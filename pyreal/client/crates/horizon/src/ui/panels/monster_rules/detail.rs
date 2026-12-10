//! The Monsters window's detail page, RynthAi's Monster Detail: what is known of a monster on
//! the left, its rule on the right. The DEFAULT row and a name rule open the same page.

use pyreal_rynthai_panel::flat::{self, Look};
use pyreal_rynthai_panel::icons::mix;
use pyreal_rynthai_panel::ui::Face;

use super::super::automation::RuleView;
use super::pen::{Pen, Who, CONTROL, LINE};
use super::popup::{Field, Pop, Popup};
use super::{model, HealthFrom, Page};
use crate::draw::Rect;
use crate::ui::monsters::Tally;
use crate::ui::paint::Align;

const NO_OWN_EXPRESSION: &str = "A monster's own rule is matched by its name. Give a name rule \
                                 an expression instead.";
/// The priority slider's reach; a higher priority is typed.
const SLIDER_PRIORITY: i32 = 20;
/// The left column's width, in RynthAi pixels.
const LEFT: f32 = 400.0;
/// A field's label's width.
const LABEL: f32 = 84.0;
/// A plain line of text's height.
const TEXT_LINE: f32 = 16.0;

/// The bars of "Weak to", in RynthAi's order.
const BARS: [&str; 8] = [
    "slash",
    "pierce",
    "bludgeon",
    "fire",
    "cold",
    "lightning",
    "acid",
    "nether",
];

impl Pen<'_, '_, '_, '_> {
    pub(super) fn detail(&mut self, body: Rect, who: &Who) {
        let Some((_, rule)) = self.resolve(who) else {
            // Its rule has gone.
            self.s.page = Page::List;
            return;
        };
        self.s.wanted = match who {
            Who::Monster(n) => vec![n.clone()],
            _ => Vec::new(),
        };
        let (x, w) = (body.x, body.w);
        let y = body.y;
        self.detail_header(Rect::new(x, y, w, self.u(CONTROL)), who);
        if !matches!(self.s.page, Page::Detail(_)) {
            return;
        }
        let top = y + self.u(CONTROL + 12.0);
        let left = Rect::new(x, top, self.u(LEFT), body.bottom() - top);
        let right = Rect::new(
            left.right() + self.u(20.0),
            top,
            x + w - left.right() - self.u(20.0),
            left.h,
        );
        let line = self.ui.t.line;
        let divider = Rect::new(left.right() + self.u(10.0), top, 1.0, left.h);
        flat::fill(&mut self.ui, divider, 0.0, line);
        match who {
            Who::Monster(name) => self.known(left, name),
            Who::Anything => self.about_anything(left),
            Who::Rule { .. } => self.about_rule(left, &rule),
        }
        self.rule_column(right, who);
    }

    fn detail_header(&mut self, r: Rect, who: &Who) {
        let t = self.ui.t;
        let back = Rect::new(r.x, r.y, self.u(70.0), r.h);
        if self.key("back", back, "Back", Look::Plain) {
            self.s.page = Page::List;
            self.s.confirm = false;
        }
        let title = Rect::new(back.right() + self.u(12.0), r.y, self.u(260.0), r.h);
        let style = self.ui.style(Face::NarrowBold13, t.text, 0.12);
        let words = who.title().to_uppercase();
        let tw = self.ui.text(style, title.x, title.y, title.h, &words);
        self.s.texts.push(who.title().to_owned());
        let facts = match who {
            Who::Monster(n) => self.facts_line(n),
            Who::Anything => "The spell settings every monster set to Default uses.".to_owned(),
            Who::Rule { name, .. } if name.trim().is_empty() => {
                "An expression rule: used for every monster its expression holds for.".to_owned()
            }
            Who::Rule { name, .. } => {
                format!("A name rule: used for every monster whose name contains {name}.")
            }
        };
        let fx = title.x + tw.min(title.w) + self.u(14.0);
        let fr = Rect::new(fx, r.y, (r.right() - fx - self.u(300.0)).max(0.0), r.h);
        self.text(fr, Face::Narrow10, t.dim, Align::Left, &facts);
        let remove = Rect::new(r.right() - self.u(150.0), r.y, self.u(150.0), r.h);
        let (label, ask) = match who {
            Who::Anything => return,
            Who::Monster(_) => ("Remove monster", "Remove it?"),
            Who::Rule { .. } => ("Delete rule", "Delete it?"),
        };
        if self.s.confirm {
            let no = Rect::new(r.right() - self.u(64.0), r.y, self.u(64.0), r.h);
            let yes = Rect::new(no.x - self.u(70.0), r.y, self.u(64.0), r.h);
            let q = Rect::new(yes.x - self.u(150.0), r.y, self.u(140.0), r.h);
            self.text(q, Face::Narrow11, t.text, Align::Right, ask);
            if self.key("confirm yes", yes, "Yes", Look::Danger) {
                self.s.confirm = false;
                match who {
                    Who::Monster(n) => self.forget(n),
                    _ => {
                        if let Some((Some(at), _)) = self.resolve(who) {
                            self.remove(at);
                        }
                        self.s.page = Page::List;
                    }
                }
            }
            if self.key("confirm no", no, "No", Look::Plain) {
                self.s.confirm = false;
            }
            return;
        }
        if self.key(label, remove, label, Look::Danger) {
            self.s.confirm = true;
        }
        if let Who::Monster(n) = who {
            let selected = self
                .data
                .selected()
                .filter(|(_, s)| s.eq_ignore_ascii_case(n))
                .map(|(id, _)| id);
            let test = Rect::new(remove.x - self.u(96.0), r.y, self.u(90.0), r.h);
            let look = if selected.is_some() {
                Look::Plain
            } else {
                Look::Off("Select this monster in the world to test its rule.")
            };
            if self.key("test", test, "Test", look) {
                if let Some(id) = selected {
                    self.asks.push(super::pen::Ask::Test(id));
                }
            }
        }
    }

    /// "HP 120 (appraised) · 3.2 seconds per kill · 91 percent of your blows land", of what is known.
    fn facts_line(&self, name: &str) -> String {
        let mut parts = Vec::new();
        if let Some((h, from)) = self.data.fact(name).and_then(|f| f.health) {
            let from = match from {
                HealthFrom::Appraised => "appraised",
                HealthFrom::Kills => "from your kills",
            };
            parts.push(format!("HP {h} ({from})"));
        }
        if let Some(m) = self.data.record(name) {
            if let Some(s) = m.time_to_kill() {
                parts.push(format!("{s:.1} seconds per kill"));
            }
            let landed = m.your_blows;
            if let Some(evaded) =
                crate::ui::monsters::Monster::evaded(landed, m.it_evaded + m.it_resisted)
            {
                parts.push(format!(
                    "{} percent of your blows land",
                    100u32.saturating_sub(evaded)
                ));
            }
        }
        if parts.is_empty() {
            "Nothing observed of it yet.".to_owned()
        } else {
            parts.join(" \u{b7} ")
        }
    }

    /// A section's head: its name in spaced capitals and a hairline after it.
    pub(super) fn heading(&mut self, x: f32, y: &mut f32, w: f32, words: &str) {
        *y = flat::section(&mut self.ui, x, *y, w, words);
        self.s.texts.push(words.to_owned());
    }

    pub(super) fn plain(&mut self, x: f32, y: &mut f32, w: f32, colour: u32, words: &str) {
        let h = self.u(TEXT_LINE);
        self.text(
            Rect::new(x, *y, w, h),
            Face::Narrow10,
            colour,
            Align::Left,
            words,
        );
        *y += h;
    }

    /// What is known of the monster `name`.
    fn known(&mut self, r: Rect, name: &str) {
        let mut y = r.y;
        let t = self.ui.t;
        self.heading(r.x, &mut y, r.w, "Weak to");
        let fact = self.data.fact(name).cloned();
        let shares = fact.as_ref().map(|f| f.shares.clone()).unwrap_or_default();
        let most = shares.iter().map(|(_, s)| *s).fold(1.0_f32, f32::max);
        for key in BARS {
            let h = self.u(16.0);
            let label = Rect::new(r.x, y, self.u(76.0), h);
            self.text(
                label,
                Face::Narrow10,
                t.dim,
                Align::Left,
                model::named(&model::DAMAGE, key),
            );
            let track = Rect::new(
                label.right(),
                y + (h - self.u(4.0)) / 2.0,
                r.w - self.u(76.0 + 52.0),
                self.u(4.0),
            );
            flat::fill(&mut self.ui, track, 2.0, mix(t.line, t.bg, 0.3));
            let share = shares.iter().find(|(k, _)| k == key).map(|(_, s)| *s);
            if let Some(s) = share {
                let weak = fact
                    .as_ref()
                    .is_some_and(|f| f.weak.iter().any(|k| k == key));
                let colour = if weak { t.accent } else { t.dim };
                let fill = Rect::new(
                    track.x,
                    track.y,
                    track.w * (s / most).clamp(0.0, 1.0),
                    track.h,
                );
                flat::fill(&mut self.ui, fill, 2.0, colour);
            }
            let value = share.map_or_else(|| "?".to_owned(), |s| format!("{s:.2}"));
            let vr = Rect::new(r.right() - self.u(44.0), y, self.u(44.0), h);
            let colour = if share.is_some() { t.text } else { t.faint };
            self.text(vr, Face::Dash9, colour, Align::Right, &value);
            y += h;
        }
        let says = fact.map_or_else(
            || "No weakness table knows it yet.".to_owned(),
            |f| format!("1.0 = full damage. {}", f.says),
        );
        self.plain(r.x, &mut y, r.w, t.dim, &says);
        y += self.u(8.0);
        self.heading(r.x, &mut y, r.w, "Accuracy and speed");
        let record = self.data.record(name).cloned();
        let Some(m) = record else {
            let why = if self.data.observed.is_some() {
                "Nothing observed of it yet."
            } else {
                "This world doesn't let the client keep what you observe."
            };
            self.plain(r.x, &mut y, r.w, t.dim, why);
            y += self.u(8.0);
            self.summons_and_test(r, y, name);
            return;
        };
        let pct = |v: Option<u32>| v.map_or_else(|| "?".to_owned(), |v| format!("{v} percent"));
        let evaded = crate::ui::monsters::Monster::evaded;
        let lines = [
            format!(
                "Kills {}   Time per kill {}   XP per kill {}",
                m.kills,
                m.time_to_kill()
                    .map_or_else(|| "?".to_owned(), |s| format!("{s:.1} seconds")),
                m.xp_per_kill()
                    .map_or_else(|| "?".to_owned(), |x| x.to_string()),
            ),
            format!(
                "It evades {} of your blows, resists {} of your spells",
                pct(evaded(m.your_blows, m.it_evaded)),
                pct(evaded(m.your_blows, m.it_resisted)),
            ),
            format!(
                "You evade {} of its blows, resist {} of its spells",
                pct(evaded(m.its_blows, m.you_evaded)),
                pct(evaded(m.its_blows, m.you_resisted)),
            ),
        ];
        for line in lines {
            self.plain(r.x, &mut y, r.w, t.text, &line);
        }
        y += self.u(8.0);
        let half = (r.w - self.u(12.0)) / 2.0;
        let below = self.tallies(r.x, y, half, "Damage", &m.dealt);
        let other = self.tallies(r.x + half + self.u(12.0), y, half, "Damage taken", &m.taken);
        y = below.max(other) + self.u(8.0);
        self.summons_and_test(r, y, name);
    }

    fn summons_and_test(&mut self, r: Rect, mut y: f32, name: &str) {
        let t = self.ui.t;
        self.heading(r.x, &mut y, r.w, "Summons");
        let says = self.summons_line(name);
        self.plain(r.x, &mut y, r.w, t.dim, &says);
        let tested = self.data.combat.tested.clone();
        if tested.first().is_some_and(|l| l.starts_with(name)) {
            y += self.u(8.0);
            let style = self.ui.style(Face::Narrow10, t.text, 0.0);
            for line in tested {
                for part in self.ui.p.wrap(&style, &line, r.w) {
                    if y + self.u(TEXT_LINE) <= r.bottom() {
                        self.plain(r.x, &mut y, r.w, t.text, &part);
                    }
                }
            }
        }
    }

    /// Hits by type, most first; where the next thing goes.
    fn tallies(&mut self, x: f32, mut y: f32, w: f32, title: &str, list: &[Tally]) -> f32 {
        let t = self.ui.t;
        self.heading(x, &mut y, w, title);
        if list.is_empty() {
            self.plain(x, &mut y, w, t.dim, "None seen.");
            return y;
        }
        let h = self.u(16.0);
        let columns = [0.0, 0.40, 0.58, 0.80];
        let head = ["Type", "Hits", "Avg", "Most"];
        for (at, words) in columns.iter().zip(head) {
            let r = Rect::new(x + w * at, y, w * 0.22, h);
            self.caps(r, words, t.dim, Align::Left);
        }
        y += h;
        for tally in list.iter().take(5) {
            let average = tally.total / u64::from(tally.hits.max(1));
            let cells = [
                format!("{:?}", tally.kind),
                tally.hits.to_string(),
                average.to_string(),
                tally.highest.to_string(),
            ];
            for (i, (at, words)) in columns.iter().zip(cells).enumerate() {
                let (width, face) = if i == 0 {
                    (0.39, Face::Narrow10)
                } else {
                    (0.21, Face::Dash9)
                };
                let r = Rect::new(x + w * at, y, w * width, h);
                self.text(r, face, t.text, Align::Left, &words);
            }
            y += h;
        }
        y
    }

    fn about_anything(&mut self, r: Rect) {
        let mut y = r.y;
        let t = self.ui.t;
        let f = self.data.facts.fight.clone();
        self.heading(r.x, &mut y, r.w, "Where a rule says nothing");
        let weapon = f.weapon.unwrap_or_else(|| "what you hold".to_owned());
        for line in [
            format!("Fought with {weapon}."),
            format!("Attack height {}, power {}.", f.height, f.power),
            format!("Off hand: {}.", f.off_hand),
        ] {
            self.plain(r.x, &mut y, r.w, t.text, &line);
        }
        y += self.u(8.0);
        self.heading(r.x, &mut y, r.w, "How DEFAULT is followed");
        for line in [
            "A monster with no rule of its own and no name rule",
            "fights by this one. A name rule or its own rule takes",
            "its place; a weapon, off hand or Prefer such a rule",
            "leaves at Default still comes from here.",
        ] {
            self.plain(r.x, &mut y, r.w, t.dim, line);
        }
        y += self.u(8.0);
        self.pets_and_kite(r, y);
    }

    fn about_rule(&mut self, r: Rect, rule: &RuleView) {
        let mut y = r.y;
        let t = self.ui.t;
        let title = if rule.part {
            "Monsters it covers"
        } else {
            "The monster it names"
        };
        self.heading(r.x, &mut y, r.w, title);
        if model::by_expression(rule) {
            for line in [
                "Its expression is weighed against each monster as",
                "Auto-Combat meets it, before any name rule. Use Test",
                "on a selected monster to see whether it holds.",
            ] {
                self.plain(r.x, &mut y, r.w, t.dim, line);
            }
            return;
        }
        let covered: Vec<String> = self
            .rows()
            .into_iter()
            .map(|m| m.name)
            .filter(|n| {
                model::deciding(&self.rules, n).is_some_and(|i| self.rules[i].name == rule.name)
            })
            .collect();
        if covered.is_empty() {
            self.plain(r.x, &mut y, r.w, t.dim, "None met yet.");
        }
        for name in covered.iter().take(20) {
            self.plain(r.x, &mut y, r.w, t.text, name);
        }
    }

    /// A field's label in small spaced capitals at the left of `r`; the room left for its
    /// control, a control's height in the line's middle.
    pub(super) fn labelled(&mut self, r: Rect, label: &str) -> Rect {
        let lw = self.u(LABEL);
        let dim = self.ui.t.dim;
        self.caps(Rect::new(r.x, r.y, lw, r.h), label, dim, Align::Left);
        let h = self.u(CONTROL);
        Rect::new(r.x + lw, r.y + (r.h - h) / 2.0, r.w - lw, h)
    }

    /// A list's box on a field's line.
    fn field(&mut self, who: &Who, r: Rect, label: &str, value: &str, set: bool, field: Field) {
        let b = self.labelled(r, label);
        if self.choice(label, b, value, set) {
            self.open(Popup::new(Pop::Pick(who.clone(), field), b));
        }
    }

    #[allow(clippy::too_many_lines)]
    fn rule_column(&mut self, r: Rect, who: &Who) {
        let Some((_, stored)) = self.resolve(who) else {
            return;
        };
        let (mine, shown) = match who {
            Who::Monster(n) => (
                model::own(&self.rules, n).is_some(),
                model::fought(&self.rules, n),
            ),
            _ => (true, stored),
        };
        let own = match who {
            Who::Monster(n) => model::own(&self.rules, n).map(|i| self.rules[i].clone()),
            _ => Some(shown.clone()),
        };
        let line = self.u(LINE);
        let mut y = self.rule_head(r, who, mine);
        if let Who::Rule { at, name } = who {
            let row = Rect::new(r.x, y, r.w, line);
            let b = self.labelled(row, "Name");
            let b = Rect::new(b.x, b.y, self.u(280.0), b.h);
            if let Some(new) = self.typed("rule name", &format!("name {at}"), b, name, true, false)
            {
                let new = new.trim().to_owned();
                if !new.is_empty() {
                    self.edit(who, |r| r.name.clone_from(&new));
                    self.s.page = Page::Detail(Who::Rule { at: *at, name: new });
                    return;
                }
            }
            y += line;
        }
        y = self.priority_field(r, y, who, shown.priority, mine);
        y = self.power_field(r, y, who, &shown, own.as_ref());
        y += self.u(6.0);
        self.heading(r.x, &mut y, r.w, "Fighting it");
        let gap = self.u(20.0);
        let half = (r.w - gap) / 2.0;
        let a = |y: f32, n: f32| Rect::new(r.x, y + line * n, half, line);
        let b = |y: f32, n: f32| Rect::new(r.x + half + gap, y + line * n, half, line);
        let set = |f: fn(&RuleView) -> bool| mine && own.as_ref().is_some_and(f);
        let damage = model::named(&model::DAMAGE, shown.damage.as_deref().unwrap_or(""));
        self.field(
            who,
            a(y, 0.0),
            "Damage",
            damage,
            set(|r| r.damage.is_some()),
            Field::Damage,
        );
        let weapon = model::weapon_words(
            &shown.weapon,
            *who == Who::Anything,
            self.data.facts.fight.weapon.as_deref(),
        );
        self.field(
            who,
            a(y, 1.0),
            "Weapon",
            &weapon,
            set(|r| r.weapon != super::super::automation::WeaponPick::Default),
            Field::Weapon,
        );
        let off = model::off_hand_words(&shown);
        self.field(
            who,
            a(y, 2.0),
            "Off hand",
            &off,
            set(|r| r.off_hand.is_some() || r.off_hand_item.is_some()),
            Field::OffHand,
        );
        let prefer = model::named(&model::PREFER, &shown.style);
        self.field(
            who,
            a(y, 3.0),
            "Prefer",
            prefer,
            set(|r| !r.style.is_empty()),
            Field::Prefer,
        );
        let extra = shown
            .second_vulnerability
            .as_deref()
            .map_or("None", |k| model::named(&model::DAMAGE, k));
        self.field(
            who,
            b(y, 0.0),
            "Extra vuln",
            extra,
            set(|r| r.second_vulnerability.is_some()),
            Field::ExtraVuln,
        );
        let height = model::named(&model::HEIGHTS, shown.height.as_deref().unwrap_or(""));
        self.field(
            who,
            b(y, 1.0),
            "Height",
            height,
            set(|r| r.height.is_some()),
            Field::Height,
        );
        let pet = model::named(&model::DAMAGE, shown.pet_damage.as_deref().unwrap_or(""));
        self.field(
            who,
            b(y, 2.0),
            "Pet",
            pet,
            set(|r| r.pet_damage.is_some()),
            Field::Pet,
        );
        let kite = match (shown.kite, who) {
            (None, Who::Anything) => "Off",
            (k, _) => model::named(&model::KITES, model::kite_key(k)),
        };
        self.field(
            who,
            b(y, 3.0),
            "Kite",
            kite,
            set(|r| r.kite.is_some()),
            Field::Kite,
        );
        y += line * 4.0;
        let attack = self.labelled(a(y, 0.0), "Attack it");
        let attack = Rect::new(attack.x, attack.y, self.u(110.0), attack.h);
        let (words, look) = if shown.attack {
            ("Attack", Look::Lit)
        } else {
            ("Debuff only", Look::Plain)
        };
        if self.key("attack", attack, words, look) {
            self.edit(who, |r| r.attack = !r.attack);
        }
        match who {
            Who::Anything => {}
            Who::Monster(_) => {
                let e = self.labelled(b(y, 0.0), "Match expr");
                self.greyed("Match expression", e, "By name only", NO_OWN_EXPRESSION);
            }
            Who::Rule { .. } => {
                let e = self.labelled(b(y, 0.0), "Match expr");
                self.expression_box(who, &shown, e, "match expression");
            }
        }
        y += line + self.u(6.0);
        self.heading(r.x, &mut y, r.w, "Spells");
        y = self.shapes(r, y, who, &shown);
        self.debuff_rows(r, y, who, &shown);
    }

    /// Whose rule it is, and Back to Default; where the fields start.
    fn rule_head(&mut self, r: Rect, who: &Who, mine: bool) -> f32 {
        let mut y = r.y;
        self.heading(r.x, &mut y, r.w, "Rule");
        let h = self.u(CONTROL);
        let covering = match who {
            Who::Monster(n) => model::deciding(&self.rules, n)
                .map(|i| self.rules[i].name.clone())
                .filter(|n| !n.trim().is_empty()),
            _ => None,
        };
        let says = match who {
            Who::Anything => "The DEFAULT row.".to_owned(),
            Who::Rule { .. } => "A name rule.".to_owned(),
            Who::Monster(_) if mine => "Custom settings for this monster.".to_owned(),
            Who::Monster(_) => covering.map_or_else(
                || "Following Default (a change here gives it its own settings).".to_owned(),
                |n| format!("Following the name rule {n} (a change here gives it its own)."),
            ),
        };
        let colour = if mine {
            self.ui.t.accent
        } else {
            self.ui.t.dim
        };
        let sr = Rect::new(r.x, y, r.w - self.u(150.0), h);
        self.text(sr, Face::Narrow11, colour, Align::Left, &says);
        if let Who::Monster(n) = who {
            if mine {
                let back = Rect::new(r.right() - self.u(140.0), y, self.u(140.0), h);
                if self.key("back to default", back, "Back to Default", Look::Plain) {
                    self.back_to_default(n);
                }
            }
        }
        y + h + self.u(4.0)
    }

    /// Priority: its label, its box with minus and plus, and a slider across the rest.
    fn priority_field(&mut self, r: Rect, y: f32, who: &Who, value: i32, mine: bool) -> f32 {
        let line = self.u(LINE);
        let b = self.labelled(Rect::new(r.x, y, r.w, line), "Priority");
        let field = Rect::new(b.x, b.y, self.u(110.0), b.h);
        self.priority(who, field, value, mine);
        let track = Rect::new(
            field.right() + self.u(14.0),
            b.y,
            r.right() - field.right() - self.u(14.0),
            b.h,
        );
        let value = match who {
            Who::Monster(n) => model::fought(&self.rules, n).priority,
            _ => self.resolve(who).map_or(value, |(_, r)| r.priority),
        };
        let most = value.max(SLIDER_PRIORITY);
        #[allow(clippy::cast_precision_loss)]
        // LINT-OK: priorities to 999.
        let at = value.max(0) as f32 / most as f32;
        if self.ui.ctx.over_quiet(&track) {
            self.tip(
                "Priority",
                &["0 = never attacked or tracked. Higher is fought first."],
            );
        }
        if let Some(t) = flat::slider(&mut self.ui, "priority slider", track, at, Look::Plain) {
            #[allow(clippy::cast_precision_loss)]
            // LINT-OK: priorities to 999.
            let n = pyreal_primitives::num::to_i32((t * most as f32).round());
            let n = if n <= 0 { -1 } else { n };
            if n != value {
                self.edit(who, |r| r.priority = n);
            }
        }
        y + line
    }

    /// Power: its mode, the box a percent is typed into, then a slider across the rest.
    fn power_field(
        &mut self,
        r: Rect,
        y: f32,
        who: &Who,
        shown: &RuleView,
        own: Option<&RuleView>,
    ) -> f32 {
        let line = self.u(LINE);
        let b = self.labelled(Rect::new(r.x, y, r.w, line), "Power");
        let percent = shown.power.parse::<u8>().ok();
        let mode = if percent.is_some() {
            "A set percent".to_owned()
        } else {
            model::named(&model::POWER_MODES, &shown.power).to_owned()
        };
        let set = own.is_some_and(|r| !r.power.is_empty());
        let list = Rect::new(b.x, b.y, self.u(140.0), b.h);
        if self.choice("Power", list, &mode, set) {
            self.open(Popup::new(Pop::Pick(who.clone(), Field::Power), list));
        }
        let field = Rect::new(list.right() + self.u(6.0), b.y, self.u(60.0), b.h);
        if self.ui.ctx.over_quiet(&field) {
            let says = format!(
                "Type 0 to 100 and press Enter. Empty is the fight's own power ({}).",
                self.data.facts.fight.power
            );
            self.tip("Power percent", &[&says]);
        }
        let words = percent.map_or_else(|| "fight".to_owned(), |p| p.to_string());
        if let Some(text) = self.typed_unit(
            "power percent",
            &format!("power {}", who.key()),
            field,
            &words,
            set,
            percent.is_some(),
            if percent.is_some() { "%" } else { "" },
        ) {
            let text = text.trim().trim_end_matches('%').trim();
            if text.is_empty() {
                self.edit(who, |r| r.power.clear());
            } else if let Ok(n) = text.parse::<u32>() {
                self.edit(who, |r| r.power = n.min(100).to_string());
            }
        }
        let track = Rect::new(
            field.right() + self.u(12.0),
            b.y,
            r.right() - field.right() - self.u(12.0),
            b.h,
        );
        // With no percent of its own the knob stands at the fight's.
        let fights = self.data.facts.fight.power.split_whitespace().next();
        let at = percent
            .or_else(|| fights.and_then(|p| p.parse::<u8>().ok()))
            .map_or(1.0, |p| f32::from(p) / 100.0);
        if let Some(t) = flat::slider(&mut self.ui, "power slider", track, at, Look::Plain) {
            let n = pyreal_primitives::num::to_i32((t * 100.0).round()).clamp(0, 100);
            self.edit(who, |r| r.power = n.to_string());
        }
        y + line
    }

    /// A row of lit keys across `b`, `n` to a row, for the switches of a list.
    fn key_cell(&self, b: Rect, i: usize, n: usize) -> Rect {
        let gap = self.u(2.0);
        #[allow(clippy::cast_precision_loss)]
        // LINT-OK: a few keys.
        let (i, n) = (i as f32, n as f32);
        let w = (b.w - gap * (n - 1.0)) / n;
        Rect::new((b.x + (w + gap) * i).round(), b.y, w.floor(), b.h)
    }

    fn shapes(&mut self, r: Rect, y: f32, who: &Who, shown: &RuleView) -> f32 {
        let line = self.u(LINE);
        let b = self.labelled(Rect::new(r.x, y, r.w, line), "Shapes");
        let n = model::SHAPES.len();
        for (i, (key, name, says)) in model::SHAPES.iter().enumerate() {
            let at = self.key_cell(b, i, n);
            let on = shown.shapes.iter().any(|s| s == key);
            let look = if on { Look::Lit } else { Look::Plain };
            if self.ui.ctx.over_quiet(&at) {
                self.tip(name, &[says]);
            }
            if self.key(&format!("shape {name}"), at, name, look) {
                self.edit(who, |r| model::flip_shape(r, key));
            }
        }
        let y = y + line;
        let now = match who {
            Who::Monster(n) => model::fought(&self.rules, n),
            _ => self.resolve(who).map_or_else(|| shown.clone(), |(_, r)| r),
        };
        let h = self.u(TEXT_LINE);
        let cr = Rect::new(b.x, y, b.w, h);
        let dim = self.ui.t.dim;
        self.text(
            cr,
            Face::Narrow10,
            dim,
            Align::Left,
            &model::casts_line(&now),
        );
        y + h + self.u(2.0)
    }

    fn debuff_rows(&mut self, r: Rect, mut y: f32, who: &Who, shown: &RuleView) {
        let line = self.u(LINE);
        for (label, list) in [
            ("Debuffs", &model::DEBUFFS[..]),
            ("Void", &model::VOID_DEBUFFS[..]),
        ] {
            let b = self.labelled(Rect::new(r.x, y, r.w, line), label);
            for (i, d) in list.iter().enumerate() {
                let at = self.key_cell(b, i, 6);
                self.debuff_check(who, shown, d, at);
            }
            y += line;
        }
        let b = self.labelled(Rect::new(r.x, y, r.w, line), "Your own");
        self.own_debuffs_box(who, shown, b, "Your own debuffs");
    }
}
