//! The automation engine: the run controller that picks one activity a tick, the watchdog that
//! can stop it, and the log, over a world and a clock it is given.
//!
//! **Depends on** `pyreal-plugin-api` (the policy gate and the pace limits plugins keep to).
//! **Used by** `pyreal-plugin-host`, which runs it each frame over the game session and hands its
//! [`Status`] to the RynthAi windows, and the client shell (`pyreal-client-shell`), whose
//! Low-Power Mode follows that status; and the Horizon interface (`pyreal-horizon`), whose
//! RynthSort window draws [`rynth_sort::Screen`].
//!
//! **Must never** depend on the client, the renderer or the plugin host (`cargo xtask seams`,
//! `seam: automation deps`): it is driven by a [`World`] and a [`Clock`] it is given, so every
//! decision can be tested with a scripted world and a fake clock.
//!
//! [`Automation`] is the controller: [`Activity`] values offer what they want with a
//! [`Priority`], it picks one a tick, gates it ([`pyreal_plugin_api::gate`]), keeps one
//! [`Action`] in flight and rate limits each [`ActionKind`]. The [`watchdog`] checks it every
//! second, the [`log`] keeps every decision, refusal and stop, and [`Status`] is what the window
//! shows. [`StatusOutbox`] says when a Dereth Network world is told the [`ServerStatus`].
//! [`AutoBuff`] and [`AutoHeal`] are features: they read the [`Character`] the world
//! observes and send [`Command`]s. [`RynthLoot`] and [`AutoSell`] read its [`Inventory`].
//! [`follow`] follows a leader and helps it, [`combat`] fights by the player's monster rules
//! over the fights' typed events and picks its damage by the [`weakness`] tables, and a plugin can take an activity or switch
//! features through the control [`Lease`]. Every bot that casts counts its components by how
//! fast each burns ([`components`]). [`away`] keeps Auto-Combat
//! hunting while the player is away and recovers from deaths, [`hunt`] takes it along a route,
//! round an area or through a dungeon's rooms, and [`report`] reads the While
//! You Were Away report back from the log. [`shop`](mod@shop) is the buyer's side of another
//! player's shop. [`auto_vendor`] trades with a vendor as it opens, by a loot profile of its
//! own, and [`rynth_sort`] sorts items into side packs; the host runs both beside the controller.

#![forbid(unsafe_code)]

pub mod action;
pub mod active_gear;
pub mod activity;
pub mod amount;
pub mod anim_stuck;
pub mod auto_vendor;
pub mod away;
pub mod buff;
pub mod character;
pub mod clock;
pub mod combat;
pub mod command;
pub mod components;
pub mod controller;
pub mod fight;
pub mod follow;
pub mod hazard;
pub mod heal;
pub mod hunt;
pub mod inventory;
pub mod kits;
pub mod levels;
pub mod log;
pub mod loot;
pub mod report;
pub mod rewear;
pub mod rynth_loot;
pub mod rynth_sort;
#[cfg(any(test, feature = "test-support"))]
pub mod sample;
#[cfg(any(test, feature = "test-support"))]
pub mod sample_away;
#[cfg(any(test, feature = "test-support"))]
pub mod sample_combat;
#[cfg(any(test, feature = "test-support"))]
pub mod sample_hunt;
#[cfg(any(test, feature = "test-support"))]
pub mod sample_loot;
#[cfg(any(test, feature = "test-support"))]
pub mod sample_sort;
pub mod scribe;
pub mod script_spells;
pub mod sell;
pub mod server_status;
pub mod shop;
pub mod status;
pub mod stuck_cast;
pub mod tinker;
pub mod watchdog;
pub mod weakness;
pub mod weapon_lost;
pub mod world;

#[cfg(test)]
mod tests;

pub use action::{Action, ActionId, ActionKind, Body, RateLimits};
pub use activity::{
    Activity, ActivityState, After, Answer, BuffRun, Fight, IdleActivity, Priority, Report,
    Routine, Signal, Step, Toggle, View, Want, FIGHT_RANGE, GAVE_WAY, LET_GO, PLAYER_TOOK_OVER,
    TRAVELLING,
};
pub use auto_vendor::{AutoVendor, VendorSettings};
pub use away::{keep_hunting, AwayHandle, AwaySettings, Recovering};
pub use buff::{
    AutoBuff, BuffNeed, BuffSettings, BuffedItem, KeptCast, KeptCasts, Profile, Recharge,
};
pub use character::{
    buff_name, same_buff, Aim, Appraised, Arms, Catalogue, Character, Effect, Family, FamilyKey,
    Item, ItemSpell, ManaSource, School, Skill, Spell, Spellbook, Stance,
};
pub use clock::{Budget, Clock, FakeClock, SystemClock, WallTime};
pub use combat::{
    auto_combat, pick_damage, Ammo, Arm, CombatHandle, CombatSettings, CombatSpell, Debuff, Field,
    Fixture, FixtureKind, Matching, Monster, MonsterRule, MonsterRules, NoTable, OffHand, Pattern,
    PetDevice, Ranking, Shape, Shield, SightRules, SpellKind, Style, Unlist, Unlisted, Weaknesses,
    Weapon, WeaponChoice, SUMMONING, TOP_PRIORITY,
};
pub use combat::{
    is_essence_name, is_pet_name, PetCare, PetEntry, PetKind, PetLine, PetOut, PetPick, PetPress,
    PetRole, PetSigns, PetsNow, PET_MONSTERS, PET_RANGE,
};
pub use combat::{power, Power, PowerMode};
pub use command::{Command, Leg, Steering};
pub use controller::{
    player_yield, Automation, EndedItself, Hold, InputKind, Lease, LeaseNews, MetaKept, MetaSwitch,
    PlayerInput, Settings, AUTOMATIONS_OFF, NAVIGATION,
};
pub use follow::{follow_and_assist, FollowSettings, Mate, MateBuff, Party, Vitals};
pub use heal::{
    spell_for_other, AutoHeal, HealSettings, KitRules, Method, Restorative, RestorativeKind, Vital,
    VitalEffect, VitalLines, VitalSpell,
};
pub use hunt::{
    hunting, Area, Coverage, HuntHandle, HuntPick, HuntSettings, Progress, Resume, RoomSpot, Rooms,
    Route, RouteKind, Waypoint, UNNAMED_PORTAL,
};
pub use inventory::{
    Bag, Container, GroundObject, Inventory, ItemExtra, Judgement, KeepMatch, KeptBy, Mark,
    NeverSell, Pack, Room, Shop, Source, Thing, Vendor, Verdict, Ware,
};
pub use levels::SpellLevels;
pub use log::{CrashRecord, LineKind, Log, LogFile, LogLine};
pub use loot::Combine;
pub use report::AwayReport;
pub use rewear::Rewear;
pub use rynth_loot::{
    is_mana_stone, ChestPickup, ChestSeen, ChestShown, LootFrom, PickupStep, RynthLoot,
    RynthSettings, SalvageSeen, SalvageShown, Tally as SalvageTally, KEYS as RYNTH_KEYS,
};
pub use sell::{AutoSell, SellSettings};
pub use server_status::{ServerStatus, StatusOutbox};
pub use status::{ActivityStatus, FeatureStatus, GateKind, Held, Phase, Status};
pub use stuck_cast::OpenCast;
pub use watchdog::{Escalation, HardStop, Limits, Watchdog};
pub use weakness::{Learned, LearnedRow, Origin, Shares, Table, Tally, Weakness};
pub use weapon_lost::WeaponLost;
pub use world::{Journey, Observation, Place, World};
