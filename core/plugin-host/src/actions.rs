//! The action queue: what plugins ask the game to do, sent one request at a time and settled when
//! the client sees how it ended.
//!
//! A plugin's action becomes the requests the retail interface makes for the same gesture
//! ([`UiRequest`]), so it passes the same checks and sends the same messages. The queue holds every
//! plugin's actions in the order they were asked for and sends the next only when nothing of
//! theirs is outstanding and the client itself is not busy with an item (the interface's own rule:
//! one item request at a time). A plugin's appraisal is the exception: the server answers one while
//! the character is busy, so it goes past whatever waits or is outstanding (RynthSuite's keep their
//! turn). Each action has a completion signal, read from the frame (an
//! appraisal delivered, an item where it was sent, a use acknowledged, a vendor's answer), and a
//! timeout; its promise is settled with the one that comes first.

use std::collections::{BTreeMap, VecDeque};

use pyreal_client_contract::chat::interface::ChatMessage;
use pyreal_client_contract::feedback::{FeedbackKind, RequestTag};
use pyreal_client_contract::panels::salvage::SalvageAction;
use pyreal_client_contract::view::{DropTarget, InventoryIntent, PlayerOption};
use pyreal_client_contract::UiRequest;
use pyreal_client_runtime::frame_hook::{HookFrame, Outcome};
use pyreal_plugin_api::{AutoDomain, CallError, Value};
use pyreal_primitives::ObjectId;
use pyreal_rules::slots::loc;

/// How long a gesture's activation lasts, in seconds of the frame clock.
pub const ACTIVATION_SECS: f64 = 30.0;
/// The most appraisals one plugin may ask for in one second.
pub const APPRAISALS_PER_SECOND: usize = 5;
/// The longest an action waits in the queue before it fails as `busy`, in seconds.
pub const QUEUE_WAIT_SECS: f64 = 30.0;
/// How long after it is queued an attack waits for a launcher's stance to settle, in
/// seconds; and RynthSuite's own, which waits out a bow drawn and an arrow put to it.
const MISSILE_READY_SECS: f64 = 0.5;
const OWN_MISSILE_READY_SECS: f64 = 2.5;
/// After the server's result, the salvaged items have this long to leave the packs. What is left
/// then was not taken.
const SALVAGE_SETTLE_SECS: f64 = 0.5;
/// The most single items one `vendor.buy` may ask for: a purchase counts its slots in a signed
/// byte for the packs and one for the items.
const ORDER_SINGLES: u32 = 254;
/// The most actions one plugin may have queued.
pub const MAX_QUEUED: usize = 256;

/// What an action does, with what its completion signal compares against.
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Select(ObjectId),
    /// Nothing selected.
    ClearSelection,
    /// The open corpse or chest closed.
    CloseContainer(ObjectId),
    Use(ObjectId),
    /// What a shortcut slot holds used, as `Use`.
    UseShortcut(ObjectId),
    UseOn {
        item: ObjectId,
        target: ObjectId,
    },
    Appraise(ObjectId),
    /// Several appraisals asked for at once, done as they are sent.
    AppraiseAll,
    /// What the character's `items` make used on one another, asked of the server.
    Recipes(Vec<ObjectId>),
    /// The answer to the craft question `context` about the plugin's own combine.
    Confirm {
        context: u32,
        yes: bool,
    },
    /// The answer to question `context` put to the character (`social.question`).
    Answer {
        context: u32,
        yes: bool,
    },
    Move {
        item: ObjectId,
        container: ObjectId,
    },
    Split {
        item: ObjectId,
        container: ObjectId,
    },
    Merge {
        item: ObjectId,
        target: ObjectId,
    },
    Drop(ObjectId),
    Give {
        item: ObjectId,
        target: ObjectId,
    },
    Wield(ObjectId),
    /// A plugin's second weapon, for the off hand alone.
    WieldOffHand(ObjectId),
    Inscribe(ObjectId),
    Salvage(Vec<ObjectId>),
    /// The salvaging tool used, which opens the salvage panel.
    OpenSalvage(ObjectId),
    VendorBuy,
    VendorSell,
    VendorClose,
    /// A plugin's order at this shop, in carts of its own ([`plan_order`]).
    OrderBuy(ObjectId),
    OrderSell(ObjectId),
    /// This shop closed (`None`: none was open) while its carts are empty.
    OrderClose(Option<ObjectId>),
    FillComponents,
    TradeOpen(ObjectId),
    TradeAdd(ObjectId),
    TradeAccept,
    TradeDecline,
    TradeReset,
    TradeClose,
    FellowshipCreate,
    FellowshipQuit,
    FellowshipRecruit(ObjectId),
    FellowshipDismiss(ObjectId),
    FellowshipLeader(ObjectId),
    FellowshipOpenness,
    FriendAdd(String),
    FriendRemove(ObjectId),
    RaiseSkill(u32),
    TrainSkill(u32),
    RaiseAttribute(u32),
    RaiseVital(u32),
    SetOption(PlayerOption, bool),
    /// A shortcut slot (from 0) made to hold this object, or emptied.
    SetShortcut(usize, Option<ObjectId>),
    Cast(u32),
    /// Into combat (`true`) or back to peace.
    CombatMode(bool),
    Attack(ObjectId),
    /// The attack under way cancelled.
    CancelAttack,
    /// A contract the character holds given up.
    AbandonContract(u32),
}

impl Kind {
    /// The action's name, as the plugin called it.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Select(_) => "act.select",
            Self::ClearSelection => "act.clear_selection",
            Self::CloseContainer(_) => "act.close_container",
            Self::Use(_) => "act.use",
            Self::UseShortcut(_) => "character.use_shortcut",
            Self::UseOn { .. } => "act.use_on",
            Self::Appraise(_) | Self::AppraiseAll => "act.appraise",
            Self::Recipes(_) => "craft.recipes",
            Self::Confirm { .. } => "act.confirm",
            Self::Answer { .. } => "social.answer",
            Self::Move { .. } => "items.move",
            Self::Split { .. } => "items.split",
            Self::Merge { .. } => "items.merge",
            Self::Drop(_) => "items.drop",
            Self::Give { .. } => "items.give",
            Self::Wield(_) | Self::WieldOffHand(_) => "items.wield",
            Self::Inscribe(_) => "items.inscribe",
            Self::Salvage(_) => "items.salvage",
            Self::OpenSalvage(_) => "items.open_salvage",
            Self::VendorBuy | Self::OrderBuy(_) => "vendor.buy",
            Self::VendorSell | Self::OrderSell(_) => "vendor.sell",
            Self::VendorClose | Self::OrderClose(_) => "vendor.close",
            Self::FillComponents => "vendor.fill_components",
            Self::TradeOpen(_) => "trade.open",
            Self::TradeAdd(_) => "trade.add",
            Self::TradeAccept => "trade.accept",
            Self::TradeDecline => "trade.decline",
            Self::TradeReset => "trade.reset",
            Self::TradeClose => "trade.close",
            Self::FellowshipCreate => "social.fellowship_create",
            Self::FellowshipQuit => "social.fellowship_quit",
            Self::FellowshipRecruit(_) => "social.fellowship_recruit",
            Self::FellowshipDismiss(_) => "social.fellowship_dismiss",
            Self::FellowshipLeader(_) => "social.fellowship_leader",
            Self::FellowshipOpenness => "social.fellowship_openness",
            Self::FriendAdd(_) => "social.friend_add",
            Self::FriendRemove(_) => "social.friend_remove",
            Self::RaiseSkill(_) => "character.raise_skill",
            Self::TrainSkill(_) => "character.train_skill",
            Self::RaiseAttribute(_) => "character.raise_attribute",
            Self::RaiseVital(_) => "character.raise_vital",
            Self::SetOption(..) => "character.set_option",
            Self::SetShortcut(..) => "character.set_shortcut",
            Self::Cast(_) => "magic.cast",
            Self::CombatMode(_) => "combat.set_mode",
            Self::Attack(_) => "combat.attack",
            Self::CancelAttack => "combat.cancel_attack",
            Self::AbandonContract(_) => "quests.abandon",
        }
    }

    /// Whether it waits while the player has the controls, as automation's own do: a cast, an
    /// attack or a stance change.
    #[must_use]
    pub const fn yields_to_player(&self) -> bool {
        matches!(self, Self::Cast(_) | Self::Attack(_) | Self::CombatMode(_))
    }

    /// Whether the client's item lock must be free before it is sent, and whether it takes the
    /// lock itself.
    fn uses_item_lock(&self) -> bool {
        matches!(
            self,
            Self::Move { .. }
                | Self::Split { .. }
                | Self::Merge { .. }
                | Self::Drop(_)
                | Self::Give { .. }
                | Self::Wield(_)
                | Self::WieldOffHand(_)
                | Self::VendorBuy
                | Self::VendorSell
                | Self::OrderBuy(_)
                | Self::OrderSell(_)
        )
    }

    /// The item it moves, for one that takes the client's item lock for an item.
    const fn item(&self) -> Option<ObjectId> {
        match self {
            Self::Move { item, .. }
            | Self::Split { item, .. }
            | Self::Merge { item, .. }
            | Self::Drop(item)
            | Self::Give { item, .. }
            | Self::Wield(item)
            | Self::WieldOffHand(item) => Some(*item),
            _ => None,
        }
    }

    /// Whether it waits for the client's use acknowledgement to be free (no use or cast
    /// outstanding).
    fn waits_for_use(&self) -> bool {
        matches!(
            self,
            Self::Use(_)
                | Self::UseShortcut(_)
                | Self::UseOn { .. }
                | Self::Cast(_)
                | Self::Salvage(_)
                | Self::CloseContainer(_)
        )
    }

    /// How long, in seconds after it is sent, before it fails as `timeout`.
    fn timeout(&self) -> f64 {
        use pyreal_plugin_api::pace::timeout as t;
        match self {
            Self::Select(_)
            | Self::ClearSelection
            | Self::Inscribe(_)
            | Self::FillComponents
            | Self::VendorClose
            | Self::OrderClose(_)
            | Self::SetOption(..)
            | Self::CancelAttack
            | Self::Confirm { .. }
            | Self::Answer { .. }
            | Self::AppraiseAll => t::QUICK,
            Self::Appraise(_) => t::APPRAISE,
            Self::CombatMode(_) => t::MODE,
            Self::Attack(_) => t::ATTACK,
            // Taking an item from the world waits while the character is busy, too.
            Self::Move { .. } => t::TAKE,
            // A use on a target waits on the server's walk to the target and on the motion.
            Self::UseOn { .. } => t::USE_ON,
            Self::TradeOpen(_) => t::TRADE_OPEN,
            _ => t::OTHER,
        }
    }
}

/// An action, planned: what it is, the requests that carry it out and its automation domain.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub kind: Kind,
    pub requests: Vec<UiRequest>,
    /// The automation domain an action with no gesture behind it needs; `None` for an action any
    /// plugin may take at any time (a selection, an appraisal).
    pub domain: Option<AutoDomain>,
    /// Actions no plugin may take without a gesture.
    pub gesture_only: bool,
}

fn bad(msg: impl Into<String>) -> CallError {
    CallError::BadArgs(msg.into())
}

fn id_of(v: &Value, what: &str) -> Result<ObjectId, CallError> {
    v.as_i64()
        .and_then(|i| u32::try_from(i).ok())
        .filter(|i| *i != 0)
        .map(ObjectId)
        .ok_or_else(|| bad(format!("{what} must be an object id")))
}

fn ids_of(v: &Value, what: &str) -> Result<Vec<ObjectId>, CallError> {
    let list = v
        .as_list()
        .ok_or_else(|| bad(format!("{what} must be a list of object ids")))?;
    list.iter().map(|e| id_of(e, what)).collect()
}

fn count_of(v: &Value, what: &str) -> Result<Option<u32>, CallError> {
    if v.is_nil() {
        return Ok(None);
    }
    v.as_i64()
        .and_then(|i| u32::try_from(i).ok())
        .filter(|i| *i > 0)
        .map(Some)
        .ok_or_else(|| bad(format!("{what} must be a whole number above 0")))
}

/// Whether `item` sits in the corpse or chest the player has open, rather than with the player.
fn in_external_container(frame: &HookFrame<'_>, item: ObjectId) -> bool {
    let w = frame.world;
    let Some(ground) = w.ground_object else {
        return false;
    };
    let mut at = w.weenie(item).and_then(|x| x.pwd.container_id);
    for _ in 0..4 {
        match at {
            Some(c) if c == ground => return true,
            Some(c) => at = w.weenie(c).and_then(|x| x.pwd.container_id),
            None => return false,
        }
    }
    false
}

/// The player's option named `name` (`view_combat_target`, `auto_repeat_attack`, …).
fn option_named(name: &str) -> Option<PlayerOption> {
    PlayerOption::ALL
        .into_iter()
        .find(|o| option_name(*o) == name)
}

/// A player option's name as plugins spell it: `view_combat_target`, `auto_repeat_attack`, ….
#[must_use]
pub fn option_name(o: PlayerOption) -> String {
    let debug = format!("{o:?}");
    let mut snake = String::new();
    for (i, c) in debug.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                snake.push('_');
            }
            snake.push(c.to_ascii_lowercase());
        } else {
            snake.push(c);
        }
    }
    snake
}

/// The spell table's flag of a spell that helps its target (a buff, a protection, a heal).
const SPELL_BENEFICIAL: u32 = 0x4;

/// The spell table's flag of a spell cast only on oneself.
const SPELL_SELF_TARGETED: u32 = 0x8;

/// Whether a spell of these flags helps and is cast on someone picked.
#[must_use]
pub const fn lands_on_another(flags: u32) -> bool {
    flags & SPELL_BENEFICIAL != 0 && flags & SPELL_SELF_TARGETED == 0
}

/// Whether `plugin` is part of RynthSuite: its automation, or the runner of its metas.
pub(crate) fn of_rynthsuite(plugin: &str) -> bool {
    plugin == crate::automation::NATIVE || plugin == crate::automation::metas::RUNNER
}

/// Whether `q` goes past the actions waiting and the one in flight: a plugin's appraisal, which the
/// server answers whatever the character is doing.
fn passes(q: &Queued) -> bool {
    matches!(q.plan.kind, Kind::Appraise(_)) && !of_rynthsuite(&q.plugin)
}

/// Plan the action `name` as `plugin` takes it: as [`plan`] does, but for a plugin outside
/// RynthSuite a vendor order takes [`plan_order`] and `items.wield` takes `offhand`.
///
/// # Errors
/// As [`plan`].
pub fn plan_for(
    plugin: &str,
    name: &str,
    args: &Value,
    frame: &HookFrame<'_>,
) -> Result<Plan, CallError> {
    if of_rynthsuite(plugin) {
        return plan(name, args, frame);
    }
    match name {
        "vendor.buy" | "vendor.sell" | "vendor.close" => plan_order(name, args, frame),
        "items.wield" => {
            let offhand = match args.get("offhand") {
                Value::Nil => false,
                v => v
                    .as_bool()
                    .ok_or_else(|| bad("items.wield's offhand must be true or false"))?,
            };
            let mut plan = plan(name, args, frame)?;
            if offhand {
                let Kind::Wield(item) = plan.kind else {
                    return Ok(plan);
                };
                may_wield_off_hand(item, frame)?;
                plan.kind = Kind::WieldOffHand(item);
                plan.requests = wield_off_hand(item).requests;
            }
            Ok(plan)
        }
        _ => plan(name, args, frame),
    }
}

/// Whether `item` may go in the off hand: a one-handed melee weapon, in an era with dual wield.
fn may_wield_off_hand(item: ObjectId, frame: &HookFrame<'_>) -> Result<(), CallError> {
    use pyreal_client_model::combat::combat_use::TWO_HANDED;
    use pyreal_rules::weenie::item_type;
    if !frame.world.era_features.dual_wield {
        return Err(bad("dual wield is unavailable in this era"));
    }
    let one_handed = frame.world.weenie(item).is_some_and(|w| {
        w.pwd.obj_type & item_type::MELEE_WEAPON != 0
            && w.pwd.combat_use != Some(TWO_HANDED)
            && w.pwd.valid_locations.unwrap_or(0) & (loc::MELEE_WEAPON | loc::TWO_HANDED)
                == loc::MELEE_WEAPON
    });
    if one_handed {
        Ok(())
    } else {
        Err(bad("dual wield requires a one-handed melee weapon"))
    }
}

/// Plan a plugin's `vendor.buy`, `vendor.sell` or `vendor.close`: an order for the shop open now,
/// put in empty carts and taken out of them again, bought or refused.
fn plan_order(name: &str, args: &Value, frame: &HookFrame<'_>) -> Result<Plan, CallError> {
    let shop = &frame.world.shop;
    let player_needed = || CallError::Failed(format!("{name} needs a character in the world"));
    frame.world.player.ok_or_else(player_needed)?;
    let order = |kind: Kind, requests: Vec<UiRequest>| Plan {
        kind,
        requests,
        domain: Some(AutoDomain::Vendor),
        gesture_only: false,
    };
    if name == "vendor.close" {
        return Ok(order(
            Kind::OrderClose(shop.vendor_id),
            vec![UiRequest::VendorClose],
        ));
    }
    let merchant = shop
        .vendor_id
        .ok_or_else(|| CallError::Failed(format!("{name}: no vendor is open")))?;
    let mut requests = Vec::new();
    if name == "vendor.sell" {
        for item in ids_of(args.get("ids"), "vendor.sell's ids")? {
            requests.push(UiRequest::VendorAddToSell { item });
        }
        if requests.is_empty() {
            return Err(bad("vendor.sell needs at least one item"));
        }
        requests.push(UiRequest::VendorSellAll);
        requests.push(UiRequest::VendorClearList {
            sell: true,
            item: None,
        });
        return Ok(order(Kind::OrderSell(merchant), requests));
    }
    let rows = args
        .get("items")
        .as_list()
        .ok_or_else(|| bad("vendor.buy takes a list of {id, count}"))?;
    let mut singles_left = ORDER_SINGLES;
    for r in rows {
        let item = id_of(r.get("id"), "vendor.buy's id")?;
        let n = count_of(r.get("count"), "vendor.buy's count")?.unwrap_or(1);
        if let Some(row) = shop.stock_item(item) {
            let max = i32::from(row.pwd.max_stack_size.unwrap_or(0));
            if max <= 1 {
                // The list takes one of an item that does not stack, whatever the count.
                singles_left = singles_left
                    .checked_sub(n)
                    .ok_or_else(|| bad("vendor.buy asks for more individual items than can fit"))?;
                for _ in 0..n {
                    requests.push(UiRequest::VendorAddToBuyList { item, split: 1 });
                }
                continue;
            }
            // As in `plan`: the count asked for is bought rather than one.
            let size = if row.amount == -1 {
                max
            } else {
                row.amount.min(max)
            };
            requests.push(UiRequest::VendorSetObjectStackSize { item, size });
        }
        requests.push(UiRequest::VendorAddToBuyList {
            item,
            split: i32::try_from(n).unwrap_or(i32::MAX),
        });
    }
    if requests.is_empty() {
        return Err(bad("vendor.buy needs at least one item"));
    }
    requests.push(UiRequest::VendorBuyAll);
    // A refused purchase keeps its rows for the player to change; this order's go.
    requests.push(UiRequest::VendorClearList {
        sell: false,
        item: None,
    });
    Ok(order(Kind::OrderBuy(merchant), requests))
}

/// Why a plugin's order can no longer be sent: its shop is not the one open, or something is in
/// the carts.
fn order_stopped(kind: &Kind, frame: &HookFrame<'_>) -> Option<&'static str> {
    let shop = &frame.world.shop;
    let open = shop.vendor_id;
    let changed = match kind {
        Kind::OrderBuy(id) | Kind::OrderSell(id) => open != Some(*id),
        Kind::OrderClose(id) => open.is_some() && open != *id,
        _ => return None,
    };
    if changed {
        return Some("vendor changed");
    }
    (!shop.buy_list.is_empty() || !shop.sell_list.is_empty() || shop.pending_sell_split.is_some())
        .then_some("vendor has a pending cart")
}

/// Why an item request is not made whose item is gone since it was asked for; `None` while another
/// request holds the item lock, and it may be on its way.
fn gone(q: &Queued, frame: &HookFrame<'_>) -> Option<&'static str> {
    let w = frame.world;
    let item = q.plan.kind.item().filter(|_| w.request_lock.is_idle())?;
    w.weenie(item).is_none().then_some(CLIENT_REFUSED)
}

/// Whether an attack waits for the launcher's stance to settle, which the client would drop it in:
/// `None` to send it now.
fn missile_wait(q: &Queued, frame: &HookFrame<'_>) -> Option<Result<(), &'static str>> {
    let Kind::Attack(target) = q.plan.kind else {
        return None;
    };
    let w = frame.world;
    if w.combat.combat_mode != pyreal_client_model::combat::CombatMode::Missile {
        return None;
    }
    let ready = frame.attack_ready?;
    if w.weenie(target).is_none() {
        return Some(Err(TARGET_GONE));
    }
    if ready {
        return None;
    }
    let wait = if of_rynthsuite(&q.plugin) {
        OWN_MISSILE_READY_SECS
    } else {
        MISSILE_READY_SECS
    };
    Some(if frame.local_time - q.queued_at < wait {
        Ok(())
    } else {
        Err(CLIENT_REFUSED)
    })
}

/// Plan the action `name` with `args`, against the frame's state.
///
/// # Errors
/// Unknown action, or arguments that do not make one.
#[allow(clippy::too_many_lines)]
pub fn plan(name: &str, args: &Value, frame: &HookFrame<'_>) -> Result<Plan, CallError> {
    let arg = |k: &str| args.get(k).clone();
    let player = frame
        .world
        .player
        .ok_or_else(|| CallError::Failed(format!("{name} needs a character in the world")))?;
    let view = frame.view;
    let one = |kind: Kind, r: UiRequest, domain: Option<AutoDomain>| Plan {
        kind,
        requests: vec![r],
        domain,
        gesture_only: false,
    };
    let loot_or_craft = |item: ObjectId| {
        if in_external_container(frame, item) {
            AutoDomain::Loot
        } else {
            AutoDomain::Craft
        }
    };
    // Taking up or putting away a weapon, a caster or ammunition is part of fighting (a macro
    // swaps them by the monster); anything else worn is the inventory's business.
    let combat_or_craft = |item: ObjectId| {
        use pyreal_rules::weenie::item_type;
        let t = frame.world.weenie(item).map_or(0, |w| w.pwd.obj_type);
        if t & (item_type::MELEE_WEAPON | item_type::MISSILE_WEAPON | item_type::CASTER) != 0 {
            AutoDomain::Combat
        } else {
            AutoDomain::Craft
        }
    };
    // A spell domain named as an action's purpose (`buff`, `heal` or `support`): the magic stance
    // and its caster serve the spells cast in it, so a world that allows those spells and forbids
    // fighting lets a plugin take up its caster and enter the stance for them.
    let spell_purpose = |what: &str| -> Result<Option<AutoDomain>, CallError> {
        match arg("purpose").as_str() {
            None => Ok(None),
            Some("buff") => Ok(Some(AutoDomain::Buff)),
            Some("heal") => Ok(Some(AutoDomain::Heal)),
            Some("support") => Ok(Some(AutoDomain::Support)),
            Some(p) => Err(bad(format!(
                "{what}'s purpose is \"buff\", \"heal\" or \"support\", not {p:?}"
            ))),
        }
    };
    let is_caster = |item: ObjectId| {
        frame
            .world
            .weenie(item)
            .is_some_and(|w| w.pwd.obj_type & pyreal_rules::weenie::item_type::CASTER != 0)
    };
    let is_weapon = |item: ObjectId| {
        use pyreal_rules::weenie::item_type;
        frame.world.weenie(item).is_some_and(|w| {
            w.pwd.obj_type
                & (item_type::MELEE_WEAPON | item_type::MISSILE_WEAPON | item_type::CASTER)
                != 0
        })
    };
    let stack_of = |item: ObjectId| {
        frame
            .world
            .weenie(item)
            .and_then(|w| w.pwd.stack_size)
            .map_or(1, u32::from)
    };
    Ok(match name {
        "act.select" => {
            let id = id_of(&arg("id"), "act.select's id")?;
            one(Kind::Select(id), UiRequest::Select(id), None)
        }
        // Nothing selected, as the Escape key leaves it.
        "act.clear_selection" => one(Kind::ClearSelection, UiRequest::Select(ObjectId(0)), None),
        // The open corpse or chest closed, as its window's close button closes it; one already
        // closed, or another, is not the one open.
        "act.close_container" => {
            let open = frame
                .world
                .ground_object
                .ok_or_else(|| CallError::Failed("no corpse or chest is open".into()))?;
            if !arg("id").is_nil() && id_of(&arg("id"), "act.close_container's id")? != open {
                return Err(CallError::Failed(
                    "that is not the corpse or chest that is open".into(),
                ));
            }
            one(
                Kind::CloseContainer(open),
                UiRequest::CloseExternalContainer(open),
                Some(AutoDomain::Loot),
            )
        }
        "act.appraise" => {
            let id = id_of(&arg("id"), "act.appraise's id")?;
            one(Kind::Appraise(id), UiRequest::Appraise(id), None)
        }
        "act.use" => {
            let id = id_of(&arg("id"), "act.use's id")?;
            let w = frame.world.weenie(id);
            let ty = w.map_or(0, |w| w.pwd.obj_type);
            let bits = w.map_or(0, |w| w.pwd.bitfield);
            let domain = if ty & pyreal_rules::weenie::item_type::CONTAINER != 0
                || bits & pyreal_rules::weenie::bitfield::CORPSE != 0
            {
                AutoDomain::Loot
            } else {
                AutoDomain::Nav
            };
            Plan {
                kind: Kind::Use(id),
                // Marked as the plugin's first, so a question that follows it is the plugin's.
                requests: vec![UiRequest::PluginUses(id), UiRequest::Use(id)],
                domain: Some(domain),
                gesture_only: false,
            }
        }
        "act.use_on" => {
            let item = id_of(&arg("item"), "act.use_on's item")?;
            let target = id_of(&arg("target"), "act.use_on's target")?;
            let w = frame.world.weenie(item);
            let healer =
                w.is_some_and(|w| w.pwd.bitfield & pyreal_rules::weenie::bitfield::HEALER != 0);
            // A wielded item is used where it is, as the interface for plugins uses an equipped
            // item: its own spell cast (a caster's), never the item put in the pack.
            let equipped = w.is_some_and(|w| w.pwd.wielder_id == Some(player));
            let purpose_heal = match arg("purpose").as_str() {
                None => false,
                Some("heal") => true,
                Some(p) => return Err(bad(format!("a use's purpose is \"heal\", not {p:?}"))),
            };
            // A wielded item's spell is a cast: on oneself or what one holds `buff`, on anyone
            // else `support` when it helps and `combat` when not, and asked for as a heal `heal`.
            let domain = if healer || (equipped && purpose_heal) {
                AutoDomain::Heal
            } else if equipped {
                let mine = target == player
                    || frame.world.weenie(target).is_some_and(|t| {
                        t.pwd.wielder_id == Some(player) || t.pwd.container_id == Some(player)
                    });
                let beneficial = w
                    .and_then(|w| w.pwd.spell_id)
                    .and_then(|s| view.spell(u32::from(s)))
                    .is_some_and(|s| s.bitfield & SPELL_BENEFICIAL != 0);
                if mine {
                    AutoDomain::Buff
                } else if beneficial {
                    AutoDomain::Support
                } else {
                    AutoDomain::Combat
                }
            } else {
                AutoDomain::Craft
            };
            one(
                Kind::UseOn { item, target },
                UiRequest::UseOn {
                    item,
                    target,
                    equipped,
                },
                Some(domain),
            )
        }
        "craft.recipes" => {
            let items = ids_of(&arg("items"), "craft.recipes' items")?;
            if items.is_empty() || items.len() > pyreal_protocol::admin::RecipeQuery::MOST {
                return Err(bad(format!(
                    "craft.recipes takes 1 to {} items",
                    pyreal_protocol::admin::RecipeQuery::MOST
                )));
            }
            let held = crate::observe::held_items(frame);
            if let Some(i) = items.iter().find(|i| !held.contains_key(&i.0)) {
                return Err(bad(format!("{:#x} is not the character's", i.0)));
            }
            Plan {
                kind: Kind::Recipes(items),
                // Built when it is sent, with its request number.
                requests: Vec::new(),
                domain: None,
                gesture_only: false,
            }
        }
        "act.confirm" => {
            let context = arg("question")
                .as_i64()
                .and_then(|i| u32::try_from(i).ok())
                .ok_or_else(|| bad("act.confirm's question must be a question's number"))?;
            let yes = arg("yes")
                .as_bool()
                .ok_or_else(|| bad("act.confirm's answer must be true or false"))?;
            // A question that followed the plugin's own give or use is part of that act, which
            // took its own domain; a craft question takes the craft domain.
            if frame
                .world
                .plugin_questions
                .questions
                .iter()
                .any(|q| q.context == context)
            {
                one(
                    Kind::Confirm { context, yes },
                    UiRequest::AnswerQuestion { context, yes },
                    None,
                )
            } else {
                one(
                    Kind::Confirm { context, yes },
                    UiRequest::AnswerCraft { context, yes },
                    Some(AutoDomain::Craft),
                )
            }
        }
        "social.answer" => {
            let context = arg("question")
                .as_i64()
                .and_then(|i| u32::try_from(i).ok())
                .ok_or_else(|| bad("social.answer's question must be a question's number"))?;
            let yes = arg("yes")
                .as_bool()
                .ok_or_else(|| bad("social.answer's answer must be true or false"))?;
            one(
                Kind::Answer { context, yes },
                UiRequest::AnswerPutQuestion { context, yes },
                Some(AutoDomain::Social),
            )
        }
        "items.move" => {
            let item = id_of(&arg("id"), "items.move's id")?;
            let container = match arg("container") {
                Value::Nil => player,
                v => id_of(&v, "items.move's container")?,
            };
            let place = count_of(&arg("slot"), "items.move's slot")?.map_or(0, |s| s - 1);
            one(
                Kind::Move { item, container },
                UiRequest::Inventory(InventoryIntent::PutInContainer {
                    item,
                    container,
                    place,
                }),
                Some(loot_or_craft(item)),
            )
        }
        "items.split" => {
            let item = id_of(&arg("id"), "items.split's id")?;
            let amount = count_of(&arg("count"), "items.split's count")?
                .ok_or_else(|| bad("items.split needs a count"))?;
            if amount >= stack_of(item) {
                return Err(bad("items.split's count must be less than the stack"));
            }
            let container = match arg("container") {
                Value::Nil => player,
                v => id_of(&v, "items.split's container")?,
            };
            one(
                Kind::Split { item, container },
                UiRequest::Inventory(InventoryIntent::SplitToContainer {
                    item,
                    container,
                    place: 0,
                    amount,
                }),
                Some(loot_or_craft(item)),
            )
        }
        "items.merge" => {
            let item = id_of(&arg("id"), "items.merge's id")?;
            let target = id_of(&arg("target"), "items.merge's target")?;
            let amount = count_of(&arg("count"), "items.merge's count")?.unwrap_or(stack_of(item));
            one(
                Kind::Merge { item, target },
                UiRequest::Inventory(InventoryIntent::Merge {
                    item,
                    target,
                    amount,
                }),
                Some(loot_or_craft(item)),
            )
        }
        "items.drop" => {
            let item = id_of(&arg("id"), "items.drop's id")?;
            one(
                Kind::Drop(item),
                UiRequest::Inventory(InventoryIntent::Drop { item }),
                Some(AutoDomain::Craft),
            )
        }
        "items.give" => {
            let item = id_of(&arg("id"), "items.give's id")?;
            let target = id_of(&arg("target"), "items.give's target")?;
            let amount = count_of(&arg("count"), "items.give's count")?.unwrap_or(stack_of(item));
            Plan {
                kind: Kind::Give { item, target },
                // Marked as the plugin's first, so a question that follows it is the plugin's.
                requests: vec![
                    UiRequest::PluginGives(target),
                    UiRequest::Inventory(InventoryIntent::Give {
                        item,
                        target,
                        amount,
                    }),
                ],
                domain: Some(AutoDomain::Trade),
                gesture_only: false,
            }
        }
        "items.wield" => {
            let item = id_of(&arg("id"), "items.wield's id")?;
            let domain = match spell_purpose("items.wield")? {
                Some(d) if is_caster(item) => d,
                Some(_) => return Err(bad("a wield's purpose is for a caster")),
                None => combat_or_craft(item),
            };
            one(
                Kind::Wield(item),
                UiRequest::Inventory(InventoryIntent::Wield {
                    item,
                    wear_armor: true,
                }),
                Some(domain),
            )
        }
        "items.unwield" => {
            let item = id_of(&arg("id"), "items.unwield's id")?;
            let domain = match spell_purpose("items.unwield")? {
                Some(d) if is_weapon(item) => d,
                Some(_) => return Err(bad("an unwield's purpose is for a weapon or a caster")),
                None => combat_or_craft(item),
            };
            one(
                Kind::Move {
                    item,
                    container: player,
                },
                UiRequest::Inventory(InventoryIntent::PutInContainer {
                    item,
                    container: player,
                    place: 0,
                }),
                Some(domain),
            )
        }
        "items.inscribe" => {
            let object = id_of(&arg("id"), "items.inscribe's id")?;
            let text = arg("text")
                .as_str()
                .ok_or_else(|| bad("items.inscribe's text must be a string"))?
                .to_owned();
            one(
                Kind::Inscribe(object),
                UiRequest::SetInscription { object, text },
                Some(AutoDomain::Craft),
            )
        }
        "items.open_salvage" => {
            let tool = match arg("tool") {
                Value::Nil => salvage_tool(frame).ok_or_else(|| {
                    CallError::Failed("items.open_salvage: no salvaging tool in the pack".into())
                })?,
                v => id_of(&v, "items.open_salvage's tool")?,
            };
            one(
                Kind::OpenSalvage(tool),
                UiRequest::Use(tool),
                Some(AutoDomain::Craft),
            )
        }
        "items.salvage" if arg("panel").as_bool() == Some(true) => {
            let items = ids_of(&arg("ids"), "items.salvage's ids")?;
            if items.is_empty() {
                return Err(bad("items.salvage needs at least one item"));
            }
            let requests = panel_salvage(&view.salvage_list(), &items)?;
            Plan {
                kind: Kind::Salvage(items),
                requests,
                domain: Some(AutoDomain::Craft),
                gesture_only: false,
            }
        }
        "items.salvage" => {
            let items = ids_of(&arg("ids"), "items.salvage's ids")?;
            if items.is_empty() {
                return Err(bad("items.salvage needs at least one item"));
            }
            let tool = match arg("tool") {
                Value::Nil => salvage_tool(frame).ok_or_else(|| {
                    CallError::Failed("items.salvage: no salvaging tool in the pack".into())
                })?,
                v => id_of(&v, "items.salvage's tool")?,
            };
            let mut reversed = items.clone();
            reversed.reverse();
            one(
                Kind::Salvage(items),
                UiRequest::SalvageItems {
                    tool,
                    items: reversed,
                },
                Some(AutoDomain::Craft),
            )
        }
        "vendor.buy" => {
            if !frame.world.shop.is_open() {
                return Err(CallError::Failed("vendor.buy: no vendor is open".into()));
            }
            let rows = arg("items");
            let rows = rows
                .as_list()
                .ok_or_else(|| bad("vendor.buy takes a list of {id, count}"))?;
            let mut requests = Vec::new();
            for r in rows {
                let item = id_of(r.get("id"), "vendor.buy's id")?;
                let n = count_of(r.get("count"), "vendor.buy's count")?.unwrap_or(1);
                // A stackable stock row takes the stack size the vendor's list gives it before it
                // is added, as the list does when it shows the stock: the whole stack it sells (or
                // all it has), so the count asked for is bought rather than one.
                if let Some(row) = frame.world.shop.stock.iter().find(|p| p.iid == item) {
                    let max = i32::from(row.pwd.max_stack_size.unwrap_or(0));
                    if max > 1 {
                        let size = if row.amount == -1 {
                            max
                        } else {
                            row.amount.min(max)
                        };
                        requests.push(UiRequest::VendorSetObjectStackSize { item, size });
                    }
                }
                requests.push(UiRequest::VendorAddToBuyList {
                    item,
                    split: i32::try_from(n).unwrap_or(i32::MAX),
                });
            }
            if requests.is_empty() {
                return Err(bad("vendor.buy needs at least one item"));
            }
            requests.push(UiRequest::VendorBuyAll);
            Plan {
                kind: Kind::VendorBuy,
                requests,
                domain: Some(AutoDomain::Vendor),
                gesture_only: false,
            }
        }
        "vendor.sell" => {
            if !frame.world.shop.is_open() {
                return Err(CallError::Failed("vendor.sell: no vendor is open".into()));
            }
            let items = ids_of(&arg("ids"), "vendor.sell's ids")?;
            if items.is_empty() {
                return Err(bad("vendor.sell needs at least one item"));
            }
            let mut requests: Vec<UiRequest> = items
                .into_iter()
                .map(|item| UiRequest::VendorAddToSell { item })
                .collect();
            requests.push(UiRequest::VendorSellAll);
            Plan {
                kind: Kind::VendorSell,
                requests,
                domain: Some(AutoDomain::Vendor),
                gesture_only: false,
            }
        }
        "vendor.close" => one(
            Kind::VendorClose,
            UiRequest::VendorClose,
            Some(AutoDomain::Vendor),
        ),
        "vendor.fill_components" => {
            let max_price = arg("max_price").as_i64().unwrap_or(0);
            one(
                Kind::FillComponents,
                UiRequest::VendorFillComponents {
                    category: None,
                    max_price: i32::try_from(max_price.max(0)).unwrap_or(i32::MAX),
                },
                Some(AutoDomain::Vendor),
            )
        }
        "trade.open" => {
            let p = id_of(&arg("id"), "trade.open's player")?;
            one(
                Kind::TradeOpen(p),
                UiRequest::Use(p),
                Some(AutoDomain::Trade),
            )
        }
        "trade.add" => {
            let item = id_of(&arg("id"), "trade.add's id")?;
            let position = u32::try_from(view.trade().self_rows.len()).unwrap_or(u32::MAX);
            one(
                Kind::TradeAdd(item),
                UiRequest::TradeAddItem { item, position },
                Some(AutoDomain::Trade),
            )
        }
        "trade.accept" => {
            let t = view.trade();
            one(
                Kind::TradeAccept,
                UiRequest::TradeAccept {
                    displayed_self: t.self_rows.len(),
                    displayed_partner: t.partner_rows.len(),
                },
                Some(AutoDomain::Trade),
            )
        }
        "trade.decline" => one(
            Kind::TradeDecline,
            UiRequest::TradeDecline,
            Some(AutoDomain::Trade),
        ),
        "trade.reset" => one(
            Kind::TradeReset,
            UiRequest::TradeReset,
            Some(AutoDomain::Trade),
        ),
        "trade.close" => one(
            Kind::TradeClose,
            UiRequest::TradeClose,
            Some(AutoDomain::Trade),
        ),
        "social.fellowship_create" => {
            let name = arg("name")
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| bad("a fellowship needs a name"))?
                .to_owned();
            let share_xp = arg("share_xp").as_bool().unwrap_or(true);
            one(
                Kind::FellowshipCreate,
                UiRequest::FellowshipCreate { name, share_xp },
                Some(AutoDomain::Social),
            )
        }
        "social.fellowship_quit" => one(
            Kind::FellowshipQuit,
            UiRequest::FellowshipQuit {
                disband: arg("disband").as_bool().unwrap_or(false),
            },
            Some(AutoDomain::Social),
        ),
        "social.fellowship_recruit" => {
            let t = id_of(&arg("id"), "the player to recruit")?;
            one(
                Kind::FellowshipRecruit(t),
                UiRequest::FellowshipRecruit { target: t },
                Some(AutoDomain::Social),
            )
        }
        "social.fellowship_dismiss" => {
            let t = id_of(&arg("id"), "the member to dismiss")?;
            one(
                Kind::FellowshipDismiss(t),
                UiRequest::FellowshipDismiss { target: t },
                Some(AutoDomain::Social),
            )
        }
        "social.fellowship_leader" => {
            let t = id_of(&arg("id"), "the new leader")?;
            one(
                Kind::FellowshipLeader(t),
                UiRequest::FellowshipAssignNewLeader { target: t },
                Some(AutoDomain::Social),
            )
        }
        "social.fellowship_openness" => one(
            Kind::FellowshipOpenness,
            UiRequest::FellowshipToggleOpenness,
            Some(AutoDomain::Social),
        ),
        "social.friend_add" => {
            let name = arg("name")
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| bad("social.friend_add needs a name"))?
                .to_owned();
            one(
                Kind::FriendAdd(name.clone()),
                UiRequest::AddFriend { name },
                Some(AutoDomain::Social),
            )
        }
        "social.friend_remove" => {
            let t = id_of(&arg("id"), "the friend to remove")?;
            one(
                Kind::FriendRemove(t),
                UiRequest::RemoveFriend { target: t },
                Some(AutoDomain::Social),
            )
        }
        "character.raise_skill" => {
            let skill = count_of(&arg("id"), "the skill")?.unwrap_or(0);
            let adv = view
                .skill_advancement(skill)
                .ok_or_else(|| CallError::Failed(format!("no skill {skill} to raise")))?;
            gesture(
                Kind::RaiseSkill(skill),
                UiRequest::TrainSkill {
                    skill,
                    xp: adv.cost_to_raise,
                },
            )
        }
        "character.train_skill" => {
            let skill = count_of(&arg("id"), "the skill")?.unwrap_or(0);
            let adv = view
                .skill_advancement(skill)
                .ok_or_else(|| CallError::Failed(format!("no skill {skill} to train")))?;
            // Below trained, the raise cost is the skill's price in credits.
            if adv.sac >= SAC_TRAINED {
                return Err(CallError::Failed(format!(
                    "skill {skill} is trained already"
                )));
            }
            if adv.cost_to_raise == 0 {
                return Err(CallError::Failed(format!("skill {skill} can't be trained")));
            }
            gesture(
                Kind::TrainSkill(skill),
                UiRequest::TrainSkillAdvancementClass {
                    skill,
                    credits: adv.cost_to_raise,
                },
            )
        }
        "character.raise_attribute" => {
            let attribute = count_of(&arg("id"), "the attribute")?.unwrap_or(0);
            let adv = view
                .attribute_advancement(attribute, false)
                .ok_or_else(|| CallError::Failed(format!("no attribute {attribute} to raise")))?;
            gesture(
                Kind::RaiseAttribute(attribute),
                UiRequest::TrainAttribute {
                    attribute,
                    xp: adv.cost_to_raise,
                },
            )
        }
        "character.raise_vital" => {
            let vital = count_of(&arg("id"), "the vital")?.unwrap_or(0);
            let adv = view
                .attribute_advancement(vital, true)
                .ok_or_else(|| CallError::Failed(format!("no vital {vital} to raise")))?;
            gesture(
                Kind::RaiseVital(vital),
                UiRequest::TrainAttribute2nd {
                    vital,
                    xp: adv.cost_to_raise,
                },
            )
        }
        "character.use_shortcut" => {
            let n = count_of(&arg("slot"), "the shortcut slot")?.unwrap_or(0);
            let slot = shortcut_slot(n, "character.use_shortcut")?;
            let item = frame
                .world
                .player_system
                .shortcut_at(slot)
                .ok_or_else(|| CallError::Failed(format!("shortcut slot {n} holds nothing")))?;
            // What the slot holds, used as `act.use` uses it.
            use_plan(frame, Kind::UseShortcut(item), item)
        }
        "character.set_shortcut" => {
            let n = count_of(&arg("slot"), "the shortcut slot")?.unwrap_or(0);
            let slot = shortcut_slot(n, "character.set_shortcut")?;
            let held = frame.world.player_system.shortcut_at(slot);
            match arg("id") {
                Value::Nil => {
                    let item = held.ok_or_else(|| {
                        CallError::Failed(format!("shortcut slot {n} holds nothing"))
                    })?;
                    gesture(
                        Kind::SetShortcut(slot, None),
                        UiRequest::RemoveShortcut(item),
                    )
                }
                v => {
                    let item = id_of(&v, "the shortcut's object")?;
                    // As the player dropping it on the slot: the toolbar's own checks decide.
                    gesture(
                        Kind::SetShortcut(slot, Some(item)),
                        UiRequest::DragDrop {
                            item,
                            target: DropTarget::ShortcutSlot(u32::try_from(slot).unwrap_or(0)),
                        },
                    )
                }
            }
        }
        "character.set_option" => {
            let o = arg("name");
            let o = o
                .as_str()
                .and_then(option_named)
                .ok_or_else(|| bad(format!("no player option {o:?}")))?;
            let on = arg("value")
                .as_bool()
                .ok_or_else(|| bad("character.set_option's value must be a boolean"))?;
            gesture(Kind::SetOption(o, on), UiRequest::SetPlayerOption(o, on))
        }
        "magic.cast" => {
            let spell = count_of(&arg("spell"), "the spell")?.unwrap_or(0);
            let target = match arg("target") {
                Value::Nil => None,
                v => Some(id_of(&v, "the spell's target")?),
            };
            let mut requests = Vec::new();
            if let Some(t) = target {
                requests.push(UiRequest::Select(t));
            }
            requests.push(UiRequest::CastSpell { spell_id: spell });
            // On oneself, or on an item one holds or wields (a weapon's or armour's buff).
            let mine = |t: ObjectId| {
                let w = frame.world.weenie(t);
                let wielded = w.is_some_and(|w| w.pwd.wielder_id == Some(player));
                let holder = w.and_then(|w| w.pwd.container_id);
                let held = holder == Some(player)
                    || holder.is_some_and(|c| {
                        frame.world.weenie(c).and_then(|c| c.pwd.container_id) == Some(player)
                    });
                wielded || held
            };
            // With no target, a spell not cast on oneself lands on the selection (none for an
            // untargeted one): the client casts it there.
            let flags = view.spell(spell).map_or(0, |s| s.bitfield);
            let lands_on = target.or_else(|| {
                (flags & SPELL_SELF_TARGETED == 0)
                    .then(|| view.selection())
                    .flatten()
            });
            let on_self = match lands_on {
                Some(t) => t == player || mine(t),
                // A self spell, or one that lands nowhere and helps.
                None => flags & (SPELL_SELF_TARGETED | SPELL_BENEFICIAL) != 0,
            };
            // A heal is asked for as one (`purpose = "heal"`), and only a Life spell is one.
            let heal = match arg("purpose").as_str() {
                None => false,
                Some("heal") => {
                    if view.spell(spell).is_none_or(|s| s.school != 2) {
                        return Err(bad("only a known Life spell is cast as a heal"));
                    }
                    true
                }
                Some(p) => return Err(bad(format!("a cast's purpose is \"heal\", not {p:?}"))),
            };
            // On another character, a spell the spell table marks beneficial (a buff, a
            // protection) is support; any other is combat.
            let beneficial = view
                .spell(spell)
                .is_some_and(|s| s.bitfield & SPELL_BENEFICIAL != 0);
            Plan {
                kind: Kind::Cast(spell),
                requests,
                domain: Some(if heal {
                    AutoDomain::Heal
                } else if on_self {
                    AutoDomain::Buff
                } else if beneficial {
                    AutoDomain::Support
                } else {
                    AutoDomain::Combat
                }),
                gesture_only: false,
            }
        }
        "combat.set_mode" => {
            let fight = match arg("mode").as_str() {
                Some("peace") => false,
                Some("combat") => true,
                _ => return Err(bad("combat.set_mode takes \"peace\" or \"combat\"")),
            };
            let in_combat = view.combat_mode() != pyreal_client_contract::combat_mode::NONCOMBAT;
            // With a purpose, peace, or the magic stance (a caster held), is that spell domain's.
            let caster_held = frame
                .world
                .tables
                .weenies
                .iter()
                .any(|(id, w)| w.pwd.wielder_id == Some(player) && is_caster(id));
            let domain = match spell_purpose("combat.set_mode")? {
                Some(d) if !fight || caster_held => d,
                Some(_) => {
                    return Err(bad(
                        "a stance's purpose is for peace or the magic stance (a caster held)",
                    ))
                }
                None => AutoDomain::Combat,
            };
            Plan {
                kind: Kind::CombatMode(fight),
                requests: if in_combat == fight {
                    Vec::new()
                } else {
                    vec![UiRequest::ToggleCombatMode]
                },
                domain: Some(domain),
                gesture_only: false,
            }
        }
        "combat.attack" => {
            let target = id_of(&arg("target"), "combat.attack's target")?;
            let height = match arg("height").as_str() {
                None | Some("medium") => 2,
                Some("high") => 1,
                Some("low") => 3,
                Some(_) => return Err(bad("an attack's height is high, medium or low")),
            };
            let power = match arg("power") {
                Value::Nil => 0.5,
                v => v
                    .as_f64()
                    .filter(|p| (0.0..=1.0).contains(p))
                    .ok_or_else(|| bad("an attack's power is from 0 to 1"))?,
            };
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 0..=1000
            let position = (power * 1000.0).round() as u32;
            Plan {
                kind: Kind::Attack(target),
                requests: vec![
                    UiRequest::Select(target),
                    UiRequest::CombatSetDesiredPower { position },
                    UiRequest::CombatSetAttackHeight { height },
                    UiRequest::CombatEndAttack { height },
                ],
                domain: Some(AutoDomain::Combat),
                gesture_only: false,
            }
        }
        "quests.abandon" => {
            let id = count_of(&arg("id"), "the contract's number")?.unwrap_or(0);
            gesture(
                Kind::AbandonContract(id),
                UiRequest::AbandonContract { contract_id: id },
            )
        }
        other => return Err(CallError::Unknown(other.to_owned())),
    })
}

/// Automation's own action, not a plugin's: the attack under way cancelled with the server, as
/// the escape key does, before the attack moves to another monster.
#[must_use]
pub fn cancel_attack() -> Plan {
    Plan {
        kind: Kind::CancelAttack,
        requests: vec![UiRequest::CombatAbortAttack],
        domain: Some(AutoDomain::Combat),
        gesture_only: false,
    }
}

/// Automation's own action, not a plugin's: armor or clothing put on over all it covers, as a drop
/// on the paper doll does, or jewelry put in `slots`, on their side of a pair.
#[must_use]
pub fn wear(item: ObjectId, slots: u32, frame: &HookFrame<'_>) -> Plan {
    let fits = frame
        .world
        .weenie(item)
        .and_then(|w| w.pwd.valid_locations)
        .unwrap_or(0);
    let target = if fits & loc::WEARABLE != 0 {
        DropTarget::EquipCanvas
    } else {
        let side = if slots & (loc::WRIST_WEAR_LEFT | loc::FINGER_WEAR_LEFT) != 0 {
            1
        } else {
            u32::from(slots & (loc::WRIST_WEAR_RIGHT | loc::FINGER_WEAR_RIGHT) != 0) * 2
        };
        DropTarget::EquipLocation { mask: slots, side }
    };
    Plan {
        kind: Kind::Wield(item),
        requests: vec![UiRequest::DragDrop { item, target }],
        domain: Some(AutoDomain::Combat),
        gesture_only: false,
    }
}

/// Automation's own action, not a plugin's: a corpse's items asked about at once.
#[must_use]
pub fn appraise_all(items: &[u32]) -> Plan {
    let asks = items.iter().filter(|id| **id != 0);
    Plan {
        kind: Kind::AppraiseAll,
        requests: asks.map(|id| UiRequest::Appraise(ObjectId(*id))).collect(),
        domain: None,
        gesture_only: false,
    }
}

/// Automation's own action, not a plugin's: a second weapon put back in the off hand, which
/// `items.wield` would put in the main hand.
#[must_use]
pub fn wield_off_hand(item: ObjectId) -> Plan {
    Plan {
        kind: Kind::Wield(item),
        requests: vec![UiRequest::DragDrop {
            item,
            target: DropTarget::EquipLocation {
                mask: loc::SHIELD,
                side: 0,
            },
        }],
        domain: Some(AutoDomain::Combat),
        gesture_only: false,
    }
}

/// Whether the action `name` may only follow a gesture: the character's own advancement, options
/// and shortcut bar (but using a slot, which is using an object), giving up a contract (its
/// progress is lost, and the game's own button asks nothing), and the player's keys.
#[must_use]
pub fn gesture_only(name: &str) -> bool {
    (name.starts_with("character.") && name != "character.use_shortcut")
        || name == "quests.abandon"
        || name.starts_with("bindings.")
}

/// A shortcut slot as an action names it, from 1, as the bar's index from 0.
fn shortcut_slot(n: u32, action: &str) -> Result<usize, CallError> {
    usize::try_from(n)
        .ok()
        .filter(|s| (1..=pyreal_client_model::player::SHORTCUT_SLOTS).contains(s))
        .map(|s| s - 1)
        .ok_or_else(|| {
            bad(format!(
                "{action}'s slot must be 1 to {}",
                pyreal_client_model::player::SHORTCUT_SLOTS
            ))
        })
}

/// A use of `id` as `kind`: in the loot domain for a container or a corpse, the nav domain
/// otherwise.
fn use_plan(frame: &HookFrame<'_>, kind: Kind, id: ObjectId) -> Plan {
    let w = frame.world.weenie(id);
    let ty = w.map_or(0, |w| w.pwd.obj_type);
    let bits = w.map_or(0, |w| w.pwd.bitfield);
    let domain = if ty & pyreal_rules::weenie::item_type::CONTAINER != 0
        || bits & pyreal_rules::weenie::bitfield::CORPSE != 0
    {
        AutoDomain::Loot
    } else {
        AutoDomain::Nav
    };
    Plan {
        kind,
        // Marked as the plugin's first, so a question that follows it is the plugin's.
        requests: vec![UiRequest::PluginUses(id), UiRequest::Use(id)],
        domain: Some(domain),
        gesture_only: false,
    }
}

/// A character action: only ever with a gesture.
fn gesture(kind: Kind, r: UiRequest) -> Plan {
    Plan {
        kind,
        requests: vec![r],
        domain: None,
        gesture_only: true,
    }
}

/// The salvaging tool in the player's pack, if any: the first item that is a tinkering tool.
fn salvage_tool(frame: &HookFrame<'_>) -> Option<ObjectId> {
    let player = frame.world.player?;
    let tool = pyreal_rules::weenie::item_type::TINKERING_TOOL;
    let mut packs = vec![player];
    packs.extend(frame.view.contained_containers(player).iter().copied());
    packs.into_iter().find_map(|c| {
        frame.view.container_contents(c).iter().copied().find(|i| {
            frame
                .world
                .weenie(*i)
                .is_some_and(|w| w.pwd.obj_type & tool != 0)
        })
    })
}

/// An action's promise, settled.
#[derive(Debug, Clone, PartialEq)]
pub struct Settled {
    pub plugin: String,
    pub id: i64,
    pub action: &'static str,
    /// `Ok(value)` or `Err(reason)`.
    pub result: Result<Value, String>,
}

/// One queued action.
#[derive(Debug, Clone)]
struct Queued {
    id: i64,
    plugin: String,
    plan: Plan,
    queued_at: f64,
}

/// What the frame looked like when an action was sent.
#[derive(Debug, Clone, Default)]
struct Baseline {
    delivery: u64,
    /// The client's count of uses and casts awaiting their acknowledgement.
    busy: u32,
    /// Whether a plugin's cast was sent to the client with a component of the spell missing.
    missing_components: bool,
    level: i64,
    stack: u32,
    fellowship_open: Option<bool>,
    /// The recipe query's request number.
    request: u32,
}

/// The action in flight.
#[derive(Debug, Clone)]
struct Sent {
    q: Queued,
    at: f64,
    /// Frames seen since it was sent.
    frames: u32,
    /// Whether the client's item lock has been seen held for it (for an attack: whether the
    /// client has been seen building or sending it).
    locked: bool,
    base: Baseline,
    /// The last refusal the server sent while it was in flight.
    error: Option<u32>,
    /// For a plugin's cast: whether the server has begun it, and else what it said.
    begun: Begun,
    /// When the server gave a salvage's result.
    salvaged: Option<f64>,
}

/// How far a plugin's cast has come, by the lines that arrived while it was in flight.
#[derive(Debug, Clone, Default)]
struct Begun {
    /// The character said a spell's words, as it does once the server has accepted the cast.
    spoken: bool,
    /// The server's last transient line before that.
    said: Option<String>,
}

/// A cast refused once the character has said its words ends twice: with the refusal, and with no
/// error when the character's motion is over.
#[derive(Debug, Clone, Copy, Default)]
struct Recoil {
    /// The character has said a spell's words since the last cast ended.
    spoken: bool,
    /// The latest the second end is waited for.
    until: Option<f64>,
}

/// The refusals a server gives after the words too: a target out of the spell's reach, and a spell
/// that can't be cast outside, or inside.
const REFUSED_AFTER_WORDS: [u32; 3] = [0x0550, 0x0407, 0x0408];

/// How long, in seconds, a plugin's next use or cast waits for the second end, which comes within
/// about a second where a server sends one.
const SECOND_END_SECS: f64 = 2.0;

/// Whether `q` waits for the second end of a refused cast, which would answer it: a plugin's use or
/// cast. RynthSuite's own never wait.
fn waits_for_second_end(q: &Queued) -> bool {
    q.plan.kind.waits_for_use() && !of_rynthsuite(&q.plugin)
}

/// A question the server asked about a plugin's own act.
#[derive(Debug, Clone, PartialEq)]
pub enum Question {
    /// About a combine it sent (`act.use_on`), heard as `craft.confirm`.
    Craft(pyreal_client_model::crafting::CraftQuestion),
    /// A Yes/No question after a give or a use it sent, heard as `game.confirm`.
    AfterAct(pyreal_client_model::questions::ActQuestion),
}

impl Question {
    /// The server's context for it, which the answer carries back.
    #[must_use]
    pub fn context(&self) -> u32 {
        match self {
            Self::Craft(q) => q.context,
            Self::AfterAct(q) => q.context,
        }
    }
}

/// The queue (see the module documentation).
#[derive(Debug, Default)]
pub struct ActionQueue {
    next_id: i64,
    queue: VecDeque<Queued>,
    sent: Option<Sent>,
    /// Plugins' appraisals in flight beside it, in the order they were sent.
    looks: Vec<Sent>,
    /// Each plugin's recent appraisal times.
    appraisals: BTreeMap<String, VecDeque<f64>>,
    /// Actions settled without being sent (refused, or failed before their turn).
    early: Vec<Settled>,
    /// The plugin whose attack the client last sent: an attack goes on repeating after its promise
    /// settles, until something cancels it.
    last_attacker: Option<String>,
    /// A meta queued a fellowship's creation, for fellowship management to see.
    meta_fellowship: bool,
    /// An attack's swing is to be dropped (or, already out, cancelled): its target stopped being
    /// the selection, so it would go at something else.
    abort_swing: bool,
    /// The last recipe query's number, and when each plugin last asked one.
    last_request: u32,
    recipes_asked: BTreeMap<String, f64>,
    /// The plugin whose combine the client last sent: a craft question about it is that plugin's.
    last_combiner: Option<String>,
    /// The plugin whose give or use the client last sent: a Yes/No question that follows it is
    /// that plugin's.
    last_actor: Option<String>,
    /// The craft questions, and the questions after a plugin's give or use, told to a plugin, by
    /// the server's context: whose each is, and when it was told.
    pub(crate) questions: BTreeMap<u32, (String, f64)>,
    /// The questions put to the character the plugins were told of, by the server's context.
    pub(crate) put_told: std::collections::BTreeSet<u32>,
    /// The last of their endings the plugins were told of.
    pub(crate) put_seen: u64,
    /// The plugin whose answer to a question put to the character went out, by its context.
    pub(crate) put_answers: BTreeMap<u32, String>,
    /// The last actions the client sent, newest last, each with its plugin: a change the client
    /// makes as it carries out one of an action's requests is that plugin's.
    sent_by: VecDeque<(i64, String)>,
    /// RynthSuite's Give Interval: the least time between two gives of the client's own packages.
    own_give_gap: f64,
    /// When the last of those gives went.
    last_own_give: Option<f64>,
    /// What RynthSuite last sent that changes the character's stance.
    pub(crate) ours: crate::automation::stance_hold::Ours,
    /// RynthSuite's last cast, until the server answers it: kept when its asker stops waiting.
    open_cast: Option<OpenCast>,
    /// The second end of a refused cast, which the plugins' uses and casts wait for.
    recoil: Recoil,
}

/// A cast of RynthSuite's that went to the server.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OpenCast {
    /// The action's id.
    pub id: i64,
    pub spell: u32,
    pub target: Option<ObjectId>,
    /// When it went, on the frame clock.
    pub at: f64,
    /// The client counts it as awaiting the server.
    counted: bool,
    /// The server's answer, for the frame that sees it: 0, or the refusal's code.
    pub answered: Option<u32>,
}

/// Whether `plugin` is one of the client's own packages (RynthSuite's runner and the like).
fn is_own(plugin: &str) -> bool {
    !crate::scripts::is_script(plugin)
        && pyreal_plugin_api::PluginId::parse(plugin).is_some_and(|p| p.is_reserved())
}

/// How many of the actions sent [`ActionQueue::sent_by`] answers for: far more than are sent
/// between a request and the frame that sees what it did.
const SENT_BY: usize = 64;

/// The mark an action's requests carry to the client: the action's id.
#[must_use]
pub fn action_mark(id: i64) -> Option<RequestTag> {
    u64::try_from(id).ok().map(RequestTag)
}

/// The action a line's mark names, for a line the client printed as it carried out one of an
/// action's requests.
#[must_use]
pub fn marked_action(mark: RequestTag) -> Option<i64> {
    i64::try_from(mark.0).ok()
}

/// How often one plugin may ask what its items make, at most: once in this many seconds.
pub const RECIPE_QUERY_SECS: f64 = 1.0;

impl ActionQueue {
    /// The plugin whose action's requests carry `mark`, among the last actions sent.
    #[must_use]
    pub fn sent_by(&self, mark: RequestTag) -> Option<&str> {
        let id = marked_action(mark)?;
        self.sent_by
            .iter()
            .rev()
            .find(|(sent, _)| *sent == id)
            .map(|(_, plugin)| plugin.as_str())
    }

    /// The questions put to the character asked since the plugins were last told, and the endings
    /// of those they were told of, each with the plugin whose answer ended it.
    pub fn put_news(
        &mut self,
        frame: &HookFrame<'_>,
    ) -> (
        Vec<pyreal_client_model::questions::PutQuestion>,
        Vec<(
            pyreal_client_model::questions::EndedQuestion,
            Option<String>,
        )>,
    ) {
        use pyreal_client_model::questions::Ender;
        let q = &frame.world.character_questions;
        let asked = q
            .open
            .iter()
            .filter(|x| self.put_told.insert(x.context))
            .cloned()
            .collect();
        let mut ended = Vec::new();
        for e in q.ended.iter().filter(|e| e.seq > self.put_seen) {
            let answered_by = self.put_answers.remove(&e.context);
            if self.put_told.remove(&e.context) {
                ended.push((e.clone(), answered_by.filter(|_| e.by == Ender::Plugin)));
            }
        }
        if let Some(last) = q.ended.back() {
            self.put_seen = self.put_seen.max(last.seq);
        }
        (asked, ended)
    }

    /// The questions the server asked since the last frame about a plugin's own act, each with
    /// the plugin it is told to: a craft question, the plugin whose combine the client sent last;
    /// a question after a give or a use, the plugin whose give or use it sent last. A question
    /// answered or gone is forgotten.
    pub fn new_questions(&mut self, frame: &HookFrame<'_>) -> Vec<(String, Question)> {
        let craft = &frame.world.crafting.questions;
        let after_act = &frame.world.plugin_questions.questions;
        self.questions.retain(|c, _| {
            craft.iter().any(|q| q.context == *c) || after_act.iter().any(|q| q.context == *c)
        });
        let asked = craft
            .iter()
            .map(|q| (q.context, &self.last_combiner, Question::Craft(q.clone())))
            .chain(
                after_act
                    .iter()
                    .map(|q| (q.context, &self.last_actor, Question::AfterAct(q.clone()))),
            );
        let mut out = Vec::new();
        for (context, owner, q) in asked {
            if self.questions.contains_key(&context) {
                continue;
            }
            let Some(owner) = owner.clone() else {
                continue;
            };
            out.push((owner, q));
        }
        for (owner, q) in &out {
            self.questions
                .insert(q.context(), (owner.clone(), frame.local_time));
        }
        out
    }

    /// The questions told to a plugin and left unanswered past
    /// [`pyreal_client_model::crafting::QUESTION_SECONDS`]: answered No, well inside the server's
    /// own wait.
    pub fn expire_questions(&mut self, frame: &mut HookFrame<'_>) {
        let now = frame.local_time;
        for (context, (_, at)) in &mut self.questions {
            if *at >= 0.0 && now - *at > pyreal_client_model::crafting::QUESTION_SECONDS {
                let after_act = frame
                    .world
                    .plugin_questions
                    .questions
                    .iter()
                    .any(|q| q.context == *context);
                frame.request(if after_act {
                    UiRequest::AnswerQuestion {
                        context: *context,
                        yes: false,
                    }
                } else {
                    UiRequest::AnswerCraft {
                        context: *context,
                        yes: false,
                    }
                });
                // Sent once; the question leaves the list when the client takes the answer.
                *at = -1.0;
            }
        }
    }

    /// Queue `plan` for `plugin`; answers the action's id.
    ///
    /// # Errors
    /// The plugin has too many actions queued.
    pub fn push(&mut self, plugin: &str, mut plan: Plan, now: f64) -> Result<i64, CallError> {
        let queued = self.queue.iter().filter(|q| q.plugin == plugin).count();
        if queued >= MAX_QUEUED {
            return Err(CallError::Failed(format!(
                "a plugin may have at most {MAX_QUEUED} actions queued"
            )));
        }
        if plugin == crate::automation::metas::RUNNER && plan.kind == Kind::FellowshipCreate {
            self.meta_fellowship = true;
        }
        // RynthSuite puts armor on a slot at a time, as it always has.
        if of_rynthsuite(plugin) {
            for r in &mut plan.requests {
                if let UiRequest::Inventory(InventoryIntent::Wield { wear_armor, .. }) = r {
                    *wear_armor = false;
                }
            }
        }
        self.next_id += 1;
        self.queue.push_back(Queued {
            id: self.next_id,
            plugin: plugin.to_owned(),
            plan,
            queued_at: now,
        });
        Ok(self.next_id)
    }

    /// Whether a meta queued a fellowship's creation since this was last asked.
    pub fn take_meta_fellowship(&mut self) -> bool {
        std::mem::take(&mut self.meta_fellowship)
    }

    /// An action refused before it was queued (a world that forbids it): its id, settled failed
    /// at the next frame.
    pub fn refuse(&mut self, plugin: &str, action: &'static str, reason: &str) -> i64 {
        self.next_id += 1;
        self.early.push(Settled {
            plugin: plugin.to_owned(),
            id: self.next_id,
            action,
            result: Err(reason.to_owned()),
        });
        self.next_id
    }

    /// A fresh action id, for a promise settled outside the queue (a movement, a session
    /// operation, a request).
    pub fn allocate(&mut self) -> i64 {
        self.next_id += 1;
        self.next_id
    }

    /// Settle a promise at the next frame's settlement.
    pub fn settle_later(&mut self, s: Settled) {
        self.early.push(s);
    }

    /// Take `plugin`'s attacks out of the queue, and the one in flight if it is its attack: each
    /// settled failed as `stopped`.
    pub fn stop_attacks(&mut self, plugin: &str) -> Vec<Settled> {
        let stopped = |q: &Queued| Settled {
            plugin: q.plugin.clone(),
            id: q.id,
            action: q.plan.kind.name(),
            result: Err("stopped".into()),
        };
        let mine = |q: &Queued| q.plugin == plugin && matches!(q.plan.kind, Kind::Attack(_));
        let mut out: Vec<Settled> = self.queue.iter().filter(|q| mine(q)).map(stopped).collect();
        self.queue.retain(|q| !mine(q));
        if let Some(s) = self.sent.take_if(|s| mine(&s.q)) {
            out.insert(0, stopped(&s.q));
        }
        out
    }

    /// Take all of `plugin`'s actions out of the queue and the one in flight if it is its own, each
    /// settled failed as `stopped` (the plugin is going inactive and lives on to hear it); with
    /// whether the client's current attack is the plugin's, as [`Self::forget`] answers.
    pub fn stop_all(&mut self, plugin: &str) -> (Vec<Settled>, bool) {
        let stopped = |q: &Queued| Settled {
            plugin: q.plugin.clone(),
            id: q.id,
            action: q.plan.kind.name(),
            result: Err("stopped".into()),
        };
        let mut out: Vec<Settled> = Vec::new();
        if let Some(s) = self.sent.take_if(|s| s.q.plugin == plugin) {
            out.push(stopped(&s.q));
        }
        out.extend(
            self.looks
                .extract_if(.., |s| s.q.plugin == plugin)
                .map(|s| stopped(&s.q)),
        );
        out.extend(
            self.queue
                .iter()
                .filter(|q| q.plugin == plugin)
                .map(stopped),
        );
        self.queue.retain(|q| q.plugin != plugin);
        self.appraisals.remove(plugin);
        let attacking = self.last_attacker.take_if(|p| p == plugin).is_some();
        (out, attacking)
    }

    /// Drop `plugin`'s action `id`, queued or in flight, settling nothing: its asker stopped
    /// waiting for it. Whether it was there. The next action may go at once, and the server's
    /// answer to one already sent is not waited for.
    pub fn drop_action(&mut self, plugin: &str, id: i64) -> bool {
        let mine = |q: &Queued| q.plugin == plugin && q.id == id;
        let before = self.queue.len();
        self.queue.retain(|q| !mine(q));
        let looks = self.looks.len();
        self.looks.retain(|s| !mine(&s.q));
        let sent = self.sent.take_if(|s| mine(&s.q)).is_some();
        sent || self.queue.len() < before || self.looks.len() < looks
    }

    /// Drop everything of `plugin`'s (it is being unloaded, or was suspended). Answers whether the
    /// client's current attack is the plugin's (the last attack sent was), which the caller then
    /// cancels while the client is still attacking: an attack repeats after its promise settles,
    /// and left running it would go on with no plugin to stop it. Any other request already sent
    /// stays sent; its answer is simply not waited for.
    pub fn forget(&mut self, plugin: &str) -> bool {
        self.queue.retain(|q| q.plugin != plugin);
        self.early.retain(|s| s.plugin != plugin);
        self.appraisals.remove(plugin);
        self.sent = self.sent.take().filter(|s| s.q.plugin != plugin);
        self.looks.retain(|s| s.q.plugin != plugin);
        self.last_attacker.take_if(|p| p == plugin).is_some()
    }

    /// Whether the client's current attack, if any, is `plugin`'s: the last attack sent was its.
    #[must_use]
    pub fn is_last_attacker(&self, plugin: &str) -> bool {
        self.last_attacker.as_deref() == Some(plugin)
    }

    /// [`Self::is_last_attacker`], and no longer after: its attack is being aborted.
    pub fn take_last_attacker(&mut self, plugin: &str) -> bool {
        self.last_attacker.take_if(|p| p == plugin).is_some()
    }

    /// Whether an attack settled this frame wants its swing dropped, or cancelled if it went out:
    /// its target is no longer the selection. Asking clears it.
    pub fn take_abort_swing(&mut self) -> bool {
        std::mem::take(&mut self.abort_swing)
    }

    /// Whether the action in flight is a cast of `plugin`'s.
    #[must_use]
    pub fn casting(&self, plugin: &str) -> bool {
        self.sent
            .as_ref()
            .is_some_and(|s| s.q.plugin == plugin && matches!(s.q.plan.kind, Kind::Cast(_)))
    }

    /// RynthSuite's cast the server has yet to answer, or answered this frame.
    #[must_use]
    pub const fn open_cast(&self) -> Option<&OpenCast> {
        self.open_cast.as_ref()
    }

    /// Whether the server answered the open cast this frame. A "too busy" while the client still
    /// counts an answer to come refused something else.
    fn watch_open_cast(&mut self, frame: &HookFrame<'_>) {
        self.open_cast.take_if(|c| c.answered.is_some());
        let Some(c) = &mut self.open_cast else {
            return;
        };
        let waits = frame.world.magic.busy_count > 0;
        c.answered = frame.outcomes.iter().find_map(|o| match *o {
            Outcome::UseDone { failure }
                if failure != pyreal_automation::activity::TOO_BUSY || !waits =>
            {
                Some(failure)
            }
            _ => None,
        });
        c.counted |= waits;
        // Never sent, or given up on by the client.
        if c.answered.is_none() && !waits && (c.counted || frame.local_time > c.at) {
            self.open_cast = None;
        }
    }

    /// Follow the casts' ends, the player's own among them: whether the server still owes the second
    /// end of one it refused.
    fn watch_recoil(&mut self, frame: &HookFrame<'_>) {
        self.recoil.spoken |= frame.chat.iter().any(says_spell_words);
        // A caster's own spell has no words, so its refusal may have come after the motion began.
        let wordless = self.sent.as_ref().is_some_and(|s| match s.q.plan.kind {
            Kind::UseOn { item, .. } => casts_its_spell(item, frame),
            _ => false,
        });
        for o in frame.outcomes {
            let Outcome::UseDone { failure } = *o else {
                continue;
            };
            // "Too busy" ends no cast but the one it answers.
            if failure == pyreal_automation::activity::TOO_BUSY {
                continue;
            }
            let owed = REFUSED_AFTER_WORDS.contains(&failure) && (self.recoil.spoken || wordless);
            self.recoil = Recoil {
                spoken: false,
                until: owed.then_some(frame.local_time + SECOND_END_SECS),
            };
        }
        self.recoil.until.take_if(|t| frame.local_time > *t);
    }

    /// Whether an action of the character's own is queued or out, the plugins' appraisals aside. A
    /// plugin's that waits for a refused cast's second end, and those behind it, count once it goes.
    #[must_use]
    pub fn is_acting(&self) -> bool {
        let mut queued = self.queue.iter().filter(|q| !passes(q));
        self.sent.is_some()
            || queued.next().is_some_and(|q| {
                self.recoil.until.is_none()
                    || !waits_for_second_end(q)
                    || queued.any(|q| of_rynthsuite(&q.plugin))
            })
    }

    /// Whether anything is queued or in flight.
    #[must_use]
    pub fn is_idle(&self) -> bool {
        self.queue.is_empty()
            && self.sent.is_none()
            && self.looks.is_empty()
            && self.early.is_empty()
    }

    /// The actions this frame settles: those in flight whose signal or timeout came, in the order
    /// they were asked for, and queued ones that waited too long.
    pub fn settle(&mut self, frame: &HookFrame<'_>) -> Vec<Settled> {
        let now = frame.local_time;
        self.watch_open_cast(frame);
        self.watch_recoil(frame);
        let mut out = std::mem::take(&mut self.early);
        let looks = std::mem::take(&mut self.looks);
        let mut flying: Vec<Sent> = self.sent.take().into_iter().chain(looks).collect();
        flying.sort_by_key(|s| s.q.id);
        for mut s in flying {
            s.frames += 1;
            let result = check(&mut s, frame);
            if matches!(&result, Some(Err(r)) if r == TARGET_GONE) {
                self.abort_swing = true;
            }
            if let Some(r) = &result {
                tracing::debug!(target: "dereth::plugin::actions", "{} {} {} after {:.2} s: {r:?}",
                    s.q.plugin, s.q.id, s.q.plan.kind.name(), now - s.at);
            } else if now - s.at > s.q.plan.kind.timeout() {
                tracing::debug!(target: "dereth::plugin::actions", "{} {} {} timed out after {:.2} s ({} frames, outcomes this frame {:?})",
                    s.q.plugin, s.q.id, s.q.plan.kind.name(), now - s.at, s.frames, frame.outcomes);
            }
            match result {
                Some(result) => out.push(Settled {
                    plugin: s.q.plugin.clone(),
                    id: s.q.id,
                    action: s.q.plan.kind.name(),
                    result,
                }),
                None if now - s.at > s.q.plan.kind.timeout() => out.push(Settled {
                    plugin: s.q.plugin.clone(),
                    id: s.q.id,
                    action: s.q.plan.kind.name(),
                    result: Err("timeout".into()),
                }),
                None if passes(&s.q) => self.looks.push(s),
                None => self.sent = Some(s),
            }
        }
        let mut kept = VecDeque::new();
        for q in std::mem::take(&mut self.queue) {
            if now - q.queued_at > QUEUE_WAIT_SECS {
                out.push(Settled {
                    plugin: q.plugin.clone(),
                    id: q.id,
                    action: q.plan.kind.name(),
                    result: Err("busy".into()),
                });
            } else {
                kept.push_back(q);
            }
        }
        self.queue = kept;
        out
    }

    /// Set RynthSuite's Give Interval, in seconds; other plugins' gives go at the server's pace.
    pub fn set_own_give_gap(&mut self, secs: f64) {
        self.own_give_gap = secs.max(0.0);
    }

    /// Whether a give of `plugin`'s waits out the Give Interval at `now`.
    fn own_give_waits(&self, plugin: &str, kind: &Kind, now: f64) -> bool {
        matches!(kind, Kind::Give { .. })
            && is_own(plugin)
            && self
                .last_own_give
                .is_some_and(|t| now - t < self.own_give_gap)
    }

    /// Send what may go this frame, in the order asked for: the plugins' appraisals, and the next of
    /// the other actions if none is in flight and the client is free for it.
    pub fn start(&mut self, frame: &mut HookFrame<'_>) {
        let (looks, rest): (VecDeque<_>, _) = std::mem::take(&mut self.queue)
            .into_iter()
            .partition(passes);
        self.queue = rest;
        let next = self.queue.front().map_or(i64::MAX, |q| q.id);
        let (before, after): (Vec<_>, Vec<_>) = looks.into_iter().partition(|q| q.id < next);
        let mut held = Vec::new();
        self.start_looks(before, &mut held, frame);
        self.start_next(frame);
        self.start_looks(after, &mut held, frame);
        // Back in front, so they stay before the appraisals asked for later.
        for q in held.into_iter().rev() {
            self.queue.push_front(q);
        }
    }

    /// Send those of the plugins' appraisals `looks` that may go: within the plugin's rate, and
    /// with no other out for the same object, whose answer would settle both. The rest are `held`.
    fn start_looks(
        &mut self,
        looks: Vec<Queued>,
        held: &mut Vec<Queued>,
        frame: &mut HookFrame<'_>,
    ) {
        for q in looks {
            let same = |k: &Kind| *k == q.plan.kind;
            let mut out = self.sent.iter().chain(&self.looks);
            let waits = out.any(|s| same(&s.q.plan.kind))
                || held.iter().any(|h| same(&h.plan.kind))
                || !self.may_appraise(&q.plugin, frame.local_time);
            if waits {
                held.push(q);
                continue;
            }
            let base = baseline(&q.plan.kind, frame);
            let s = self.send(q, base, frame);
            self.looks.push(s);
        }
    }

    /// Whether `plugin` may appraise at `now`, within its rate; counted when it may.
    fn may_appraise(&mut self, plugin: &str, now: f64) -> bool {
        let times = self.appraisals.entry(plugin.to_owned()).or_default();
        while times.front().is_some_and(|t| now - t >= 1.0) {
            times.pop_front();
        }
        let may = times.len() < APPRAISALS_PER_SECOND;
        if may {
            times.push_back(now);
        }
        may
    }

    /// Send the next action, if none is in flight and the client is free for it.
    fn start_next(&mut self, frame: &mut HookFrame<'_>) {
        if self.sent.is_some() {
            return;
        }
        let now = frame.local_time;
        // A plugin's attack waiting for its stance, or its use or cast waiting for a refused cast's
        // second end, never holds back an action of RynthSuite's; nor does RynthSuite's own attack
        // go before the stance is ready.
        let owed = self.recoil.until.is_some();
        let waits = |q: &Queued| {
            matches!(missile_wait(q, frame), Some(Ok(()))) || (owed && waits_for_second_end(q))
        };
        if self.queue.front().is_some_and(waits) {
            let own = self
                .queue
                .iter()
                .position(|q| of_rynthsuite(&q.plugin) && !waits(q));
            let Some(own) = own else {
                return;
            };
            if let Some(q) = self.queue.remove(own) {
                self.queue.push_front(q);
            }
        }
        let Some(q) = self.queue.front() else {
            return;
        };
        let w = frame.world;
        let stopped = order_stopped(&q.plan.kind, frame)
            .or_else(|| missile_wait(q, frame).and_then(Result::err))
            .or_else(|| gone(q, frame));
        if let Some(why) = stopped {
            let q = self.queue.pop_front().expect("the front");
            self.early.push(Settled {
                plugin: q.plugin,
                id: q.id,
                action: q.plan.kind.name(),
                result: Err(why.into()),
            });
            return;
        }
        if q.plan.kind.uses_item_lock() && !w.request_lock.is_idle() {
            return;
        }
        if q.plan.kind.waits_for_use() && w.magic.busy_count > 0 {
            return;
        }
        if self.own_give_waits(&q.plugin, &q.plan.kind, now) {
            return;
        }
        // The interface takes one use each fifth of a second; a use sent sooner would be
        // dropped by the client's own throttle.
        if matches!(
            q.plan.kind,
            Kind::Use(_) | Kind::UseShortcut(_) | Kind::UseOn { .. } | Kind::CloseContainer(_)
        ) && w.last_used.is_some_and(|t| {
            frame.server_time < t.0 + pyreal_client_model::inventory::use_object::USE_THROTTLE
        }) {
            return;
        }
        if matches!(q.plan.kind, Kind::Appraise(_)) {
            let plugin = q.plugin.clone();
            if !self.may_appraise(&plugin, now) {
                return;
            }
        }
        let Some(q) = self.queue.front() else {
            return;
        };
        // A recipe query: only to a world that answers them, and once a second at most.
        if let Kind::Recipes(_) = &q.plan.kind {
            if !w.crafting.recipes_offered {
                let q = self.queue.pop_front().expect("the front");
                self.early.push(Settled {
                    plugin: q.plugin,
                    id: q.id,
                    action: q.plan.kind.name(),
                    result: Err("no_recipes".into()),
                });
                return;
            }
            if self
                .recipes_asked
                .get(&q.plugin)
                .is_some_and(|t| now - t < RECIPE_QUERY_SECS)
            {
                return;
            }
        }
        // An answer: only to a question still open, and only by the plugin it was told to.
        if let Kind::Confirm { context, .. } = &q.plan.kind {
            let open = w.crafting.questions.iter().any(|x| x.context == *context)
                || w.plugin_questions
                    .questions
                    .iter()
                    .any(|x| x.context == *context);
            let why = if !open {
                Some("no_such_question")
            } else if self.questions.get(context).map(|(p, _)| p) != Some(&q.plugin) {
                Some("not_yours")
            } else {
                None
            };
            if let Some(why) = why {
                let q = self.queue.pop_front().expect("the front");
                self.early.push(Settled {
                    plugin: q.plugin,
                    id: q.id,
                    action: q.plan.kind.name(),
                    result: Err(why.into()),
                });
                return;
            }
        }
        // An answer to a question put to the character: only while it is open, and only the first
        // plugin's.
        if let Kind::Answer { context, .. } = &q.plan.kind {
            if w.character_questions.get(*context).is_none()
                || self.put_answers.contains_key(context)
            {
                let q = self.queue.pop_front().expect("the front");
                self.early.push(Settled {
                    plugin: q.plugin,
                    id: q.id,
                    action: q.plan.kind.name(),
                    result: Err("no_such_question".into()),
                });
                return;
            }
        }
        // An item given or used up since it was asked about: the client would wait for the server's
        // word on it for good.
        if let Kind::Give { item, .. } = &q.plan.kind {
            if w.weenie(*item).is_none() {
                let q = self.queue.pop_front().expect("the front");
                self.early.push(Settled {
                    plugin: q.plugin,
                    id: q.id,
                    action: q.plan.kind.name(),
                    result: Err("item_gone".into()),
                });
                return;
            }
        }
        let Some(mut q) = self.queue.pop_front() else {
            return;
        };
        if let Kind::Answer { context, .. } = &q.plan.kind {
            self.put_answers
                .entry(*context)
                .or_insert_with(|| q.plugin.clone());
        }
        let mut request = 0;
        if let Kind::Recipes(items) = &q.plan.kind {
            self.last_request = self.last_request.wrapping_add(1).max(1);
            request = self.last_request;
            self.recipes_asked.insert(q.plugin.clone(), now);
            q.plan.requests = vec![UiRequest::RecipeQuery {
                request,
                items: items.clone(),
            }];
        }
        if matches!(q.plan.kind, Kind::UseOn { .. }) {
            self.last_combiner = Some(q.plugin.clone());
        }
        if matches!(
            q.plan.kind,
            Kind::Give { .. } | Kind::Use(_) | Kind::UseShortcut(_) | Kind::UseOn { .. }
        ) {
            self.last_actor = Some(q.plugin.clone());
        }
        // Spells are cast in magic stance, as the spell bar is only there in it; the server lets
        // a cast in any other stance end with nothing cast, so it is not sent.
        if matches!(q.plan.kind, Kind::Cast(_))
            && frame.view.combat_mode() != pyreal_client_contract::combat_mode::MAGIC
        {
            self.early.push(Settled {
                plugin: q.plugin.clone(),
                id: q.id,
                action: q.plan.kind.name(),
                result: Err("not_in_magic_mode".into()),
            });
            return;
        }
        let mut base = baseline(&q.plan.kind, frame);
        base.request = request;
        if let (Kind::Cast(id), false) = (&q.plan.kind, of_rynthsuite(&q.plugin)) {
            base.missing_components = missing_components(*id, frame);
        }
        self.sent = Some(self.send(q, base, frame));
    }

    /// Hand `q`'s requests to the client.
    fn send(&mut self, q: Queued, base: Baseline, frame: &mut HookFrame<'_>) -> Sent {
        let now = frame.local_time;
        tracing::debug!(target: "dereth::plugin::actions", "{} {} {} sent: {:?}",
            q.plugin, q.id, q.plan.kind.name(), q.plan.requests);
        // Each request carries the action's id, so the lines the client prints as it carries
        // them out name the action.
        let mark = action_mark(q.id);
        for r in &q.plan.requests {
            frame.request_marked(r.clone(), mark);
        }
        if !q.plan.requests.is_empty() {
            if self.sent_by.len() == SENT_BY {
                self.sent_by.pop_front();
            }
            self.sent_by.push_back((q.id, q.plugin.clone()));
        }
        if matches!(q.plan.kind, Kind::Attack(_)) {
            self.last_attacker = Some(q.plugin.clone());
        }
        if matches!(q.plan.kind, Kind::Give { .. }) && is_own(&q.plugin) {
            self.last_own_give = Some(now);
        }
        if of_rynthsuite(&q.plugin) {
            match &q.plan.kind {
                Kind::CombatMode(fight) => self.ours.stance = Some((*fight, now)),
                Kind::Cast(spell) => {
                    let target = q.plan.requests.iter().find_map(|r| match r {
                        UiRequest::Select(t) => Some(*t),
                        _ => None,
                    });
                    self.open_cast = Some(OpenCast {
                        id: q.id,
                        spell: *spell,
                        target,
                        at: now,
                        counted: false,
                        answered: None,
                    });
                }
                Kind::Use(id) if frame.world.weenie(*id).is_some_and(|w| w.is_corpse()) => {
                    self.ours.corpses = self.ours.corpses.wrapping_add(1);
                }
                Kind::Use(_)
                | Kind::UseShortcut(_)
                | Kind::UseOn { .. }
                | Kind::Wield(_)
                | Kind::WieldOffHand(_) => self.ours.item = Some(now),
                _ => {}
            }
        }
        Sent {
            q,
            at: now,
            frames: 0,
            locked: false,
            base,
            error: None,
            begun: Begun::default(),
            salvaged: None,
        }
    }
}

/// A skill's advancement class at which it counts as trained (untrained is 1).
const SAC_TRAINED: u32 = 2;

/// A skill's advancement class (0 when the character has no such skill).
pub(crate) fn skill_class(frame: &HookFrame<'_>, skill: u32) -> i64 {
    frame
        .view
        .skill_advancement(skill)
        .map_or(0, |a| i64::from(a.sac))
}

fn skill_level(frame: &HookFrame<'_>, skill: u32) -> i64 {
    frame
        .view
        .skills()
        .iter()
        .find(|s| s.id == skill)
        .map_or(0, |s| i64::from(s.level))
}

fn baseline(kind: &Kind, frame: &HookFrame<'_>) -> Baseline {
    let w = frame.world;
    let view = frame.view;
    let mut b = Baseline {
        busy: w.magic.busy_count,
        ..Baseline::default()
    };
    match kind {
        Kind::Appraise(id) => b.delivery = w.appraisal.delivery(*id),
        Kind::Split { item, .. } | Kind::Merge { item, .. } | Kind::Give { item, .. } => {
            b.stack = w
                .weenie(*item)
                .and_then(|x| x.pwd.stack_size)
                .map_or(1, u32::from);
        }
        Kind::RaiseSkill(s) => b.level = skill_level(frame, *s),
        Kind::TrainSkill(s) => b.level = skill_class(frame, *s),
        Kind::RaiseAttribute(a) => {
            b.level = view
                .attribute_advancement(*a, false)
                .map_or(0, |x| i64::from(x.value));
        }
        Kind::RaiseVital(v) => {
            b.level = view
                .attribute_advancement(*v, true)
                .map_or(0, |x| i64::from(x.value));
        }
        Kind::FellowshipOpenness => {
            b.fellowship_open = view.fellowship().map(|f| f.open_fellow);
        }
        _ => {}
    }
    b
}

/// Refusals of something the character said, not did: a tell to someone who is not there, a
/// channel joined, left or not listened to, a chat emote out of place, a message blocked by a
/// squelch, the hear list, a gag, and the notice that someone told is away. Each answers the
/// line that was said, so none settles an action, whatever is waiting when it comes.
const SAID: &[u32] = &[
    0x0042, 0x0044, // a chat emote in combat, or not standing
    0x0422, 0x0423, 0x0424,
    0x0425, // a channel that does not exist, or is not the character's
    0x051B, 0x051C, 0x051D, // a channel entered, left; chat on the network
    0x051F, // a message blocked by a squelch
    0x0520, 0x0521, 0x0522, 0x0524, // the hear list
    0x052B, // the one told is not there
    0x0533, 0x0534, // booted from allegiance chat
    0x0548, // channels while gagged
    0x0551, // not listening to a channel
    0x055E, // the one told is away
    0x057D, 0x057E, 0x057F, 0x0580, 0x0581, 0x0582, 0x0583, // gags
];

/// Notices of what someone else did, or that something worked: the protection a monster's attack
/// ran into, a spell of another's that failed on the character, a patron or a fellowship's leader
/// changing things, a lifestone or a portal linked. None refuses anything.
const NOTICES: &[u32] = &[
    0x0497, // the patron broke the allegiance
    0x049D, 0x04A1, // linked with a lifestone, a portal
    0x04F1, 0x04F2, // a player killer again, or for now no longer
    0x04F4, 0x04F5, 0x04F6, 0x04F7, 0x04F8, 0x04F9, // another's spell fails on the character
    0x0502, 0x0503, // the lifestone's or a portal's protection from an attack
    0x0504, // no longer a player killer
    0x050B, 0x050C, 0x050D, 0x050E, // the fellowship opened, closed, or has another leader
];

/// The notice that the character teleported, which can come before the answer to the use of a
/// portal. It answers no plugin's action; RynthSuite's own read it as they always have.
const TELEPORTED: u32 = 0x003C;

/// Whether `code` refuses what the character asked for, in an action of RynthSuite's own
/// (`suite`) or of a plugin's.
fn refuses(code: u32, suite: bool) -> bool {
    !SAID.contains(&code) && !NOTICES.contains(&code) && (suite || code != TELEPORTED)
}

/// The server's refusal of the request this action made, if one came this frame. A refusal
/// carries no word of which request it answers but its object and its kind: one naming an object
/// (an inventory request or a trade add refused) is this action's only when the object is one of
/// `objects`; one of something the character said ([`SAID`]) is no action's, nor is a notice
/// ([`NOTICES`], [`TELEPORTED`]). A late or stray refusal is left in the frame's log and settles nothing. A
/// refusal naming an object with no reason takes the reason the server gave with its
/// acknowledgement in the same frame.
fn refused(frame: &HookFrame<'_>, suite: bool, objects: &[ObjectId]) -> Option<String> {
    refused_among(frame.outcomes, suite, objects)
}

/// [`refused`], among `outcomes` alone.
fn refused_among(outcomes: &[Outcome], suite: bool, objects: &[ObjectId]) -> Option<String> {
    let acknowledged = outcomes.iter().find_map(|o| match *o {
        Outcome::UseDone { failure } if failure != 0 => Some(failure),
        _ => None,
    });
    outcomes.iter().find_map(|o| match *o {
        Outcome::AttemptFailed { object, reason } | Outcome::TradeFailed { object, reason }
            if objects.contains(&object) =>
        {
            let reason = if reason == 0 {
                acknowledged.unwrap_or(0)
            } else {
                reason
            };
            Some(format!("refused (0x{reason:04X})"))
        }
        Outcome::WeenieError { code }
            if refuses(code, suite) && !ends_an_attack(outcomes, code) =>
        {
            Some(format!("refused (0x{code:04X})"))
        }
        _ => None,
    })
}

/// Whether `code` came with the end of an attack, and so answers the attack: its cancelling, said
/// again after it, or why the server refused it, just before it. A use, a cast or a wield that
/// cuts an attack short hears both before its own answer.
fn ends_an_attack(outcomes: &[Outcome], code: u32) -> bool {
    let over = Outcome::AttackDone {
        error: ACTION_CANCELLED,
    };
    if code == ACTION_CANCELLED {
        return outcomes.contains(&over);
    }
    outcomes
        .windows(2)
        .any(|w| w[0] == Outcome::WeenieError { code } && w[1] == over)
}

/// The server's word that a friend add cannot be done, as its refusal: that the character it
/// names does not exist, in the transient line a server says it with as the game's own did or the
/// chat line (of the default type) another says it in, or that it names the character itself, in
/// a chat line. None names the character, so it is the add's that is out: a friend add waits its
/// turn with the actions the server is busy with, one out at a time.
fn no_such_character(frame: &HookFrame<'_>) -> Option<String> {
    frame.chat.iter().find_map(|m| {
        let said = match m.feedback.kind {
            FeedbackKind::ServerTransient => m.body == "That character does not exist.",
            FeedbackKind::Ordinary => {
                u32::from(m.ty) == pyreal_client_model::chat::text_type::DEFAULT
                    && (m.body == "That character does not exist"
                        || m.body == "Sorry, but you can't be friends with yourself.")
            }
            _ => false,
        };
        said.then(|| format!("refused ({})", m.body))
    })
}

/// What a refusal of a buy or a sale may name: the items the plan's requests name, the vendor, and
/// the character itself (the server refuses a whole transaction as a failed save of the
/// character, giving the reason with its acknowledgement).
fn trade_objects(requests: &[UiRequest], frame: &HookFrame<'_>) -> Vec<ObjectId> {
    requests
        .iter()
        .filter_map(|r| match *r {
            UiRequest::VendorAddToBuyList { item, .. }
            | UiRequest::VendorSetObjectStackSize { item, .. }
            | UiRequest::VendorAddToSell { item } => Some(item),
            _ => None,
        })
        .chain(frame.world.shop.vendor_id)
        .chain(frame.world.player)
        .collect()
}

/// A use acknowledgement this frame: `Ok` for success, `Err` with the reason.
fn use_done(frame: &HookFrame<'_>) -> Option<Result<Value, String>> {
    frame.outcomes.iter().find_map(|o| match *o {
        Outcome::UseDone { failure: 0 } => Some(Ok(Value::Nil)),
        Outcome::UseDone { failure } => Some(Err(format!("failed (0x{failure:04X})"))),
        _ => None,
    })
}

/// Whether a chat line is the character's own, saying a spell's words.
fn says_spell_words(m: &ChatMessage) -> bool {
    m.spell_words && m.body.starts_with("You say, ")
}

/// Whether using `item` on something casts the item's own spell: a caster in the character's hand.
fn casts_its_spell(item: ObjectId, frame: &HookFrame<'_>) -> bool {
    frame.world.weenie(item).is_some_and(|x| {
        x.pwd.wielder_id.is_some()
            && x.pwd.wielder_id == frame.world.player
            && x.pwd.obj_type & pyreal_rules::weenie::item_type::CASTER != 0
    })
}

/// How a plugin's cast ended this frame. An acknowledgement of 0 says only that the server is done
/// with it: a refusal comes before it, as an error or in words, a transient line. A line that comes
/// once the character said the spell's words is about something else; a caster's own spell has no
/// words, so there every line counts. RynthSuite's casts are read by [`refused_then_done`].
fn plugin_cast_done(
    s: &mut Sent,
    frame: &HookFrame<'_>,
    objects: &[ObjectId],
) -> Option<Result<Value, String>> {
    for m in frame.chat {
        if says_spell_words(m) {
            s.begun.spoken = true;
        } else if m.feedback.kind == FeedbackKind::ServerTransient && !s.begun.spoken {
            s.begun.said = Some(m.body.trim().to_owned());
        }
    }
    let Some(end) = frame
        .outcomes
        .iter()
        .position(|o| matches!(o, Outcome::UseDone { .. }))
    else {
        return refused(frame, false, objects).map(Err);
    };
    let ended = use_done(frame)?;
    Some(ended.and_then(|done| {
        if let Some(why) = refused_among(&frame.outcomes[..end], false, objects) {
            return Err(why);
        }
        match &s.begun {
            Begun {
                spoken: false,
                said: Some(words),
            } => Err(format!("refused ({words})")),
            _ => Ok(done),
        }
    }))
}

/// A GDLE server's refusal of RynthSuite's cast: the reason, then an acknowledgement of 0 right
/// after it.
fn refused_then_done(frame: &HookFrame<'_>) -> Option<Result<Value, String>> {
    frame.outcomes.windows(2).find_map(|w| match *w {
        [Outcome::WeenieError { code }, Outcome::UseDone { failure: 0 }] if refuses(code, true) => {
            Some(Err(format!("refused (0x{code:04X})")))
        }
        _ => None,
    })
}

/// A use or a cast the client did not send: by the first frame after it was asked for, the
/// client's count of uses awaiting acknowledgement has not risen and no item was taken.
fn client_refused(s: &Sent, frame: &HookFrame<'_>) -> Option<Result<Value, String>> {
    (s.frames == 1 && !s.locked && frame.world.magic.busy_count <= s.base.busy).then(|| {
        Err(if s.base.missing_components {
            "the client rejected the request because spell components are missing".to_owned()
        } else {
            CLIENT_REFUSED.to_owned()
        })
    })
}

/// How an action fails that the client's own checks kept from the server.
const CLIENT_REFUSED: &str = "refused by the client";

/// Whether the character carries too few of the components the spell needs, as the cast checks.
fn missing_components(spell: u32, frame: &HookFrame<'_>) -> bool {
    let w = frame.world;
    let table = w.magic.spell_table.as_ref();
    table
        .and_then(|t| t.spells.get(&spell))
        .is_some_and(|base| w.missing_component(base).is_some())
}

/// An action the client's own check, `why`, kept it from sending, by the first frame after it was
/// asked for. RynthSuite's own actions run out their time instead, as they always have.
fn not_sent(s: &Sent, why: &str) -> Option<Result<Value, String>> {
    (s.frames == 1 && !of_rynthsuite(&s.q.plugin))
        .then(|| Err(format!("refused by the client ({why})")))
}

/// An attack's state this frame. The server answers an attack request with no message of its
/// own: a swing ends with attack-done, `0` when the sequence goes on (the next swing is announced
/// by commence-attack) and `ActionCancelled` (`0x0036`) when the sequence ends, which is also how
/// a refused attack ends, after the refusal. A request made while a sequence runs joins it, and is
/// answered by that sequence's next swing. So: done on a swing ended or begun, or on the end of
/// the sequence with no refusal; refused with the refusal's code; refused by the client when the
/// client neither charged nor sent it, or gave up charging it.
///
/// The swing goes at whatever is selected when the power bar reaches the power, so it is the
/// attack's only while `target` is the selection: one whose target stops being selected before
/// it is answered (the target fell and its body went, and the client's automatic targeting
/// picked the next monster, or the player picked something) fails as [`TARGET_GONE`], and its
/// swing is dropped, or cancelled if it went out, never left to land on something else.
fn attack(s: &mut Sent, frame: &HookFrame<'_>, target: ObjectId) -> Option<Result<Value, String>> {
    let c = &frame.world.combat;
    let charging_or_sent = c.build_in_progress || c.attack_server_response_pending;
    for o in frame.outcomes {
        match *o {
            Outcome::WeenieError { code } if refuses(code, of_rynthsuite(&s.q.plugin)) => {
                s.error = Some(code);
            }
            // How the attack ended, for a plugin that wants to know: a sequence the server ended
            // (`done`), the next swing begun (`commenced`), or the sequence cancelled with no
            // refusal (`cancelled`: often the target already fell, or was out of reach).
            Outcome::AttackDone { error: 0 } => {
                return Some(Ok(Value::map().with("ended", "done")));
            }
            Outcome::AttackCommenced => {
                return Some(Ok(Value::map().with("ended", "commenced")));
            }
            Outcome::AttackDone {
                error: ACTION_CANCELLED,
            } => {
                return Some(match s.error {
                    Some(code) => Err(format!("refused (0x{code:04X})")),
                    None => Ok(Value::map().with("ended", "cancelled")),
                });
            }
            Outcome::AttackDone { error } => return Some(Err(format!("failed (0x{error:04X})"))),
            _ => {}
        }
    }
    let waiting = charging_or_sent || c.attack_when_response_received;
    if waiting && frame.world.selected != Some(target) {
        return Some(Err(TARGET_GONE.to_owned()));
    }
    if charging_or_sent {
        s.locked = true;
        return None;
    }
    (s.locked || s.frames >= 2).then(|| Err("refused by the client".to_owned()))
}

/// `ActionCancelled`: the end of an attack sequence.
const ACTION_CANCELLED: u32 = 0x0036;

/// How an attack fails whose target stopped being the selection before it was answered.
pub const TARGET_GONE: &str = "target_gone";

/// The in-flight action's state this frame: `Some` once it has ended.
#[allow(clippy::too_many_lines)]
fn check(s: &mut Sent, frame: &HookFrame<'_>) -> Option<Result<Value, String>> {
    let w = frame.world;
    let view = frame.view;
    let player = w.player;
    let weenie = |id: ObjectId| w.weenie(id);
    let suite = of_rynthsuite(&s.q.plugin);
    let container_of = |id: ObjectId| weenie(id).and_then(|x| x.pwd.container_id);
    let stack_of = |id: ObjectId| {
        weenie(id)
            .and_then(|x| x.pwd.stack_size)
            .map_or(1, u32::from)
    };
    // An item request: done when the item is where it was sent, or when the client's lock,
    // taken for it, is released with no refusal; refused by the client itself when the lock was
    // never taken and nothing happened.
    let item_request = |s: &mut Sent, item: ObjectId, arrived: bool| {
        if arrived {
            return Some(Ok(Value::Nil));
        }
        if let Some(r) = refused(frame, suite, &[item]) {
            return Some(Err(r));
        }
        let held = !w.request_lock.is_idle();
        let waiting = weenie(item).is_some_and(|x| x.waiting);
        if held || waiting {
            s.locked = true;
            return None;
        }
        if s.locked {
            Some(Ok(Value::Nil))
        } else {
            Some(Err("refused by the client".into()))
        }
    };
    match s.q.plan.kind.clone() {
        Kind::Select(id) => (w.selected == Some(id)).then_some(Ok(Value::Nil)),
        Kind::ClearSelection => w.selected.is_none().then_some(Ok(Value::Nil)),
        Kind::CloseContainer(id) => (w.ground_object != Some(id)).then_some(Ok(Value::Nil)),
        Kind::SetShortcut(slot, item) => {
            (w.player_system.shortcut_at(slot) == item).then_some(Ok(Value::Nil))
        }
        Kind::Inscribe(_) | Kind::FillComponents | Kind::SetOption(..) if matches!(s.q.plan.kind, Kind::SetOption(o, v) if view.player_option(o) != v) => {
            None
        }
        Kind::Inscribe(_) | Kind::FillComponents | Kind::SetOption(..) | Kind::AppraiseAll => {
            Some(Ok(Value::Nil))
        }
        Kind::Appraise(id) => {
            (w.appraisal.delivery(id) > s.base.delivery).then(|| Ok(crate::reads::appraisal(w, id)))
        }
        Kind::Recipes(_) => w.crafting.answer(s.base.request).map(|a| {
            use pyreal_protocol::admin::RecipeAnswerStatus as A;
            match a.status {
                A::Answered => Ok(crate::reads::recipes(a)),
                A::TooSoon => Err("too_soon".to_owned()),
                A::NotHeld => Err("not_held".to_owned()),
            }
        }),
        Kind::Confirm { context, .. } => {
            (!w.crafting.questions.iter().any(|q| q.context == context)
                && !w
                    .plugin_questions
                    .questions
                    .iter()
                    .any(|q| q.context == context))
            .then_some(Ok(Value::Nil))
        }
        // Settled when the question ends: by this answer, or first by the player's or the
        // server's.
        Kind::Answer { context, .. } => {
            let q = &w.character_questions;
            if q.get(context).is_some() {
                return None;
            }
            Some(match q.ended.iter().rev().find(|e| e.context == context) {
                // Only the first plugin's answer goes out, so a plugin's ending is this one.
                Some(e) if e.by == pyreal_client_model::questions::Ender::Plugin => Ok(Value::Nil),
                _ => Err("no_such_question".to_owned()),
            })
        }
        Kind::UseOn { item, target } => {
            let on = [item, target];
            let ended = if !suite && casts_its_spell(item, frame) {
                plugin_cast_done(s, frame, &on)
            } else {
                use_done(frame).or_else(|| refused(frame, suite, &on).map(Err))
            };
            if ended.is_some() {
                return ended;
            }
            // Sent only when the client counts a use awaiting the server; one it answered itself
            // by moving or wielding the item, or never sent, used nothing on the target.
            if frame.world.magic.busy_count > s.base.busy {
                s.locked = true;
            }
            (!s.locked && s.frames >= 1).then(|| Err("refused by the client".to_owned()))
        }
        Kind::Use(id) | Kind::UseShortcut(id) => {
            if let Some(r) = use_done(frame) {
                return Some(r);
            }
            let on = vec![id];
            if let Some(r) = refused(frame, suite, &on) {
                return Some(Err(r));
            }
            // A use the client answers itself by moving the item (into the pack, onto the body).
            if w.request_lock.object == Some(id) {
                s.locked = true;
            } else if s.locked && w.request_lock.is_idle() {
                return Some(Ok(Value::Nil));
            }
            client_refused(s, frame)
        }
        Kind::CombatMode(fight) => {
            let in_combat = view.combat_mode() != pyreal_client_contract::combat_mode::NONCOMBAT;
            (in_combat == fight).then(|| Ok(Value::from(view.combat_mode())))
        }
        Kind::Attack(target) => attack(s, frame, target),
        Kind::CancelAttack => Some(Ok(Value::Nil)),
        Kind::Cast(_) => {
            let ended = if suite {
                refused_then_done(frame)
                    .or_else(|| use_done(frame))
                    .or_else(|| refused(frame, suite, &[]).map(Err))
            } else {
                plugin_cast_done(s, frame, &[])
            };
            if ended.is_some() {
                return ended;
            }
            // The client's own refusal of the target, said in chat, goes with the answer.
            client_refused(s, frame).map(|r| {
                r.map_err(|why| {
                    frame
                        .chat
                        .iter()
                        .find(|l| l.body.starts_with("This spell cannot be cast on"))
                        .map_or(why.clone(), |l| format!("{why}: {}", l.body.trim()))
                })
            })
        }
        // A salvage takes no use the client counts, and the server's answer is the items gone
        // into bags, its result (with items it would not take left in the pack), or a use
        // acknowledgement or a refusal.
        // The tool's use opens the panel on the client alone: the server is told nothing.
        Kind::OpenSalvage(tool) => {
            let panel = frame.view.salvage_list();
            (panel.visible && panel.tool == Some(tool)).then_some(Ok(Value::Nil))
        }
        Kind::Salvage(items) => {
            if let Some(r) = use_done(frame) {
                return Some(r);
            }
            if let Some(r) = refused(frame, suite, &items) {
                return Some(Err(r));
            }
            let held = crate::observe::held_items(frame);
            let gone = items.iter().all(|i| !held.contains_key(&i.0));
            if frame.outcomes.contains(&Outcome::Salvaged) {
                s.salvaged.get_or_insert(frame.local_time);
            }
            let settled = s
                .salvaged
                .is_some_and(|t| frame.local_time - t >= SALVAGE_SETTLE_SECS);
            (s.frames > 1 && (gone || settled)).then_some(Ok(Value::Nil))
        }
        Kind::Move { item, container } => {
            let arrived = container_of(item) == Some(container)
                || (Some(container) == player
                    && weenie(item)
                        .is_some_and(|x| crate::reads::holder(x.pwd.wielder_id).is_none())
                    && container_of(item)
                        .is_some_and(|c| c == container || container_of(c) == Some(container))
                    && s.frames > 1
                    && !weenie(item).is_some_and(|x| x.waiting));
            item_request(s, item, arrived)
        }
        Kind::Split { item, .. } | Kind::Merge { item, .. } | Kind::Give { item, .. } => {
            let changed = weenie(item).is_none() || stack_of(item) < s.base.stack;
            item_request(s, item, changed)
        }
        Kind::Drop(item) => {
            let on_ground = weenie(item).is_none_or(|x| {
                crate::reads::holder(x.pwd.container_id).is_none()
                    && crate::reads::holder(x.pwd.wielder_id).is_none()
                    && !x.waiting
            }) && s.frames > 1;
            item_request(s, item, on_ground)
        }
        Kind::Wield(item) => {
            let worn = player.is_some() && weenie(item).and_then(|x| x.pwd.wielder_id) == player;
            item_request(s, item, worn)
        }
        Kind::WieldOffHand(item) => {
            let there = player.is_some()
                && weenie(item).is_some_and(|x| {
                    x.pwd.wielder_id == player && x.pwd.location == Some(loc::SHIELD)
                });
            item_request(s, item, there)
        }
        Kind::VendorBuy | Kind::VendorSell | Kind::OrderBuy(_) | Kind::OrderSell(_) => {
            if let Some(r) = refused(frame, suite, &trade_objects(&s.q.plan.requests, frame)) {
                return Some(Err(r));
            }
            if !w.request_lock.is_idle() {
                s.locked = true;
                return None;
            }
            Some(if s.locked {
                Ok(Value::Nil)
            } else {
                Err("refused by the client".into())
            })
        }
        Kind::VendorClose | Kind::OrderClose(_) => (!w.shop.is_open()).then_some(Ok(Value::Nil)),
        Kind::TradeOpen(with) => {
            if view.trade().open {
                return Some(Ok(Value::Nil));
            }
            refused(frame, suite, &[with]).map(Err)
        }
        Kind::TradeAdd(item) => {
            if view.trade().self_rows.iter().any(|r| r.item == item) {
                return Some(Ok(Value::Nil));
            }
            refused(frame, suite, &[item]).map(Err)
        }
        Kind::TradeAccept => view.trade().accepted.then_some(Ok(Value::Nil)),
        Kind::TradeDecline => (!view.trade().accepted).then_some(Ok(Value::Nil)),
        Kind::TradeReset => view.trade().self_rows.is_empty().then_some(Ok(Value::Nil)),
        Kind::TradeClose => (!view.trade().open).then_some(Ok(Value::Nil)),
        Kind::FellowshipCreate => view.fellowship().is_some().then_some(Ok(Value::Nil)),
        Kind::FellowshipQuit => view.fellowship().is_none().then_some(Ok(Value::Nil)),
        Kind::FellowshipRecruit(t) => view
            .fellowship()
            .is_some_and(|f| f.members.iter().any(|m| m.id == t))
            .then_some(Ok(Value::Nil))
            .or_else(|| refused(frame, suite, &[t]).map(Err))
            .or_else(|| {
                // The client invites only a player it knows, into a fellowship the character is
                // in; for any other it sends nothing, and the failure names the check.
                let why = if w.fellowship.is_none() {
                    "not in a fellowship"
                } else if !weenie(t).is_some_and(|x| x.is_player()) {
                    "not a player"
                } else {
                    return None;
                };
                not_sent(s, why)
            }),
        Kind::FellowshipDismiss(t) => (!view
            .fellowship()
            .is_some_and(|f| f.members.iter().any(|m| m.id == t)))
        .then_some(Ok(Value::Nil)),
        Kind::FellowshipLeader(t) => view
            .fellowship()
            .is_some_and(|f| f.leader == t)
            .then_some(Ok(Value::Nil))
            .or_else(|| {
                // The client hands the leadership only to another member of the character's
                // fellowship; for any other it sends nothing, and the failure names the check.
                let why = match &w.fellowship {
                    None => "not in a fellowship",
                    Some(_) if player == Some(t) => "the character itself",
                    Some(f) if !f.members.contains_key(&t) => "not a member",
                    Some(_) => return None,
                };
                not_sent(s, why)
            }),
        Kind::FellowshipOpenness => {
            let now = view.fellowship().map(|f| f.open_fellow);
            (now != s.base.fellowship_open).then_some(Ok(Value::Nil))
        }
        Kind::FriendAdd(name) => view
            .friends()
            .iter()
            .any(|f| f.name.eq_ignore_ascii_case(&name))
            .then_some(Ok(Value::Nil))
            .or_else(|| refused(frame, suite, &[]).map(Err))
            .or_else(|| no_such_character(frame).map(Err)),
        Kind::FriendRemove(t) => {
            (!view.friends().iter().any(|f| f.id == t)).then_some(Ok(Value::Nil))
        }
        Kind::RaiseSkill(skill) => {
            (skill_level(frame, skill) > s.base.level).then_some(Ok(Value::Nil))
        }
        Kind::TrainSkill(skill) => {
            (skill_class(frame, skill) > s.base.level).then_some(Ok(Value::Nil))
        }
        // Settled once the server takes the contract away.
        Kind::AbandonContract(id) => {
            (!w.contract_trackers().contains_key(&id)).then_some(Ok(Value::Nil))
        }
        Kind::RaiseAttribute(a) => (view
            .attribute_advancement(a, false)
            .map_or(0, |x| i64::from(x.value))
            > s.base.level)
            .then_some(Ok(Value::Nil)),
        Kind::RaiseVital(v) => (view
            .attribute_advancement(v, true)
            .map_or(0, |x| i64::from(x.value))
            > s.base.level)
            .then_some(Ok(Value::Nil)),
    }
}

/// The requests that put `items` in the open salvage panel and salvage them from it, as a
/// player's drags and its button do.
fn panel_salvage(
    panel: &pyreal_client_contract::panels::salvage::SalvageListView,
    items: &[ObjectId],
) -> Result<Vec<UiRequest>, CallError> {
    if !panel.visible || panel.tool.is_none() {
        return Err(CallError::Failed(
            "items.salvage: the salvage panel isn't open".into(),
        ));
    }
    let mut requests = vec![UiRequest::SalvageList(SalvageAction::Clear)];
    requests.extend(
        items
            .iter()
            .map(|i| UiRequest::SalvageList(SalvageAction::Add(*i))),
    );
    requests.push(UiRequest::SalvageList(SalvageAction::Submit));
    Ok(requests)
}

#[cfg(test)]
mod tests {
    use super::{cancel_attack, option_named, panel_salvage, ActionQueue, Baseline, Begun};
    use super::{Kind, Sent};
    use pyreal_automation::ActionKind;
    use pyreal_client_contract::panels::salvage::{SalvageAction, SalvageListView};
    use pyreal_client_contract::view::PlayerOption;
    use pyreal_client_contract::UiRequest;
    use pyreal_primitives::ObjectId;

    #[test]
    fn the_engine_never_gives_up_on_an_action_before_the_queue_does() {
        // Uses, casts and stance changes wait RynthAi's own times, and on running out the
        // engine has the queue let go of the action (`ActionQueue::drop_action`).
        let o = ObjectId(1);
        for (kind, engine) in [
            (Kind::Attack(o), ActionKind::Attack),
            (Kind::CancelAttack, ActionKind::Attack),
            (
                Kind::Move {
                    item: o,
                    container: o,
                },
                ActionKind::PickUp,
            ),
            (Kind::Merge { item: o, target: o }, ActionKind::PickUp),
            (Kind::Give { item: o, target: o }, ActionKind::Give),
            (Kind::VendorSell, ActionKind::Vendor),
            (Kind::VendorBuy, ActionKind::Vendor),
            (Kind::TradeOpen(o), ActionKind::Trade),
            (Kind::TradeAccept, ActionKind::Trade),
        ] {
            let engine = engine.default_timeout().as_secs_f64();
            assert!(kind.timeout() < engine, "{kind:?}: {engine} s");
        }
    }

    #[test]
    fn rynthsuites_gives_wait_out_the_give_interval_and_other_plugins_gives_dont() {
        let give = Kind::Give {
            item: ObjectId(1),
            target: ObjectId(2),
        };
        let mut q = ActionQueue::default();
        q.set_own_give_gap(0.5);
        assert!(
            !q.own_give_waits("pyreal.metas", &give, 10.0),
            "none given yet"
        );
        q.last_own_give = Some(10.0);
        assert!(q.own_give_waits("pyreal.metas", &give, 10.4));
        assert!(!q.own_give_waits("pyreal.metas", &give, 10.5));
        assert!(
            !q.own_give_waits("someone.helper", &give, 10.1),
            "a plugin's give goes at the server's pace"
        );
        assert!(
            !q.own_give_waits("pyreal.metas", &cancel_attack().kind, 10.1),
            "only gives wait"
        );
        q.set_own_give_gap(0.0);
        assert!(!q.own_give_waits("pyreal.metas", &give, 10.0));
    }

    #[test]
    fn a_plugins_wield_wears_armor_whole_and_rynthsuites_does_not() {
        use pyreal_client_contract::view::InventoryIntent;
        let wield = |wear_armor| {
            UiRequest::Inventory(InventoryIntent::Wield {
                item: ObjectId(1),
                wear_armor,
            })
        };
        for (plugin, whole) in [
            ("someone.helper", true),
            (crate::automation::NATIVE, false),
            (crate::automation::metas::RUNNER, false),
        ] {
            let mut q = ActionQueue::default();
            let plan = super::Plan {
                kind: Kind::Wield(ObjectId(1)),
                requests: vec![wield(true)],
                domain: None,
                gesture_only: false,
            };
            q.push(plugin, plan, 0.0).expect("queued");
            assert_eq!(q.queue[0].plan.requests, [wield(whole)], "{plugin}");
        }
    }

    #[test]
    fn an_unsent_fellowship_action_fails_at_once_for_a_plugin_and_not_for_rynthsuite() {
        for (plugin, fails) in [
            ("someone.helper", true),
            (crate::automation::NATIVE, false),
            (crate::automation::metas::RUNNER, false),
        ] {
            let mut q = ActionQueue::default();
            q.push(plugin, cancel_attack(), 0.0).expect("queued");
            let sent = Sent {
                q: q.queue.pop_front().expect("queued"),
                at: 0.0,
                frames: 1,
                locked: false,
                base: Baseline::default(),
                error: None,
                begun: Begun::default(),
                salvaged: None,
            };
            let why = super::not_sent(&sent, "not a player");
            assert_eq!(why.is_some(), fails, "{plugin}");
        }
    }

    #[test]
    fn an_action_dropped_leaves_the_queue_and_the_rest_stays() {
        let mut q = ActionQueue::default();
        let a = q.push("p", cancel_attack(), 0.0).expect("queued");
        let b = q.push("p", cancel_attack(), 0.0).expect("queued");
        let other = q.push("q", cancel_attack(), 0.0).expect("queued");
        assert!(!q.drop_action("q", a), "another's id is not dropped");
        assert!(q.drop_action("p", a));
        assert!(!q.drop_action("p", a), "only once");
        let ids: Vec<i64> = q.queue.iter().map(|x| x.id).collect();
        assert_eq!(ids, [b, other]);
        // The one in flight goes too, so the next may be sent.
        let sent = q.queue.pop_front().expect("b");
        q.sent = Some(Sent {
            q: sent,
            at: 0.0,
            frames: 0,
            locked: false,
            base: Baseline::default(),
            error: None,
            begun: Begun::default(),
            salvaged: None,
        });
        assert!(q.drop_action("p", b));
        assert!(q.sent.is_none());
        assert_eq!(q.queue.len(), 1);
    }

    #[test]
    fn a_salvage_through_the_panel_empties_it_puts_the_items_in_and_presses_salvage() {
        let shut = SalvageListView::default();
        assert!(panel_salvage(&shut, &[ObjectId(5)]).is_err());
        let open = SalvageListView {
            visible: true,
            tool: Some(ObjectId(9)),
            ..SalvageListView::default()
        };
        assert_eq!(
            panel_salvage(&open, &[ObjectId(5), ObjectId(6)]).expect("open"),
            [
                UiRequest::SalvageList(SalvageAction::Clear),
                UiRequest::SalvageList(SalvageAction::Add(ObjectId(5))),
                UiRequest::SalvageList(SalvageAction::Add(ObjectId(6))),
                UiRequest::SalvageList(SalvageAction::Submit),
            ]
        );
        assert_eq!(Kind::OpenSalvage(ObjectId(9)).name(), "items.open_salvage");
    }

    #[test]
    fn a_player_option_is_named_in_snake_case() {
        assert_eq!(
            option_named("view_combat_target"),
            Some(PlayerOption::ViewCombatTarget)
        );
        assert_eq!(option_named("ViewCombatTarget"), None);
        assert_eq!(option_named("no_such_option"), None);
    }
}
