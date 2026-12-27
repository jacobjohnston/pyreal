//! A save copied a few answers a frame while play goes on.

use super::edge_cases::tinkered;
use super::*;

/// The character in its world with `n` answers kept in `owner`'s store, every fourth in view and
/// some past their time, and the account's storage open with ten items it has yet to keep.
fn stocked(owner: Owner, n: u32) -> World {
    let mut w = with_account(1000 * DAY, None);
    for i in 0..n {
        let id = ObjectId(0x8001_0000 + i);
        if i % 4 == 0 {
            add(&mut w, id, sword_desc(PLAYER));
        }
        let kept = Kept {
            stamp: Stamp::of(&sword_desc(PLAYER)),
            assessed: 900 * DAY,
            seen: (1000 - u64::from(i % 9)) * DAY - u64::from(i),
            place: [Place::Kept, Place::Passing, Place::Carried][i as usize % 3],
            profile: full_answer(),
        };
        w.answers(owner).entries.insert(id, kept);
    }
    let stored: Vec<ObjectId> = (0..10).map(|i| ObjectId(0x8003_0000 + i)).collect();
    for id in &stored {
        add(&mut w, *id, sword_desc(PLAYER));
        answer(&mut w, *id, full_answer());
        w.appraisal.kept.entries.remove(id);
    }
    w.shop.vendor_id = Some(VAULT);
    open_storage(&mut w, &stored);
    for id in &stored {
        w.appraisal.account.entries.remove(id);
    }
    w
}

/// `owner`'s save gone on with frame by frame until it is whole, `play` changing the world before
/// each, and how many frames it took.
fn saved(w: &mut World, owner: Owner, mut play: impl FnMut(usize, &mut World)) -> (Save, usize) {
    for frame in 0..1000 {
        play(frame, w);
        let handled = w.save_appraisals(owner);
        assert!(handled <= SAVED_A_FRAME, "{handled} in frame {frame}");
        if let Some(save) = w.answers(owner).pending.take() {
            assert!(w.answers(owner).saving.is_none());
            return (save, frame + 1);
        }
    }
    panic!("never whole");
}

#[test]
fn a_save_handles_a_few_answers_a_frame_and_holds_what_one_at_once_does() {
    // As many as fit, few enough for one frame, exactly a frame's, and too many.
    for owner in [Owner::Character, Owner::Account] {
        for n in [0, 5, 64, 1500, 4000] {
            let mut w = stocked(owner, n);
            let mut at_once = stocked(owner, n);
            at_once.close_appraisals(owner);
            let whole = at_once.answers(owner).pending.take().unwrap();
            assert!(at_once.answers(owner).entries.is_empty());
            assert!(at_once.answers(owner).file.is_none());

            let (save, frames) = saved(&mut w, owner, |_, _| {});
            assert!(save == whole, "{owner:?} {n}: not what one at once holds");
            assert!(save.entries.len() <= MAX_ENTRIES);
            assert!(frames > n as usize / SAVED_A_FRAME);
            assert!(w.answers(owner).entries == save.entries, "as it keeps on");
            assert_eq!(AppraisalStore::parse(&save.to_bytes()), save.entries);
            if owner == Owner::Account {
                assert!(save.entries.contains_key(&ObjectId(0x8003_0009)));
            }
            assert!(
                w.answers(owner).unsaved_since.is_none(),
                "nothing more owed"
            );
        }
    }
}

#[test]
fn a_change_while_a_save_is_copied_is_in_it_or_owes_another() {
    let mut w = stocked(Owner::Character, 1500);
    let first = ObjectId(0x8001_0000);
    let last = ObjectId(0x8001_0000 + 1484);
    let gone = ObjectId(0x8001_0004);
    let newer = tinkered(3);
    let (save, _) = saved(&mut w, Owner::Character, |frame, w| {
        if frame == 5 {
            // The first are copied by now, and the last is not.
            assert!(w.appraisal.kept.unsaved_since.is_none());
            answer(w, last, newer.clone());
            answer(w, first, newer.clone());
            w.appraisal.kept.forget(gone);
        }
    });
    assert_eq!(save.entries[&last].profile, newer);
    assert_eq!(save.entries[&first].profile, full_answer());
    assert!(save.entries.contains_key(&gone));
    assert!(w.appraisal.kept.unsaved_since.is_some(), "another is owed");
    let (save, _) = saved(&mut w, Owner::Character, |_, _| {});
    assert_eq!(save.entries[&first].profile, newer);
    assert!(!save.entries.contains_key(&gone));
    assert!(w.appraisal.kept.unsaved_since.is_none());
}

#[test]
fn leaving_while_a_save_is_copied_leaves_all_of_it() {
    let mut w = stocked(Owner::Character, 1500);
    assert_eq!(w.save_appraisals(Owner::Character), SAVED_A_FRAME);
    let first = ObjectId(0x8001_0000);
    answer(&mut w, first, tinkered(3));
    w.close_appraisals(Owner::Character);
    assert!(w.appraisal.kept.saving.is_none());
    let save = w.appraisal.kept.pending.take().unwrap();
    assert_eq!(save.entries[&first].profile, tinkered(3));
    // Of 1500: some passing things and nothing else were past their time.
    assert!(save.entries.len() > 1000);
}
