//! The automation engine in the interface: its status fills the RynthAi windows, and their
//! requests and the player's presses go back to it.

use std::collections::BTreeSet;
use std::time::Duration;

use pyreal_automation::{ActivityState, Held, Phase, Status};
use pyreal_horizon::ui::panels::automation::combat::Tune;
use pyreal_horizon::ui::panels::automation::{
    AutomationRequest, AutomationView, BuffsView, CampSpotView, CampView, CombatPage,
    CombatRequest, FeatureView, GearRow, GearState, GearView, HuntAsk, HuntView, LootAsk, LootView,
    MetaRequest, MetaRule, MetaState, MetasView, NamedAct, NamedKind, NamedRow, PetOutView,
    PetRemoteView, PetsAsk, ReachAsk, ReachView, RechargeAsk, RechargeView, RuleView, RunState,
    SafeChoice, SafeView, WeaponPick,
};
use pyreal_horizon::ui::panels::away_report::AwayReportView;
use pyreal_horizon::ui::panels::item_rules::{
    Carried, CarriedKind, ItemsAsk, ItemsView, PetCareView, PetKind, PetRowView, PetsTabView,
};
use pyreal_horizon::ui::panels::monster_rules::{
    model::OFF_HANDS, FightView, HealthFrom, MonsterFact, MonsterFacts, PetsView,
};
use pyreal_horizon::ui::panels::scribe::{ScribeRow, ScribeSpell, ScribeView};
use pyreal_horizon::ui::panels::shop::{Coin, PlayerShopRow, PlayerShopStage, PlayerShopView};
use pyreal_plugin_api::BotFeature;
use pyreal_plugin_host::automation::away::{AfterDeath, StaySafe};
pub(crate) use pyreal_plugin_host::automation::files::named::{
    Act as NamedDo, Kind as NamedFile, LayoutDoc,
};
use pyreal_plugin_host::automation::items::ItemsChange;
use pyreal_plugin_host::automation::metas::{MetaAsk, MetaView};
use pyreal_plugin_host::automation::{Ask, LootChange, Native, RangeChange};

/// What the shell keeps between frames for the automation windows.
#[derive(Debug, Default)]
pub(crate) struct AutomationSurface {
    /// The features on at the last frame.
    on: BTreeSet<BotFeature>,
    /// The run stopped with nothing left on, by the world's rules, Stop All, Panic or the
    /// watchdog, until a feature is switched on. Why, for the Low-Power card.
    stopped: Option<String>,
    /// The view last handed over.
    last: Option<AutomationView>,
    /// The character and the count of the interface's marks last handed to the engine.
    marks_seen: Option<(String, u64)>,
    /// Auto-Loot's settings and the engine's named settings, with the engine's settings serial
    /// and when the loot folder was listed.
    settings: Option<(u64, std::time::Instant, LootView, Knobs)>,
    /// The named profiles and layouts, listed with the loot folder.
    named: (Option<NamedRow>, Option<NamedRow>),
    /// The Meta window's data, and whether that window is open.
    meta_edit: super::meta_edit::EditCache,
    meta_shown: bool,
}

/// The profiles or layouts to choose from, and the one in use.
fn named_row(n: &Native, kind: NamedFile) -> Option<NamedRow> {
    n.named_list(kind)
        .map(|(items, chosen)| NamedRow { items, chosen })
}

/// A Loaded files row as the engine names it.
#[must_use]
pub(crate) const fn named_file(k: NamedKind) -> NamedFile {
    match k {
        NamedKind::Profile => NamedFile::Profile,
        NamedKind::Nav => NamedFile::Nav,
        NamedKind::Loot => NamedFile::Loot,
        NamedKind::Meta => NamedFile::Meta,
        NamedKind::Buffs => NamedFile::Buffs,
        NamedKind::Layout => NamedFile::Layout,
    }
}

/// The engine's settings by name, as the window reads them.
type Knobs = std::collections::BTreeMap<&'static str, String>;

/// How long the loot, settings profile and layout folders' lists serve before they are read
/// again: the once a second every list of files in RynthSuite's windows is looked at.
const PROFILES_FRESH: Duration = pyreal_plugin_host::automation::files::listing::LOOK_EVERY;

/// A request of the window's as the engine takes it: a request, or a feature's setting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ToEngine {
    Ask(Ask),
    Setting(BotFeature, &'static str, String),
    Loot(LootChange),
    /// A setting of Auto-Heal's, by its name in the character's file.
    Heal(&'static str, String),
    /// The buff profile to use.
    BuffProfile(String),
    /// A request of the Metas tab's.
    Meta(MetaAsk),
    /// A command of the Meta panel's Schedule view.
    MetaSchedule(pyreal_horizon::ui::panels::automation::MetaScheduleCmd),
    /// Open the metas folder in the system's file window.
    MetasFolder,
    /// A Loaded files row's file menu or list.
    Named(NamedFile, NamedDo),
    /// Make a new settings profile of another tool's: the file's name, and its text or why it
    /// could not be read.
    ImportProfile(String, Result<String, String>),
    /// Open a Loaded files row's folder in the system's file window.
    NamedFolder(NamedFile),
    /// A change in the Items window's lists.
    Items(ItemsChange),
    /// A setting of the RynthSuite Settings window's, by its name.
    Knob(&'static str, String),
    /// A word of `/ra`'s that a window's button says.
    Word(Vec<String>),
    /// The Active Gear window's Check Items.
    CheckGear,
    /// The Out of components window's OK.
    CloseCastWarning,
    /// Open the plugin panel.
    PluginPanel,
    /// A change made in RynthSort's window.
    Sort(pyreal_automation::rynth_sort::ScreenAsk),
    /// Start on the Navigation window.
    NavStart,
}

/// A request of the window's as the engine takes it.
#[must_use]
pub(crate) fn ask_of(r: AutomationRequest) -> ToEngine {
    ToEngine::Ask(match r {
        AutomationRequest::Pause => Ask::Pause,
        AutomationRequest::Resume => Ask::Resume,
        AutomationRequest::StopAll => Ask::StopAll,
        AutomationRequest::Panic => Ask::Panic,
        AutomationRequest::Switch { feature, on } => Ask::Switch(feature, on),
        AutomationRequest::Loot(a) => {
            return ToEngine::Loot(match a {
                LootAsk::Profile(n) => LootChange::Profile(n),
                LootAsk::CombineBags(on) => LootChange::CombineBags(on),
            })
        }
        AutomationRequest::Recharge(a) => {
            let yes = |on: bool| if on { "yes" } else { "no" }.to_owned();
            return match a {
                RechargeAsk::Line(key, percent) => ToEngine::Heal(key, percent.to_string()),
                RechargeAsk::FailsafeRecall(on) => ToEngine::Heal("failsafe_recall", yes(on)),
                RechargeAsk::Hold(vital, true) => ToEngine::Heal("hold_recharge", vital.into()),
                RechargeAsk::Hold(vital, false) => ToEngine::Heal("resume_recharge", vital.into()),
            };
        }
        AutomationRequest::Rebuff(on) => {
            let how = if on { "force" } else { "cancel" };
            return ToEngine::Setting(BotFeature::SelfBuff, "rebuff", how.into());
        }
        AutomationRequest::BuffProfile(name) => return ToEngine::BuffProfile(name),
        AutomationRequest::Named(k, act) => {
            let k = named_file(k);
            return match act {
                NamedAct::OpenFolder => ToEngine::NamedFolder(k),
                NamedAct::Import { file, text } => ToEngine::ImportProfile(file, text),
                NamedAct::Choose(n) => ToEngine::Named(k, NamedDo::Choose(n)),
                NamedAct::Save => ToEngine::Named(k, NamedDo::Save),
                NamedAct::SaveAs { name, replace } => {
                    ToEngine::Named(k, NamedDo::SaveAs { name, replace })
                }
                NamedAct::New(n) => ToEngine::Named(k, NamedDo::New(n)),
                NamedAct::Rename(n) => ToEngine::Named(k, NamedDo::Rename(n)),
                NamedAct::Delete => ToEngine::Named(k, NamedDo::Delete),
                NamedAct::Reload => ToEngine::Named(k, NamedDo::Reload),
            };
        }
        AutomationRequest::Meta(m) => {
            return match m {
                MetaRequest::Choose(f) => ToEngine::Meta(MetaAsk::Choose(f)),
                MetaRequest::Switch(on) => ToEngine::Meta(MetaAsk::Switch(on)),
                MetaRequest::Reload => ToEngine::Meta(MetaAsk::Reload),
                MetaRequest::OpenFolder => ToEngine::MetasFolder,
                MetaRequest::GoTo(s) => ToEngine::Meta(MetaAsk::GoTo(s)),
                MetaRequest::Cmd(c) => ToEngine::Meta(MetaAsk::Cmd(super::meta_edit::host_cmd(c))),
                MetaRequest::Schedule(c) => ToEngine::MetaSchedule(c),
            }
        }
        AutomationRequest::Items(a) => return ToEngine::Items(items_change(a)),
        AutomationRequest::Knob(key, value) => return ToEngine::Knob(key, value),
        AutomationRequest::Word(words) => return ToEngine::Word(words),
        AutomationRequest::CheckGear => return ToEngine::CheckGear,
        AutomationRequest::CloseCastWarning => return ToEngine::CloseCastWarning,
        AutomationRequest::PluginPanel => return ToEngine::PluginPanel,
        AutomationRequest::NavStart => return ToEngine::NavStart,
        AutomationRequest::Sort(ask) => return ToEngine::Sort(ask),
        AutomationRequest::EndNavigation => Ask::EndNavigation,
    })
}

/// The worn items as the Active Gear window shows them.
fn gear_view(v: &pyreal_plugin_host::automation::active_gear::GearView) -> GearView {
    use pyreal_automation::active_gear::{slot_name, GearActive};
    /// Mana under this share, in percent, and a time left under this, in seconds, stand out.
    const LOW_MANA: u32 = 25;
    const SHORT: f64 = 30.0 * 60.0;
    let row = |r: &pyreal_automation::active_gear::GearRow| GearRow {
        name: r.name().to_owned(),
        slot: slot_name(r.facts.slot).to_owned(),
        state: match r.verdict.active {
            GearActive::Yes => GearState::On,
            GearActive::No => GearState::Off,
            GearActive::Unknown => GearState::Unknown,
        },
        reason: r.verdict.reason.clone(),
        mana: r.mana(),
        mana_low: r.verdict.mana_percent.is_some_and(|p| p < LOW_MANA),
        time_left: r.time_left(),
        time_short: r.verdict.seconds_left.is_some_and(|s| s < SHORT),
        spells: r.spells(),
        spell_list: r
            .spell_names
            .iter()
            .cloned()
            .zip(r.verdict.spells.iter().map(|(_, on)| *on))
            .collect(),
    };
    GearView {
        rows: v.rows.iter().map(row).collect(),
        summary: v.summary.clone(),
        readable: v.readable,
        checking: v.checking,
    }
}

/// Camp as its key and its window show it.
fn camp_view(n: &Native) -> CampView {
    let v = n.camp.view();
    CampView {
        on: n.camp.is_on() || n.camp.waits(),
        holding: v.holding,
        in_dungeon: v.in_dungeon,
        landblock: v.landblock,
        status: v.status.clone(),
        detail: v.detail.clone(),
        spots: v
            .rows
            .iter()
            .map(|r| CampSpotView {
                id: r.id.clone(),
                label: r.label.clone(),
                marked: r.marked,
                chosen: r.chosen,
                players: r.players,
                unreachable: r.unreachable,
                distance: u32::try_from(pyreal_primitives::num::to_i32_f64(r.distance.round()))
                    .unwrap_or(0),
                note: r.note.clone(),
            })
            .collect(),
        spawn_points: v.spawn_points,
        sightings: v.sightings,
        map: v.map,
        path: v.path.clone(),
    }
}

/// The Items window's change as the client's.
fn items_change(a: ItemsAsk) -> ItemsChange {
    use pyreal_automation::{PetCare, PetPress};
    use pyreal_plugin_host::automation::items::PetChange;
    match a {
        ItemsAsk::Weapons(w) => ItemsChange::Weapons(w),
        ItemsAsk::NoBuff(name, never) => ItemsChange::NoBuff(name, never),
        ItemsAsk::Consumables(c) => ItemsChange::Consumables(c),
        ItemsAsk::Recharge(on) => ItemsChange::Recharge(on),
        ItemsAsk::RechargeBelow(p) => ItemsChange::RechargeBelow(p),
        ItemsAsk::PetKind(name, k) => ItemsChange::Pets(PetChange::Role(name, k.map(role_of))),
        ItemsAsk::PetPick(name, k, on) => ItemsChange::Pets(PetChange::Pick(name, role_of(k), on)),
        ItemsAsk::PetMove(name, up) => ItemsChange::Pets(PetChange::Move(name, up)),
        ItemsAsk::PetCare(c) => ItemsChange::Pets(PetChange::Care(PetCare {
            roles: Vec::new(),
            heal: c.heal,
            heal_pet: c.heal_pet,
            heal_below: c.heal_below,
            heal_least: c.heal_least,
            heal_dismiss: c.heal_dismiss,
            heal_again: c.heal_again,
            heal_wait: c.heal_wait,
            cosmetic_pet: c.cosmetic_pet,
            cosmetic_out: c.cosmetic_out,
            cosmetic_again: c.cosmetic_again,
        })),
        ItemsAsk::PetSummon(id, k) => {
            ItemsChange::Pets(PetChange::Press(PetPress::Summon(id, role_of(k))))
        }
        ItemsAsk::PetDespawn => ItemsChange::Pets(PetChange::Press(PetPress::Despawn)),
    }
}

/// The window's pet type as the engine's.
fn role_of(k: PetKind) -> pyreal_automation::PetRole {
    match k {
        PetKind::Combat => pyreal_automation::PetRole::Combat,
        PetKind::Healing => pyreal_automation::PetRole::Healing,
        PetKind::Cosmetic => pyreal_automation::PetRole::Cosmetic,
    }
}

/// The engine's pet role as the window's.
fn kind_of(r: pyreal_automation::PetRole) -> PetKind {
    match r {
        pyreal_automation::PetRole::Combat => PetKind::Combat,
        pyreal_automation::PetRole::Healing => PetKind::Healing,
        pyreal_automation::PetRole::Cosmetic => PetKind::Cosmetic,
    }
}

/// The Items window's Pets section, while the essences are read.
#[must_use]
pub(crate) fn pets_tab_view(n: &Native) -> Option<PetsTabView> {
    let t = n.pets_tab()?;
    let s = n.combat.settings();
    let c = t.care;
    Some(PetsTabView {
        rows: t
            .rows
            .into_iter()
            .map(|r| PetRowView {
                id: r.entry.device.id,
                name: r.entry.device.name.clone(),
                kind: kind_of(r.entry.role),
                assigned: r.entry.assigned,
                chosen: r.entry.chosen,
                priority: r.entry.priority,
                empty: r.stats.most_uses > 0 && r.stats.uses == 0,
                appraised: r.stats.appraised,
                bond: r.stats.bond,
                stored_potency: r.stats.stored_potency,
                active_potency: r.stats.active_potency,
                breed_ready: r.stats.breed_ready,
                level: r.stats.level,
                uses: r.stats.uses,
                damage: r.stats.damage_type,
                lines: r.stats.lines,
            })
            .collect(),
        active: t.out.map(|o| o.name),
        heal_status: t.heal_status,
        cosmetic_status: t.cosmetic_status,
        care: PetCareView {
            heal: c.heal,
            heal_pet: c.heal_pet,
            heal_below: c.heal_below,
            heal_least: c.heal_least,
            heal_dismiss: c.heal_dismiss,
            heal_again: c.heal_again,
            heal_wait: c.heal_wait,
            cosmetic_pet: c.cosmetic_pet,
            cosmetic_out: c.cosmetic_out,
            cosmetic_again: c.cosmetic_again,
        },
        summon: s.summon,
        monsters: s.pet_monsters,
        refill: s.pet_refill,
        refill_at: s.pet_refill_at,
        element: s.pet_element.map(|d| d.key().to_owned()),
    })
}

/// The Mini Remote's pet line.
#[must_use]
pub(crate) fn pet_remote_view(n: &Native) -> PetRemoteView {
    let p = n.pet_remote();
    PetRemoteView {
        out: p.out.map(|o| PetOutView {
            name: o.name,
            left: o.left,
            lifespan: o.lifespan,
            out_for: o.out_for,
        }),
        line: p.line.map(|(name, state)| (name, state.to_owned())),
        summon: p.summon,
    }
}

/// The Items window's lists, with the weapons, shields and essences the character carries.
#[must_use]
pub(crate) fn item_lists_view(n: &Native) -> ItemsView {
    use pyreal_automation::Arm;
    use pyreal_plugin_api::combat::DamageType;
    let l = n.item_lists();
    let element = |mask: u32| {
        let d = DamageType::from_mask(mask);
        let k = d.key();
        (mask != 0 && !matches!(d, DamageType::Other(_) | DamageType::Drain)).then(|| {
            let mut c = k.chars();
            c.next()
                .map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
        })
    };
    let unusable = n.field().map(|f| f.unusable.clone()).unwrap_or_default();
    let carried = n
        .field()
        .map(|f| {
            let weapons = f.weapons.iter().map(|w| Carried {
                id: w.id,
                name: w.name.clone(),
                kind: match w.arm {
                    Arm::Melee => CarriedKind::Melee,
                    Arm::Missile => CarriedKind::Missile,
                    Arm::Thrown => CarriedKind::Thrown,
                    Arm::Caster => CarriedKind::Caster,
                },
                held: w.held,
                element: element(w.damage),
            });
            let shields = f.shields.iter().map(|s| Carried {
                id: s.id,
                name: s.name.clone(),
                kind: CarriedKind::Shield,
                held: s.held,
                element: None,
            });
            let pets = f
                .pets
                .iter()
                .filter(|p| p.kind != pyreal_automation::PetKind::NotCombat)
                .map(|p| Carried {
                    id: p.id,
                    name: p.name.clone(),
                    kind: CarriedKind::Essence,
                    held: false,
                    element: None,
                });
            weapons.chain(shields).chain(pets).collect()
        })
        .unwrap_or_default();
    ItemsView {
        loaded: true,
        weapons: l.weapons,
        weapon: l.weapon,
        caster: l.caster,
        no_buff: l.no_buff,
        consumables: l.consumables,
        recharge: l.recharge,
        recharge_below: l.recharge_below,
        carried,
        unusable,
        pets: pets_tab_view(n),
    }
}

/// Auto-Heal's settings for the RynthAi panel's Recharge drawer.
fn recharge_view(n: &Native) -> RechargeView {
    let heal = n.heal_in_force();
    RechargeView {
        lines: heal.lines,
        failsafe_recall: heal.failsafe_recall,
        held: heal.held,
    }
}

/// Auto-Loot's settings, from the character's file and the profile in use.
#[must_use]
pub(crate) fn loot_view(n: &Native) -> LootView {
    LootView {
        profiles: n.loot_profiles(),
        profile: n.loot_profile(),
        combine_bags: n.rynth_loot_choice().combine_salvage,
    }
}

/// RynthSuite's Crafting window, as the run controller has it.
fn crafting_view(
    n: &pyreal_plugin_host::automation::Native,
) -> pyreal_horizon::ui::panels::automation::CraftingView {
    use pyreal_horizon::ui::panels::automation::{CraftingView, KitRow};
    let s = n.craft_settings();
    let seen = n.kits_seen();
    CraftingView {
        auto_confirm: s.auto_confirm,
        percent: s.percent(),
        confirm_status: n.auto_confirm.status().to_owned(),
        confirmed: n.auto_confirm.accepted,
        floor: s.kit_floor,
        count: s.kit_count,
        kits: seen
            .rows
            .iter()
            .map(|r| KitRow {
                name: r.recipe.name.to_owned(),
                can_make: r.can_make,
                parts: pyreal_automation::kits::parts_text(r),
                chances: r
                    .chances
                    .iter()
                    .map(|c| {
                        let p = c
                            .percent
                            .map_or_else(|| "?".to_owned(), |p| format!("{p}%"));
                        (format!("{} {p}", c.label), c.under_floor)
                    })
                    .collect(),
                blocked: r.blocked.clone(),
            })
            .collect(),
        running: seen.view.running,
        status: seen.view.status,
        last: seen.view.last,
        run_on: seen.run_on,
        when_low: s.kits_when_low,
        below: s.kits_below,
        up_to: s.kits_up_to,
        auto_status: n.kits_auto_doing(),
        tinker: tinker_view(n),
    }
}

/// The Crafting window's tinkering calculator, as the run controller has it.
fn tinker_view(
    n: &pyreal_plugin_host::automation::Native,
) -> pyreal_horizon::ui::panels::automation::TinkerView {
    use pyreal_automation::tinker::{self, Bench, Kind};
    use pyreal_horizon::ui::panels::automation::{
        TinkerItemRow, TinkerRow, TinkerStepRow, TinkerView,
    };
    use pyreal_plugin_host::automation::tinkering;
    let s = n.tinker_seen();
    let items = s
        .items
        .iter()
        .map(|i| {
            let tinks = match (i.tinks, i.imbued) {
                (Some(t), Some(true)) => format!("{t} tinks, imbued"),
                (Some(t), _) => format!("{t} tinks"),
                (None, _) => "unassessed, estimated at 0 tinks".to_owned(),
            };
            TinkerItemRow {
                id: i.id,
                name: i.name.clone(),
                about: format!("Workmanship {:.2}, {tinks}.", i.workmanship),
                unassessed: i.tinks.is_none(),
            }
        })
        .collect();
    let rows = s
        .bench
        .salvage()
        .iter()
        .map(|r| {
            let bags = if r.material == tinker::REND {
                s.items
                    .get(s.item.unwrap_or(0))
                    .and_then(|i| tinker::rend_for(i.damage_type))
                    .and_then(|g| s.bags.get(&g).copied())
                    .unwrap_or(0)
            } else {
                s.bags.get(&r.material).copied().unwrap_or(0)
            };
            TinkerRow {
                material: r.material,
                name: r.name.to_owned(),
                effect: r.effect.to_owned(),
                tink: r.kind == Kind::Tink,
                imbue: r.kind == Kind::Imbue,
                count: s.counts.get(&r.material).copied().unwrap_or(0),
                bags,
            }
        })
        .collect();
    let steps = s
        .steps
        .iter()
        .map(|st| TinkerStepRow {
            name: st.name().to_owned(),
            tinks: st.tinks,
            bag: st
                .bag
                .map_or_else(|| "-".to_owned(), |(_, w)| format!("{w:.2}")),
            chance: st.chance.map_or_else(
                || {
                    let mut why = st.why.clone();
                    if let Some(c) = why.get_mut(..1) {
                        c.make_ascii_uppercase();
                    }
                    format!("{why}.")
                },
                |c| format!("{}%", tinker::percent(c)),
            ),
            blocked: st.chance.is_none(),
            under: st.chance.is_some_and(|c| tinker::percent(c) < s.floor),
        })
        .collect();
    let item = s.item.and_then(|i| s.items.get(i));
    let apply_off = if s.run_on {
        "Stop the macro before tinkering.".to_owned()
    } else if s.run.running {
        "Tinkering is in progress.".to_owned()
    } else if s.gone {
        tinkering::ITEM_GONE.to_owned()
    } else if item.is_none() {
        "No item selected for tinkering.".to_owned()
    } else if s.steps.is_empty() {
        "Select the number of bags to apply for each salvage type.".to_owned()
    } else if item.is_some_and(|i| i.tinks.is_none()) {
        "Assess the item to determine its tink count.".to_owned()
    } else if !s
        .steps
        .iter()
        .any(|st| st.chance.is_some_and(|c| tinker::percent(c) >= s.floor))
    {
        format!("No step meets the minimum success chance of {}%.", s.floor)
    } else {
        String::new()
    };
    TinkerView {
        bench: Bench::ALL.iter().position(|b| *b == s.bench).unwrap_or(0),
        items,
        item: s.item,
        rows,
        steps,
        all: tinkering::all_text(&s.steps),
        skills: s.skills.join(", "),
        assessing: s.assessing,
        floor: s.floor,
        running: s.run.running,
        status: s.run.status.clone(),
        last: s.run.last.clone(),
        apply_off,
    }
}
/// RynthSuite's Trade Shop window, as the run controller has it.
fn trade_shop_view(n: &Native) -> pyreal_horizon::ui::panels::automation::TradeShopView {
    use pyreal_horizon::ui::panels::automation::{TradeShopRow, TradeShopSale, TradeShopView};
    use pyreal_plugin_host::automation::trade_shop::{Channel, Mode};
    let f = n.trade_shop_facts();
    TradeShopView {
        on: f.on,
        status: f.status,
        sale: f.prompt.map(|p| TradeShopSale {
            buyer: p.buyer,
            item: p.item,
            price: p.price,
            price_words: p.price_words,
            paid: p.paid,
            text_listing: p.mode == Mode::Text,
        }),
        text_listings: f.mode == Mode::Text,
        confirm_each_sale: f.confirm_each_sale,
        rows: f
            .listings
            .into_iter()
            .map(|l| TradeShopRow {
                label: l.label,
                price: l.price,
                enabled: l.enabled,
                pays: l.pays,
                held_by: l.held_by,
            })
            .collect(),
        take_pyreals: f.rates.pyreals,
        take_notes: f.rates.notes,
        take_keys: f.rates.keys,
        pyreals_per_key: f.rates.per_key,
        rates_line: f.rates_line,
        advertise: f.advertise,
        channel: Channel::ALL
            .iter()
            .position(|c| *c == f.channel)
            .unwrap_or(0),
        advertise_minutes: f.advertise_minutes,
        prefix: f.prefix,
        sales: f.sales,
        refused: f.refused,
        adverts_refused: f.adverts_refused,
    }
}

/// The scroll window's lists from the engine's.
fn scribe_view(n: &Native) -> Option<ScribeView> {
    let seen = n.scribe_seen()?;
    Some(ScribeView {
        make: seen
            .make
            .iter()
            .map(|r| ScribeRow {
                name: r.name.clone(),
                count: r.count,
                known: r.known,
                uses: r.uses.clone(),
            })
            .collect(),
        read: seen
            .read
            .iter()
            .map(|r| ScribeRow {
                name: r.name.clone(),
                count: r.count,
                known: r.known,
                uses: r.uses.clone(),
            })
            .collect(),
        missing: seen.missing.clone(),
        carried: seen.carried.clone(),
        read_after: seen.read_after,
        hide_known: seen.hide_known,
        step: seen.step.clone(),
        last: seen.last.clone(),
        confirm: seen.confirm.clone(),
        spells: seen
            .spells
            .iter()
            .map(|s| ScribeSpell {
                name: s.name.clone(),
                spell: s.spell,
                spell_name: s.spell_name.clone(),
                school: s.school,
                spell_icon: s.spell_icon,
                known: s.known,
                make: s.make,
                scrolls: s.scrolls,
                missing: s.missing.clone(),
                parts: s.parts.clone(),
                icons: s.icons.clone(),
            })
            .collect(),
    })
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

/// A monster rule as the window shows it.
#[must_use]
pub(crate) fn rule_view(r: &pyreal_automation::MonsterRule) -> RuleView {
    RuleView {
        name: r.name.clone(),
        part: r.part,
        priority: r.priority,
        attack: r.attack,
        damage: r.damage.map(|d| d.key().to_owned()),
        weapon: match &r.weapon {
            pyreal_automation::WeaponChoice::Default => WeaponPick::Default,
            pyreal_automation::WeaponChoice::Auto => WeaponPick::Auto,
            pyreal_automation::WeaponChoice::Named(n) => WeaponPick::Named(n.clone()),
        },
        debuffs: r.debuffs.iter().map(|d| d.key().to_owned()).collect(),
        style: match r.style {
            pyreal_automation::Style::Auto => String::new(),
            s => s.key().to_owned(),
        },
        height: r.height.map(|h| h.key().to_owned()),
        power: power_view(r),
        second_vulnerability: r.second_vulnerability.map(|d| d.key().to_owned()),
        off_hand: r.off_hand.map(|o| o.key().to_owned()),
        shapes: r.shapes.iter().map(|s| s.key().to_owned()).collect(),
        spells: r.spells,
        off_hand_item: r.off_hand_item.clone(),
        expression: r.expression.clone(),
        kite: r.kite,
        pet_damage: r.pet_damage.map(|d| d.key().to_owned()),
        custom_debuffs: r.custom_debuffs.clone(),
        sentence: r.sentence(),
    }
}

/// A rule's power as the window picks it: its mode, else its own percent, else nothing.
fn power_view(r: &pyreal_automation::MonsterRule) -> String {
    match r.power_mode {
        pyreal_automation::PowerMode::Set => r.power.map(|p| p.to_string()).unwrap_or_default(),
        m => m.key().to_owned(),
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
    r.part = v.part;
    r.priority = v.priority.clamp(-1, pyreal_automation::TOP_PRIORITY);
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
    // The window's list is the whole of them, in the order they are cast.
    let mut debuffs: Vec<pyreal_automation::Debuff> = Vec::new();
    for k in &v.debuffs {
        if let Some(d) = pyreal_automation::Debuff::from_key(k) {
            if !debuffs.contains(&d) {
                debuffs.push(d);
            }
        }
    }
    r.debuffs = debuffs;
    r.style = pyreal_automation::Style::from_key(&v.style).unwrap_or_default();
    r.height = v
        .height
        .as_deref()
        .and_then(pyreal_plugin_api::combat::Height::from_key);
    // Only a power the player changed: the window shows a rule's mode in place of its percent.
    if was.map_or(!v.power.is_empty(), |w| power_view(w) != v.power) {
        r.power_mode = pyreal_automation::PowerMode::from_key(&v.power).unwrap_or_default();
        r.power = v.power.parse().ok();
    }
    r.second_vulnerability = v
        .second_vulnerability
        .as_deref()
        .and_then(pyreal_plugin_api::DamageType::from_key);
    r.off_hand = v
        .off_hand
        .as_deref()
        .and_then(pyreal_automation::OffHand::from_key);
    let shapes: Vec<pyreal_automation::Shape> = v
        .shapes
        .iter()
        .filter_map(|s| pyreal_automation::Shape::from_key(s))
        .collect();
    // A shape turned on in the window casts spells again.
    if shapes != r.shapes && !shapes.is_empty() {
        r.spells = true;
    }
    r.shapes = shapes;
    r.off_hand_item = v
        .off_hand_item
        .as_deref()
        .map(str::trim)
        .filter(|i| !i.is_empty())
        .map(str::to_owned);
    v.expression.trim().clone_into(&mut r.expression);
    r.kite = v.kite;
    r.pet_damage = v
        .pet_damage
        .as_deref()
        .and_then(pyreal_plugin_api::DamageType::from_key);
    r.custom_debuffs.clone_from(&v.custom_debuffs);
    r
}

/// Auto-Combat's parts from the engine.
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
    let fought = n.combat.target().and_then(|id| {
        let m = field?.monster(id)?;
        let percent = |h: f32| u8::try_from(whole(h.clamp(0.0, 1.0) * 100.0)).unwrap_or(100);
        Some((m.id, m.name.clone(), m.health.map(percent)))
    });
    CombatPage {
        rules: s.rules.rules.iter().map(rule_view).collect(),
        weapons,
        selected,
        fought,
        tested: n.tested.clone(),
        safe: safe_view(&n.away_host.stay_safe),
        hunt: hunt_view(n),
        reach: Some(ReachView {
            monster: whole(s.range),
            ring: whole(s.ring_range),
            blast: whole(s.blast_range),
            nav_tenths: whole(n.nav_reach() * 10.0),
        }),
    }
}

/// What the client knows of the monsters `names`, and of the fight where a rule says nothing,
/// for the Monsters window.
#[must_use]
pub(crate) fn monster_facts(n: &Native, names: &[String]) -> MonsterFacts {
    use pyreal_automation::weakness::{weak_to, words, TYPES};
    use pyreal_automation::Power;
    let s = n.combat.settings();
    let field = n.field();
    let capital = |w: &str| {
        let mut c = w.chars();
        c.next()
            .map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
    };
    let off = s.off_hand.key();
    let fight = FightView {
        weapon: s.weapon.clone(),
        off_hand: OFF_HANDS
            .iter()
            .find(|(k, _)| *k == off)
            .map_or_else(|| capital(off), |(_, name)| (*name).to_owned()),
        height: capital(s.height.key()),
        power: match s.fight_power(false) {
            Power::Auto => "auto".to_owned(),
            Power::At(p) => format!("{p} percent"),
        },
    };
    let monsters = names
        .iter()
        .map(|name| {
            let about = || {
                field
                    .into_iter()
                    .flat_map(|f| f.monsters.iter())
                    .filter(|m| {
                        pyreal_horizon::ui::monsters::plain_name(&m.name).eq_ignore_ascii_case(name)
                    })
            };
            let seen = about().next();
            let health = about()
                .find_map(|m| m.max_health)
                .map(|h| (h, HealthFrom::Appraised))
                .or_else(|| {
                    n.combat
                        .learned_health(seen.map_or(name.as_str(), |m| m.name.as_str()))
                        .map(|h| (whole(h), HealthFrom::Kills))
                });
            let row = n.weakness.row(
                seen.and_then(|m| m.wcid),
                seen.map_or(name.as_str(), |m| m.name.as_str()),
                about().find_map(|m| m.species),
            );
            let (shares, weak, says) = row.map_or_else(Default::default, |(shares, origin)| {
                let known = TYPES
                    .iter()
                    .filter_map(|t| shares.hit(*t).map(|v| (t.key().to_owned(), v)))
                    .collect();
                let weak = weak_to(&shares)
                    .into_iter()
                    .map(|t| t.key().to_owned())
                    .collect();
                (known, weak, words(&shares, origin))
            });
            MonsterFact {
                name: name.clone(),
                health,
                shares,
                weak,
                says,
            }
        })
        .collect();
    MonsterFacts {
        fight,
        monsters,
        pets: pets_view(n),
        off_hands: off_hands(n),
    }
}

/// The Monsters window's summoning or pull-away change as the client's.
fn pets_change(a: PetsAsk) -> pyreal_plugin_host::automation::combat::PetsAndKite {
    use pyreal_plugin_host::automation::combat::PetsAndKite as P;
    #[allow(clippy::cast_precision_loss)]
    // LINT-OK: metres to a hundred.
    let metres = |m: u32| m as f32;
    match a {
        PetsAsk::Summon(b) => P::Summon(b),
        PetsAsk::Range(m) => P::PetRange(metres(m)),
        PetsAsk::Monsters(n) => P::PetMonsters(n),
        PetsAsk::Refill(b) => P::PetRefill(b),
        PetsAsk::RefillAt(n) => P::PetRefillAt(n),
        PetsAsk::Element(e) => P::PetElement(
            e.as_deref()
                .and_then(pyreal_plugin_api::combat::DamageType::from_key),
        ),
        PetsAsk::KiteMetres(m) => P::KiteMetres(metres(m)),
        PetsAsk::KiteTagFirst(b) => P::KiteTagFirst(b),
    }
}

/// Auto-Combat's summoning and pull-away settings, and the essences it can use.
fn pets_view(n: &Native) -> PetsView {
    let s = n.combat.settings();
    let essences = n
        .field()
        .map(|f| {
            f.pets
                .iter()
                .filter(|p| p.kind != pyreal_automation::PetKind::NotCombat)
                .filter(|p| {
                    s.pets
                        .iter()
                        .any(|w| w.trim().eq_ignore_ascii_case(&p.name))
                })
                .map(|p| match p.charges {
                    Some(c) => format!("{} ({c})", p.name),
                    None => p.name.clone(),
                })
                .collect()
        })
        .unwrap_or_default();
    PetsView {
        summon: s.summon,
        range: whole(s.pet_range),
        monsters: s.pet_monsters,
        refill: s.pet_refill,
        element: s.pet_element.map(|d| d.key().to_owned()),
        essences,
        kite_metres: whole(s.kite_metres),
        kite_tag_first: s.kite_tag_first,
    }
}

/// The shields and off-hand weapons carried, by name, for a rule's particular off hand.
fn off_hands(n: &Native) -> Vec<String> {
    let mut names: Vec<String> = n
        .field()
        .map(|f| {
            f.shields
                .iter()
                .map(|s| s.name.clone())
                .chain(
                    f.weapons
                        .iter()
                        .filter(|w| w.shares_hands())
                        .map(|w| w.name.clone()),
                )
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names.dedup();
    names
}

/// A range or a count of tenths as the window shows it.
fn whole(v: f32) -> u32 {
    u32::try_from(pyreal_primitives::num::to_i32(v.round())).unwrap_or(0)
}

/// The window's range as a change to the client's.
fn reach_request(host: &mut pyreal_plugin_host::PluginHost, a: ReachAsk) {
    let metres = |v: u32| f32::from(u16::try_from(v).unwrap_or(u16::MAX));
    match a {
        ReachAsk::Monster(m) => host.set_combat_range(RangeChange::Monster(metres(m))),
        ReachAsk::Ring(m) => host.set_combat_range(RangeChange::Ring(metres(m))),
        ReachAsk::Blast(m) => host.set_combat_range(RangeChange::Blast(metres(m))),
        ReachAsk::Nav(tenths) => host.set_nav_reach(metres(tenths) / 10.0),
    }
}

/// Where to hunt, from the client's settings and the hunt's progress.
#[must_use]
pub(crate) fn hunt_view(n: &Native) -> HuntView {
    let w = &n.where_to_hunt;
    let routes = n.route_names();
    let route = w
        .route
        .as_ref()
        .and_then(|r| routes.iter().position(|x| x.eq_ignore_ascii_case(r)));
    let route_line = if let Some(why) = &n.route_trouble {
        why.clone()
    } else if let Some(r) = n.hunt.route() {
        format!("{}: {} points, {}.", r.name, r.points.len(), r.kind.word())
    } else if routes.is_empty() {
        pyreal_horizon::ui::panels::automation::combat::NO_ROUTES.to_owned()
    } else {
        "Choose the route Hunting a route follows.".to_owned()
    };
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
            .map(|(seen, all)| format!("Visited {seen} of {all} rooms this round.{laps}"))
            .unwrap_or_default()
    } else {
        String::new()
    };
    HuntView {
        walking: walking(w),
        routes,
        route,
        has_route: n.hunt.route().is_some(),
        to_waypoint: n.nav_walks_to_waypoint(),
        trip_again: {
            let (again, why) = n.nav_trip_again();
            (again, why.to_owned())
        },
        route_line,
        radius: w.radius,
        range: w.range,
        roam: w.roam,
        pick: match w.pick {
            pyreal_automation::HuntPick::Nearest => 0,
            pyreal_automation::HuntPick::Pack => 1,
            pyreal_automation::HuntPick::Experience => 2,
        },
        on_login: w.on_login,
        patrol_on_login: w.patrol_on_login,
        patrol: w.patrol,
        progress,
        meta_says: n.engine.meta().map(|m| {
            let from = m
                .state
                .as_ref()
                .map_or_else(String::new, |s| format!(", from its state {s}"));
            match &m.route {
                Some(r) => format!("The meta is running route {r}{from}."),
                None => "The meta controls hunting. No route is active.".to_owned(),
            }
        }),
    }
}

/// Whole seconds in the meta's state: the window counts them, and a view is handed over only when
/// it changes.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: clamped seconds.
fn whole_seconds(s: Option<f64>) -> Option<u32> {
    s.filter(|s| s.is_finite() && *s >= 0.0)
        .map(|s| s.min(f64::from(u32::MAX)).floor() as u32)
}

/// The meta as the RynthAi panel and the Meta window show it.
#[must_use]
pub(crate) fn metas_view(m: &MetaView) -> MetasView {
    MetasView {
        files: m
            .files
            .iter()
            .map(|f| (f.file.clone(), f.name.clone(), f.states))
            .collect(),
        chosen: m.chosen.clone(),
        on: m.on,
        states: m
            .states
            .iter()
            .map(|s| MetaState {
                name: s.name.clone(),
                now: s.now,
                rules: s.rules,
            })
            .collect(),
        rules: m
            .rules
            .iter()
            .map(|r| MetaRule {
                state: r.state.clone(),
                place: r.place,
                condition: r.condition.clone(),
                action: r.action.clone(),
                disabled: r.disabled,
                cannot: r.cannot,
                ran: r.ran,
                reading: r.reading.clone(),
            })
            .collect(),
        seconds: whole_seconds(m.seconds_in_state),
        last_change: m.last_change.clone(),
        report: m.report.clone(),
        error: m.error.clone(),
        changed: m.changed,
        folder: m.folder.clone(),
        edit: None,
    }
}

/// What happens after a death, from the client's settings.
#[must_use]
pub(crate) fn safe_view(s: &StaySafe) -> SafeView {
    SafeView {
        choice: SafeChoice {
            after_death: AfterDeath::ALL
                .iter()
                .position(|a| *a == s.after_death)
                .unwrap_or(0),
        },
    }
}

/// The choice after a death as the client keeps it; leaving the game goes when Stop does.
#[must_use]
pub(crate) fn stay_safe_of(c: SafeChoice, was: &StaySafe) -> StaySafe {
    was.after_death(
        AfterDeath::ALL
            .get(c.after_death)
            .copied()
            .unwrap_or_default(),
    )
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

/// A change to Auto-Combat's rules, a Test press, a hunt, range or pets change, or the choice
/// after a death, carried out.
pub(crate) fn combat_request(host: &mut pyreal_plugin_host::PluginHost, r: CombatRequest) {
    let Some(rules) = host.automation().map(|n| n.combat.settings().rules) else {
        return;
    };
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
        CombatRequest::Hunt(a) => hunt_request(host, a),
        CombatRequest::Reach(a) => reach_request(host, a),
        CombatRequest::Pets(a) => host.set_pets_and_kite(&pets_change(a)),
        CombatRequest::Nav(r) => host.nav_ask(super::navigation::ask_of(r)),
    }
}

/// Set one of how a route is walked, from the interface's hundredths.
fn set_walking(
    w: &mut pyreal_plugin_host::automation::hunt::WhereToHunt,
    t: Tune,
    hundredths: u32,
) {
    // LINT-OK: a setting's hundredths are far within what an f32 holds exactly.
    #[allow(clippy::cast_precision_loss)]
    let v = hundredths as f32 / 100.0;
    match t {
        Tune::StopTurn => w.steering.stop_turn = v,
        Tune::ResumeTurn => w.steering.resume_turn = v,
        Tune::DeadZone => w.steering.dead_zone = v,
        Tune::Sweep => w.steering.sweep = v,
        Tune::Lookahead => w.steering.lookahead = v,
        Tune::TurnRate => w.steering.turn_rate = v,
        Tune::PostPortal => w.post_portal = v,
        Tune::ClosestWaypoint => w.closest_waypoint = hundredths > 0,
        Tune::BoostNav => w.boost_nav = hundredths > 0,
        Tune::OpenDoors => w.open_doors = hundredths > 0,
        Tune::DoorRange => w.door_range = v,
        Tune::DoorsOnPath => w.doors_on_path = hundredths > 0,
        Tune::UnlockDoors => w.unlock_doors = hundredths > 0,
        Tune::Coverage => {
            w.coverage = match hundredths / 100 {
                1 => pyreal_automation::Coverage::Loops,
                2 => pyreal_automation::Coverage::Everything,
                3 => pyreal_automation::Coverage::Sweep,
                _ => pyreal_automation::Coverage::Patrol,
            }
        }
        Tune::Sight => w.sight = v,
        Tune::DeadEnds => w.dead_ends = hundredths / 100,
        Tune::LookIn => w.look_in = v,
    }
}

/// How a route is walked, as the interface carries it.
fn walking(w: &pyreal_plugin_host::automation::hunt::WhereToHunt) -> [u32; Tune::ALL.len()] {
    let hundredths = |v: f32| {
        u32::try_from(pyreal_primitives::num::to_i32((v * 100.0).round()).max(0)).unwrap_or(0)
    };
    Tune::ALL.map(|t| match t {
        Tune::StopTurn => hundredths(w.steering.stop_turn),
        Tune::ResumeTurn => hundredths(w.steering.resume_turn),
        Tune::DeadZone => hundredths(w.steering.dead_zone),
        Tune::Sweep => hundredths(w.steering.sweep),
        Tune::Lookahead => hundredths(w.steering.lookahead),
        Tune::TurnRate => hundredths(w.steering.turn_rate),
        Tune::PostPortal => hundredths(w.post_portal),
        Tune::ClosestWaypoint => hundredths(f32::from(u8::from(w.closest_waypoint))),
        Tune::BoostNav => hundredths(f32::from(u8::from(w.boost_nav))),
        Tune::OpenDoors => hundredths(f32::from(u8::from(w.open_doors))),
        Tune::DoorRange => hundredths(w.door_range),
        Tune::DoorsOnPath => hundredths(f32::from(u8::from(w.doors_on_path))),
        Tune::UnlockDoors => hundredths(f32::from(u8::from(w.unlock_doors))),
        // An explore is set in the file only; the window shows it as the whole dungeon.
        Tune::Coverage => match w.coverage {
            pyreal_automation::Coverage::Loops => 100,
            pyreal_automation::Coverage::Everything => 200,
            pyreal_automation::Coverage::Sweep => 300,
            pyreal_automation::Coverage::Patrol | pyreal_automation::Coverage::Explore => 0,
        },
        Tune::Sight => hundredths(w.sight),
        Tune::DeadEnds => w.dead_ends.saturating_mul(100),
        Tune::LookIn => hundredths(w.look_in),
    })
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
    let none = matches!(a, HuntAsk::Route(i) if i >= routes.len());
    match a {
        HuntAsk::Route(i) => w.route = routes.get(i).cloned(),
        HuntAsk::Radius(r) => w.radius = r,
        HuntAsk::Range(m) => w.range = m,
        HuntAsk::Roam(on) => w.roam = on,
        HuntAsk::OnLogin(on) => {
            w.on_login = on;
            w.patrol_on_login &= !on;
        }
        HuntAsk::PatrolOnLogin(on) => {
            w.patrol_on_login = on;
            w.on_login &= !on;
        }
        HuntAsk::Patrol(on) => w.patrol = on,
        // The Hunt key in a dungeon: the patrol as the Patrol key starts it, and said so.
        HuntAsk::PatrolForHunt => return host.hunt_patrol(),
        HuntAsk::Walking(t, hundredths) => set_walking(&mut w, t, hundredths),
        HuntAsk::Pick(i) => {
            w.pick = match i {
                0 => pyreal_automation::HuntPick::Nearest,
                1 => pyreal_automation::HuntPick::Pack,
                _ => pyreal_automation::HuntPick::Experience,
            };
        }
    }
    host.set_where_to_hunt(w);
    if none {
        host.drop_route();
    }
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

    /// Whether the Meta window or the Edit Meta Rule window is open, for the next view.
    pub(crate) fn set_meta_shown(&mut self, shown: bool) {
        self.meta_shown = shown;
    }

    /// Whether a view was handed over since it was made.
    pub(crate) fn has_shown(&self) -> bool {
        self.last.is_some()
    }

    /// Reads the engine's named settings again and hands them over even where the engine holds
    /// what it held, so a window that showed an unaccepted value shows the engine's again.
    pub(crate) fn forget_knobs(&mut self) {
        self.settings = None;
        if let Some(last) = &mut self.last {
            last.knobs.clear();
        }
    }

    /// The view of `native`, or `None` when it is what was handed over last.
    pub(crate) fn view(&mut self, native: &Native) -> Option<AutomationView> {
        let status = native.status();
        let mut view = self.view_of(&status);
        if !matches!(
            view.run,
            RunState::Running | RunState::HeldByControls | RunState::HeldAway
        ) {
            view.waiting = native.waiting();
            view.meta_waits = native.meta_waits();
        }
        view.combat = combat_page(native);
        let mut metas = metas_view(&native.meta_view());
        metas.edit = Some(self.meta_edit.view(native, self.meta_shown).clone());
        view.metas = Some(metas);
        view.recharge = Some(recharge_view(native));
        let (profiles, chosen) = native.buff_profiles();
        view.buffs = Some(BuffsView { profiles, chosen });
        let serial = native.settings_serial();
        let fresh = self
            .settings
            .as_ref()
            .is_some_and(|(s, at, ..)| *s == serial && at.elapsed() < PROFILES_FRESH);
        if !fresh {
            self.settings = Some((
                serial,
                std::time::Instant::now(),
                loot_view(native),
                native.knobs().into_iter().collect(),
            ));
            self.named = (
                named_row(native, NamedFile::Profile),
                named_row(native, NamedFile::Layout),
            );
        }
        view.scribe = scribe_view(native);
        view.pet = Some(pet_remote_view(native));
        view.crafting = Some(crafting_view(native));
        view.trade_shop = Some(trade_shop_view(native));
        view.sort = native.sort_screen();
        view.sort_settings = Some(native.sort_settings().into());
        view.auto_sort = native.auto_sort_on();
        view.sort_moving = native.sort_moving();
        view.timed = native.timed_rows().map(|list| {
            list.into_iter()
                .map(|r| pyreal_horizon::ui::panels::automation::TimedRow {
                    command: r.command,
                    seconds: r.seconds,
                    first_after: r.first_after,
                    enabled: r.enabled,
                    macro_only: r.macro_only,
                    next: r.next,
                })
                .collect()
        });
        view.gear = Some(native.gear_view().map(gear_view).unwrap_or_default());
        view.dirty_fighting = native.dirty_fighting_view();
        view.camp = Some(camp_view(native));
        view.cast_warning = native.cast_warning_view();
        view.profiles.clone_from(&self.named.0);
        view.layouts.clone_from(&self.named.1);
        if let Some((_, _, loot, knobs)) = &self.settings {
            view.loot = Some(loot.clone());
            view.knobs.clone_from(knobs);
        }
        if self.last.as_ref() == Some(&view) {
            return None;
        }
        self.last = Some(view.clone());
        Some(view)
    }

    /// The view's share of `status`.
    pub(crate) fn view_of(&mut self, status: &Status) -> AutomationView {
        let mut view = AutomationView::default();
        let mut on = BTreeSet::new();
        for f in &status.features {
            if f.on {
                on.insert(f.feature);
            }
            let r = &f.report;
            view.features.insert(
                f.feature,
                FeatureView {
                    on: f.on,
                    doing: r.doing.clone(),
                    problem: r.problem.clone(),
                    supplies: r.supplies.clone(),
                    notes: r.notes.clone(),
                    holder: f.lease.as_ref().map(holder_line),
                    held: f.lease.as_ref().is_some_and(|l| l.runs),
                },
            );
        }
        // A stop with nothing left on is kept until a feature is switched on: the world's rules
        // turning off the last feature, or Stop All, Panic or the watchdog.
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
        view.turn = status.turn.as_ref().map(|id| {
            let doing = status.activity(id).and_then(|a| a.report.doing.clone());
            (id.clone(), doing)
        });
        view.run_line = match &self.stopped {
            Some(why) if on_empty(status) => why.clone(),
            _ => status.line.clone(),
        };
        // An activity a plugin runs counts as running, and Stop All ends it.
        let plugin_runs = status
            .features
            .iter()
            .any(|f| f.lease.as_ref().is_some_and(|l| l.runs));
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
    use pyreal_horizon::ui::panels::automation::{
        AutomationRequest, NamedAct, NamedKind, RechargeAsk, RunState,
    };
    use pyreal_plugin_api::BotFeature;
    use pyreal_plugin_host::automation::{Ask, Native};

    use super::{ask_of, AutomationSurface, NamedDo, NamedFile, ToEngine};

    /// Every row of the RynthSuite Settings window bound to an engine setting names one the engine
    /// has, words it as the engine takes it, and is held by the same gate. A number at either end
    /// of the row's range is kept as it was written.
    /// Each `/ra` word the automation leaves to a window is one the interface answers.
    #[test]
    fn the_interface_answers_every_word_sent_to_a_window() {
        for word in pyreal_plugin_host::botwords::WINDOW_WORDS {
            let line = format!("/ra {word}");
            assert!(
                pyreal_horizon::ui::panels::ra_windows::read(&line).is_some(),
                "{line}"
            );
        }
        for line in ["/ra dfheight show", "/ra buffitems show"] {
            assert!(
                pyreal_horizon::ui::panels::ra_windows::read(line).is_some(),
                "{line}"
            );
        }
    }

    #[test]
    fn the_settings_windows_engine_rows_are_the_engines_settings() {
        use pyreal_horizon::ui::panels::rynth_settings::{
            gate_of, ports, setting_rows, Bind, Code, Kind, Val,
        };
        use pyreal_plugin_host::automation::knobs::knob_of;

        let settings = native().0.knob_settings();
        let mut wrong = Vec::new();
        let mut rows = 0;
        // Each row's setting.
        let binds = ports::PORTS.iter().filter_map(|port| match port.bind {
            Bind::Engine(key, code) => Some((port, key, code, port.range)),
            _ => None,
        });
        for (port, key, code, range) in binds {
            rows += 1;
            let Some(knob) = knob_of(key) else {
                wrong.push(format!("{key} is no setting of the engine's"));
                continue;
            };
            assert_eq!(gate_of(key), knob.group.gate(), "{key}");
            let (_, row) = setting_rows()
                .find(|(_, r)| r.id == port.id)
                .expect("a row");
            let ends = range.map(|(lo, hi, _)| (lo, hi)).or(match row.kind {
                Kind::Int { min, max, .. } => Some((f64::from(min), f64::from(max))),
                Kind::Float { min, max, .. } => Some((f64::from(min), f64::from(max))),
                _ => None,
            });
            let words: Vec<String> = match code {
                Code::Flag => vec!["yes".into(), "no".into()],
                Code::Words(words) => words
                    .iter()
                    .filter(|w| !w.is_empty())
                    .map(|w| (*w).to_owned())
                    .collect(),
                // The trace levels are categories with a level each, as RynthAi writes them.
                Code::Text if key == "diag.trace" => vec!["Combat=1,Doors=2".into()],
                Code::Text => vec!["Lugian Orb".into()],
                Code::Num | Code::Seconds | Code::Yards => {
                    let (lo, hi) = ends.expect("a number row");
                    [lo, hi]
                        .iter()
                        .filter_map(|n| code.write(&Val::Num(*n)))
                        .collect()
                }
            };
            for word in words {
                let mut s = settings.clone();
                // Bolts are the shape cast when none is on, so another is on here.
                if key == "shape.bolt" {
                    let arc = knob_of("shape.arc").expect("a setting");
                    arc.write(&mut s, "yes").expect("taken");
                }
                match knob.write(&mut s, &word) {
                    Err(why) => wrong.push(format!("{key} {word}: {why}")),
                    Ok(()) => {
                        let held = knob.read(&s);
                        if held != word {
                            wrong.push(format!("{key}: {word} is held as {held}"));
                        }
                    }
                }
            }
        }
        assert!(rows > 80, "{rows}");
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// Every command a RynthSuite Settings row, its note or its gap names is one Pyreal answers:
    /// a bot word the automation reads (one a meta's lines answer counts), or the game's own.
    #[test]
    fn find_a_features_commands_and_opens_are_words_pyreal_answers() {
        use pyreal_horizon::ui::panels::find_feature::catalog::CATALOG;
        use pyreal_plugin_host::botwords::{read, BOT_VERBS, RUNNERS};
        let answered = |verb: &str, words: &[String]| {
            let first = words.first().map(String::as_str).unwrap_or_default();
            RUNNERS.contains(&(verb, first))
                || read(verb, words).map_or_else(
                    |e| {
                        !e.starts_with("The client's automation doesn't answer")
                            && !e.contains("is not available here")
                    },
                    |_| true,
                )
        };
        // A command's verb and up to three words after it, a choice's first and a slot filled.
        let parts = |text: &str| -> (String, Vec<String>) {
            let mut w = text.split_whitespace().take(4).map(|w| {
                let w = w
                    .trim_start_matches('[')
                    .split('|')
                    .next()
                    .unwrap_or_default();
                let w = w.trim_end_matches(|c: char| ".,;:)]".contains(c));
                if w.starts_with('<') { "1" } else { w }.to_owned()
            });
            (w.next().unwrap_or_default(), w.collect())
        };
        let mut checked = 0;
        let mut wrong = Vec::new();
        for e in CATALOG.iter() {
            for c in e.command.split(" | ") {
                let Some(rest) = c.trim().strip_prefix('/') else {
                    continue;
                };
                // "/ub <command>" stands for the family, not one word.
                if rest.contains("<command>") {
                    continue;
                }
                let (verb, words) = parts(rest);
                if BOT_VERBS.contains(&verb.as_str()) {
                    checked += 1;
                    if !answered(&verb, &words) {
                        wrong.push(format!("{}: {c}", e.id));
                    }
                }
            }
            if let Some(w) = e.open.strip_prefix("ra:") {
                let words: Vec<String> = w.split_whitespace().map(str::to_owned).collect();
                checked += 1;
                if !answered("ra", &words) {
                    wrong.push(format!("{}: open {}", e.id, e.open));
                }
            }
        }
        assert!(checked > 50, "{checked}");
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn the_settings_windows_tooltips_name_only_commands_pyreal_answers() {
        use pyreal_horizon::ui::panels::rynth_settings::{ports, tabs};
        use pyreal_plugin_host::botwords::{read, BOT_VERBS, RUNNERS};

        /// The game's own commands a tooltip may name.
        const GAME: [&str; 2] = ["tell", "fellowship"];
        let mut texts: Vec<&str> = tabs()
            .iter()
            .flat_map(|t| t.rows.iter().flat_map(|r| [r.label, r.tip]))
            .collect();
        texts.extend(ports::PORTS.iter().map(|p| p.note));
        texts.extend(ports::GAPS.iter().map(|g| g.missing));
        let mut named = 0;
        let mut wrong = Vec::new();
        for text in texts {
            for (at, _) in text.match_indices('/') {
                let before = text[..at].chars().next_back();
                let after = &text[at + 1..];
                if before.is_some_and(|c| !matches!(c, ' ' | '(' | '\n'))
                    || !after.starts_with(|c: char| c.is_ascii_lowercase())
                {
                    continue;
                }
                // The verb and up to three words after it, a choice's first and a slot filled.
                let mut words = after.split_whitespace().take(4).map(|w| {
                    let w = w
                        .trim_start_matches('[')
                        .split('|')
                        .next()
                        .unwrap_or_default();
                    let w = w.trim_end_matches(|c: char| ".,;:)]".contains(c));
                    if w.starts_with('<') { "1" } else { w }.to_owned()
                });
                let verb = words.next().unwrap_or_default();
                // Part of a web address, as /chat/completions.
                if verb.contains('/') {
                    continue;
                }
                let words: Vec<String> = words.collect();
                let first = words.first().map(String::as_str).unwrap_or_default();
                named += 1;
                // A word answered with its usage counts; one the automation doesn't know doesn't.
                let answered = if BOT_VERBS.contains(&verb.as_str()) {
                    RUNNERS.contains(&(verb.as_str(), first))
                        || read(&verb, &words).map_or_else(
                            |e| {
                                !e.starts_with("The client's automation doesn't answer")
                                    && !e.contains("is not available here")
                            },
                            |_| true,
                        )
                } else {
                    GAME.contains(&verb.as_str())
                };
                if !answered {
                    wrong.push(format!("/{verb} {}", words.join(" ")));
                }
            }
        }
        assert!(named > 20, "{named}");
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// The Navigation window's Start and the card's End Navigation reach the engine as their own
    /// asks; Stop is Hunting a route turned off.
    #[test]
    fn start_and_end_navigation_go_to_the_engine() {
        assert_eq!(ask_of(AutomationRequest::NavStart), ToEngine::NavStart);
        assert_eq!(
            ask_of(AutomationRequest::CloseCastWarning),
            ToEngine::CloseCastWarning
        );
        let auto = pyreal_automation::rynth_sort::ScreenAsk::Auto(true);
        assert_eq!(
            ask_of(AutomationRequest::Sort(auto.clone())),
            ToEngine::Sort(auto)
        );
        assert_eq!(
            ask_of(AutomationRequest::EndNavigation),
            ToEngine::Ask(Ask::EndNavigation)
        );
        assert_eq!(
            ask_of(AutomationRequest::Switch {
                feature: BotFeature::CombatRoute,
                on: false
            }),
            ToEngine::Ask(Ask::Switch(BotFeature::CombatRoute, false))
        );
    }

    /// A row's request goes to the engine by name, and the window is told the engine's settings,
    /// again after a change it asked for even where the engine holds what it held.
    #[test]
    fn a_named_setting_goes_to_the_engine_and_comes_back() {
        assert!(matches!(
            ask_of(AutomationRequest::Knob("combat.tries", "7".into())),
            ToEngine::Knob("combat.tries", v) if v == "7"
        ));
        let (mut n, _) = native();
        let mut surface = AutomationSurface::default();
        let view = surface.view(&n).expect("the first view");
        assert_eq!(
            view.knobs.get("combat.tries").map(String::as_str),
            Some("3")
        );
        n.set_knob("combat.tries", "7").expect("set");
        let view = surface.view(&n).expect("a changed view");
        assert_eq!(
            view.knobs.get("combat.tries").map(String::as_str),
            Some("7")
        );
        assert!(surface.view(&n).is_none(), "nothing changed");
        surface.forget_knobs();
        let view = surface.view(&n).expect("told again");
        assert_eq!(
            view.knobs.get("combat.tries").map(String::as_str),
            Some("7")
        );
    }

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

    /// The Meta window's data is written out again only when the meta open for editing changed,
    /// and its folders are read and its clocks taken only while the window is open.
    #[test]
    fn the_meta_window_s_data_follows_the_folder_and_the_clock_only_while_it_is_open() {
        use pyreal_plugin_host::automation::meta_cmds::MetaCmd;
        use pyreal_plugin_host::automation::metas::MetaAsk;
        let dir = std::env::temp_dir().join(format!("pyreal-shell-meta-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        let hunt = "STATE: {Default} ~~ {\n\tIF:\tAlways\n\t\tDO:\tChat {/say hi}\n~~ }\n";
        std::fs::write(dir.join("Hunt.af"), hunt).expect("a meta");
        let (mut n, clock) = native();
        n.metas.dir = Some(dir.clone());
        n.metas.routes = Some(dir.clone());
        n.meta_ask(MetaAsk::Choose("Hunt.af".into()))
            .expect("chosen");
        let mut surface = AutomationSurface::default();
        let edit = |s: &mut AutomationSurface, n: &Native| {
            let v = s.view(n).or_else(|| s.last.clone()).expect("a view");
            v.metas
                .and_then(|m| m.edit)
                .expect("the Meta window's data")
        };
        let shown = |v: &pyreal_horizon::ui::panels::automation::MetaEditView| {
            v.files.iter().map(|f| f.1.clone()).collect::<Vec<_>>()
        };
        let first = edit(&mut surface, &n);
        assert_eq!(shown(&first), ["-- None --", "[af]  Hunt"]);
        assert!(first.source_text.contains("Chat {/say hi}"));

        // Shut: a file put in the folder and the clock going on hand nothing over.
        std::fs::write(dir.join("Farm.af"), hunt).expect("a meta");
        std::thread::sleep(super::PROFILES_FRESH + Duration::from_millis(100));
        clock.advance(Duration::from_secs(5));
        assert!(surface.view(&n).is_none(), "nothing is handed over");
        // Rules changed behind the host's back show that the source is not written out again.
        n.metas.edit.rules[0].action_data = "/say changed".into();
        assert_eq!(edit(&mut surface, &n), first);

        // Open: the folder is read at once, and the source is still the one written out.
        surface.set_meta_shown(true);
        let open = edit(&mut surface, &n);
        assert_eq!(shown(&open), ["-- None --", "[af]  Farm", "[af]  Hunt"]);
        assert_eq!(open.source_text, first.source_text);
        // Only the clock moving is the view the window has.
        clock.advance(Duration::from_millis(16));
        assert!(
            surface.view(&n).is_none(),
            "the clock alone hands nothing over"
        );

        // The player's edit counts a result, and the rules and source are written out again.
        n.meta_ask(MetaAsk::Cmd(MetaCmd::SetRuleEnabled(0, false)))
            .expect("edited");
        let edited = edit(&mut surface, &n);
        assert!(!edited.rules[0].enabled);
        assert!(edited.source_text.contains("/say changed"));
        assert_ne!(edited.source_text, first.source_text);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_loot_settings_go_to_the_host_and_come_back_from_the_characters_file() {
        use pyreal_horizon::ui::panels::automation::LootAsk;
        use pyreal_plugin_host::automation::LootChange;
        let pairs = [
            (
                LootAsk::Profile(Some("Loot.utl".into())),
                LootChange::Profile(Some("Loot.utl".into())),
            ),
            (LootAsk::Profile(None), LootChange::Profile(None)),
            (LootAsk::CombineBags(false), LootChange::CombineBags(false)),
        ];
        for (a, c) in pairs {
            assert_eq!(ask_of(AutomationRequest::Loot(a)), ToEngine::Loot(c));
        }
        let (mut n, _) = native();
        let mut surface = AutomationSurface::default();
        let first = surface.view(&n).expect("a view");
        let loot = first.loot.expect("Auto-Loot's settings");
        assert_eq!((loot.profile, loot.combine_bags), (None, true));
        let heal = first.recharge.expect("Auto-Heal's settings");
        assert!(heal.lines.contains(&("health_below", 60)), "{heal:?}");
        assert_eq!(first.buffs.expect("the buff profiles").chosen, "Standard");
        n.set_loot(LootChange::CombineBags(false)).expect("taken");
        let next = surface.view(&n).expect("changed, so handed over");
        assert!(!next.loot.expect("loot").combine_bags);
        assert!(
            surface.view(&n).is_none(),
            "the same view is not handed over twice"
        );
        n.set_heal("health_below", "80").expect("taken");
        let heal = surface
            .view(&n)
            .and_then(|v| v.recharge)
            .expect("changed, so handed over");
        assert!(heal.lines.contains(&("health_below", 80)), "{heal:?}");
    }

    /// A Loaded files row's file menu reaches the engine's named files, Open folder its folder.
    #[test]
    fn the_file_menus_reach_the_named_files() {
        let named = |k, a| AutomationRequest::Named(k, a);
        assert_eq!(
            ask_of(named(NamedKind::Profile, NamedAct::Choose("Tank".into()))),
            ToEngine::Named(NamedFile::Profile, NamedDo::Choose("Tank".into()))
        );
        assert_eq!(
            ask_of(named(
                NamedKind::Layout,
                NamedAct::SaveAs {
                    name: "Wide".into(),
                    replace: true
                }
            )),
            ToEngine::Named(
                NamedFile::Layout,
                NamedDo::SaveAs {
                    name: "Wide".into(),
                    replace: true
                }
            )
        );
        assert_eq!(
            ask_of(named(NamedKind::Nav, NamedAct::Rename("Loop".into()))),
            ToEngine::Named(NamedFile::Nav, NamedDo::Rename("Loop".into()))
        );
        assert_eq!(
            ask_of(named(NamedKind::Loot, NamedAct::Delete)),
            ToEngine::Named(NamedFile::Loot, NamedDo::Delete)
        );
        assert_eq!(
            ask_of(named(NamedKind::Buffs, NamedAct::Reload)),
            ToEngine::Named(NamedFile::Buffs, NamedDo::Reload)
        );
        assert_eq!(
            ask_of(named(NamedKind::Meta, NamedAct::OpenFolder)),
            ToEngine::NamedFolder(NamedFile::Meta)
        );
        assert_eq!(
            ask_of(named(NamedKind::Loot, NamedAct::OpenFolder)),
            ToEngine::NamedFolder(NamedFile::Loot)
        );
        assert_eq!(
            ask_of(named(NamedKind::Profile, NamedAct::New("Solo".into()))),
            ToEngine::Named(NamedFile::Profile, NamedDo::New("Solo".into()))
        );
        assert_eq!(
            ask_of(named(NamedKind::Profile, NamedAct::Save)),
            ToEngine::Named(NamedFile::Profile, NamedDo::Save)
        );
        let text = Ok("{}".to_owned());
        assert_eq!(
            ask_of(named(
                NamedKind::Profile,
                NamedAct::Import {
                    file: "Mira.json".into(),
                    text: text.clone()
                }
            )),
            ToEngine::ImportProfile("Mira.json".into(), text)
        );
    }

    #[test]
    fn the_recharge_and_buff_requests_reach_their_settings() {
        let heal = |key, value: &str| ToEngine::Heal(key, value.to_owned());
        for (a, c) in [
            (RechargeAsk::Line("restam_to", 80), heal("restam_to", "80")),
            (
                RechargeAsk::FailsafeRecall(true),
                heal("failsafe_recall", "yes"),
            ),
            (RechargeAsk::Hold("all", true), heal("hold_recharge", "all")),
            (
                RechargeAsk::Hold("mana", false),
                heal("resume_recharge", "mana"),
            ),
        ] {
            assert_eq!(ask_of(AutomationRequest::Recharge(a)), c);
        }
        for (on, how) in [(true, "force"), (false, "cancel")] {
            assert_eq!(
                ask_of(AutomationRequest::Rebuff(on)),
                ToEngine::Setting(BotFeature::SelfBuff, "rebuff", how.to_owned())
            );
        }
        assert_eq!(
            ask_of(AutomationRequest::BuffProfile("Mine".into())),
            ToEngine::BuffProfile("Mine".into())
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
        n.engine.pause(&mut n.world);
        let v = s.view(&n).expect("paused");
        assert_eq!(v.run, RunState::Paused);
        n.engine.stop_all(&mut n.world);
        clock.advance(Duration::from_secs(1));
        let v = s.view(&n).expect("stopped");
        assert_eq!(v.run, RunState::Stopped, "the stop stays to say why");
        assert_eq!(v.run_line, "Stopped by you.");
        clock.advance(Duration::from_secs(60));
        assert_eq!(s.view_of(&n.status()).run, RunState::Stopped);
        n.engine
            .set_feature(&mut n.world, BotFeature::SelfBuff, true)
            .expect("allowed");
        assert_eq!(s.view_of(&n.status()).run, RunState::Running);
        // Switched off by the player: Auto-Heal, which came with it, keeps the bot running...
        n.engine
            .set_feature(&mut n.world, BotFeature::SelfBuff, false)
            .expect("off");
        assert_eq!(s.view_of(&n.status()).run, RunState::Running);
        // ...until it goes off too: nothing to read.
        n.engine
            .set_feature(&mut n.world, BotFeature::Vitals, false)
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
            [Debuff::Vulnerability],
            "the window's list is the whole of them"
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
    }

    #[test]
    fn the_monsters_window_and_the_engine_put_debuffs_in_one_order() {
        use pyreal_automation::combat::Debuff;
        use pyreal_horizon::ui::panels::monster_rules::model::{DEBUFFS, VOID_DEBUFFS};
        let window = DEBUFFS.iter().chain(&VOID_DEBUFFS).map(|d| d.0);
        assert!(window.eq(Debuff::CAST_ORDER.map(Debuff::key)));
    }

    #[test]
    fn the_monsters_window_decides_a_monster_s_rule_as_the_engine_does() {
        use pyreal_automation::{MonsterRule, MonsterRules, OffHand, Style, WeaponChoice};
        use pyreal_horizon::ui::panels::monster_rules::model;
        let rule = |name: &str, part: bool| MonsterRule {
            name: name.into(),
            part,
            ..MonsterRule::default()
        };
        let rules = MonsterRules::new(vec![
            rule("Olthoi", true),
            MonsterRule {
                priority: 250,
                weapon: WeaponChoice::Named("Fire Axe".into()),
                ..rule("Olthoi Soldier", false)
            },
            rule("Soldier", true),
            MonsterRule {
                weapon: WeaponChoice::Auto,
                off_hand: Some(OffHand::Shield),
                style: Style::War,
                ..rule("", false)
            },
        ]);
        let views: Vec<_> = rules.rules.iter().map(super::rule_view).collect();
        for name in [
            "Olthoi Soldier",
            "olthoi worker",
            "Banderling Soldier",
            "Mosswart",
        ] {
            let at = model::deciding(&views, name).expect("a rule");
            assert_eq!(views[at].name, rules.rule_for(name).name, "{name}");
            let engine = super::rule_view(&rules.fought_by(name));
            let window = model::fought(&views, name);
            assert_eq!(
                (window.weapon, window.off_hand, window.style),
                (engine.weapon, engine.off_hand, engine.style),
                "{name}"
            );
        }
        // A rule for a part of a name and a priority past 9 come back from the window whole.
        for r in &rules.rules {
            assert_eq!(super::rule_of(&super::rule_view(r), None), *r);
        }
    }

    #[test]
    fn the_monsters_window_is_told_the_fight_s_settings_and_the_monsters_it_asks_about() {
        let (n, _) = native();
        let facts = super::monster_facts(&n, &["Drudge Skulker".to_owned()]);
        assert_eq!(facts.fight.weapon, None);
        assert_eq!(
            (
                facts.fight.off_hand.as_str(),
                facts.fight.height.as_str(),
                facts.fight.power.as_str()
            ),
            ("Auto", "Medium", "auto")
        );
        assert_eq!(facts.monsters.len(), 1);
        assert_eq!(facts.monsters[0].name, "Drudge Skulker");
        assert_eq!(facts.monsters[0].health, None, "none met");
    }

    #[test]
    fn how_a_rule_fights_survives_the_window_and_a_change_made_there_sticks() {
        use pyreal_automation::{MonsterRule, OffHand, PowerMode, Shape, Style};
        use pyreal_plugin_api::combat::{DamageType, Height};
        let was = MonsterRule {
            name: "Drudge Skulker".into(),
            style: Style::War,
            height: Some(Height::Low),
            power: Some(85),
            second_vulnerability: Some(DamageType::Cold),
            off_hand: Some(OffHand::Shield),
            shapes: vec![Shape::Bolt, Shape::Wall],
            ..MonsterRule::default()
        };
        let v = super::rule_view(&was);
        assert_eq!(v.power, "85");
        assert_eq!(super::rule_of(&v, Some(&was)), was, "nothing changed");
        assert_eq!(super::rule_of(&v, None), was, "and as a new rule");
        // A mode shows in place of the percent kept beside it, and both stay until changed.
        let reckless = MonsterRule {
            power_mode: PowerMode::Reckless,
            ..was.clone()
        };
        let mut v = super::rule_view(&reckless);
        assert_eq!(v.power, "reckless");
        assert_eq!(super::rule_of(&v, Some(&reckless)), reckless);
        v.power = "60".into();
        v.style = String::new();
        v.height = None;
        v.second_vulnerability = None;
        v.off_hand = None;
        v.shapes = vec!["ring".into()];
        let back = super::rule_of(&v, Some(&reckless));
        assert_eq!((back.power_mode, back.power), (PowerMode::Set, Some(60)));
        assert_eq!(
            (
                back.style,
                back.height,
                back.second_vulnerability,
                back.off_hand
            ),
            (Style::Auto, None, None, None)
        );
        assert_eq!(back.shapes, vec![Shape::Ring]);
    }

    #[test]
    fn a_rules_kite_pet_expression_own_debuffs_and_off_hand_item_survive_the_window() {
        use pyreal_automation::{MonsterRule, OffHand};
        use pyreal_plugin_api::combat::DamageType;
        let was = MonsterRule {
            name: "Drudge".into(),
            part: true,
            expression: "maxhp > 100".into(),
            kite: Some(true),
            pet_damage: Some(DamageType::Lightning),
            custom_debuffs: vec!["Clumsiness Other".into()],
            off_hand_item: Some("Kite Shield".into()),
            ..MonsterRule::default()
        };
        let v = super::rule_view(&was);
        assert_eq!(
            (
                v.expression.as_str(),
                v.kite,
                v.pet_damage.as_deref(),
                v.off_hand_item.as_deref()
            ),
            (
                "maxhp > 100",
                Some(true),
                Some("lightning"),
                Some("Kite Shield")
            )
        );
        assert_eq!(super::rule_of(&v, Some(&was)), was);
        assert_eq!(super::rule_of(&v, None), was);
        let mut v = v;
        v.kite = Some(false);
        v.pet_damage = None;
        v.expression = "  ".into();
        v.custom_debuffs.clear();
        v.off_hand_item = None;
        v.off_hand = Some("shield".into());
        let back = super::rule_of(&v, Some(&was));
        assert_eq!(
            (
                back.kite,
                back.pet_damage,
                back.expression.as_str(),
                back.off_hand_item,
                back.off_hand
            ),
            (Some(false), None, "", None, Some(OffHand::Shield))
        );
        assert!(back.custom_debuffs.is_empty());
    }

    #[test]
    fn summons_and_the_pull_set_in_the_monsters_window_reach_the_engine_and_are_kept() {
        use pyreal_horizon::ui::panels::automation::PetsAsk;
        use pyreal_plugin_host::automation::files::layout::Files;
        let root = std::env::temp_dir().join(format!("pyreal-shell-pets-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let auto = root.join("automation");
        std::fs::create_dir_all(&auto).expect("the automation folder");
        let clock = Arc::new(FakeClock::new(WallTime {
            unix_ms: 1_796_040_000_000,
            utc_offset_secs: 0,
        }));
        let open = || {
            let dyn_clock: Arc<dyn Clock> = clock.clone();
            let files = Files::new(&auto, "Thistledown", "Alba");
            Native::with(dyn_clock, Log::in_memory(), "Alba", Some(files))
        };
        let mut n = open();
        let plain = super::pets_view(&n);
        assert!(!plain.summon && plain.refill && plain.kite_tag_first);
        assert_eq!((plain.range, plain.monsters, plain.kite_metres), (5, 1, 20));
        for a in [
            PetsAsk::Summon(true),
            PetsAsk::Range(8),
            PetsAsk::Monsters(3),
            PetsAsk::Refill(false),
            PetsAsk::Element(Some("cold".into())),
            PetsAsk::KiteMetres(14),
            PetsAsk::KiteTagFirst(false),
        ] {
            n.set_pets_and_kite(&super::pets_change(a));
        }
        let check = |n: &Native| {
            let v = super::pets_view(n);
            assert!(v.summon && !v.refill && !v.kite_tag_first);
            assert_eq!((v.range, v.monsters, v.kite_metres), (8, 3, 14));
            assert_eq!(v.element.as_deref(), Some("cold"));
        };
        check(&n);
        drop(n);
        // The next login reads them from the character's settings.
        check(&open());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_items_windows_asks_reach_the_engine_and_come_back_as_its_view() {
        use pyreal_horizon::ui::panels::automation::AutomationRequest;
        use pyreal_horizon::ui::panels::item_rules::ItemsAsk;
        let (mut n, _) = native();
        let before = super::item_lists_view(&n);
        assert!(before.loaded && before.weapons.is_empty() && before.carried.is_empty());
        for a in [
            ItemsAsk::Weapons(vec!["Frost Bow".into(), "Kite Shield".into()]),
            ItemsAsk::NoBuff("Kite Shield".into(), true),
            ItemsAsk::Consumables(vec![
                ("Frost K'nath Essence (50)".into(), "pet".into()),
                ("Mana Potion".into(), "mana".into()),
            ]),
            ItemsAsk::Recharge(true),
            ItemsAsk::RechargeBelow(30),
        ] {
            let ToEngine::Items(c) = ask_of(AutomationRequest::Items(a)) else {
                panic!("an item list change");
            };
            n.set_item_lists(c).expect("taken");
        }
        let v = super::item_lists_view(&n);
        assert_eq!(v.weapons, ["Frost Bow", "Kite Shield"]);
        assert_eq!(v.no_buff, ["Kite Shield"]);
        assert_eq!(
            v.consumables,
            [
                ("Mana Potion".to_owned(), "mana".to_owned()),
                ("Frost K'nath Essence (50)".to_owned(), "pet".to_owned())
            ],
            "the essences follow the rest"
        );
        assert!(v.recharge);
        assert_eq!(v.recharge_below, 30);
        // The window shows a change the same way before the client's word comes back.
        let mut shown = before;
        pyreal_horizon::ui::panels::item_rules::apply(
            &mut shown,
            &ItemsAsk::Consumables(vec![
                ("Frost K'nath Essence (50)".into(), "pet".into()),
                ("Mana Potion".into(), "mana".into()),
            ]),
        );
        assert_eq!(shown.consumables, v.consumables);
    }

    #[test]
    fn the_pets_sections_asks_reach_the_engines_settings() {
        use pyreal_horizon::ui::panels::automation::AutomationRequest;
        use pyreal_horizon::ui::panels::item_rules::{ItemsAsk, PetCareView, PetKind};
        let (mut n, _) = native();
        let send = |n: &mut Native, a: ItemsAsk| {
            let ToEngine::Items(c) = ask_of(AutomationRequest::Items(a)) else {
                panic!("an item list change");
            };
            n.set_item_lists(c).expect("taken");
        };
        for a in [
            ItemsAsk::PetPick("Fire Banshee Essence".into(), PetKind::Combat, true),
            ItemsAsk::PetPick("Frost K'nath Essence".into(), PetKind::Combat, true),
            ItemsAsk::PetMove("Frost K'nath Essence".into(), true),
            ItemsAsk::PetKind("Plush Wasp Essence".into(), Some(PetKind::Cosmetic)),
            ItemsAsk::PetPick("Plush Wasp Essence".into(), PetKind::Cosmetic, true),
            ItemsAsk::PetCare(PetCareView {
                heal: true,
                heal_below: 60,
                cosmetic_out: true,
                cosmetic_again: 3,
                ..PetCareView::default()
            }),
        ] {
            send(&mut n, a);
        }
        let s = n.combat.settings();
        assert_eq!(s.pets, ["Frost K'nath Essence", "Fire Banshee Essence"]);
        let c = &s.pet_care;
        assert!(c.heal && c.cosmetic_out);
        assert_eq!(c.heal_below, 60);
        assert_eq!(c.cosmetic_again, 5, "RynthAi's least");
        assert_eq!(
            c.cosmetic_pet, "Plush Wasp Essence",
            "the settings keep the picks"
        );
        assert_eq!(
            c.role_set("Plush Wasp Essence"),
            Some(pyreal_automation::PetRole::Cosmetic)
        );
        // A combat essence moved to another type leaves the summon list.
        send(
            &mut n,
            ItemsAsk::PetKind("Fire Banshee Essence".into(), Some(PetKind::Healing)),
        );
        assert_eq!(n.combat.settings().pets, ["Frost K'nath Essence"]);
        // With no field read yet, the Mini Remote has no pet and the Items window no section.
        let p = super::pet_remote_view(&n);
        assert!(p.out.is_none() && p.line.is_none());
        assert!(super::item_lists_view(&n).pets.is_none());
    }

    #[test]
    fn the_ranges_set_in_the_window_reach_the_engine_are_read_back_and_kept() {
        use pyreal_plugin_host::automation::files::layout::Files;
        use pyreal_plugin_host::automation::RangeChange;
        let root = std::env::temp_dir().join(format!("pyreal-shell-reach-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let auto = root.join("automation");
        std::fs::create_dir_all(&auto).expect("the automation folder");
        let clock = Arc::new(FakeClock::new(WallTime {
            unix_ms: 1_796_040_000_000,
            utc_offset_secs: 0,
        }));
        let open = || {
            let dyn_clock: Arc<dyn Clock> = clock.clone();
            let files = Files::new(&auto, "Thistledown", "Alba");
            Native::with(dyn_clock, Log::in_memory(), "Alba", Some(files))
        };
        let mut n = open();
        let as_set = super::combat_page(&n).reach.expect("a character");
        assert_eq!(
            (as_set.monster, as_set.ring, as_set.blast, as_set.nav_tenths),
            (50, 5, 0, 15)
        );
        n.set_combat_range(RangeChange::Monster(150.0));
        n.set_combat_range(RangeChange::Ring(9.0));
        n.set_combat_range(RangeChange::Blast(14.0));
        n.set_nav_reach(1.5);
        let check = |n: &Native| {
            let r = super::combat_page(n).reach.expect("a character");
            assert_eq!((r.monster, r.ring, r.blast, r.nav_tenths), (150, 9, 14, 15));
            let s = n.combat.settings();
            assert!((s.range - 150.0).abs() < f32::EPSILON);
            assert!((s.ring_range - 9.0).abs() < f32::EPSILON);
            assert!((n.where_to_hunt.settings().arrive - 1.5).abs() < f32::EPSILON);
        };
        check(&n);
        drop(n);
        // The next login reads them from the character's settings.
        check(&open());
        let kept = Files::new(&auto, "Thistledown", "Alba")
            .load()
            .feature_text("follow.toml");
        assert!(kept.contains("range = 1.5"), "{kept}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The route and loot profile dropdowns follow their folders: a file put in or taken out is
    /// in the window's lists within a second, with no relog.
    #[test]
    fn the_route_and_loot_profile_lists_follow_their_folders_with_no_relog() {
        use pyreal_plugin_host::automation::files::layout::Files;
        let root = std::env::temp_dir().join(format!("pyreal-shell-lists-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let auto = root.join("automation");
        let files = Files::new(&auto, "Thistledown", "Alba");
        let (nav, loot) = (files.routes_dir(), files.loot_dir());
        std::fs::create_dir_all(&nav).expect("the Nav folder");
        std::fs::create_dir_all(&loot).expect("the Loot folder");
        std::fs::write(nav.join("Square.nav"), "uTank2 NAV 1.2\n1\n0\n").expect("a route");
        std::fs::write(loot.join("Mage.utl"), "").expect("a loot profile");
        let clock: Arc<dyn Clock> = Arc::new(FakeClock::new(WallTime {
            unix_ms: 1_796_040_000_000,
            utc_offset_secs: 0,
        }));
        let n = Native::with(clock, Log::in_memory(), "Alba", Some(files));
        let mut surface = AutomationSurface::default();
        let lists = |s: &mut AutomationSurface| {
            let v = s.view(&n).expect("a changed view");
            (
                v.combat.hunt.routes,
                v.loot.expect("the loot view").profiles,
            )
        };
        assert_eq!(
            lists(&mut surface),
            (vec!["Square.nav".to_owned()], vec!["Mage.utl".to_owned()])
        );
        std::fs::write(nav.join("Hives.nav"), "uTank2 NAV 1.2\n1\n0\n").expect("a route");
        std::fs::write(loot.join("Archer.utl"), "").expect("a loot profile");
        std::thread::sleep(super::PROFILES_FRESH + Duration::from_millis(100));
        assert_eq!(
            lists(&mut surface),
            (
                vec!["Hives.nav".to_owned(), "Square.nav".to_owned()],
                vec!["Archer.utl".to_owned(), "Mage.utl".to_owned()]
            )
        );
        std::fs::remove_file(nav.join("Square.nav")).expect("taken out");
        std::fs::remove_file(loot.join("Mage.utl")).expect("taken out");
        std::thread::sleep(super::PROFILES_FRESH + Duration::from_millis(100));
        assert_eq!(
            lists(&mut surface),
            (vec!["Hives.nav".to_owned()], vec!["Archer.utl".to_owned()])
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_outdoor_hunts_rows_say_the_distances_a_character_starts_with() {
        use pyreal_horizon::ui::panels::rynth_settings::setting_rows;
        let w = pyreal_plugin_host::automation::hunt::WhereToHunt::default();
        for (id, metres) in [("hunt-range-yd", w.range), ("hunt-radius-yd", w.radius)] {
            let id = format!("navigation/outdoor-hunt/{id}");
            let (_, row) = setting_rows().find(|(_, r)| r.id == id).expect(&id);
            let says = format!("The default is {metres} m.");
            assert!(row.tip.contains(&says), "{id}: {}", row.tip);
        }
    }

    /// Rows whose text once promised more than the engine does, each with the engine's test.
    #[test]
    fn the_rows_say_the_conditions_the_engine_has() {
        use pyreal_horizon::ui::panels::rynth_settings::setting_rows;
        for (id, says) in [
            // stamina_to_mana_takes_stamina_only_over_its_floor
            (
                "recharge/in-combat-target-within-monster-range/get-mana-at",
                "must exceed both Re-stam At",
            ),
            // a_monster_nearly_dead_is_finished_with_the_weapon_in_hand
            (
                "combat/weapon-swaps/no-swap-under-target-health",
                "another of the same type",
            ),
            // the_target_lock_keeps_the_monster_over_a_higher_priority_unless_one_is_on_you
            ("combat/targeting/target-lock", "With Closest targeting"),
            // a_monster_nothing_hurts_is_left_and_stays_left_while_it_hits
            ("combat/targeting/blacklist-timeout-sec", "deal no damage"),
            // a_kit_waiting_under_its_least_chance_is_said_once_not_each_tick
            (
                "recharge/kits-potions/kit-min-success",
                "may still be used as a last resort",
            ),
            // the_kits_potions_and_food_named_are_used_first_where_the_pack_holds_them
            (
                "recharge/kits-potions/use-potions",
                "Potions listed in Items take priority",
            ),
            // ammunition_must_stay_low_and_another_launcher_starts_over
            (
                "general/safety-stops/stop-macro-when-low-on-ammunition",
                "the stop applies only after restocking",
            ),
        ] {
            let (_, row) = setting_rows().find(|(_, r)| r.id == id).expect(id);
            assert!(row.tip.contains(says), "{id}: {}", row.tip);
        }
        // a_pack_the_looter_fills_stops_the_run_where_it_is_set_to
        let left = format!(
            "only {} pack slots remain free",
            pyreal_automation::inventory::LOOT_RESERVE
        );
        for id in [
            "general/safety-stops/stop-macro-when-pack-full",
            "looting/top/stop-looting-when-pack-full",
        ] {
            let (_, row) = setting_rows().find(|(_, r)| r.id == id).expect(id);
            assert!(row.tip.contains(&left), "{id}: {}", row.tip);
        }
        let (_, ring) = setting_rows()
            .find(|(_, r)| r.id == "ranges/standard-ranges-yards/ring-range")
            .expect("Ring Range");
        assert!(!ring.tip.contains("the target is in range"), "{}", ring.tip);
    }

    /// The Staying Safe section reads the client's settings and its choices come back to them,
    /// the engine's limits following; a run's report reaches the window as its sentences.
    #[test]
    fn where_to_hunt_reads_the_nav_folder_and_its_choices_reach_the_engine_and_back() {
        use pyreal_plugin_host::automation::files::layout::Files;
        use pyreal_plugin_host::automation::hunt::WhereToHunt;
        let root = std::env::temp_dir().join(format!("pyreal-shell-hunt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let auto = root.join("automation");
        std::fs::create_dir_all(auto.join("Thistledown/Nav")).expect("the Nav folder");
        let square = "uTank2 NAV 1.2\n1\n4\n0\n33.7\n42.1\n0\n0\n0\n33.7\n42.2\n0\n0\n0\n33.5\n42.2\n0\n0\n0\n33.5\n42.1\n0\n0\n";
        std::fs::write(auto.join("Thistledown/Nav/Square.nav"), square).expect("a route");
        std::fs::write(auto.join("Thistledown/Nav/Broken.nav"), "not a route").expect("a file");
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
        assert!(!v.has_route);
        assert_eq!(v.route_line, "Choose the route Hunting a route follows.");
        assert_eq!(v.radius, 60);
        assert!(v.progress.is_empty());
        n.set_where_to_hunt(WhereToHunt {
            route: Some("Square.nav".into()),
            radius: 80,
            ..WhereToHunt::default()
        });
        let v = super::hunt_view(&n);
        assert_eq!(v.route, Some(1));
        assert!(v.has_route);
        assert_eq!(v.route_line, "Square: 4 points, circular.");
        assert_eq!(v.radius, 80);
        assert_eq!(n.hunt.settings().revisit, Duration::from_secs(600));
        assert!((n.hunt.area().radius - 80.0).abs() < f32::EPSILON);
        // A file that is not a route says why.
        n.set_where_to_hunt(WhereToHunt {
            route: Some("Broken.nav".into()),
            ..n.where_to_hunt.clone()
        });
        let v = super::hunt_view(&n);
        assert_eq!(v.route, Some(0));
        assert!(v.route_line.starts_with("Broken.nav: "), "{}", v.route_line);
        assert!(!v.has_route);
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
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_choice_after_a_death_goes_both_ways_and_the_report_reaches_the_window_as_sentences() {
        use pyreal_horizon::ui::panels::automation::SafeChoice;
        use pyreal_plugin_host::automation::away::{AfterDeath, StaySafe};
        let (mut n, _) = native();
        let page = super::combat_page(&n);
        assert_eq!(
            page.safe.choice.after_death, 1,
            "the corpse is left at first"
        );
        let was = n.away_host.stay_safe;
        let choice = SafeChoice { after_death: 2 };
        let s = super::stay_safe_of(choice, &was);
        assert_eq!(
            s,
            StaySafe {
                after_death: AfterDeath::Stop,
                ..was
            }
        );
        n.set_stay_safe(s);
        assert_eq!(super::combat_page(&n).safe.choice, choice);
        let limits = &n.engine.watchdog().limits;
        assert!(limits.on_death, "Stop after a death");
        assert!(!n.away.settings().corpse);
        // Stop taken off again takes leaving the game with it, which its row shows as off.
        n.set_knob("safe.leave_on_death", "exit").expect("taken");
        n.set_stay_safe(super::stay_safe_of(
            SafeChoice { after_death: 0 },
            &n.away_host.stay_safe,
        ));
        assert!(!n.away_host.stay_safe.close_game);
        assert_eq!(n.engine.watchdog().limits.log_out_after, None);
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
