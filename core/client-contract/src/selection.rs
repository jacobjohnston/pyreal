//! What selecting something asks the server about it: a creature it would attack, another player
//! and somebody's pet are asked for their health, something of the player's own for its mana, and
//! the last asked is told to stop when the selection moves on. Every interface's selection asks
//! this way, the read-out of an interface with no screen included. The server sends the selection's
//! health on each change and every few seconds; one that falls quiet is asked again.

use pyreal_primitives::ObjectId;

use crate::view::SelectionQueryFacts;
use crate::UiRequest;

/// How long a selection whose health is asked may go without a reply before it is asked again,
/// in seconds. ACE sends one every heartbeat, about 5 s, so it never asks again there.
pub const HEALTH_REASK_SECONDS: f64 = 10.0;

/// The health and mana queries selecting an object starts. The mana-active latch is set by a
/// received mana fraction, whereas health becomes active when its query is sent.
#[derive(Debug, Default)]
pub struct SelectionQueries {
    selected: Option<ObjectId>,
    health_active: bool,
    /// The replies counted and when the count last moved; `None` until the next [`Self::refresh`].
    health_heard: Option<(u32, f64)>,
    mana_active: bool,
    /// The world's rules ask any selected object that is not a creature or a player for its
    /// mana, not only an item the player owns.
    pub any_mana: bool,
}
impl SelectionQueries {
    /// The requests a selection of `selected` (with what the client knows of it, `facts`, and the
    /// selected-object meters it shows, health and mana) raises: none while it stays the same.
    #[must_use]
    pub fn update(
        &mut self,
        selected: Option<ObjectId>,
        facts: Option<SelectionQueryFacts>,
        meters: (Option<f32>, Option<f32>),
    ) -> Vec<UiRequest> {
        self.mana_active |= meters.1.is_some();
        if self.selected == selected {
            return vec![];
        }
        self.selected = selected;
        // A creature it would attack, another player and somebody's pet are asked about their life.
        let health = selected
            .filter(|_| facts.is_some_and(|f| f.attackable || f.is_player || f.has_pet_owner));
        let any_mana = self.any_mana;
        let mana = selected.filter(|_| {
            facts.is_some_and(|f| {
                f.owned_by_player || (any_mana && !f.attackable && !f.is_player && !f.has_pet_owner)
            })
        });
        let mut out = vec![];
        if self.health_active || health.is_some() {
            out.push(UiRequest::QueryHealth(health.unwrap_or(ObjectId(0))));
        }
        self.health_active = health.is_some();
        self.health_heard = None;
        if self.mana_active || mana.is_some() {
            out.push(UiRequest::QueryItemMana(mana.unwrap_or(ObjectId(0))));
        }
        if mana.is_none() {
            self.mana_active = false;
        }
        out
    }

    /// Asks again for the selection's health once [`HEALTH_REASK_SECONDS`] pass at `now` with no
    /// new reply; `replies` counts the replies for this selection.
    pub fn refresh(&mut self, now: f64, replies: u32) -> Option<UiRequest> {
        let selected = self.selected.filter(|_| self.health_active)?;
        let heard = self.health_heard.get_or_insert((replies, now));
        if heard.0 != replies {
            *heard = (replies, now);
            return None;
        }
        if now - heard.1 < HEALTH_REASK_SECONDS {
            return None;
        }
        heard.1 = now;
        Some(UiRequest::QueryHealth(selected))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn creature() -> Option<SelectionQueryFacts> {
        Some(SelectionQueryFacts {
            attackable: true,
            ..SelectionQueryFacts::default()
        })
    }

    #[test]
    fn a_selection_whose_health_goes_quiet_is_asked_again_and_a_heard_one_is_not() {
        let mut q = SelectionQueries::default();
        let drudge = ObjectId(0x8000_0001);
        let asked = q.update(Some(drudge), creature(), (None, None));
        assert!(matches!(asked[..], [UiRequest::QueryHealth(id)] if id == drudge));
        assert!(q.refresh(0.0, 0).is_none());
        // The server answers, then sends one every heartbeat: nothing more is asked.
        for (t, n) in [(0.3, 1), (5.3, 2), (10.3, 3), (15.3, 4)] {
            assert!(q.refresh(t, n).is_none(), "heard at {t}");
        }
        // Quiet for the whole wait: asked once, then not again until the wait passes again.
        assert!(q.refresh(15.3 + HEALTH_REASK_SECONDS - 0.1, 4).is_none());
        let again = q.refresh(15.3 + HEALTH_REASK_SECONDS, 4);
        assert!(matches!(again, Some(UiRequest::QueryHealth(id)) if id == drudge));
        assert!(q.refresh(15.3 + HEALTH_REASK_SECONDS + 1.0, 4).is_none());
    }

    #[test]
    fn nothing_is_asked_again_without_a_health_selection() {
        let mut q = SelectionQueries::default();
        assert!(q.refresh(100.0, 0).is_none(), "nothing selected");
        let chest = ObjectId(0x8000_0002);
        let _ = q.update(
            Some(chest),
            Some(SelectionQueryFacts::default()),
            (None, None),
        );
        assert!(q.refresh(0.0, 0).is_none());
        assert!(
            q.refresh(100.0, 0).is_none(),
            "a thing that isn't asked for its health"
        );
        // A new selection starts its own wait.
        let drudge = ObjectId(0x8000_0001);
        let _ = q.update(Some(drudge), creature(), (None, None));
        assert!(q.refresh(100.0, 0).is_none());
        assert!(q.refresh(100.0 + HEALTH_REASK_SECONDS, 0).is_some());
    }
}
