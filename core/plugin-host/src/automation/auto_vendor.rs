//! AutoVendor in the game. Its rules and runs are [`pyreal_automation::auto_vendor`]; here is what
//! it sees of the open vendor and the pack, the loot profile named for the vendor, the `/ub
//! autovendor` and `/ub vendor` words, and its settings in the character's `[auto_vendor]`.
//!
//! A vendor's profile is `<Vendor Name>.utl`, else `default.utl`, looked for in
//! `<Server>/AutoVendor/<Character>/`, then `<Server>/AutoVendor/`, then the suite's
//! `AutoVendor/<Server>/` (RynthAi's own folder, copied whole), then its `AutoVendor/`.
//!
//! It is not one of the engine's switches, but it keeps to the same limits: the Automations
//! switch, a pause, Stop All and Panic, and the world's rule for vendor trips. While it works,
//! looting, walking and Auto-Sell wait; while Auto-Sell is on its own trip, it leaves the vendor to
//! it.

use crate::trace::cat_log;
use pyreal_plugin_api::LogCat;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::Duration;

use pyreal_automation::auto_vendor::{grouped, planner};
use pyreal_automation::auto_vendor::{Carried, Counter, Listing, Out, Seen, Wanted};
use pyreal_automation::{AutoVendor, Command, Mark, VendorSettings, World as _};
use pyreal_client_contract::UiRequest;
use pyreal_client_runtime::frame_hook::{HookFrame, NavRequest};
use pyreal_client_runtime::platform::files;
use pyreal_plugin_api::{gate, AutoDomain, BotFeature, Gate};
use pyreal_primitives::ObjectId;
use pyreal_rules::weenie::bitfield;

use super::files::layout::{safe_name, Files};
use super::inventory::Looting;
use super::{line_of, loot_edit, plan_of, Native, NATIVE};
use crate::loot::Profile;

/// The character's table of AutoVendor's settings.
pub const SECTION: &str = "auto_vendor";
/// The class id of pyreals.
const PYREAL: u32 = 273;
/// A container's and a focus's object classes.
const CONTAINER: u32 = 10;
pub(super) const FOCUS: u32 = 38;

/// The marks AutoVendor heeds: it sells nothing for a mark, and keeps what is marked Keep.
pub(super) fn kept(marks: &BTreeMap<u32, Mark>) -> BTreeMap<u32, Mark> {
    marks
        .iter()
        .filter(|(_, m)| **m == Mark::Keep)
        .map(|(id, m)| (*id, *m))
        .collect()
}

/// A magic focus. The server makes the four foci containers, so their class alone doesn't tell.
pub(super) fn is_focus(w: &pyreal_client_model::Weenie) -> bool {
    crate::reads::class_of(w).0 == FOCUS || w.pwd.name.starts_with("Foci of ")
}

/// How often the pack is looked at while nothing waits to be judged, in seconds.
const LOOK_EVERY: f64 = 0.1;
/// The most command words kept for the next frame.
const MAX_WORDS: usize = 32;

/// UtilityBelt's AutoVendor options by their names, and the setting each is.
pub const OPTIONS: [(&str, &str); 9] = [
    ("AutoVendor.Enabled", "vendor.enabled"),
    ("AutoVendor.EnableBuying", "vendor.buy"),
    ("AutoVendor.EnableSelling", "vendor.sell"),
    ("AutoVendor.TestMode", "vendor.test_mode"),
    ("AutoVendor.Think", "vendor.think"),
    ("AutoVendor.ShowMerchantInfo", "vendor.merchant_info"),
    ("AutoVendor.OnlyFromMainPack", "vendor.main_pack_only"),
    ("AutoVendor.Tries", "vendor.tries"),
    ("AutoVendor.TriesTime", "vendor.tries_ms"),
];

const USAGE: &str = "Usage: /ub vendor {open[p] <vendorname,vendorid,vendorhex> | buyall | \
                     sellall | clearbuy | clearsell | opencancel | addbuy[p] [count] <item> | \
                     addsell[p] [count] <item>}";

/// What a `/ub autovendor` or `/ub vendor` line asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VendorWord {
    /// `/ub autovendor [profile]`: a run at the open vendor.
    Run(Option<String>),
    /// `/ub autovendor cancel|stop|quit`.
    Stop,
    /// `/ub vendor open[p] [name|id|hex|selected]`.
    Open {
        who: String,
        partial: bool,
    },
    OpenCancel,
    BuyAll,
    SellAll,
    ClearBuy,
    ClearSell,
    AddBuy {
        count: u32,
        item: String,
        partial: bool,
    },
    AddSell {
        count: u32,
        item: String,
        partial: bool,
    },
}

/// `[count] item`: a leading whole number is the count, else one.
fn count_and_item(args: &str) -> (u32, String) {
    if let Some((first, rest)) = args.split_once(' ') {
        if let Ok(n) = first.parse::<i64>() {
            let n = u32::try_from(n.clamp(1, 1_000_000)).unwrap_or(1);
            return (n, rest.trim().to_owned());
        }
    }
    (1, args.to_owned())
}

impl VendorWord {
    /// The words after `/ub`, the first being `autovendor` or `vendor`.
    ///
    /// # Errors
    /// `/ub vendor`'s usage.
    pub fn read(words: &[String]) -> Result<Self, String> {
        let first = words
            .first()
            .map(|w| w.to_ascii_lowercase())
            .unwrap_or_default();
        if first == "autovendor" {
            let rest = words.get(1..).unwrap_or_default().join(" ");
            let rest = rest.trim();
            return Ok(match rest.to_ascii_lowercase().as_str() {
                "cancel" | "stop" | "quit" => Self::Stop,
                "" => Self::Run(None),
                _ => Self::Run(Some(rest.to_owned())),
            });
        }
        let action = words
            .get(1)
            .map(|w| w.to_ascii_lowercase())
            .unwrap_or_default();
        let args = words.get(2..).unwrap_or_default().join(" ");
        let args = args.trim();
        let add = |sell: bool, partial: bool| {
            let (count, item) = count_and_item(args);
            if item.is_empty() {
                Err(USAGE.to_owned())
            } else if sell {
                Ok(Self::AddSell {
                    count,
                    item,
                    partial,
                })
            } else {
                Ok(Self::AddBuy {
                    count,
                    item,
                    partial,
                })
            }
        };
        Ok(match action.as_str() {
            "buy" | "buyall" => Self::BuyAll,
            "sell" | "sellall" => Self::SellAll,
            "clearbuy" => Self::ClearBuy,
            "clearsell" => Self::ClearSell,
            // "open" with no name takes the nearest vendor, as "openp" does.
            "open" => Self::Open {
                who: args.to_owned(),
                partial: args.is_empty(),
            },
            "openp" => Self::Open {
                who: args.to_owned(),
                partial: true,
            },
            "opencancel" => Self::OpenCancel,
            "addbuy" => return add(false, false),
            "addbuyp" => return add(false, true),
            "addsell" => return add(true, false),
            "addsellp" => return add(true, true),
            _ => return Err(USAGE.to_owned()),
        })
    }

    /// Whether it starts something, which the Automations switch must allow.
    #[must_use]
    pub const fn acts(&self) -> bool {
        !matches!(
            self,
            Self::Stop | Self::OpenCancel | Self::ClearBuy | Self::ClearSell
        )
    }
}

/// AutoVendor's settings from `[auto_vendor]`: `enabled`, `buy`, `sell`, `test_mode`, `think`,
/// `merchant_info`, `main_pack_only`, `tries` and `tries_ms`.
#[must_use]
pub fn settings(text: &str) -> (VendorSettings, Option<String>) {
    let mut s = VendorSettings::default();
    let doc: toml::Table = match text.parse() {
        Ok(d) => d,
        Err(e) => return (s, Some(format!("auto-vendor.toml could not be read: {e}"))),
    };
    let flag = |k: &str, d: bool| doc.get(k).and_then(toml::Value::as_bool).unwrap_or(d);
    let whole = |k: &str, d: u32, (lo, hi): (u32, u32)| {
        doc.get(k).and_then(toml::Value::as_integer).map_or(d, |n| {
            u32::try_from(n.clamp(i64::from(lo), i64::from(hi))).unwrap_or(d)
        })
    };
    s.enabled = flag("enabled", s.enabled);
    s.buying = flag("buy", s.buying);
    s.selling = flag("sell", s.selling);
    s.test_mode = flag("test_mode", s.test_mode);
    s.think = flag("think", s.think);
    s.merchant_info = flag("merchant_info", s.merchant_info);
    s.main_pack_only = flag("main_pack_only", s.main_pack_only);
    s.tries = whole("tries", s.tries, pyreal_automation::auto_vendor::TRIES);
    s.tries_ms = whole(
        "tries_ms",
        s.tries_ms,
        pyreal_automation::auto_vendor::TRIES_MS,
    );
    (s, None)
}

/// The settings as `[auto_vendor]` keeps them.
fn table(s: &VendorSettings) -> toml::Table {
    let mut t = toml::Table::new();
    for (key, on) in [
        ("enabled", s.enabled),
        ("buy", s.buying),
        ("sell", s.selling),
        ("test_mode", s.test_mode),
        ("think", s.think),
        ("merchant_info", s.merchant_info),
        ("main_pack_only", s.main_pack_only),
    ] {
        t.insert(key.into(), on.into());
    }
    t.insert("tries".into(), i64::from(s.tries).into());
    t.insert("tries_ms".into(), i64::from(s.tries_ms).into());
    t
}

/// The folders a vendor's profile is looked for in: the character's, the server's, then the
/// suite's `AutoVendor/` for this server and for every server, as RynthAi lays its own out.
#[must_use]
pub fn profile_dirs(f: &Files) -> [PathBuf; 4] {
    let shared = f.root.join(super::files::layout::AUTO_VENDOR);
    [
        f.vendor_dir().join(safe_name(&f.character)),
        f.vendor_dir(),
        shared.join(safe_name(&f.world)),
        shared,
    ]
}

/// `name` as one file's name: a path's separators and what Windows refuses made `_`.
fn file_part(name: &str) -> String {
    name.trim()
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect()
}

/// The profile for `vendor`, or the one `named` on `/ub autovendor`: its file and text.
///
/// # Errors
/// Neither it nor a `default.utl` is there: where it was looked for in the server's folder.
pub fn profile_file(
    f: &Files,
    vendor: &str,
    named: Option<&str>,
) -> Result<(PathBuf, String), PathBuf> {
    let names = match named.map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) => {
            let n = file_part(n);
            if Path::new(&n).extension().is_some() {
                vec![n]
            } else {
                vec![n.clone(), format!("{n}.utl")]
            }
        }
        None => vec![format!("{}.utl", file_part(vendor))],
    };
    let dirs = profile_dirs(f);
    let theirs = dirs.iter().flat_map(|d| names.iter().map(|n| d.join(n)));
    let fallbacks = dirs.iter().map(|d| d.join("default.utl"));
    for path in theirs.chain(fallbacks) {
        if let Ok(bytes) = files::read(&path) {
            return Ok((path, loot_edit::decode(&bytes).0));
        }
    }
    Err(f.vendor_dir().join(&names[names.len() - 1]))
}

/// Whether the profile at `path` is the vendor's own word on it: one named on `/ub autovendor`,
/// or any but `default.utl`. A vendor that pays nothing is sold nothing with `default.utl`.
#[must_use]
pub fn own_profile(path: &Path, named: Option<&str>) -> bool {
    named.is_some_and(|n| !n.trim().is_empty())
        || !path
            .file_name()
            .is_some_and(|f| f.to_string_lossy().eq_ignore_ascii_case("default.utl"))
}

/// What the game keeps of AutoVendor between frames.
#[derive(Debug, Default)]
pub struct Vendoring {
    pub core: AutoVendor,
    /// The pack as the vendor's profile judges it, with the player's Keep marks.
    looting: Looting,
    /// The same profile, for what to buy.
    profile: Option<Profile>,
    /// The profile is the vendor's own (see [`own_profile`]).
    own_profile: bool,
    /// What the profile says to each ware, by its id, and the appraisal it was said of.
    wants: HashMap<u32, (u64, Option<Wanted>)>,
    /// The vendor open at the last frame, and its name.
    open: Option<(u32, String)>,
    /// Command words for the next frame.
    words: Vec<VendorWord>,
    /// The action the run waits on, and the answers come.
    waiting: Option<i64>,
    answers: Vec<Result<(), String>>,
    /// The `/ub vendor` lists' buys and sells under way, and whether each sells.
    lists: BTreeMap<i64, bool>,
    /// Those refused, and why.
    refused: Vec<(bool, String)>,
    /// When the pack was last looked at (frame time).
    seen_at: Option<f64>,
    /// The engine's looting, walking and errands are held for it.
    holding: bool,
    /// The use that opens a vendor, in the host's queue or sent.
    using: Option<i64>,
    /// A stop came while a vendor was being opened, so the walk up to it is let go.
    let_go: bool,
}

impl Vendoring {
    #[must_use]
    pub fn new(settings: VendorSettings) -> Self {
        Self {
            core: AutoVendor::new(settings),
            ..Self::default()
        }
    }

    /// The player's marks: only Keep matters here, since AutoVendor sells nothing for a mark.
    pub fn set_marks(&mut self, marks: &BTreeMap<u32, Mark>) {
        self.looting.set_marks(kept(marks));
        self.seen_at = None;
    }

    /// An answer the host settled; whether it was AutoVendor's.
    pub fn settle(&mut self, id: i64, result: &Result<(), String>) -> bool {
        if self.waiting == Some(id) {
            self.waiting = None;
            self.answers.push(result.clone());
            return true;
        }
        let Some(sell) = self.lists.remove(&id) else {
            return false;
        };
        if let Err(why) = result {
            if !matches!(why.as_str(), "timeout" | "busy" | "stopped") {
                self.refused.push((sell, why.clone()));
            }
        }
        true
    }

    /// The player's Stop All or Panic.
    pub fn cancel(&mut self) {
        self.let_go |= self.core.opening().is_some();
        self.core.cancel();
        self.words.clear();
        self.answers.clear();
        self.refused.clear();
        self.lists.clear();
        self.waiting = None;
    }
}

/// `vendor`'s name, or its id.
fn name_of(frame: &HookFrame<'_>, vendor: u32) -> String {
    frame
        .world
        .weenie(ObjectId(vendor))
        .map(|w| w.pwd.name.clone())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| format!("0x{vendor:08X}"))
}

/// The open vendor's own currency's name; `None` at a vendor paid in pyreals.
fn currency(frame: &HookFrame<'_>) -> Option<String> {
    let id = frame.world.shop.trade_currency()?;
    let name = &frame.world.shop.profile.trade_name;
    Some(if name.is_empty() {
        format!("wcid {}", id.0)
    } else {
        name.clone()
    })
}

/// What is said of a vendor as it opens.
fn opened_line(s: &VendorSettings, frame: &HookFrame<'_>, vendor: u32, name: &str) -> String {
    if !s.merchant_info {
        return format!("Vendor open: {name}");
    }
    let p = &frame.world.shop.profile;
    let on = |b: bool| {
        if s.enabled && b {
            "Enabled"
        } else {
            "Disabled"
        }
    };
    let most =
        u32::try_from(p.max_value).map_or_else(|_| "none".to_owned(), |n| grouped(u64::from(n)));
    let mut line = format!(
        "{name}[0x{vendor:08X}]: BuyRate: {:.0}% SellRate: {:.0}% MaxValue: {most} Buy: {} Sell: {}",
        p.buy_price * 100.0,
        p.sell_price * 100.0,
        on(s.buying),
        on(s.selling)
    );
    if let Some(c) = currency(frame) {
        line.push_str(&format!(" Currency: {c}"));
    }
    line
}

/// The vendor `who` names: its id in decimal or hex, `selected`, else the nearest of its name (or,
/// `partial`, holding it); no name is the nearest of all.
fn find_vendor(frame: &HookFrame<'_>, who: &str, partial: bool) -> Option<u32> {
    let world = frame.world;
    let is_vendor = |id: ObjectId| {
        world
            .weenie(id)
            .is_some_and(|w| w.pwd.bitfield & bitfield::VENDOR != 0)
    };
    let who = who.trim();
    if !who.is_empty() {
        let hex = who
            .strip_prefix("0x")
            .or_else(|| who.strip_prefix("0X"))
            .unwrap_or(who);
        let by_id = [who.parse::<u32>().ok(), u32::from_str_radix(hex, 16).ok()]
            .into_iter()
            .flatten()
            .map(ObjectId)
            .find(|id| is_vendor(*id));
        let selected = who
            .eq_ignore_ascii_case("selected")
            .then_some(world.selected)
            .flatten()
            .filter(|id| is_vendor(*id));
        if let Some(id) = by_id.or(selected) {
            return Some(id.0);
        }
    }
    let here = frame.places.player()?;
    let want = who.to_lowercase();
    world
        .tables
        .weenies
        .iter()
        .filter(|(_, w)| {
            let name = w.pwd.name.to_lowercase();
            w.pwd.bitfield & bitfield::VENDOR != 0
                && w.pwd.container_id.is_none()
                && w.pwd.wielder_id.is_none()
                && (want.is_empty() || name == want || (partial && name.contains(&want)))
        })
        .filter_map(|(id, _)| {
            let at = frame.places.object(id)?;
            Some((pyreal_primitives::position::distance(&here, &at), id.0))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
        .map(|(_, id)| id)
}

/// Queue one of AutoVendor's commands.
fn send(
    cmd: Command,
    frame: &HookFrame<'_>,
    actions: &mut crate::actions::ActionQueue,
) -> Result<i64, String> {
    let plan = plan_of(cmd, frame)?;
    actions
        .push(NATIVE, plan, frame.local_time)
        .map_err(|e| e.to_string())
}

impl Native {
    /// AutoVendor's settings as they are in force.
    #[must_use]
    pub fn vendor_settings(&self) -> VendorSettings {
        self.vendoring.core.settings
    }

    /// AutoVendor's settings changed: in force at once and kept in the character's file.
    pub(super) fn set_vendor_settings(&mut self, s: VendorSettings) -> Result<(), String> {
        self.vendoring.core.settings = s;
        self.doc.set_section(SECTION, table(&s));
        self.keep_settings("AutoVendor")
    }

    /// `/ub opt set` or `get` of one of [`OPTIONS`], by its setting `key`.
    pub(super) fn vendor_option(
        &mut self,
        key: &str,
        value: Option<&str>,
    ) -> Result<String, String> {
        let name = OPTIONS
            .iter()
            .find(|(_, k)| *k == key)
            .map_or(key, |(n, _)| n);
        if let Some(value) = value {
            let value = match value.trim().to_ascii_lowercase().as_str() {
                "true" | "on" | "yes" => "yes".to_owned(),
                "false" | "off" | "no" => "no".to_owned(),
                "1" if !key.starts_with("vendor.tries") => "yes".to_owned(),
                "0" if !key.starts_with("vendor.tries") => "no".to_owned(),
                other => other.to_owned(),
            };
            self.set_knob(key, &value)?;
        }
        let now = self
            .knobs()
            .into_iter()
            .find(|(k, _)| *k == key)
            .map_or_else(String::new, |(_, v)| match v.as_str() {
                "yes" => "true".to_owned(),
                "no" => "false".to_owned(),
                _ => v,
            });
        Ok(format!("{name} is {now}."))
    }

    /// A `/ub autovendor` or `/ub vendor` word, carried out at the next frame, which says what came
    /// of it.
    pub(super) fn vendor_word(&mut self, word: VendorWord) -> Result<String, String> {
        if word.acts() {
            if let Some(why) = self.refusal(BotFeature::VendorTrip) {
                return Err(why);
            }
        }
        if self.vendoring.words.len() >= MAX_WORDS {
            return Err("AutoVendor has too many commands waiting.".to_owned());
        }
        self.vendoring.words.push(word);
        Ok(String::new())
    }

    /// One frame of AutoVendor, after the engine's own.
    pub(super) fn auto_vendor_step(
        &mut self,
        frame: &mut HookFrame<'_>,
        actions: &mut crate::actions::ActionQueue,
        nav: &mut crate::nav::Nav,
        printed: &mut Vec<pyreal_client_contract::chat::interface::ChatMessage>,
        chat_out: &mut Vec<String>,
    ) {
        let now = self.clock.now();
        let shop = &frame.world.shop;
        let open = shop.vendor_id.filter(|_| shop.is_open()).map(|v| v.0);
        let v = &self.vendoring;
        let quiet = open == v.open.as_ref().map(|o| o.0)
            && v.words.is_empty()
            && v.answers.is_empty()
            && v.refused.is_empty()
            && !v.let_go
            && !v.holding
            && !v.core.holds(now)
            && !v.core.looking();
        if quiet {
            return;
        }
        if !self.engine.is_allowed() {
            self.vendoring.cancel();
            self.vendoring.open = open.map(|id| (id, name_of(frame, id)));
            if std::mem::take(&mut self.vendoring.holding) {
                self.engine.set_errand(&mut self.world, false);
            }
            return;
        }
        let mut outs = Vec::new();
        if std::mem::take(&mut self.vendoring.let_go) {
            outs.push(Out::LetGo);
        }
        for r in std::mem::take(&mut self.vendoring.answers) {
            outs.extend(self.vendoring.core.answered(&r, now));
        }
        for (sell, why) in std::mem::take(&mut self.vendoring.refused) {
            let what = if sell { "sell" } else { "buy" };
            outs.push(Out::Say(format!("AutoVendor: {what} refused: {why}")));
            outs.push(Out::Clear { sell });
        }
        self.vendor_changed(frame, open, now, &mut outs);
        for word in std::mem::take(&mut self.vendoring.words) {
            self.vendor_ask(frame, word, now, &mut outs);
        }
        if self.vendoring.core.holds(now) {
            if let Some(why) = self.vendor_blocked() {
                self.vendoring.core.cancel();
                outs.push(Out::Say(why));
            }
        }
        let holds = self.vendoring.core.holds(now);
        if holds != self.vendoring.holding {
            self.vendoring.holding = holds;
            self.engine.set_errand(&mut self.world, holds);
            // What the engine lets go of is let go before AutoVendor queues anything of its own.
            if holds {
                self.carry_out(frame, actions, nav, printed, chat_out);
            }
        }
        self.vendor_carry(frame, actions, printed, chat_out, outs);
        let v = &self.vendoring;
        let look = v.core.looking()
            && (v.looting.backlog > 0
                || v.seen_at
                    .is_none_or(|t| frame.local_time - t >= LOOK_EVERY || frame.local_time < t));
        let seen = look.then(|| self.vendor_seen(frame));
        let outs = self.vendoring.core.tick(now, seen.as_ref());
        self.vendor_carry(frame, actions, printed, chat_out, outs);
    }

    /// Why AutoVendor may not work now: the world does not let it. It works with the run stopped
    /// or paused, as RynthAi's goes whether the macro runs or not. Stop All and a panic end it.
    fn vendor_blocked(&self) -> Option<String> {
        let policy = self.world.policy();
        let ctx = self.engine.status().context;
        match gate(
            policy,
            self.world.policy_origin(),
            BotFeature::VendorTrip,
            Some(AutoDomain::Vendor),
            &ctx,
        ) {
            Gate::Allowed => None,
            Gate::AtTheKeyboard { .. } if self.engine.input_within(policy.bots.attended_for()) => {
                None
            }
            g => Some(format!(
                "AutoVendor: stopped. {}",
                g.sentence().unwrap_or_default()
            )),
        }
    }

    /// The vendor window opened, closed or changed vendors since the last frame.
    fn vendor_changed(
        &mut self,
        frame: &HookFrame<'_>,
        open: Option<u32>,
        now: Duration,
        outs: &mut Vec<Out>,
    ) {
        if open == self.vendoring.open.as_ref().map(|o| o.0) {
            return;
        }
        if let Some((_, name)) = self.vendoring.open.take() {
            outs.extend(self.vendoring.core.closed(&name));
        }
        let Some(vendor) = open else {
            return;
        };
        let name = name_of(frame, vendor);
        self.vendoring.open = Some((vendor, name.clone()));
        self.vendoring.core.opened(vendor);
        let settings = self.vendoring.core.settings;
        outs.push(Out::Say(opened_line(&settings, frame, vendor, &name)));
        if settings.enabled {
            for dir in self.files.iter().flat_map(profile_dirs) {
                if let Err(e) = files::make_dirs(&dir) {
                    cat_log!(
                        warn,
                        "automation",
                        LogCat::Vendor,
                        "{} could not be made: {e}",
                        dir.display()
                    );
                }
            }
            self.vendor_start(vendor, &name, None, now, outs);
        }
    }

    /// Start a run at the open vendor, with its profile or the one `named`.
    fn vendor_start(
        &mut self,
        vendor: u32,
        name: &str,
        named: Option<&str>,
        now: Duration,
        outs: &mut Vec<Out>,
    ) {
        let ready =
            if self.engine.on_vendor_trip() {
                Err("AutoVendor: Auto-Sell is trading here on its own trip, so this vendor is left \
                 to it."
                .to_owned())
            } else {
                self.vendor_load(name, named)
            };
        match ready {
            Ok(()) => self.vendoring.core.start(vendor, name, now),
            Err(why) => {
                // A run under way ends with the one line below.
                drop(self.vendoring.core.stop());
                outs.push(Out::Say(why));
                let end = format!("AutoVendor finished: {name}");
                outs.push(self.vendoring.core.think(end));
            }
        }
    }

    /// Load the profile for `vendor` (or the one `named`) to judge the pack and the wares by.
    fn vendor_load(&mut self, vendor: &str, named: Option<&str>) -> Result<(), String> {
        let f = self.files.as_ref().ok_or_else(|| {
            "AutoVendor cannot load profiles. Settings folder missing.".to_owned()
        })?;
        let (path, text) = profile_file(f, vendor, named)
            .map_err(|path| format!("AutoVendor: No vendor profile exists: {}", path.display()))?;
        let profile = Profile::read(&text).map_err(|e| {
            format!(
                "AutoVendor: Unable to load loot profile {}: {}",
                path.display(),
                e.0
            )
        })?;
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        self.vendoring.looting.set_profile(&name, Some(&text));
        self.vendoring.profile = Some(profile);
        self.vendoring.own_profile = own_profile(&path, named);
        self.vendoring.wants.clear();
        self.vendoring.seen_at = None;
        Ok(())
    }

    /// One command word, in the frame.
    fn vendor_ask(
        &mut self,
        frame: &HookFrame<'_>,
        word: VendorWord,
        now: Duration,
        outs: &mut Vec<Out>,
    ) {
        match word {
            VendorWord::Run(named) => match self.vendoring.open.clone() {
                None => outs.push(
                    self.vendoring
                        .core
                        .think("AutoVendor Fatal - no vendor, cannot start".to_owned()),
                ),
                Some((_, name)) if !self.vendoring.core.settings.enabled => {
                    outs.push(Out::Say(
                        "AutoVendor is disabled (/ub opt set AutoVendor.Enabled true)".to_owned(),
                    ));
                    let end = format!("AutoVendor finished: {name}");
                    outs.push(self.vendoring.core.think(end));
                }
                Some((vendor, name)) => {
                    self.vendor_start(vendor, &name, named.as_deref(), now, outs);
                }
            },
            VendorWord::Stop => outs.extend(self.vendoring.core.stop()),
            VendorWord::Open { who, partial } => {
                let Some(target) = find_vendor(frame, &who, partial) else {
                    let why = "AutoVendor failed to open vendor".to_owned();
                    outs.push(self.vendoring.core.think(why));
                    return;
                };
                if self.engine.on_vendor_trip() {
                    outs.push(Out::Say(
                        "AutoVendor: Auto-Sell is on its own vendor trip; ask again when it is \
                         done."
                            .to_owned(),
                    ));
                    return;
                }
                match self.vendoring.open.clone() {
                    // Already open: as though it had just opened.
                    Some((vendor, name)) if vendor == target => {
                        if self.vendoring.core.settings.enabled {
                            self.vendor_start(vendor, &name, None, now, outs);
                        }
                    }
                    _ => self.vendoring.core.open(target, now),
                }
            }
            VendorWord::OpenCancel => outs.extend(self.vendoring.core.open_cancel()),
            VendorWord::ClearBuy => self.vendoring.core.clear_buy(),
            VendorWord::ClearSell => self.vendoring.core.clear_sell(),
            VendorWord::BuyAll => {
                let seen = self.vendor_seen(frame);
                outs.extend(self.vendoring.core.buy_all(&seen));
            }
            VendorWord::SellAll => {
                let seen = self.vendor_seen(frame);
                outs.extend(self.vendoring.core.sell_all(&seen));
            }
            VendorWord::AddBuy {
                count,
                item,
                partial,
            } => {
                let counter = self.vendor_counter(frame);
                outs.extend(
                    self.vendoring
                        .core
                        .add_buy(count, &item, partial, counter.as_ref()),
                );
            }
            VendorWord::AddSell {
                count,
                item,
                partial,
            } => {
                let seen = self.vendor_seen(frame);
                outs.extend(
                    self.vendoring
                        .core
                        .add_sell(count, &item, partial, now, &seen),
                );
            }
        }
    }

    /// Take back the use that opens a vendor, so one still waiting its turn is never sent.
    fn drop_use(&mut self, actions: &mut crate::actions::ActionQueue) {
        if let Some(id) = self.vendoring.using.take() {
            actions.drop_action(NATIVE, id);
        }
    }

    /// Carry out what AutoVendor asked.
    fn vendor_carry(
        &mut self,
        frame: &mut HookFrame<'_>,
        actions: &mut crate::actions::ActionQueue,
        printed: &mut Vec<pyreal_client_contract::chat::interface::ChatMessage>,
        chat_out: &mut Vec<String>,
        outs: Vec<Out>,
    ) {
        for out in outs {
            match out {
                Out::Say(line) => printed.push(line_of(&line)),
                Out::Think(line) => {
                    let me = frame
                        .world
                        .player
                        .and_then(|p| frame.world.weenie(p))
                        .map_or_else(|| self.character.clone(), |w| w.pwd.name.clone());
                    chat_out.push(format!("/t {me}, {line}"));
                }
                Out::Act(cmd) => match send(cmd, frame, actions) {
                    Ok(id) => self.vendoring.waiting = Some(id),
                    Err(why) => self.vendoring.answers.push(Err(why)),
                },
                Out::Do(cmd) => {
                    let sells = match cmd {
                        Command::Sell(_) => Some(true),
                        Command::Buy(_) => Some(false),
                        _ => None,
                    };
                    // One try to open a vendor at a time: the last one no longer waits its turn.
                    let uses = matches!(cmd, Command::Use(_));
                    if uses {
                        self.drop_use(actions);
                    }
                    match (send(cmd, frame, actions), sells) {
                        (Ok(id), Some(sell)) => {
                            self.vendoring.lists.insert(id, sell);
                        }
                        (Err(why), Some(sell)) => self.vendoring.refused.push((sell, why)),
                        (Err(why), None) => {
                            cat_log!(debug, "automation", LogCat::Vendor, "AutoVendor: {why}")
                        }
                        (Ok(id), None) => {
                            if uses {
                                self.vendoring.using = Some(id);
                            }
                        }
                    }
                }
                Out::Clear { sell } => {
                    frame.request(UiRequest::VendorClearList { sell, item: None });
                }
                // A use that walks the character up is let go by a turn of one degree.
                Out::LetGo => {
                    self.drop_use(actions);
                    if let Some(h) = self.world.obs.heading {
                        frame.nav(NavRequest::Heading((h + 359.0) % 360.0));
                    }
                }
            }
        }
    }

    /// The open vendor, with what the profile says to each ware.
    fn vendor_counter(&mut self, frame: &HookFrame<'_>) -> Option<Counter> {
        let world = frame.world;
        let vendor = world.shop.vendor_id.filter(|_| world.shop.is_open())?;
        let ch = self.vendoring.looting.matcher_character(frame);
        let v = &mut self.vendoring;
        let listings = world
            .shop
            .stock
            .iter()
            .map(|p| {
                let wanted = v.profile.as_ref().and_then(|profile| {
                    // A ware appraised since is asked about again.
                    let stamp = world.appraisal.delivery(p.iid);
                    match v.wants.get(&p.iid.0) {
                        Some((s, wanted)) if *s == stamp => wanted.clone(),
                        _ => {
                            let wanted =
                                profile
                                    .purchase(world, &ch, p.iid)
                                    .map(|(rule, keep)| Wanted {
                                        keep,
                                        rule: rule.name.clone(),
                                    });
                            v.wants.insert(p.iid.0, (stamp, wanted.clone()));
                            wanted
                        }
                    }
                });
                Listing {
                    id: p.iid.0,
                    name: p.pwd.name.clone(),
                    item_type: p.pwd.obj_type,
                    amount: u32::try_from(p.amount).ok(),
                    stack: u32::from(p.pwd.stack_size.unwrap_or(1)).max(1),
                    max_stack: u32::from(p.pwd.max_stack_size.unwrap_or(1)).max(1),
                    value: p.pwd.value.unwrap_or(0),
                    pack_slot: world.needs_pack_slot(p.iid),
                    container: world
                        .weenie(p.iid)
                        .is_some_and(|w| crate::reads::class_of(w).0 == CONTAINER && !is_focus(w)),
                    wanted,
                }
            })
            .collect();
        let profile = &world.shop.profile;
        Some(Counter {
            vendor: vendor.0,
            name: name_of(frame, vendor.0),
            buy_rate: profile.buy_price,
            sell_rate: profile.sell_price,
            types: profile.item_types,
            currency: currency(frame),
            listings,
        })
    }

    /// What AutoVendor sees this frame: the vendor and the pack.
    fn vendor_seen(&mut self, frame: &HookFrame<'_>) -> Seen {
        let world = frame.world;
        let view = frame.view;
        let Some(me) = world.player else {
            return Seen::default();
        };
        self.vendoring.seen_at = Some(frame.local_time);
        let inventory = self.vendoring.looting.build(frame);
        let counter = self.vendor_counter(frame);
        let carried_as = |id: ObjectId, place: &str, order: u32| Carried {
            takes: view.sell_safety(id).vendor_refusal == Some(0),
            holds: world.needs_pack_slot(id)
                || world
                    .inventory(id)
                    .is_some_and(|i| !i.items.is_empty() || !i.containers.is_empty()),
            focus: world.weenie(id).is_some_and(is_focus),
            place: place.to_owned(),
            order,
        };
        let sides: Vec<ObjectId> = view.contained_containers(me).to_vec();
        let mut carried = BTreeMap::new();
        let mut order = 0;
        for (n, pack) in std::iter::once(me).chain(sides.iter().copied()).enumerate() {
            let place = if n == 0 {
                "Main Pack".to_owned()
            } else {
                format!("{} #{n}", name_of(frame, pack.0))
            };
            for id in view.container_contents(pack).iter() {
                order += 1;
                carried.insert(id.0, carried_as(*id, &place, order));
            }
        }
        for id in sides
            .iter()
            .copied()
            .chain(view.equipment(me).iter().map(|(i, _)| *i))
        {
            order += 1;
            carried
                .entry(id.0)
                .or_insert_with(|| carried_as(id, "Main Pack", order));
        }
        let currency = counter.as_ref().is_some_and(|c| c.currency.is_some());
        let funds = if currency {
            u64::try_from(world.trade_currency_held().unwrap_or(0)).unwrap_or(0)
        } else {
            inventory.coins
        };
        let free_main = inventory
            .packs
            .first()
            .map_or(0, |p| p.slots.saturating_sub(p.used));
        let pack_slots = world
            .weenie(me)
            .and_then(|w| w.pwd.containers_capacity)
            .map_or(7, u32::from);
        let free_packs = pack_slots.saturating_sub(u32::try_from(sides.len()).unwrap_or(u32::MAX));
        let pyreal_stack = inventory
            .items
            .values()
            .find(|t| t.class == PYREAL)
            .map_or(planner::PYREAL_STACK, |t| t.max_stack);
        let judged = self.vendoring.looting.backlog == 0;
        Seen {
            counter,
            funds,
            free_main,
            free_packs,
            pyreal_stack,
            judged,
            ready: inventory.ready && !inventory.busy,
            listed: (
                !world.shop.buy_list.is_empty(),
                !world.shop.sell_list.is_empty(),
            ),
            carried,
            inventory: std::sync::Arc::new(inventory),
            own_profile: self.vendoring.own_profile,
        }
    }
}

#[cfg(test)]
mod tests;
