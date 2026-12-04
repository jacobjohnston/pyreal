//! The automation engine in the interface: its status fills the Automation window and the chat
//! window's Automation tab, and their requests and the player's presses go back to it.

use std::collections::BTreeSet;
use std::time::Duration;

use pyreal_automation::{ActivityState, Held, LineKind, Phase, Status};
use pyreal_horizon::ui::panels::automation::{
    AutomationRequest, AutomationView, BuffOthersAsk, CombatPage, CombatRequest, FeatureView,
    HuntAsk, HuntView, LogKind, LogLine, LootAsk, LootView, MetaRequest, MetaRule, MetaState,
    MetasView, RowToggle, RuleLine, RuleView, RunState, SafeChoice, SafeView, SellAsk, SellView,
    WeaponPick,
};
use pyreal_horizon::ui::panels::away_report::AwayReportView;
use pyreal_horizon::ui::panels::buff_others::{BuffOthersView, ComponentLine, LineRow};
use pyreal_horizon::ui::panels::connect_claude::{ConnectRequest, ConnectView, TestShown};
use pyreal_horizon::ui::panels::shop::{
    Coin, PlayerShopRow, PlayerShopStage, PlayerShopView, ShopAsk, ShopView, StockLine, TradeLine,
};
use pyreal_plugin_api::BotFeature;
use pyreal_plugin_host::automation::away::{AfterDeath, StaySafe};
use pyreal_plugin_host::automation::claude::Tested;
use pyreal_plugin_host::automation::metas::{MetaAsk, MetaView};
use pyreal_plugin_host::automation::{Ask, LootChange, Native, SellChange};

/// The most log lines the Log tab is handed.
pub(crate) const LOG_SHOWN: usize = 500;

/// What the shell keeps between frames for the window and the Automation tab.
#[derive(Debug, Default)]
pub(crate) struct AutomationSurface {
    /// The features on at the last frame.
    on: BTreeSet<BotFeature>,
    /// The run stopped with nothing left on, by the world's rules, Stop All, Panic or the
    /// watchdog: the Automation tab stays until a feature is switched on. Why, for the Low-Power
    /// card.
    stopped: Option<String>,
    /// The log's length and last line's time when the Log tab's lines were taken.
    log_key: (usize, u64),
    log: Vec<LogLine>,
    /// How many older lines were left out of `log`.
    log_dropped: usize,
    /// The view last handed over.
    last: Option<AutomationView>,
    /// The character and the count of the interface's marks last handed to the engine.
    marks_seen: Option<(String, u64)>,
    /// Auto-Loot's and Auto-Sell's settings, with the engine's settings serial and when the
    /// loot folder was listed.
    settings: Option<(u64, std::time::Instant, LootView, SellView)>,
    /// The player's hold at the last frame: when they last acted, and how much is left. It goes
    /// to the interface every frame, apart from the view.
    hold: (Option<Duration>, Option<Duration>),
}

/// How long the loot folder's listing serves before it is read again.
const PROFILES_FRESH: Duration = Duration::from_secs(2);

/// A request of the window's as the engine takes it: a request, or a feature's setting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ToEngine {
    Ask(Ask),
    Setting(BotFeature, &'static str, String),
    Loot(LootChange),
    Sell(SellChange),
    /// A request of the Metas tab's.
    Meta(MetaAsk),
    /// Open the metas folder in the system's file window.
    MetasFolder,
}

/// A request of the window's as the engine takes it.
#[must_use]
pub(crate) fn ask_of(r: AutomationRequest) -> ToEngine {
    let bot = |key, value: String| ToEngine::Setting(BotFeature::BuffBot, key, value);
    ToEngine::Ask(match r {
        AutomationRequest::Pause => Ask::Pause,
        AutomationRequest::Resume => Ask::Resume,
        AutomationRequest::HandBack => Ask::HandBack,
        AutomationRequest::StopAll => Ask::StopAll,
        AutomationRequest::Panic => Ask::Panic,
        AutomationRequest::Switch { feature, on } => Ask::Switch(feature, on),
        AutomationRequest::Toggle { feature, index, on } => Ask::Toggle(feature, index, on),
        AutomationRequest::BuffOthers(a) => {
            return match a {
                BuffOthersAsk::SetPostHere => bot("post", "here".into()),
                BuffOthersAsk::Cooldown(m) => bot("cooldown_minutes", m.to_string()),
                BuffOthersAsk::LineMax(n) => bot("line_max", n.to_string()),
                BuffOthersAsk::FriendsFirst(on) => {
                    bot("friends_first", if on { "yes" } else { "no" }.into())
                }
                BuffOthersAsk::AdvertiseMinutes(m) => bot("advertise_minutes", m.to_string()),
                BuffOthersAsk::Advert(words) => bot("advert", words),
            }
        }
        AutomationRequest::Shop(a) => {
            let shop = |key, value: String| ToEngine::Setting(BotFeature::Shop, key, value);
            return match a {
                ShopAsk::SetPostHere => shop("post", "here".into()),
                ShopAsk::Accept => shop("sale", "accept".into()),
                ShopAsk::Decline => shop("sale", "decline".into()),
                ShopAsk::ConfirmEachSale(on) => {
                    shop("confirm_each_sale", if on { "yes" } else { "no" }.into())
                }
                ShopAsk::Price { item, amount, coin } => {
                    shop("price", format!("{item:08X} {amount} {}", coin.key()))
                }
                ShopAsk::Remove(item) => shop("price", format!("{item:08X} off")),
                ShopAsk::Add(item) => shop("price", format!("{item:08X} add")),
            };
        }
        AutomationRequest::Loot(a) => {
            return ToEngine::Loot(match a {
                LootAsk::Profile(n) => LootChange::Profile(n),
                LootAsk::Fellows(on) => LootChange::Fellows(on),
                LootAsk::Chests(on) => LootChange::Chests(on),
                LootAsk::Salvage(on) => LootChange::Salvage(on),
                LootAsk::CombineBags(on) => LootChange::CombineBags(on),
                LootAsk::Tidy(on) => LootChange::Tidy(on),
                LootAsk::KeepUnlearned(on) => LootChange::KeepUnlearned(on),
                LootAsk::ViiiComponents(on) => LootChange::ViiiComponents(on),
                LootAsk::Range(m) => LootChange::Range(m),
            })
        }
        AutomationRequest::Meta(m) => {
            return match m {
                MetaRequest::Choose(f) => ToEngine::Meta(MetaAsk::Choose(f)),
                MetaRequest::Switch(on) => ToEngine::Meta(MetaAsk::Switch(on)),
                MetaRequest::Reload => ToEngine::Meta(MetaAsk::Reload),
                MetaRequest::Reset => ToEngine::Meta(MetaAsk::Reset),
                MetaRequest::GoTo(s) => ToEngine::Meta(MetaAsk::GoTo(s)),
                MetaRequest::CheckOnce => ToEngine::Meta(MetaAsk::CheckOnce),
                MetaRequest::Add(p, replace) => ToEngine::Meta(MetaAsk::Add(p, replace)),
                MetaRequest::OpenFolder => ToEngine::MetasFolder,
            }
        }
        AutomationRequest::Sell(a) => {
            return ToEngine::Sell(match a {
                SellAsk::Junk(on) => SellChange::Junk(on),
                SellAsk::Profile(on) => SellChange::Profile(on),
                SellAsk::FreeSlots(n) => SellChange::FreeSlots(n),
                SellAsk::Restock { name, count } => SellChange::Restock { name, count },
            })
        }
    })
}

/// Auto-Loot's settings for its row, from the character's file and the profile in use.
#[must_use]
pub(crate) fn loot_view(n: &Native) -> LootView {
    let (s, profile) = n.loot_choice();
    let rules = if profile.is_some() {
        n.loot_rules()
            .into_iter()
            .map(|r| RuleLine {
                name: r.name,
                action: r.action,
                conditions: r.conditions,
            })
            .collect()
    } else {
        Vec::new()
    };
    LootView {
        profiles: n.loot_profiles(),
        profile,
        fellows: s.fellows,
        chests: s.chests,
        salvage: s.salvage,
        combine_bags: s.combine_bags,
        tidy: s.tidy,
        keep_unlearned: s.keep_unlearned,
        viii_components: s.viii_components,
        // Whole metres, as the row's stepper names them.
        range: u32::try_from(pyreal_primitives::num::to_i32(s.range.round())).unwrap_or(20),
        rules,
    }
}

/// Auto-Sell's settings for its row, from the character's file.
#[must_use]
pub(crate) fn sell_view(n: &Native) -> SellView {
    let s = n.sell_choice();
    SellView {
        junk: s.junk,
        profile: s.profile,
        free_slots: s.free_slots,
        restock: s.restock.into_iter().map(|r| (r.name, r.count)).collect(),
    }
}

/// What the Shop's page says while it is off.
pub(crate) const SHOP_OFF: &str = "Off. Buyers who tell you list or buy get no answer.";

/// The Shop's page from the engine's; `on` is its switch.
#[must_use]
pub(crate) fn shop_view(d: &pyreal_automation::ShopDesk, on: bool) -> ShopView {
    let coin = |c: pyreal_automation::shop::stock::Coin| match c {
        pyreal_automation::shop::stock::Coin::Pyreals => Coin::Pyreals,
        pyreal_automation::shop::stock::Coin::TradeNotes => Coin::TradeNotes,
    };
    ShopView {
        on,
        headline: if on {
            d.headline.clone()
        } else {
            SHOP_OFF.to_owned()
        },
        selling: d.selling,
        stock: d
            .stock
            .iter()
            .map(|s| StockLine {
                number: s.number,
                name: s.name.clone(),
                count: s.count,
                price: s.price.amount,
                coin: coin(s.price.coin),
                priced: s.priced,
                item: s.item,
                icon: s.icon,
            })
            .collect(),
        candidates: d.candidates.clone(),
        trade: d.trade.as_ref().filter(|_| on).map(|t| TradeLine {
            buyer: t.buyer.clone(),
            goods: t.goods.clone(),
            line: t.line.clone(),
            checked: t.checked,
            awaiting_click: t.awaiting_click,
        }),
        waiting: if on { d.waiting.clone() } else { Vec::new() },
        confirm_each_sale: d.confirm_each_sale,
        today_sales: d.today_sales,
        today_takings: d.today_takings.clone(),
        turned_away: d.turned_away.clone(),
        restarts: d.today_restarts,
        recent: d.recent.clone(),
        gap_secs: d.gap_secs,
        per_minute: d.per_minute,
        sent_last_minute: d.sent_last_minute,
        advertise: d.advertise.clone(),
    }
}

/// The buyer's Player Shop window from the host's.
#[must_use]
pub(crate) fn player_shop_view(
    v: &pyreal_plugin_host::automation::shop::ShopWindowView,
) -> PlayerShopView {
    use pyreal_automation::shop::window::Stage;
    PlayerShopView {
        shop: v.shop.clone(),
        stage: match v.stage {
            Stage::Asking => PlayerShopStage::Asking,
            Stage::Loading => PlayerShopStage::Loading,
            Stage::Ready => PlayerShopStage::Ready,
            Stage::NoAnswer => PlayerShopStage::NoAnswer,
        },
        rows: v
            .rows
            .iter()
            .map(|r| PlayerShopRow {
                number: r.number,
                name: r.name.clone(),
                count: r.count,
                price: r.price.amount,
                coin: match r.price.coin {
                    pyreal_automation::shop::stock::Coin::Pyreals => Coin::Pyreals,
                    pyreal_automation::shop::stock::Coin::TradeNotes => Coin::TradeNotes,
                },
                icon: r.icon,
            })
            .collect(),
        pages: v.pages,
        pages_in: v.pages_in,
        trade_shop: v.kind == pyreal_automation::shop::window::Kind::TradeShop,
        more: v.more,
    }
}

/// What the page says while Buff Others is off.
pub(crate) const OFF: &str = "Off. Players who tell you a profile's name get no answer.";

/// Buff Others' page from the engine's; `on` is its switch.
#[must_use]
pub(crate) fn buff_others_view(d: &pyreal_automation::Desk, on: bool) -> BuffOthersView {
    BuffOthersView {
        on,
        headline: if on {
            d.headline.clone()
        } else {
            OFF.to_owned()
        },
        taking: d.taking && on,
        line: d
            .line
            .iter()
            .map(|w| LineRow {
                place: w.place,
                name: w.name.clone(),
                profile: w.profile.clone(),
                status: w.status.clone(),
            })
            .collect(),
        components: d
            .components
            .iter()
            .map(|c| ComponentLine {
                name: c.name.clone(),
                carried: c.carried,
                lasts: c.lasts.clone(),
                low: c.low,
                out: c.out,
            })
            .collect(),
        restock: d.restock.clone(),
        profiles: d.profiles.clone(),
        cooldown_minutes: d.cooldown_minutes,
        line_max: d.line_max,
        friends_first: d.friends_first,
        advertise_minutes: d.advertise_minutes,
        advert: d.advert.clone(),
        report: d.report_lines(),
        ai_key: d.ai.key == pyreal_automation::ai::KeyState::Kept,
    }
}

/// One line of the engine's log as the Log tab shows it.
pub(crate) fn log_line(l: &pyreal_automation::LogLine) -> LogLine {
    LogLine {
        at: l.at.unix_ms / 1000,
        kind: match l.kind {
            LineKind::Stop => LogKind::Stop,
            LineKind::Refusal => LogKind::Refusal,
            LineKind::Decision | LineKind::Note => LogKind::Plain,
        },
        text: l.text.clone(),
        routine: l.routine,
    }
}

/// The Connect Claude window's view from the host's courier and the engine's AI settings.
#[must_use]
pub(crate) fn connect_view(host: &pyreal_plugin_host::PluginHost) -> ConnectView {
    let mut v = ConnectView::default();
    if let Some(c) = host.claude() {
        let k = c.view();
        v.reach = true;
        v.shown = k.shown;
        v.pasted = k.pasted;
        v.kept = k.kept;
        v.problem = k.problem;
        v.tested = match k.tested {
            Tested::Untested => TestShown::Untested,
            Tested::Testing => TestShown::Testing,
            Tested::Works => TestShown::Works,
            Tested::Refused(w) => TestShown::Refused(w),
            Tested::Failed(w) => TestShown::Failed(w),
        };
    }
    let a = host
        .automation()
        .map(Native::ai_settings)
        .unwrap_or_default();
    v.model = usize::from(a.model == pyreal_automation::ai::Model::Sonnet);
    v.daily_cents = u32::try_from(a.daily_limit / pyreal_automation::ai::CENT).unwrap_or(u32::MAX);
    v.per_player_hour = a.per_player_hour;
    if let Some(n) = host.automation() {
        let d = n.ai.desk();
        v.today = format!("{} on {} replies", d.today, d.replies_today);
        v.month = d.month;
    }
    v
}

/// One of the Connect Claude window's requests: the key through the courier, the limits to the
/// engine. Paste reads `clipboard`; the key never passes through the window.
pub(crate) fn connect_request(
    host: &mut pyreal_plugin_host::PluginHost,
    r: ConnectRequest,
    clipboard: &mut dyn crate::clipboard::HostClipboard,
) {
    let model = host
        .automation()
        .map(Native::ai_settings)
        .unwrap_or_default()
        .model;
    let ai = |host: &mut pyreal_plugin_host::PluginHost, key: &str, value: String| {
        host.set_automation_option(BotFeature::BuffBotAi, key, &value);
    };
    match r {
        ConnectRequest::Paste => {
            let text = clipboard.get_text().ok().flatten().unwrap_or_default();
            if let Some(c) = host.claude_mut() {
                // A paste that isn't a key is said on the window.
                let _ = c.paste(&text);
            }
        }
        ConnectRequest::Test => {
            if let Some(c) = host.claude_mut() {
                c.test(model);
            }
        }
        ConnectRequest::Save => {
            if let Some(c) = host.claude_mut() {
                if let Err(e) = c.save() {
                    tracing::warn!("the Claude key was not kept: {e}");
                }
            }
        }
        ConnectRequest::Remove => {
            if let Some(c) = host.claude_mut() {
                if let Err(e) = c.remove() {
                    tracing::warn!("the Claude key was not removed: {e}");
                }
            }
        }
        ConnectRequest::Closed => {
            if let Some(c) = host.claude_mut() {
                c.forget_pasted();
            }
        }
        ConnectRequest::Model(i) => {
            let m = if i == 1 {
                pyreal_automation::ai::Model::Sonnet
            } else {
                pyreal_automation::ai::Model::Haiku
            };
            ai(host, "ai_model", m.id().to_owned());
        }
        ConnectRequest::DailyCents(c) => ai(host, "ai_daily_cents", c.to_string()),
        ConnectRequest::PerPlayerHour(n) => ai(host, "ai_per_player_hour", n.to_string()),
    }
}

/// A monster rule as the window shows it.
#[must_use]
pub(crate) fn rule_view(r: &pyreal_automation::MonsterRule) -> RuleView {
    RuleView {
        name: r.name.clone(),
        priority: r.priority,
        attack: r.attack,
        damage: r.damage.map(|d| d.key().to_owned()),
        weapon: match &r.weapon {
            pyreal_automation::WeaponChoice::Default => WeaponPick::Default,
            pyreal_automation::WeaponChoice::Auto => WeaponPick::Auto,
            pyreal_automation::WeaponChoice::Named(n) => WeaponPick::Named(n.clone()),
        },
        debuffs: r.debuffs.iter().map(|d| d.key().to_owned()).collect(),
        sentence: r.sentence(),
    }
}

/// The window's rule as the engine's, keeping what the window does not show of `was`.
#[must_use]
pub(crate) fn rule_of(
    v: &RuleView,
    was: Option<&pyreal_automation::MonsterRule>,
) -> pyreal_automation::MonsterRule {
    let mut r = was.cloned().unwrap_or_default();
    r.name.clone_from(&v.name);
    r.priority = v.priority.clamp(-1, 9);
    r.attack = v.attack;
    r.damage = v
        .damage
        .as_deref()
        .and_then(pyreal_plugin_api::DamageType::from_key);
    r.weapon = match &v.weapon {
        WeaponPick::Default => pyreal_automation::WeaponChoice::Default,
        WeaponPick::Auto => pyreal_automation::WeaponChoice::Auto,
        WeaponPick::Named(n) => pyreal_automation::WeaponChoice::Named(n.clone()),
    };
    // The window shows some debuffs; the others a file names stay.
    let shown = |d: &pyreal_automation::Debuff| {
        pyreal_horizon::ui::panels::automation::combat::DEBUFFS
            .iter()
            .any(|(k, _)| *k == d.key())
    };
    let mut debuffs: Vec<pyreal_automation::Debuff> =
        r.debuffs.iter().copied().filter(|d| !shown(d)).collect();
    for k in &v.debuffs {
        if let Some(d) = pyreal_automation::Debuff::from_key(k) {
            if !debuffs.contains(&d) {
                debuffs.push(d);
            }
        }
    }
    // Kept in the order the window lists them, after any the window does not show.
    r.debuffs = debuffs;
    r
}

/// The Auto-Combat tab's parts from the engine.
#[must_use]
pub(crate) fn combat_page(n: &Native) -> CombatPage {
    let s = n.combat.settings();
    let field = n.field();
    let mut weapons: Vec<String> = field
        .map(|f| f.weapons.iter().map(|w| w.name.clone()).collect())
        .unwrap_or_default();
    weapons.sort();
    weapons.dedup();
    let selected = field.and_then(|f| {
        f.selected
            .and_then(|id| f.monster(id))
            .map(|m| (m.id, m.name.clone()))
    });
    let with = s.weapon.as_deref().map_or_else(
        || "with what you hold".to_owned(),
        |w| format!("with the {w} unless a rule says otherwise"),
    );
    CombatPage {
        rules: s.rules.rules.iter().map(rule_view).collect(),
        weapons,
        selected,
        tested: n.tested.clone(),
        attack: format!(
            "Attacks {} at {} percent power within {} metres, {with}.",
            s.height.key(),
            s.power,
            s.range.round()
        ),
        drain_under: u32::try_from(pyreal_primitives::num::to_i32(
            (s.drain_under * 100.0).round(),
        ))
        .unwrap_or(0),
        safe: safe_view(&n.away_host.stay_safe),
        hunt: hunt_view(n),
    }
}

/// The Where to Hunt section from the client's settings and the hunt's progress.
#[must_use]
pub(crate) fn hunt_view(n: &Native) -> HuntView {
    let w = &n.where_to_hunt;
    let routes = n.route_names();
    let route = w
        .route
        .as_ref()
        .and_then(|r| routes.iter().position(|x| x.eq_ignore_ascii_case(r)));
    let route_line = if let Some(said) = &n.recorded {
        said.clone()
    } else if let Some(why) = &n.route_trouble {
        why.clone()
    } else if let Some(r) = n.hunt.route() {
        format!("{}: {} points, {}.", r.name, r.points.len(), r.kind.word())
    } else if routes.is_empty() {
        pyreal_horizon::ui::panels::automation::combat::NO_ROUTES.to_owned()
    } else {
        "Choose the route Hunting a route follows.".to_owned()
    };
    let centre = n.where_to_hunt.centre.or_else(|| n.hunt.area().centre);
    let p = n.hunt.progress();
    let laps = match p.rounds {
        0 => String::new(),
        1 => " 1 round so far.".to_owned(),
        r => format!(" {r} rounds so far."),
    };
    let progress = if n.engine.is_on(BotFeature::CombatRoute) {
        p.point
            .map(|(i, all)| format!("Walking the route: point {i} of {all}.{laps}"))
            .unwrap_or_default()
    } else if n.engine.is_on(BotFeature::CombatRoam) {
        p.rooms
            .map(|(seen, all)| {
                format!("Patrolling the rooms: {seen} of {all} visited this round.{laps}")
            })
            .unwrap_or_default()
    } else {
        String::new()
    };
    HuntView {
        routes,
        route,
        route_line,
        recording: n.recorder.as_ref().map(|r| r.points.len()),
        radius: w.radius,
        centre: centre.map_or_else(
            || "where you stand when it starts".to_owned(),
            |c| pyreal_automation::away::where_words(Some(&c)),
        ),
        revisit: w.revisit_minutes,
        progress,
        testing: n.hunt.testing(),
        meta_says: n.engine.meta().map(|m| {
            let from = m
                .state
                .as_ref()
                .map_or_else(String::new, |s| format!(", from its state {s}"));
            match &m.route {
                Some(r) => format!("The meta chooses where to hunt. Now: the route {r}{from}."),
                None => "The meta chooses where to hunt. Now it walks no route.".to_owned(),
            }
        }),
    }
}

/// A length of time, rounded as a row says it: "40 seconds", "4 minutes", "2 hours".
fn about(secs: f64) -> String {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let s = secs.max(0.0).round() as u64;
    let (n, one, many) = if s >= 7200 {
        (s / 3600, "an hour", "hours")
    } else if s >= 120 {
        (s / 60, "a minute", "minutes")
    } else {
        (s, "a second", "seconds")
    };
    if n == 1 {
        one.to_owned()
    } else {
        format!("{n} {many}")
    }
}

/// The Metas tab's view: the host's meta, its row's lines, and what the world says of its chain.
#[must_use]
pub(crate) fn metas_view(m: &MetaView, status: &Status) -> MetasView {
    use pyreal_automation::GateKind;
    let paused = matches!(status.phase, Phase::Paused { .. });
    let refused = [BotFeature::Combat, BotFeature::Vitals, BotFeature::SelfBuff]
        .into_iter()
        .find(|f| {
            status
                .feature(*f)
                .is_some_and(|s| s.gate == GateKind::NotAllowed)
        })
        .map(|f| {
            if f == BotFeature::Combat {
                "The meta needs Auto-Combat, which this server doesn't allow.".to_owned()
            } else {
                format!(
                    "The meta needs Auto-Combat, which needs {}. This server doesn't allow {}.",
                    f.name(),
                    f.name()
                )
            }
        });
    let status_line = match (&m.chosen, m.on, &m.state) {
        (None, ..) => "Choose a meta from your metas folder.".to_owned(),
        (Some(_), true, Some(s)) => {
            let mut line = format!(
                "In state {s} for {}.",
                about(m.seconds_in_state.unwrap_or(0.0))
            );
            if let Some(c) = &m.last_change {
                let mut ch = c.chars();
                let lower: String = ch
                    .next()
                    .map(|f| f.to_lowercase().chain(ch).collect())
                    .unwrap_or_default();
                line.push_str(&format!(" Last, it {lower}"));
            }
            line
        }
        (Some(_), true, None) => "On. Reading its first state.".to_owned(),
        (Some(_), false, _) => {
            "Off. Turning it on keeps Auto-Combat, Auto-Heal and Auto-Buff on with it.".to_owned()
        }
    };
    let cannot = m.waiting.iter().filter(|r| r.cannot).count();
    let warning = refused
        .clone()
        .or_else(|| {
            m.error
                .as_ref()
                .map(|e| format!("{} can't run: {e}", m.name.clone().unwrap_or_default()))
        })
        .or_else(|| (m.on && paused).then(|| "Paused from the chat's Automation tab.".to_owned()))
        .or_else(|| {
            (m.on && cannot > 0).then(|| match cannot {
                1 => "1 rule can't run in Pyreal and never holds.".to_owned(),
                n => format!("{n} rules can't run in Pyreal and never hold."),
            })
        });
    let mut details = Vec::new();
    if let Some(f) = &m.chosen {
        details.push(format!("From {f} in your metas folder."));
    }
    if m.changed {
        details.push("The file changed since it was read. Reload reads it again.".to_owned());
    }
    if m.on {
        details.extend(m.report.iter().skip(1).take(4).cloned());
    }
    MetasView {
        files: m
            .files
            .iter()
            .map(|f| (f.file.clone(), f.name.clone(), f.states))
            .collect(),
        chosen: m.chosen.clone(),
        name: m.name.clone(),
        on: m.on,
        status: status_line,
        warning,
        details,
        report: m.report.clone(),
        states: m
            .states
            .iter()
            .map(|s| MetaState {
                name: s.name.clone(),
                rules: s.rules,
                now: s.now,
                when: if s.now {
                    "Now".to_owned()
                } else {
                    s.last_here.map_or_else(
                        || "Not visited".to_owned(),
                        |t| format!("Last here {} ago", about(t)),
                    )
                },
            })
            .collect(),
        waiting: m
            .waiting
            .iter()
            .map(|r| MetaRule {
                words: r.words.clone(),
                reading: r.reading.clone(),
                ran: r.ran,
                disabled: r.disabled,
                cannot: r.cannot,
            })
            .collect(),
        last_rule: m
            .last_rule
            .as_ref()
            .map(|(w, ago)| format!("Last rule run: {w}, {} ago.", about(*ago))),
        paused,
        folder: m.folder.clone(),
    }
}

/// The Staying Safe section from the client's settings.
#[must_use]
pub(crate) fn safe_view(s: &StaySafe) -> SafeView {
    SafeView {
        choice: SafeChoice {
            after_death: AfterDeath::ALL
                .iter()
                .position(|a| *a == s.after_death)
                .unwrap_or(0),
            deaths: s.deaths,
            hours: s.hours,
            log_out_minutes: s.log_out_minutes,
        },
        stop: s.stop_line(),
        then: s.then_line(),
    }
}

/// The section's choices as the client keeps them; the minutes a death counts within stay.
#[must_use]
pub(crate) fn stay_safe_of(c: SafeChoice, was: &StaySafe) -> StaySafe {
    StaySafe {
        after_death: AfterDeath::ALL
            .get(c.after_death)
            .copied()
            .unwrap_or_default(),
        deaths: c.deaths.max(1),
        hours: c.hours,
        log_out_minutes: c.log_out_minutes,
        ..*was
    }
}

/// The While You Were Away report's sentences for its window.
#[must_use]
pub(crate) fn report_view(r: &pyreal_automation::AwayReport) -> AwayReportView {
    AwayReportView {
        headline: r.headline(),
        hours: r.by_hour.clone(),
        hours_line: r.hours_line(),
        rows: r.rows(),
    }
}

/// The window's change to Auto-Combat's rules, its Test press, its Staying Safe section or its
/// ask for the last run's report, carried out; the report to show, when one was asked for.
pub(crate) fn combat_request(
    host: &mut pyreal_plugin_host::PluginHost,
    r: CombatRequest,
) -> Option<Option<AwayReportView>> {
    let rules = host.automation().map(|n| n.combat.settings().rules)?;
    match r {
        CombatRequest::SetRule { at, rule } => {
            let was = at.and_then(|i| rules.rules.get(i));
            let new = rule_of(&rule, was);
            let rules = pyreal_plugin_host::automation::combat::with_rule(&rules, at, new);
            host.set_combat_rules(rules);
        }
        CombatRequest::RemoveRule(i) => {
            if rules.rules.get(i).is_some_and(|r| !r.is_default()) {
                let mut list = rules.rules.clone();
                list.remove(i);
                host.set_combat_rules(pyreal_automation::MonsterRules::new(list));
            }
        }
        CombatRequest::Test(id) => {
            let _ = host.test_combat(id);
        }
        CombatRequest::StaySafe(c) => {
            if let Some(was) = host.automation().map(|n| n.away_host.stay_safe) {
                host.set_stay_safe(stay_safe_of(c, &was));
            }
        }
        CombatRequest::ShowReport => return Some(host.away_report().as_ref().map(report_view)),
        CombatRequest::Hunt(a) => hunt_request(host, a),
        CombatRequest::DrainUnder(percent) => host.set_drain_under(percent),
    }
    None
}

/// A Where to Hunt change carried out.
pub(crate) fn hunt_request(host: &mut pyreal_plugin_host::PluginHost, a: HuntAsk) {
    let Some((was, routes)) = host
        .automation()
        .map(|n| (n.where_to_hunt.clone(), n.route_names()))
    else {
        return;
    };
    let mut w = was.clone();
    match a {
        HuntAsk::Route(i) => w.route = routes.get(i).cloned(),
        HuntAsk::Radius(r) => w.radius = r,
        HuntAsk::Revisit(m) => w.revisit_minutes = m,
        HuntAsk::CentreHere => return host.centre_hunt_here(),
        HuntAsk::Record(on) => return host.record_route(on),
        HuntAsk::TestMode(on) => return host.set_hunt_test(on),
    }
    host.set_where_to_hunt(w);
}

/// The interface's mark as the engine's.
#[must_use]
pub(crate) fn mark_of(m: pyreal_horizon::ui::panels::marks::Mark) -> pyreal_automation::Mark {
    match m {
        pyreal_horizon::ui::panels::marks::Mark::Keep => pyreal_automation::Mark::Keep,
        pyreal_horizon::ui::panels::marks::Mark::Junk => pyreal_automation::Mark::Junk,
    }
}

impl AutomationSurface {
    /// Whether the marks counted `serial` for `character` are new to the engine; noted as handed
    /// over when they are.
    pub(crate) fn marks_due(&mut self, character: &str, serial: u64) -> bool {
        let key = (character.to_owned(), serial);
        if self.marks_seen.as_ref() == Some(&key) {
            return false;
        }
        self.marks_seen = Some(key);
        true
    }

    /// The player's hold at the last view: when they last acted, and how much is left.
    pub(crate) const fn hold(&self) -> (Option<Duration>, Option<Duration>) {
        self.hold
    }

    /// Whether a view was handed over since it was made.
    pub(crate) fn has_shown(&self) -> bool {
        self.last.is_some()
    }

    /// The view of `native`, or `None` when it is what was handed over last.
    pub(crate) fn view(&mut self, native: &Native) -> Option<AutomationView> {
        let log = native.engine.log();
        let key = (log.lines().len(), log.last().map_or(0, |l| l.at.unix_ms));
        let log_changed = key != self.log_key;
        if log_changed {
            self.log_key = key;
            let skip = log.lines().len().saturating_sub(LOG_SHOWN);
            self.log_dropped = skip;
            self.log = log.lines().skip(skip).map(log_line).collect();
        }
        let status = native.status();
        self.hold = (status.controls_since, status.hold_left);
        let mut view = self.view_of(&status);
        view.combat = combat_page(native);
        view.metas = Some(metas_view(&native.meta_view(), &status));
        let serial = native.settings_serial();
        let fresh = self
            .settings
            .as_ref()
            .is_some_and(|(s, at, _, _)| *s == serial && at.elapsed() < PROFILES_FRESH);
        if !fresh {
            self.settings = Some((
                serial,
                std::time::Instant::now(),
                loot_view(native),
                sell_view(native),
            ));
        }
        if let Some((_, _, loot, sell)) = &self.settings {
            view.loot = Some(loot.clone());
            view.sell = Some(sell.clone());
        }
        let same = self.last.as_ref().is_some_and(|last| {
            last.features == view.features
                && last.run == view.run
                && last.run_line == view.run_line
                && last.gate_context == view.gate_context
                && last.combat == view.combat
                && last.buff_others == view.buff_others
                && last.shop == view.shop
                && last.loot == view.loot
                && last.sell == view.sell
                && last.metas == view.metas
        });
        if same && !log_changed {
            return None;
        }
        view.log.clone_from(&self.log);
        view.log_dropped = self.log_dropped;
        self.last = Some(view.clone());
        Some(view)
    }

    /// The window's and the Automation tab's share of `status`, the log aside.
    pub(crate) fn view_of(&mut self, status: &Status) -> AutomationView {
        let mut view = AutomationView::default();
        let mut on = BTreeSet::new();
        for f in &status.features {
            if f.on {
                on.insert(f.feature);
            }
            let r = &f.report;
            match &r.page {
                Some(pyreal_automation::Page::BuffOthers(d)) => {
                    view.buff_others = Some(buff_others_view(d, f.on));
                }
                Some(pyreal_automation::Page::Shop(d)) => view.shop = Some(shop_view(d, f.on)),
                None => {}
            }
            view.features.insert(
                f.feature,
                FeatureView {
                    on: f.on,
                    doing: r.doing.clone(),
                    warning: r.warning,
                    detail: r.settings.clone(),
                    problem: r.problem.clone(),
                    supplies: r.supplies.clone(),
                    notes: r.notes.clone(),
                    holder: f.lease.as_ref().map(holder_line),
                    held: f.lease.as_ref().is_some_and(|l| l.runs),
                    toggles: r
                        .toggles
                        .iter()
                        .map(|t| RowToggle {
                            label: t.label.clone(),
                            on: t.on,
                            tip: t.tip.clone(),
                        })
                        .collect(),
                    kept_for: f.kept_for.clone(),
                    resting: f.resting.clone(),
                },
            );
        }
        // A stop with nothing left on keeps the Automation tab until a feature is switched on:
        // the world's rules turning off the last feature, or Stop All, Panic or the watchdog.
        let refused = status.features.iter().find(|f| {
            self.on.contains(&f.feature) && !f.on && matches!(f.state, ActivityState::Refused(_))
        });
        let ended = !self.on.is_empty() && on.is_empty();
        if !on.is_empty() {
            self.stopped = None;
        } else if let (true, Some(f)) = (ended, refused) {
            self.stopped = Some(format!(
                "This server no longer allows {}. It has stopped.",
                f.feature.name()
            ));
        } else if let (true, Phase::Stopped(why)) = (ended, &status.phase) {
            self.stopped = Some(why.clone());
        } else if ended {
            self.stopped = None;
        }
        self.on = on;
        view.run_line = match &self.stopped {
            Some(why) if on_empty(status) => why.clone(),
            _ => status.line.clone(),
        };
        // An activity a plugin runs counts as running, and Stop All ends it.
        let plugin_runs = status
            .features
            .iter()
            .any(|f| f.lease.as_ref().is_some_and(|l| l.runs));
        view.held_since = status.controls_since;
        view.held_left = status.hold_left;
        view.run = match &status.phase {
            Phase::Running => match status.held {
                Some(Held::Controls) => RunState::HeldByControls,
                Some(Held::Away) => RunState::HeldAway,
                None => RunState::Running,
            },
            Phase::Paused { .. } => RunState::Paused,
            Phase::Off | Phase::Stopped(_) if plugin_runs => RunState::Running,
            Phase::Off | Phase::Stopped(_) if self.stopped.is_some() => RunState::Stopped,
            Phase::Off | Phase::Stopped(_) => RunState::Off,
        };
        let mut ctx = status.context;
        // Whole minutes: the window asks the gate about hours, and the view stays the same
        // from one frame to the next.
        ctx.running_for = Duration::from_secs(ctx.running_for.as_secs() / 60 * 60);
        view.gate_context = ctx;
        view
    }
}

/// Whether no feature is on in `status`.
fn on_empty(status: &Status) -> bool {
    !status.features.iter().any(|f| f.on)
}

/// The row's line for the plugin holding a feature.
fn holder_line(l: &pyreal_automation::Lease) -> String {
    match (&l.doing, l.runs) {
        (Some(d), true) => format!("The {} plugin is running this. {d}", l.name),
        (None, true) => format!("The {} plugin is running this.", l.name),
        (_, false) => format!("The {} plugin turned this on.", l.name),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use pyreal_automation::{Clock, FakeClock, Log, WallTime};
    use pyreal_horizon::ui::panels::automation::{AutomationRequest, LogKind, RunState};
    use pyreal_plugin_api::BotFeature;
    use pyreal_plugin_host::automation::{Ask, Native};

    use super::{ask_of, AutomationSurface, ToEngine};

    fn native() -> (Native, Arc<FakeClock>) {
        let clock = Arc::new(FakeClock::new(WallTime {
            unix_ms: 1_796_040_000_000,
            utc_offset_secs: 0,
        }));
        let dyn_clock: Arc<dyn Clock> = clock.clone();
        (
            Native::with(dyn_clock, Log::in_memory(), "Alba", None),
            clock,
        )
    }

    /// A host with no plugin and a courier over a key store in memory and a transport that
    /// answers every key test with `status`.
    fn host_with_claude(status: u16) -> pyreal_plugin_host::PluginHost {
        use pyreal_plugin_api::HostCapability;
        use pyreal_plugin_host::automation::claude::{Courier, MemoryKeyStore, Secret, Transport};
        use pyreal_plugin_host::{HostConfig, MemoryStorage, PluginHost, StaticSource};
        struct Answers(u16);
        impl Transport for Answers {
            fn post_messages(
                &self,
                _: &Secret,
                _: &str,
            ) -> Result<pyreal_automation::ai::HttpReply, String> {
                Err("no network in tests".into())
            }
            fn get_model(
                &self,
                _: &Secret,
                _: &str,
            ) -> Result<pyreal_automation::ai::HttpReply, String> {
                Ok(pyreal_automation::ai::HttpReply {
                    status: self.0,
                    retry_after: None,
                    body: "{}".into(),
                })
            }
        }
        let mut h = PluginHost::new(
            HostConfig::new("dereth-test", vec![HostCapability::Core]),
            Box::new(pyreal_plugin_lua::LuauEngine),
            Box::new(StaticSource {
                packages: Vec::new(),
            }),
            Box::new(MemoryStorage::default()),
        );
        h.set_claude(Courier::direct(
            Box::new(MemoryKeyStore::default()),
            Arc::new(Answers(status)),
        ));
        h
    }

    const KEY: &str =
        "sk-ant-api03-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789-_AbCdEfGhIjKlMnOpQrStUvQ7fA";

    #[test]
    fn connect_claude_pastes_from_the_clipboard_and_the_window_sees_only_the_last_four() {
        use pyreal_horizon::ui::panels::connect_claude::{ConnectRequest, TestShown};
        let mut host = host_with_claude(200);
        let mut clip = crate::clipboard::FakeClipboard {
            contents: Some(format!("  {KEY}\n")),
            ..crate::clipboard::FakeClipboard::default()
        };
        assert!(!super::connect_view(&host).pasted);
        super::connect_request(&mut host, ConnectRequest::Paste, &mut clip);
        let v = super::connect_view(&host);
        assert!(v.reach && v.pasted && !v.kept);
        let shown = v.shown.clone().expect("shown");
        assert!(
            shown.ends_with("Q7fA") && !shown.contains("api03"),
            "{shown}"
        );
        assert!(!format!("{v:?}").contains("api03"));
        super::connect_request(&mut host, ConnectRequest::Test, &mut clip);
        let _ = host
            .claude_mut()
            .map(pyreal_plugin_host::automation::claude::Courier::poll);
        assert_eq!(super::connect_view(&host).tested, TestShown::Works);
        super::connect_request(&mut host, ConnectRequest::Save, &mut clip);
        let v = super::connect_view(&host);
        assert!(v.kept && !v.pasted);
        super::connect_request(&mut host, ConnectRequest::Remove, &mut clip);
        let v = super::connect_view(&host);
        assert!(!v.kept && v.shown.is_none());
        // A clipboard that holds no key: the window says so and nothing is kept.
        clip.contents = Some("hunter2".into());
        super::connect_request(&mut host, ConnectRequest::Paste, &mut clip);
        let v = super::connect_view(&host);
        assert!(v
            .problem
            .is_some_and(|p| p.contains("Keys start with sk-ant-")));
        assert!(!v.pasted);
        // Pasted and closed unsaved: forgotten.
        clip.contents = Some(KEY.into());
        super::connect_request(&mut host, ConnectRequest::Paste, &mut clip);
        super::connect_request(&mut host, ConnectRequest::Closed, &mut clip);
        assert!(super::connect_view(&host).shown.is_none());
    }

    #[test]
    fn a_refused_test_says_why_and_a_client_with_no_courier_cannot_reach_claude() {
        use pyreal_horizon::ui::panels::connect_claude::{ConnectRequest, TestShown};
        let mut host = host_with_claude(401);
        let mut clip = crate::clipboard::FakeClipboard {
            contents: Some(KEY.into()),
            ..crate::clipboard::FakeClipboard::default()
        };
        super::connect_request(&mut host, ConnectRequest::Paste, &mut clip);
        super::connect_request(&mut host, ConnectRequest::Test, &mut clip);
        let _ = host
            .claude_mut()
            .map(pyreal_plugin_host::automation::claude::Courier::poll);
        assert_eq!(
            super::connect_view(&host).tested,
            TestShown::Refused("Anthropic refused this key.".into())
        );
        let plain = pyreal_plugin_host::PluginHost::new(
            pyreal_plugin_host::HostConfig::new("dereth-test", vec![]),
            Box::new(pyreal_plugin_lua::LuauEngine),
            Box::new(pyreal_plugin_host::StaticSource {
                packages: Vec::new(),
            }),
            Box::new(pyreal_plugin_host::MemoryStorage::default()),
        );
        assert!(!super::connect_view(&plain).reach);
    }

    #[test]
    fn the_window_tells_players_the_engines_own_disclosure_word_for_word() {
        assert_eq!(
            pyreal_horizon::ui::panels::connect_claude::DISCLOSURE,
            pyreal_automation::ai::DISCLOSURE
        );
    }

    #[test]
    fn the_buff_others_conversation_reaches_the_log_tab_with_how_each_line_was_answered() {
        use pyreal_automation::buff_others::sample::{settings, BuffOthersSample};
        let mut s = BuffOthersSample::new_with_ai(settings(), Default::default(), |_| {});
        s.ai_on();
        s.claude
            .then(pyreal_automation::ai::fake::reply("Mage suits you."));
        s.tell("Kaelis", "what do you have for casters");
        s.tell("Alba", "help");
        s.run(14, 0.5);
        let v = super::buff_others_view(&s.desk(), true);
        assert!(v.ai_key);
        let log: Vec<pyreal_horizon::ui::panels::automation::LogLine> =
            s.sample.engine.log().lines().map(super::log_line).collect();
        let text: Vec<&str> = log.iter().map(|l| l.text.as_str()).collect();
        for want in [
            "Buff Others: Kaelis told it \"what do you have for casters\" (AI).",
            "Buff Others: Told Kaelis \"Mage suits you.\" (AI).",
            "Buff Others: Alba told it \"help\" (keyword).",
        ] {
            assert!(text.contains(&want), "{want} in {text:#?}");
        }
        // In the Log tab only, off the chat's Automation tab.
        assert!(log
            .iter()
            .filter(|l| l.text.contains(" told it ") || l.text.contains(": Told "))
            .all(|l| l.routine));
    }

    #[test]
    fn the_loot_and_sell_rows_settings_go_to_the_host_and_come_back_from_the_characters_file() {
        use pyreal_horizon::ui::panels::automation::{LootAsk, SellAsk};
        use pyreal_plugin_host::automation::{LootChange, SellChange};
        let pairs = [
            (
                LootAsk::Profile(Some("Loot.utl".into())),
                LootChange::Profile(Some("Loot.utl".into())),
            ),
            (LootAsk::Profile(None), LootChange::Profile(None)),
            (LootAsk::Fellows(true), LootChange::Fellows(true)),
            (LootAsk::Chests(false), LootChange::Chests(false)),
            (LootAsk::Salvage(true), LootChange::Salvage(true)),
            (LootAsk::CombineBags(false), LootChange::CombineBags(false)),
            (LootAsk::Tidy(true), LootChange::Tidy(true)),
            (LootAsk::Range(35), LootChange::Range(35)),
        ];
        for (a, c) in pairs {
            assert_eq!(ask_of(AutomationRequest::Loot(a)), ToEngine::Loot(c));
        }
        let pairs = [
            (SellAsk::Junk(false), SellChange::Junk(false)),
            (SellAsk::Profile(true), SellChange::Profile(true)),
            (SellAsk::FreeSlots(5), SellChange::FreeSlots(5)),
            (
                SellAsk::Restock {
                    name: "Mana Scarab".into(),
                    count: 20,
                },
                SellChange::Restock {
                    name: "Mana Scarab".into(),
                    count: 20,
                },
            ),
        ];
        for (a, c) in pairs {
            assert_eq!(ask_of(AutomationRequest::Sell(a)), ToEngine::Sell(c));
        }
        let (mut n, _) = native();
        let mut surface = AutomationSurface::default();
        let first = surface.view(&n).expect("a view");
        let loot = first.loot.expect("Auto-Loot's settings");
        assert_eq!((loot.profile, loot.range, loot.tidy), (None, 20, true));
        assert!(first.sell.expect("Auto-Sell's settings").junk);
        n.set_loot(LootChange::Range(35)).expect("taken");
        n.set_sell(SellChange::Restock {
            name: "Mana Scarab".into(),
            count: 20,
        })
        .expect("taken");
        let next = surface.view(&n).expect("changed, so handed over");
        assert_eq!(next.loot.expect("loot").range, 35);
        assert_eq!(
            next.sell.expect("sell").restock,
            [("Mana Scarab".to_owned(), 20)]
        );
        assert!(
            surface.view(&n).is_none(),
            "the same view is not handed over twice"
        );
    }

    #[test]
    fn each_request_maps_to_the_engines_own() {
        assert_eq!(ask_of(AutomationRequest::Pause), ToEngine::Ask(Ask::Pause));
        assert_eq!(
            ask_of(AutomationRequest::Resume),
            ToEngine::Ask(Ask::Resume)
        );
        assert_eq!(
            ask_of(AutomationRequest::StopAll),
            ToEngine::Ask(Ask::StopAll)
        );
        assert_eq!(ask_of(AutomationRequest::Panic), ToEngine::Ask(Ask::Panic));
        assert_eq!(
            ask_of(AutomationRequest::Switch {
                feature: BotFeature::SelfBuff,
                on: true
            }),
            ToEngine::Ask(Ask::Switch(BotFeature::SelfBuff, true))
        );
        assert_eq!(
            ask_of(AutomationRequest::Toggle {
                feature: BotFeature::Vitals,
                index: 2,
                on: true
            }),
            ToEngine::Ask(Ask::Toggle(BotFeature::Vitals, 2, true))
        );
        use pyreal_horizon::ui::panels::automation::BuffOthersAsk;
        for (a, key, value) in [
            (BuffOthersAsk::SetPostHere, "post", "here"),
            (BuffOthersAsk::Cooldown(15), "cooldown_minutes", "15"),
            (BuffOthersAsk::LineMax(5), "line_max", "5"),
            (BuffOthersAsk::FriendsFirst(true), "friends_first", "yes"),
            (BuffOthersAsk::FriendsFirst(false), "friends_first", "no"),
        ] {
            assert_eq!(
                ask_of(AutomationRequest::BuffOthers(a)),
                ToEngine::Setting(BotFeature::BuffBot, key, value.to_owned())
            );
        }
        use pyreal_horizon::ui::panels::shop::{Coin, ShopAsk};
        for (a, key, value) in [
            (ShopAsk::SetPostHere, "post", "here"),
            (ShopAsk::Accept, "sale", "accept"),
            (ShopAsk::Decline, "sale", "decline"),
            (ShopAsk::ConfirmEachSale(false), "confirm_each_sale", "no"),
            (ShopAsk::ConfirmEachSale(true), "confirm_each_sale", "yes"),
            (
                ShopAsk::Price {
                    item: 0x6000_0001,
                    amount: 1_500,
                    coin: Coin::TradeNotes,
                },
                "price",
                "60000001 1500 notes",
            ),
            (ShopAsk::Remove(0x6000_0001), "price", "60000001 off"),
            (ShopAsk::Add(0x6000_0001), "price", "60000001 add"),
        ] {
            assert_eq!(
                ask_of(AutomationRequest::Shop(a)),
                ToEngine::Setting(BotFeature::Shop, key, value.to_owned())
            );
        }
    }

    #[test]
    fn the_shops_page_reaches_the_window_from_the_engine() {
        let (n, _) = native();
        let mut surface = AutomationSurface::default();
        let view = surface.view_of(&n.status());
        let page = view.shop.expect("the Shop's page");
        assert_eq!(page.headline, super::SHOP_OFF);
        assert!(page.confirm_each_sale, "on by default");
        assert!(page.trade.is_none() && page.waiting.is_empty());
        assert_eq!((page.gap_secs, page.per_minute), (2, 30));
        assert_eq!(page.today_takings, "0 pyreals");
    }

    #[test]
    fn the_buyers_window_reaches_the_window_from_the_host() {
        use pyreal_automation::shop::window::{Browse, Stage};
        let mut b = Browse::open("Mira", Duration::ZERO);
        let _ = b.take_line(Duration::ZERO);
        b.hear(
            "Mira",
            "[PS1] abc 1/1 1/1 2~Sturdy Iron Key~120p~14~6001001",
            Duration::from_secs(1),
        );
        let v = pyreal_plugin_host::automation::shop::ShopWindowView {
            shop: "Mira".into(),
            stage: Stage::Ready,
            rows: b.rows(),
            pages: 1,
            pages_in: 1,
            kind: pyreal_automation::shop::window::Kind::Pyreal,
            more: 0,
        };
        let w = super::player_shop_view(&v);
        assert_eq!(w.shop, "Mira");
        assert_eq!(w.rows.len(), 1);
        assert_eq!(
            (
                w.rows[0].number,
                w.rows[0].count,
                w.rows[0].price,
                w.rows[0].icon
            ),
            (2, 14, 120, 0x0600_1001)
        );
        assert_eq!(
            w.stage,
            pyreal_horizon::ui::panels::shop::PlayerShopStage::Ready
        );
        assert!(!w.trade_shop);
        let t = super::player_shop_view(&pyreal_plugin_host::automation::shop::ShopWindowView {
            kind: pyreal_automation::shop::window::Kind::TradeShop,
            more: 4,
            ..v
        });
        assert_eq!((t.trade_shop, t.more), (true, 4));
    }

    #[test]
    fn buff_others_page_reaches_the_window_from_the_engine() {
        let (n, _) = native();
        let mut surface = AutomationSurface::default();
        let view = surface.view_of(&n.status());
        let page = view.buff_others.expect("the page");
        let names: Vec<&str> = page.profiles.iter().map(|(n, _)| n.as_str()).collect();
        // No world is known here, so every era's words are offered.
        assert_eq!(
            names,
            [
                "buffs",
                "protections",
                "heavy",
                "light",
                "finesse",
                "two-handed",
                "missile",
                "sword",
                "axe",
                "mace",
                "spear",
                "staff",
                "dagger",
                "unarmed",
                "bow",
                "crossbow",
                "thrown",
                "war",
                "void",
                "life",
                "creature",
                "item",
                "shield",
                "dual-wield",
                "recklessness",
                "sneak-attack",
                "dirty-fighting",
                "summoning",
                "mana-conversion",
                "weapon",
                "melee + mastery",
                "missile + mastery",
                "mage + mastery",
            ]
        );
        assert_eq!((page.cooldown_minutes, page.line_max), (10, 8));
        assert_eq!(page.restock, "Restocking is off: no vendor is set.");
        assert_eq!(page.headline, super::OFF);
        assert!(!page.taking);
    }

    #[test]
    fn a_rows_toggles_reach_the_window_with_their_labels_presses_and_tips() {
        let (n, _) = native();
        let mut status = n.status();
        let f = status
            .features
            .iter_mut()
            .find(|f| f.feature == BotFeature::Vitals)
            .expect("Auto-Heal");
        f.on = true;
        f.report.toggles = vec![pyreal_automation::Toggle {
            label: "Hold health".into(),
            on: true,
            tip: "Auto-Heal leaves health alone for now. Click to restore it again.".into(),
        }];
        let v = AutomationSurface::default().view_of(&status);
        assert_eq!(
            v.features[&BotFeature::Vitals].toggles,
            [super::RowToggle {
                label: "Hold health".into(),
                on: true,
                tip: "Auto-Heal leaves health alone for now. Click to restore it again.".into(),
            }]
        );
    }

    #[test]
    fn the_engines_status_fills_the_rows_and_the_run_and_a_stop_stays_until_a_feature_is_on() {
        let (mut n, clock) = native();
        let mut s = AutomationSurface::default();
        let v = s.view(&n).expect("the first view");
        assert_eq!(v.run, RunState::Off, "nothing runs");
        assert!(!v.features[&BotFeature::SelfBuff].on);
        assert!(
            s.view(&n).is_none(),
            "the same view is not handed over again"
        );
        n.engine
            .set_feature(&mut n.world, BotFeature::SelfBuff, true)
            .expect("allowed");
        let v = s.view(&n).expect("changed");
        assert!(v.features[&BotFeature::SelfBuff].on);
        assert_eq!(v.run, RunState::Running);
        assert!(
            v.log.iter().any(|l| l.text == "Auto-Buff was turned on."),
            "{:?}",
            v.log
        );
        n.engine.pause(&mut n.world);
        let v = s.view(&n).expect("paused");
        assert_eq!(v.run, RunState::Paused);
        let paused = v.log.iter().find(|l| l.text == "Paused by you.");
        assert_eq!(paused.map(|l| l.kind), Some(LogKind::Stop), "an amber line");
        n.engine.stop_all(&mut n.world);
        clock.advance(Duration::from_secs(1));
        let v = s.view(&n).expect("stopped");
        assert_eq!(v.run, RunState::Stopped, "the tab stays to say why");
        assert!(v.log.iter().any(|l| l.text == "Stopped by you."));
        clock.advance(Duration::from_secs(60));
        assert_eq!(s.view_of(&n.status()).run, RunState::Stopped);
        n.engine
            .set_feature(&mut n.world, BotFeature::SelfBuff, true)
            .expect("allowed");
        assert_eq!(s.view_of(&n.status()).run, RunState::Running);
        // Switched off by the player: nothing to read, the tab goes.
        n.engine
            .set_feature(&mut n.world, BotFeature::SelfBuff, false)
            .expect("off");
        assert_eq!(s.view_of(&n.status()).run, RunState::Off);
    }

    #[test]
    fn the_world_turning_off_the_last_feature_keeps_the_tab_and_held_runs_say_why() {
        use pyreal_automation::{ActivityState, Held, Phase};
        let (n, _) = native();
        let mut s = AutomationSurface::default();
        let mut status = n.status();
        let buff = |st: &mut pyreal_automation::Status, on, state| {
            let f = st
                .features
                .iter_mut()
                .find(|f| f.feature == BotFeature::SelfBuff)
                .expect("Auto-Buff");
            f.on = on;
            f.state = state;
        };
        buff(&mut status, true, ActivityState::Running);
        status.phase = Phase::Running;
        assert_eq!(s.view_of(&status).run, RunState::Running);
        for (held, run) in [
            (Held::Controls, RunState::HeldByControls),
            (Held::Away, RunState::HeldAway),
        ] {
            status.held = Some(held);
            assert_eq!(s.view_of(&status).run, run);
        }
        status.held = None;
        buff(
            &mut status,
            false,
            ActivityState::Refused("No automation here.".into()),
        );
        status.phase = Phase::Off;
        status.line = "Automation is off.".into();
        let v = s.view_of(&status);
        assert_eq!(v.run, RunState::Stopped);
        assert_eq!(
            v.run_line,
            "This server no longer allows Auto-Buff. It has stopped."
        );
        assert_eq!(s.view_of(&status).run, RunState::Stopped, "and stays");
    }

    #[test]
    fn a_plugin_holding_a_feature_is_named_on_its_row_and_its_activity_runs() {
        let (mut n, _) = native();
        let mut s = AutomationSurface::default();
        n.engine
            .take(&n.world, "test.tank", "Tank", BotFeature::Follow)
            .expect("taken");
        let v = s.view(&n).expect("a view");
        assert_eq!(
            v.features[&BotFeature::Follow].holder.as_deref(),
            Some("The Tank plugin is running this.")
        );
        assert!(v.features[&BotFeature::Follow].held, "its switch is held");
        assert_eq!(v.run, RunState::Running);
        n.engine
            .publish(
                "test.tank",
                BotFeature::Follow,
                Some("Following Hamar.".into()),
            )
            .expect("its own");
        let v = s.view(&n).expect("changed");
        assert_eq!(
            v.features[&BotFeature::Follow].holder.as_deref(),
            Some("The Tank plugin is running this. Following Hamar.")
        );
        assert_eq!(v.run, RunState::Running);
        // A feature a plugin turned on: named.
        n.engine
            .switch_by(
                &mut n.world,
                "test.tank",
                "Tank",
                BotFeature::SelfBuff,
                true,
            )
            .expect("on");
        let v = s.view(&n).expect("changed");
        assert_eq!(
            v.features[&BotFeature::SelfBuff].holder.as_deref(),
            Some("The Tank plugin turned this on.")
        );
        assert!(
            !v.features[&BotFeature::SelfBuff].held,
            "the player can still turn off one a plugin turned on"
        );
        // Stop All ends what the plugin ran.
        n.engine.stop_all(&mut n.world);
        let v = s.view(&n).expect("changed");
        assert!(v.features[&BotFeature::Follow].holder.is_none());
        assert_eq!(s.view_of(&n.status()).run, RunState::Stopped);
    }

    #[test]
    fn a_rule_from_the_window_keeps_what_the_window_does_not_show_and_the_page_comes_from_the_engine(
    ) {
        use pyreal_automation::{Debuff, MonsterRule, MonsterRules, WeaponChoice};
        use pyreal_plugin_api::combat::{DamageType, Height};
        let was = MonsterRule {
            name: "Drudge Skulker".into(),
            priority: 2,
            damage: Some(DamageType::Fire),
            weapon: WeaponChoice::Auto,
            debuffs: vec![Debuff::Corrosion, Debuff::Imperil],
            debuff_over: 400,
            height: Some(Height::Low),
            power: Some(40),
            ..MonsterRule::default()
        };
        let mut v = super::rule_view(&was);
        assert_eq!(v.debuffs, ["corrosion", "imperil"]);
        assert_eq!(v.damage.as_deref(), Some("fire"));
        v.priority = 4;
        v.debuffs = vec!["vulnerability".into()];
        let back = super::rule_of(&v, Some(&was));
        assert_eq!(back.priority, 4);
        assert_eq!(
            back.debuffs,
            [Debuff::Corrosion, Debuff::Vulnerability],
            "Corrosion is not on the window: kept"
        );
        assert_eq!(
            (back.debuff_over, back.height, back.power),
            (400, Some(Height::Low), Some(40))
        );
        assert_eq!(back.weapon, WeaponChoice::Auto);
        let (mut n, _) = native();
        n.set_combat_rules(MonsterRules::new(vec![was]));
        let page = super::combat_page(&n);
        let names: Vec<&str> = page.rules.iter().map(|r| r.title()).collect();
        assert_eq!(names, ["Drudge Skulker", "Anything else"]);
        assert_eq!(
            page.attack,
            "Attacks high at 85 percent power within 20 metres, with what you hold."
        );
        assert!(page.safe.stop.starts_with("After 3 deaths in an hour"));
    }

    /// The Staying Safe section reads the client's settings and its choices come back to them,
    /// the engine's limits following; a run's report reaches the window as its sentences.
    #[test]
    fn where_to_hunt_reads_the_routes_folder_and_its_choices_reach_the_engine_and_back() {
        use pyreal_plugin_host::automation::files::layout::Files;
        use pyreal_plugin_host::automation::hunt::WhereToHunt;
        let root = std::env::temp_dir().join(format!("pyreal-shell-hunt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let auto = root.join("automation");
        std::fs::create_dir_all(auto.join("routes")).expect("the routes folder");
        let square = "uTank2 NAV 1.2\n1\n4\n0\n33.7\n42.1\n0\n0\n0\n33.7\n42.2\n0\n0\n0\n33.5\n42.2\n0\n0\n0\n33.5\n42.1\n0\n0\n";
        std::fs::write(auto.join("routes/Square.nav"), square).expect("a route");
        std::fs::write(auto.join("routes/Broken.nav"), "not a route").expect("a file");
        let clock = Arc::new(FakeClock::new(WallTime {
            unix_ms: 1_796_040_000_000,
            utc_offset_secs: 0,
        }));
        let dyn_clock: Arc<dyn Clock> = clock.clone();
        let files = Files::new(&auto, "Thistledown", "Alba");
        let mut n = Native::with(dyn_clock, Log::in_memory(), "Alba", Some(files));
        let v = super::hunt_view(&n);
        assert_eq!(v.routes, ["Broken.nav", "Square.nav"]);
        assert_eq!(v.route, None);
        assert_eq!(v.route_line, "Choose the route Hunting a route follows.");
        assert_eq!((v.radius, v.revisit), (60, 10));
        assert_eq!(v.centre, "where you stand when it starts");
        assert!(v.progress.is_empty() && !v.testing && v.recording.is_none());
        n.set_where_to_hunt(WhereToHunt {
            route: Some("Square.nav".into()),
            radius: 80,
            revisit_minutes: 15,
            ..WhereToHunt::default()
        });
        let v = super::hunt_view(&n);
        assert_eq!(v.route, Some(1));
        assert_eq!(v.route_line, "Square: 4 points, circular.");
        assert_eq!((v.radius, v.revisit), (80, 15));
        assert_eq!(n.hunt.settings().revisit, Duration::from_secs(900));
        assert!((n.hunt.area().radius - 80.0).abs() < f32::EPSILON);
        // A file that is not a route says why.
        n.set_where_to_hunt(WhereToHunt {
            route: Some("Broken.nav".into()),
            ..n.where_to_hunt.clone()
        });
        let v = super::hunt_view(&n);
        assert_eq!(v.route, Some(0));
        assert!(v.route_line.starts_with("Broken.nav: "), "{}", v.route_line);
        assert!(n.hunt.route().is_none());
        // The choices are kept in the character's settings and read back at the next login.
        n.set_where_to_hunt(WhereToHunt {
            route: Some("Square.nav".into()),
            ..n.where_to_hunt.clone()
        });
        let dyn_clock: Arc<dyn Clock> = clock.clone();
        let again = Native::with(
            dyn_clock,
            Log::in_memory(),
            "Alba",
            Some(Files::new(&auto, "Thistledown", "Alba")),
        );
        assert_eq!(again.where_to_hunt, n.where_to_hunt);
        assert_eq!(
            again.hunt.route().map(|r| r.name.clone()).as_deref(),
            Some("Square")
        );
        // Test Mode turns the route on with it, and off again.
        n.set_test_mode(true);
        assert!(super::hunt_view(&n).testing);
        n.set_test_mode(false);
        assert!(!super::hunt_view(&n).testing);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn staying_safe_goes_both_ways_and_the_report_reaches_the_window_as_sentences() {
        use pyreal_horizon::ui::panels::automation::SafeChoice;
        use pyreal_plugin_host::automation::away::{AfterDeath, StaySafe};
        let (mut n, _) = native();
        let page = super::combat_page(&n);
        assert_eq!(page.safe.choice, SafeChoice::default());
        let was = n.away_host.stay_safe;
        let choice = SafeChoice {
            after_death: 2,
            deaths: 5,
            hours: 0,
            log_out_minutes: 15,
        };
        let s = super::stay_safe_of(choice, &was);
        assert_eq!(
            s,
            StaySafe {
                after_death: AfterDeath::Stop,
                deaths: 5,
                within_minutes: 60,
                hours: 0,
                log_out_minutes: 15,
            }
        );
        n.set_stay_safe(s);
        assert_eq!(super::combat_page(&n).safe.choice, choice);
        let limits = &n.engine.watchdog().limits;
        assert_eq!(limits.deaths, 1, "Stop after a death");
        assert_eq!(limits.session, None);
        assert_eq!(limits.log_out_after, Some(Duration::from_secs(900)));
        assert!(!n.away.settings().corpse);
        assert_eq!(
            super::combat_page(&n).safe.then,
            "Logs out 15 minutes after it stops."
        );
        // A run's report as the window shows it.
        let lines = vec![
            pyreal_automation::LogLine::new(
                WallTime {
                    unix_ms: 1_796_040_000_000,
                    utc_offset_secs: 0,
                },
                pyreal_automation::LineKind::Note,
                "Keep Hunting While I Am Away was turned on.",
            ),
            pyreal_automation::LogLine::new(
                WallTime {
                    unix_ms: 1_796_040_600_000,
                    utc_offset_secs: 0,
                },
                pyreal_automation::LineKind::Stop,
                "Automation stopped because you were disconnected.",
            ),
        ];
        let r = pyreal_automation::AwayReport::read(&lines, None).expect("a run");
        let v = super::report_view(&r);
        assert_eq!(
            v.headline,
            "Auto-Combat ran for 10 minutes and stopped at 12:10 PM because you were disconnected."
        );
        assert_eq!(v.hours, r.by_hour);
        assert_eq!(v.rows, r.rows());
    }
}
