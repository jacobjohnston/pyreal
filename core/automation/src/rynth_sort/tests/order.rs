//! Order inside a pack.

use super::*;
use crate::rynth_sort::order::Order;

/// Puts the pack in order as the loop would, counting the moves.
fn settle(items: &mut Vec<SortItem>, order: Order<'_>) -> usize {
    let mut moves = 0;
    while let Some((from, place)) = order.next_move(items, |_| true) {
        let it = items.remove(from);
        items.insert(place, it);
        moves += 1;
        assert!(moves <= items.len(), "it settles");
    }
    moves
}

#[test]
fn any_order_of_six_settles_in_the_fewest_moves() {
    let names = ["Agate", "Beryl", "Citrine", "Diamond", "Emerald", "Garnet"];
    let mut orders: Vec<Vec<usize>> = vec![vec![]];
    for n in 0..names.len() {
        orders = orders
            .into_iter()
            .flat_map(|o| {
                (0..=o.len()).map(move |at| {
                    let mut o = o.clone();
                    o.insert(at, n);
                    o
                })
            })
            .collect();
    }
    assert_eq!(orders.len(), 720);
    for o in orders {
        let mut items: Vec<SortItem> = o
            .iter()
            .map(|n| gem(u32::try_from(*n).unwrap() + 1, names[*n]))
            .collect();
        let out = Order::default().out_of_place(&items);
        assert_eq!(settle(&mut items, Order::default()), out, "{o:?}");
        assert!(items.iter().map(|i| &*i.name).eq(names));
    }
}

#[test]
fn names_then_class_ids_then_object_ids() {
    let order = Order::default();
    let mut a = gem(9, "ruby");
    let b = gem(1, "Ruby");
    assert!(order.cmp(&b, &a).is_lt(), "the same name by letters' case");
    a.name = "Ruby".into();
    assert!(order.cmp(&b, &a).is_lt(), "then by object id");
    a.wcid = 1;
    let mut c = b.clone();
    c.wcid = 2;
    assert!(order.cmp(&a, &c).is_lt(), "by class id before that");
    let kind = Order {
        kind_first: true,
        ..order
    };
    let food = item(2, "Zucchini", kinds::FOOD);
    assert!(kind.cmp(&food, &b).is_lt(), "Food before Gem");
    assert!(order.cmp(&food, &b).is_gt());
}

#[test]
fn an_arriving_item_lands_in_its_place() {
    let order = Order::default();
    let here = [gem(1, "Agate"), gem(2, "Ruby")];
    assert_eq!(order.insert_at(&here, &gem(3, "Garnet")), 1);
    assert_eq!(order.insert_at(&here, &gem(3, "Aa")), 0);
    assert_eq!(order.insert_at(&here, &gem(3, "Zircon")), 2);
}
