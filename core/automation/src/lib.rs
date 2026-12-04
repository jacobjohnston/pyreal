//! The automation engine: the run controller that picks one activity a tick, the watchdog that
//! can stop it, and the log, over a world and a clock it is given.
//!
//! **Depends on** `pyreal-plugin-api` (the policy gate and the pace limits plugins keep to) and
//! `serde_json` (the Claude API's requests and responses, built and read in [`ai`]).
//! **Used by** `pyreal-plugin-host`, which runs it each frame over the game session and hands its
//! [`Status`] to the Automation window, and the client shell (`pyreal-client-shell`), whose
//! Low-Power Mode follows that status.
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
//! observes and send [`Command`]s. [`AutoLoot`] and [`AutoSell`] read its [`Inventory`].
//! [`follow`] follows a leader and helps it, [`combat`] fights by the player's monster rules
//! over the fights' typed events and picks its damage by the [`weakness`] tables, and a plugin can take an activity or switch
//! features through the control [`Lease`]. Every bot that casts counts its components by how
//! fast each burns ([`components`]). [`buff_others`](mod@buff_others) buffs other players who ask by tell,
//! and answers the lines its keywords can't place with Claude through the [`ai`] bridge. [`away`] keeps Auto-Combat
//! hunting while the player is away and recovers from deaths, [`hunt`] takes it along a route,
//! round an area or through a dungeon's rooms, and [`report`] reads the While
//! You Were Away report back from the log. [`shop`](mod@shop) sells the owner's marked items by
//! tell and trade, checking both sides of every trade.

#![forbid(unsafe_code)]

pub mod action;
pub mod activity;
pub mod ai;
pub mod away;
pub mod buff;
pub mod buff_others;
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
pub mod log;
pub mod loot;
pub mod report;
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
pub mod sell;
pub mod server_status;
pub mod shop;
pub mod status;
pub mod watchdog;
pub mod weakness;
pub mod world;

#[cfg(test)]
mod tests;

pub use action::{Action, ActionId, ActionKind, Body, RateLimits};
pub use activity::{
    Activity, ActivityState, After, Answer, Fight, IdleActivity, Page, Priority, Report, Signal,
    Step, Toggle, View, Want, FIGHT_RANGE, GAVE_WAY, LET_GO, PLAYER_TOOK_OVER,
};
pub use away::{keep_hunting, AwayHandle, AwaySettings, Recovering};
pub use buff::{AutoBuff, BuffSettings, BuffedItem, Profile, Recharge};
pub use buff_others::{buff_others, BuffOthersSettings, Desk, People, Person, Post, Tell};
pub use character::{
    Aim, Appraised, Catalogue, Character, Effect, Family, FamilyKey, Item, ItemSpell, ManaSource,
    School, Skill, Spell, Spellbook, Stance,
};
pub use clock::{Budget, Clock, FakeClock, SystemClock, WallTime};
pub use combat::{
    auto_combat, pick_damage, Ammo, Arm, CombatHandle, CombatSettings, CombatSpell, Debuff, Field,
    Fixture, FixtureKind, Monster, MonsterRule, MonsterRules, NoTable, OffHand, Ranking, Shape,
    Shield, SpellKind, Style, Unlist, Unlisted, Weaknesses, Weapon, WeaponChoice,
};
pub use command::Command;
pub use controller::{
    player_yield, Automation, Hold, InputKind, Keeper, Lease, LeaseNews, MetaSwitch, PlayerInput,
    Settings, AUTOMATIONS_OFF,
};
pub use follow::{follow_and_assist, FollowSettings, Mate, MateBuff, Party, Vitals};
pub use heal::{
    spell_for_other, AutoHeal, HealSettings, KitRules, Method, Restorative, RestorativeKind, Vital,
    VitalEffect, VitalSpell,
};
pub use hunt::{
    hunting, Area, Coverage, HuntHandle, HuntPick, HuntSettings, Progress, Resume, RoomSpot, Rooms,
    Route, RouteKind, Waypoint,
};
pub use inventory::{
    Bag, Container, Inventory, Judgement, KeepMatch, KeptBy, Mark, NeverSell, Pack, Room, Shop,
    Source, Thing, Vendor, Verdict, Ware,
};
pub use log::{CrashRecord, LineKind, Log, LogFile, LogLine};
pub use loot::{AutoLoot, Combine, LootSettings};
pub use report::AwayReport;
pub use sell::{AutoSell, Restock, SellSettings};
pub use server_status::{ServerStatus, StatusOutbox};
pub use shop::{shop, shop_with, ShopDesk, ShopSettings};
pub use status::{ActivityStatus, FeatureStatus, GateKind, Held, Phase, Status};
pub use watchdog::{Escalation, HardStop, Limits, Watchdog};
pub use weakness::{Learned, LearnedRow, Origin, Shares, Table, Tally, Weakness};
pub use world::{Journey, Observation, Place, World};
