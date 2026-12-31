//! The Towns page: who owns each town, when the character's allegiance can attack it, and the
//! battles announced since signing in.

use super::{clock, empty, lasting, table, BUTTON_ROW, ROW};
use crate::draw::Rect;
use crate::ui::kit;
use crate::ui::paint::Align;
use crate::ui::panels::servers::asks::{Reading, Want};
use crate::ui::panels::servers::jawntide::towns::{Outcome, Owner, Respite, Town, OWNERS, RESPITE};
use crate::ui::panels::servers::jawntide::{JawnTide, TOWN_PAGE};
use crate::ui::panels::servers::shell::View;

const HELD: [super::Column; 4] = [
    ("Town", 0.8, Align::Left),
    ("Owner", 1.3, Align::Left),
    ("When Your Allegiance Can Attack", 2.2, Align::Left),
    ("", 0.6, Align::Right),
];
const BATTLES: [super::Column; 4] = [
    ("Time", 0.9, Align::Left),
    ("Town", 0.8, Align::Left),
    ("Attackers", 1.3, Align::Left),
    ("Result", 2.2, Align::Left),
];

impl JawnTide {
    pub(in super::super) fn towns_page(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        let r = v.title("icon.flag", "Who Owns Each Town", r);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: three towns.
        let h = (8.0 + ROW + BUTTON_ROW * Town::ALL.len() as f32) * k;
        let list = Rect::new(r.x, r.y, r.w, h);
        if self.towns.owners.iter().all(Option::is_none) {
            kit::well(v.p, list);
            v.unread((&OWNERS, 0), list);
        } else {
            self.held(v, list);
        }
        let mut y = list.bottom() + 6.0 * k;
        let text =
            "An allegiance goes by its monarch's name. Select Check to ask when yours can attack.";
        y = v.para(r.x, y, r.w, text) + 12.0 * k;
        v.titled(r.x, y, "icon.swords", "Battles Since You Signed In");
        y += 24.0 * k;
        let foot = 34.0 * k;
        self.battles(v, Rect::new(r.x, y, r.w, r.bottom() - foot - y));
        let line = Rect::new(r.x, r.bottom() - 26.0 * k, r.w, 26.0 * k);
        let label = "Open Town Control Page";
        let w = kit::button_label_width(v.p, label) + 28.0 * k;
        let b = Rect::new(line.right() - w, line.y, w, line.h);
        let words = Rect::new(line.x, line.y, b.x - line.x - 10.0 * k, line.h);
        let st = v.st;
        let text = "JawnTide's website shows how long each battle has left.";
        v.cut(&st.dim, words, Align::Left, text);
        if self.ui.button(v, b, label, true) {
            // The browser is asked about first, as for a link in the chat.
            let link = pyreal_client_contract::UiRequest::ChatLinkClicked(TOWN_PAGE.to_owned());
            v.out.requests.push(link);
        }
    }

    fn held(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        let (now, st) = (v.now(), v.st);
        let (towns, ui) = (&self.towns, &mut self.ui);
        let rows = (Town::ALL.len(), BUTTON_ROW * k);
        table(v, r, &HELD, rows, &mut 0.0, &mut |v, i, c, _| {
            let town = Town::ALL[i];
            let key = (&RESPITE, i);
            v.cut(&st.text, c[0], Align::Left, town.name());
            match &towns.owners[i] {
                Some(Owner::Monarch(name)) => v.cut(&st.text, c[1], Align::Left, name),
                Some(Owner::Nobody) => v.cut(&st.dim, c[1], Align::Left, "Nobody"),
                None => {}
            }
            let (style, says) = match (v.asks.state(key), towns.respite(town, now)) {
                (Reading::Reading, _) => (st.dim, "Reading".to_owned()),
                (_, Some(Respite::AnyTime)) => (st.text, "Any time".to_owned()),
                (_, Some(Respite::In(s))) => (st.text, format!("In {}", lasting(s))),
                (_, Some(Respite::Owned)) => (st.text, "Your allegiance owns it".to_owned()),
                (_, Some(Respite::NoAllegiance)) => {
                    (st.dim, "You are not in an allegiance".to_owned())
                }
                (Reading::Failed(why), None) => (st.dim, why.to_owned()),
                _ => (st.dim, "Not checked yet".to_owned()),
            };
            v.cut(&style, c[2], Align::Left, &says);
            let b = Rect::new(c[3].x, c[3].y + 2.0 * k, c[3].w, c[3].h - 4.0 * k);
            let ready = !v.asks.reading(key) && v.asks.wait(key, now) <= 0.0;
            if ui.button(v, b, "Check", ready) {
                v.want(Want::of(&RESPITE, i));
            }
        });
    }

    fn battles(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        let battles = &self.towns.battles;
        if battles.is_empty() {
            empty(v, r, "No battle has been announced since you signed in.");
            return;
        }
        let (now, st, state) = (v.now(), v.st, v.state);
        let rows = (battles.len(), ROW * k);
        table(
            v,
            r,
            &BATTLES,
            rows,
            &mut self.ui.battles,
            &mut |v, i, c, _| {
                let (at, b) = &battles[battles.len() - 1 - i];
                v.p.text_in(&st.small, c[0], Align::Left, &clock(state, now, *at));
                v.cut(&st.text, c[1], Align::Left, b.town.name());
                v.cut(&st.text, c[2], Align::Left, &b.attackers);
                let result = match &b.outcome {
                    Outcome::Began(Some(owner)) => format!("Attacked, owned by {owner}"),
                    Outcome::Began(None) => "Attacked, with no owner".to_owned(),
                    Outcome::Taken(Some(owner)) => format!("Taken from {owner}"),
                    Outcome::Taken(None) => "Taken".to_owned(),
                    Outcome::Defended(owner) => format!("Defended by {owner}"),
                    Outcome::Unclaimed => "Attack failed, still with no owner".to_owned(),
                };
                v.cut(&st.text, c[3], Align::Left, &result);
            },
        );
    }
}
