//! What DreamWeave's Mule holds, counted down as the player buys from it.
//!
//! The answers are the ones its server's public source sends. A purchase that leaves some of a row:
//! each item and where it went, an empty failure naming the player, then the acknowledgement, and
//! no list. One that empties a row: the items, the list, the acknowledgement. A refused one: the
//! empty failure and the acknowledgement, with a list between them only when it owes one.

use super::*;
use pyreal_protocol::objects::{
    ItemCreateObject, ItemServerSaysContainId, ItemUseDone, ObjectCreatePayload,
};
use pyreal_protocol::trade::{ItemProfile, VendorInfo};

const MULE: ObjectId = ObjectId(0x800D_A672);
const SCARABS: ObjectId = ObjectId(0x8000_0101);
const SALVAGE: ObjectId = ObjectId(0x8000_0102);
const SCARAB_CLASS: u32 = 691;
const SALVAGE_CLASS: u32 = 20_983;
const FIRST_BOUGHT: u32 = 0x9000_0200;

/// A row as the Mule's list has it: the most a stack holds, or 0 for an item that doesn't stack.
fn row(id: ObjectId, class: u32, name: &str, held: i32, most: u16) -> ItemProfile {
    let stacks = most > 0;
    let mut header = pwd_header::VALUE;
    if stacks {
        header |= pwd_header::STACK_SIZE | pwd_header::MAX_STACK_SIZE;
    }
    let shown = u16::try_from(held).unwrap_or(u16::MAX).min(most.max(1));
    ItemProfile {
        amount: held,
        iid: id,
        pwd: Some(PublicWeenieDesc {
            header,
            name: name.to_owned(),
            wcid: class,
            obj_type: item_type::MISC,
            value: Some(u32::from(shown)),
            stack_size: stacks.then_some(shown),
            max_stack_size: stacks.then_some(most),
            ..PublicWeenieDesc::default()
        }),
    }
}

fn scarabs(held: i32) -> ItemProfile {
    let name = format!("Mana Scarab ({held} in vault)");
    row(SCARABS, SCARAB_CLASS, &name, held, 100)
}

fn salvage(held: i32) -> ItemProfile {
    let name = format!("Salvage (73) ({held} in vault)");
    row(SALVAGE, SALVAGE_CLASS, &name, held, 0)
}

fn list(items: Vec<ItemProfile>) -> VendorInfo {
    VendorInfo {
        items,
        ..a_shop(MULE, &[])
    }
}

/// The player at an open Mule holding `items`.
fn at_the_mule(items: Vec<ItemProfile>) -> HeadlessClient {
    let mut c = HeadlessClient::model();
    a_solvent_player(&mut c);
    // The failure is answered for the vendor the request was made of, so the client has to know it.
    put(c.world_mut(), MULE, "A Vault", PublicWeenieDesc::default());
    c.world_mut()
        .view_object_contents(PLAYER, &[], &mut RecordingSink::default());
    c.when(Inbound::message(&list(items)));
    c
}

fn buy(c: &mut HeadlessClient, item: ObjectId, split: i32) {
    c.when(Player::ui(UiRequest::VendorBuySingle { item, split }));
}

/// The item's description, which comes on a queue of its own.
fn describe(c: &mut HeadlessClient, id: u32, class: u32, stack: u16) {
    c.when(Inbound::world_view(&ItemCreateObject(
        ObjectCreatePayload {
            id: ObjectId(id),
            wdesc: PublicWeenieDesc {
                header: pwd_header::STACK_SIZE
                    | pwd_header::MAX_STACK_SIZE
                    | pwd_header::CONTAINER_ID,
                name: "Bought".into(),
                wcid: class,
                obj_type: item_type::MISC,
                stack_size: Some(stack),
                max_stack_size: Some(100),
                container_id: Some(PLAYER),
                ..PublicWeenieDesc::default()
            },
            ..ObjectCreatePayload::default()
        },
    )));
}

/// Where the item went.
fn into_the_pack(c: &mut HeadlessClient, id: u32) {
    c.when(Inbound::message(&ItemServerSaysContainId {
        item: ObjectId(id),
        container: PLAYER,
        slot: 0,
        container_properties: 0,
    }));
}

fn give(c: &mut HeadlessClient, id: u32, class: u32, stack: u16) {
    describe(c, id, class, stack);
    into_the_pack(c, id);
}

/// The end of an answer with no list.
fn no_list(c: &mut HeadlessClient) {
    c.when(Inbound::message(&a_refusal(PLAYER, 0)));
    done(c);
}

fn done(c: &mut HeadlessClient) {
    c.when(Inbound::message(&ItemUseDone { failure_type: 0 }));
}

/// The rows the Vendor window and the Mule page are given: names and counts.
fn shown(c: &HeadlessClient) -> Vec<(String, i32)> {
    pyreal_client_runtime::vendor_view::shop(c.view().world())
        .stock
        .into_iter()
        .map(|r| (r.name, r.amount))
        .collect()
}

fn a_row(name: &str, held: i32) -> Vec<(String, i32)> {
    vec![(name.to_owned(), held)]
}

#[test]
fn buying_part_of_one_stack_lowers_the_row() {
    let mut c = at_the_mule(vec![scarabs(1_295)]);
    // The server writes thousands with a comma.
    c.when(Inbound::message(&list(vec![row(
        SCARABS,
        SCARAB_CLASS,
        "Mana Scarab (1,295 in vault)",
        1_295,
        100,
    )])));
    buy(&mut c, SCARABS, 5);
    assert_eq!(
        shown(&c),
        a_row("Mana Scarab (1,295 in vault)", 1_295),
        "nothing is taken off before the server answers"
    );
    give(&mut c, FIRST_BOUGHT, SCARAB_CLASS, 5);
    no_list(&mut c);
    assert_eq!(shown(&c), a_row("Mana Scarab (1,290 in vault)", 1_290));
    let named = &c.view().world().weenie(SCARABS).expect("the row").pwd.name;
    assert_eq!(named, "Mana Scarab (1,290 in vault)", "its object as well");
}

#[test]
fn buying_a_whole_stack_lowers_the_row() {
    let mut c = at_the_mule(vec![scarabs(295)]);
    buy(&mut c, SCARABS, 100);
    give(&mut c, FIRST_BOUGHT, SCARAB_CLASS, 100);
    no_list(&mut c);
    assert_eq!(shown(&c), a_row("Mana Scarab (195 in vault)", 195));
}

#[test]
fn buying_more_than_one_stack_lowers_the_row_and_empties_the_shopping_list() {
    let mut c = at_the_mule(vec![scarabs(295)]);
    for split in [100, 50] {
        c.when(Player::ui(UiRequest::VendorAddToBuyList {
            item: SCARABS,
            split,
        }));
    }
    c.when(Player::ui(UiRequest::VendorBuyAll));
    give(&mut c, FIRST_BOUGHT, SCARAB_CLASS, 100);
    give(&mut c, FIRST_BOUGHT + 1, SCARAB_CLASS, 50);
    no_list(&mut c);
    assert_eq!(shown(&c), a_row("Mana Scarab (145 in vault)", 145));
    assert!(
        c.view().world().shop.buy_list.is_empty(),
        "bought, so pressing Buy All again does not buy it twice"
    );
}

#[test]
fn a_row_of_items_that_do_not_stack_goes_down_one_at_a_time() {
    let mut c = at_the_mule(vec![salvage(3)]);
    for (n, name, held) in [(0, "Salvage (73) (2 in vault)", 2), (1, "Salvage (73)", 1)] {
        buy(&mut c, SALVAGE, 1);
        give(&mut c, FIRST_BOUGHT + n, SALVAGE_CLASS, 1);
        no_list(&mut c);
        assert_eq!(shown(&c), a_row(name, held));
    }
}

#[test]
fn a_row_of_several_whole_stacks_goes_down_by_the_stacks_bought() {
    // Stacks the Mule keeps apart: the row counts stacks, and one bought is a stack of 25.
    let mut c = at_the_mule(vec![scarabs(3)]);
    buy(&mut c, SCARABS, 1);
    give(&mut c, FIRST_BOUGHT, SCARAB_CLASS, 25);
    no_list(&mut c);
    assert_eq!(shown(&c), a_row("Mana Scarab (2 in vault)", 2));
}

#[test]
fn buying_the_last_of_them_is_the_server_s_list_to_show() {
    let mut c = at_the_mule(vec![scarabs(105), salvage(4)]);
    buy(&mut c, SCARABS, 100);
    give(&mut c, FIRST_BOUGHT, SCARAB_CLASS, 100);
    no_list(&mut c);
    assert_eq!(shown(&c)[0], ("Mana Scarab (5 in vault)".to_owned(), 5));
    buy(&mut c, SCARABS, 5);
    give(&mut c, FIRST_BOUGHT + 1, SCARAB_CLASS, 5);
    assert_eq!(shown(&c).len(), 2, "still there until the list says not");
    c.when(Inbound::message(&list(vec![salvage(4)])));
    done(&mut c);
    assert_eq!(shown(&c), a_row("Salvage (73) (4 in vault)", 4));

    // More put in by someone else since: no list follows, so some are left.
    let mut c = at_the_mule(vec![scarabs(5)]);
    buy(&mut c, SCARABS, 5);
    give(&mut c, FIRST_BOUGHT, SCARAB_CLASS, 5);
    no_list(&mut c);
    assert_eq!(shown(&c), a_row("Mana Scarab (1 in vault)", 1));
}

#[test]
fn two_quick_buys_are_each_taken_off_once() {
    // Both sent before the first answer.
    let mut c = at_the_mule(vec![scarabs(295)]);
    buy(&mut c, SCARABS, 10);
    buy(&mut c, SCARABS, 20);
    give(&mut c, FIRST_BOUGHT, SCARAB_CLASS, 10);
    no_list(&mut c);
    assert_eq!(shown(&c), a_row("Mana Scarab (285 in vault)", 285));
    give(&mut c, FIRST_BOUGHT + 1, SCARAB_CLASS, 20);
    no_list(&mut c);
    assert_eq!(shown(&c), a_row("Mana Scarab (265 in vault)", 265));

    // The second is answered with the list, which counts them both already.
    buy(&mut c, SCARABS, 10);
    buy(&mut c, SCARABS, 20);
    give(&mut c, FIRST_BOUGHT + 2, SCARAB_CLASS, 10);
    no_list(&mut c);
    give(&mut c, FIRST_BOUGHT + 3, SCARAB_CLASS, 20);
    c.when(Inbound::message(&list(vec![scarabs(235)])));
    done(&mut c);
    assert_eq!(shown(&c), a_row("Mana Scarab (235 in vault)", 235));
}

#[test]
fn a_refused_buy_leaves_the_row_alone() {
    let mut c = at_the_mule(vec![scarabs(295)]);
    buy(&mut c, SCARABS, 100);
    no_list(&mut c);
    assert_eq!(shown(&c), a_row("Mana Scarab (295 in vault)", 295));

    // The same item from elsewhere afterwards is not the purchase.
    give(&mut c, FIRST_BOUGHT, SCARAB_CLASS, 100);
    done(&mut c);
    assert_eq!(shown(&c), a_row("Mana Scarab (295 in vault)", 295));

    // Refused, with the list the server still owed from the buy before it.
    buy(&mut c, SCARABS, 10);
    give(&mut c, FIRST_BOUGHT + 1, SCARAB_CLASS, 10);
    no_list(&mut c);
    assert_eq!(shown(&c), a_row("Mana Scarab (285 in vault)", 285));
    buy(&mut c, SCARABS, 100);
    c.when(Inbound::message(&a_refusal(PLAYER, 0)));
    assert_eq!(shown(&c), a_row("Mana Scarab (285 in vault)", 285));
    c.when(Inbound::message(&list(vec![scarabs(285)])));
    done(&mut c);
    assert_eq!(shown(&c), a_row("Mana Scarab (285 in vault)", 285));
}

#[test]
fn an_item_described_after_the_answer_is_still_taken_off_once() {
    let mut c = at_the_mule(vec![scarabs(295)]);
    buy(&mut c, SCARABS, 5);
    into_the_pack(&mut c, FIRST_BOUGHT);
    no_list(&mut c);
    assert_eq!(shown(&c), a_row("Mana Scarab (295 in vault)", 295));
    describe(&mut c, FIRST_BOUGHT, SCARAB_CLASS, 5);
    // The next answer of any kind settles it.
    done(&mut c);
    assert_eq!(shown(&c), a_row("Mana Scarab (290 in vault)", 290));
    done(&mut c);
    assert_eq!(shown(&c), a_row("Mana Scarab (290 in vault)", 290));

    // A list that came first already counts it.
    buy(&mut c, SCARABS, 5);
    into_the_pack(&mut c, FIRST_BOUGHT + 1);
    no_list(&mut c);
    c.when(Inbound::message(&list(vec![scarabs(285)])));
    describe(&mut c, FIRST_BOUGHT + 1, SCARAB_CLASS, 5);
    done(&mut c);
    assert_eq!(shown(&c), a_row("Mana Scarab (285 in vault)", 285));
}

/// The items delivered, each with its row.
fn delivered(c: &HeadlessClient) -> Vec<(ObjectId, u32)> {
    let all = c.view().world().deliveries();
    all.iter().map(|d| (d.row, d.item.0)).collect()
}

#[test]
fn each_item_bought_is_known_by_its_row_whichever_way_the_server_answers() {
    // Some left, with no list; then the last of a row, with one.
    let mut c = at_the_mule(vec![scarabs(105), salvage(1)]);
    buy(&mut c, SCARABS, 5);
    give(&mut c, FIRST_BOUGHT, SCARAB_CLASS, 5);
    assert!(delivered(&c).is_empty(), "not before the answer");
    no_list(&mut c);
    assert_eq!(delivered(&c), [(SCARABS, FIRST_BOUGHT)]);
    buy(&mut c, SALVAGE, 1);
    give(&mut c, FIRST_BOUGHT + 1, SALVAGE_CLASS, 1);
    c.when(Inbound::message(&list(vec![scarabs(100)])));
    done(&mut c);
    let both = [(SCARABS, FIRST_BOUGHT), (SALVAGE, FIRST_BOUGHT + 1)];
    assert_eq!(delivered(&c), both);
    // A refused one brings nothing, and neither does something looted since.
    buy(&mut c, SCARABS, 5);
    no_list(&mut c);
    give(&mut c, FIRST_BOUGHT + 2, SCARAB_CLASS, 5);
    done(&mut c);
    assert_eq!(delivered(&c), both);
}

#[test]
fn buy_all_gives_each_row_its_own_items_in_the_order_asked() {
    // Two rows of one class and name: the server hands them over in the order of the list.
    const OTHER: ObjectId = ObjectId(0x8000_0103);
    let boots = |id| row(id, SALVAGE_CLASS, "Steel Toe Boots", 1, 0);
    let mut c = at_the_mule(vec![boots(SALVAGE), scarabs(300), boots(OTHER)]);
    for (item, split) in [(OTHER, 1), (SCARABS, 100), (SCARABS, 50), (SALVAGE, 1)] {
        c.when(Player::ui(UiRequest::VendorAddToBuyList { item, split }));
    }
    c.when(Player::ui(UiRequest::VendorBuyAll));
    give(&mut c, FIRST_BOUGHT, SALVAGE_CLASS, 1);
    give(&mut c, FIRST_BOUGHT + 1, SCARAB_CLASS, 100);
    give(&mut c, FIRST_BOUGHT + 2, SCARAB_CLASS, 50);
    // One of another class came from somewhere else.
    give(&mut c, FIRST_BOUGHT + 3, 7, 1);
    give(&mut c, FIRST_BOUGHT + 4, SALVAGE_CLASS, 1);
    no_list(&mut c);
    assert_eq!(
        delivered(&c),
        [
            (OTHER, FIRST_BOUGHT),
            (SCARABS, FIRST_BOUGHT + 1),
            (SCARABS, FIRST_BOUGHT + 2),
            (SALVAGE, FIRST_BOUGHT + 4),
        ]
    );
}

#[test]
fn an_item_moved_between_packs_during_a_purchase_is_not_taken_for_it() {
    let mut c = at_the_mule(vec![scarabs(300)]);
    give(&mut c, FIRST_BOUGHT, SCARAB_CLASS, 5);
    buy(&mut c, SCARABS, 5);
    into_the_pack(&mut c, FIRST_BOUGHT);
    give(&mut c, FIRST_BOUGHT + 1, SCARAB_CLASS, 5);
    no_list(&mut c);
    assert_eq!(delivered(&c), [(SCARABS, FIRST_BOUGHT + 1)]);
}

#[test]
fn an_item_described_late_or_after_the_shop_closed_is_still_known_by_its_row() {
    let mut c = at_the_mule(vec![scarabs(300)]);
    buy(&mut c, SCARABS, 5);
    into_the_pack(&mut c, FIRST_BOUGHT);
    no_list(&mut c);
    assert!(delivered(&c).is_empty(), "nothing is known of it yet");
    describe(&mut c, FIRST_BOUGHT, SCARAB_CLASS, 5);
    done(&mut c);
    assert_eq!(delivered(&c), [(SCARABS, FIRST_BOUGHT)]);

    buy(&mut c, SCARABS, 5);
    c.when(Player::ui(UiRequest::VendorClose));
    assert!(!c.view().world().shop.is_open());
    give(&mut c, FIRST_BOUGHT + 1, SCARAB_CLASS, 5);
    no_list(&mut c);
    let both = [(SCARABS, FIRST_BOUGHT), (SCARABS, FIRST_BOUGHT + 1)];
    assert_eq!(delivered(&c), both);
}
