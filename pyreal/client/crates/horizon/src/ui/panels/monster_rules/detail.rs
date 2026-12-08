//! The Monsters window's detail page, RynthAi's Monster Detail: what is known of a monster on
//! the left, its rule on the right. The DEFAULT row and a name rule open the same page.

use super::super::automation::RuleView;
use super::pen::{Look, Pen, Who, SMALL, TEXT};
use super::popup::{Field, Pop, Popup};
use super::{model, HealthFrom, Page};
use crate::draw::Rect;
use crate::ui::kit;
use crate::ui::monsters::Tally;
use crate::ui::paint::Align;

const NO_OWN_EXPRESSION: &str = "A monster's own rule is matched by its name. Give a name rule \
                                 an expression instead.";
/// The priority slider's reach; a higher priority is typed.
const SLIDER_PRIORITY: i32 = 20;
/// The left column's width, in layout units.
const LEFT: f32 = 436.0;
/// A field's line, in layout units.
const LINE: f32 = 34.0;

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
        let (x, w) = (body.x + self.u(6.0), body.w - self.u(12.0));
        let y = body.y + self.u(6.0);
        self.detail_header(Rect::new(x, y, w, self.u(30.0)), who);
        if !matches!(self.s.page, Page::Detail(_)) {
            return;
        }
        let top = y + self.u(40.0);
        let left = Rect::new(x, top, self.u(LEFT), body.bottom() - top);
        let right = Rect::new(
            left.right() + self.u(16.0),
            top,
            x + w - left.right() - self.u(16.0),
            left.h,
        );
        self.fill(
            Rect::new(left.right() + self.u(7.0), top, self.u(1.0), left.h),
            self.t.line,
        );
        match who {
            Who::Monster(name) => self.known(left, name),
            Who::Anything => self.about_anything(left),
            Who::Rule { .. } => self.about_rule(left, &rule),
        }
        self.rule_column(right, who);
    }

    fn detail_header(&mut self, r: Rect, who: &Who) {
        let back = Rect::new(r.x, r.y, self.u(90.0), r.h);
        if self.button("back", back, "     Back", Look::Plain) {
            self.s.page = Page::List;
            self.s.confirm = false;
        }
        let arrow = Rect::new(back.x + self.u(10.0), back.y, self.u(14.0), back.h);
        let mark = self.middle(arrow, 7.0, 12.0);
        kit::side_arrow(self.p, mark, true, self.t.text);
        let title = Rect::new(back.right() + self.u(14.0), r.y, self.u(300.0), r.h);
        self.text(title, 18.0, self.t.text, Align::Left, who.title());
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
        let fr = Rect::new(
            title.right() + self.u(10.0),
            r.y,
            r.right() - title.right() - self.u(340.0),
            r.h,
        );
        self.text(fr, SMALL, self.t.dim, Align::Left, &facts);
        let remove = Rect::new(r.right() - self.u(170.0), r.y, self.u(170.0), r.h);
        let (label, ask) = match who {
            Who::Anything => return,
            Who::Monster(_) => ("Remove monster", "Remove it?"),
            Who::Rule { .. } => ("Delete rule", "Delete it?"),
        };
        if self.s.confirm {
            let no = Rect::new(r.right() - self.u(80.0), r.y, self.u(80.0), r.h);
            let yes = Rect::new(no.x - self.u(88.0), r.y, self.u(80.0), r.h);
            let q = Rect::new(yes.x - self.u(150.0), r.y, self.u(140.0), r.h);
            self.text(q, TEXT, self.t.text, Align::Right, ask);
            if self.button("confirm yes", yes, "Yes", Look::Danger) {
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
            if self.button("confirm no", no, "No", Look::Plain) {
                self.s.confirm = false;
            }
            return;
        }
        if self.button(label, remove, label, Look::Danger) {
            self.s.confirm = true;
        }
        if let Who::Monster(n) = who {
            let selected = self
                .data
                .selected()
                .filter(|(_, s)| s.eq_ignore_ascii_case(n))
                .map(|(id, _)| id);
            let test = Rect::new(remove.x - self.u(130.0), r.y, self.u(120.0), r.h);
            let look = if selected.is_some() {
                Look::Plain
            } else {
                Look::Greyed("Select this monster in the world to test its rule.")
            };
            if self.button("test", test, "Test", look) {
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

    pub(super) fn heading(&mut self, x: f32, y: &mut f32, w: f32, words: &str) {
        let h = self.u(22.0);
        self.text(
            Rect::new(x, *y, w, h),
            TEXT,
            self.t.accent,
            Align::Left,
            words,
        );
        *y += h;
    }

    pub(super) fn plain(&mut self, x: f32, y: &mut f32, w: f32, colour: u32, words: &str) {
        let h = self.u(18.0);
        self.text(Rect::new(x, *y, w, h), SMALL, colour, Align::Left, words);
        *y += h;
    }

    /// What is known of the monster `name`.
    fn known(&mut self, r: Rect, name: &str) {
        let mut y = r.y;
        let dim = self.t.dim;
        self.heading(r.x, &mut y, r.w, "Weak to");
        let fact = self.data.fact(name).cloned();
        let shares = fact.as_ref().map(|f| f.shares.clone()).unwrap_or_default();
        let most = shares.iter().map(|(_, s)| *s).fold(1.0_f32, f32::max);
        for key in BARS {
            let h = self.u(19.0);
            let label = Rect::new(r.x, y, self.u(90.0), h);
            self.text(
                label,
                SMALL,
                dim,
                Align::Left,
                model::named(&model::DAMAGE, key),
            );
            let track = Rect::new(
                label.right(),
                y + self.u(5.0),
                r.w - self.u(150.0),
                self.u(9.0),
            );
            self.fill(track, self.t.inset | 0xFF00_0000);
            let share = shares.iter().find(|(k, _)| k == key).map(|(_, s)| *s);
            if let Some(s) = share {
                let weak = fact
                    .as_ref()
                    .is_some_and(|f| f.weak.iter().any(|k| k == key));
                let colour = if weak {
                    self.t.accent
                } else {
                    self.t.dim | 0xFF00_0000
                };
                let fill = Rect::new(
                    track.x,
                    track.y,
                    track.w * (s / most).clamp(0.0, 1.0),
                    track.h,
                );
                self.fill(fill, colour);
            }
            let value = share.map_or_else(|| "?".to_owned(), |s| format!("{s:.2}"));
            let vr = Rect::new(track.right() + self.u(8.0), y, self.u(46.0), h);
            self.text(vr, SMALL, self.t.text, Align::Right, &value);
            y += h;
        }
        let says = fact.map_or_else(
            || "No weakness table knows it yet.".to_owned(),
            |f| format!("1.0 = full damage. {}", f.says),
        );
        self.plain(r.x, &mut y, r.w, dim, &says);
        y += self.u(6.0);
        self.heading(r.x, &mut y, r.w, "Accuracy and speed");
        let record = self.data.record(name).cloned();
        let Some(m) = record else {
            let why = if self.data.observed.is_some() {
                "Nothing observed of it yet."
            } else {
                "This world doesn't let the client keep what you observe."
            };
            self.plain(r.x, &mut y, r.w, dim, why);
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
            self.plain(r.x, &mut y, r.w, self.t.text, &line);
        }
        y += self.u(6.0);
        let half = (r.w - self.u(12.0)) / 2.0;
        let below = self.tallies(r.x, y, half, "Damage", &m.dealt);
        let other = self.tallies(r.x + half + self.u(12.0), y, half, "Damage taken", &m.taken);
        y = below.max(other) + self.u(6.0);
        self.summons_and_test(r, y, name);
    }

    fn summons_and_test(&mut self, r: Rect, mut y: f32, name: &str) {
        self.heading(r.x, &mut y, r.w, "Summons");
        let says = self.summons_line(name);
        self.plain(r.x, &mut y, r.w, self.t.dim, &says);
        let tested = self.data.combat.tested.clone();
        if tested.first().is_some_and(|l| l.starts_with(name)) {
            y += self.u(6.0);
            let style = self.style(SMALL, self.t.text);
            for line in tested {
                for part in self.p.wrap(&style, &line, r.w) {
                    if y + self.u(18.0) <= r.bottom() {
                        self.plain(r.x, &mut y, r.w, self.t.text, &part);
                    }
                }
            }
        }
    }

    /// Hits by type, most first; where the next thing goes.
    fn tallies(&mut self, x: f32, mut y: f32, w: f32, title: &str, list: &[Tally]) -> f32 {
        self.heading(x, &mut y, w, title);
        if list.is_empty() {
            self.plain(x, &mut y, w, self.t.dim, "None seen.");
            return y;
        }
        let h = self.u(17.0);
        let columns = [0.0, 0.40, 0.58, 0.80];
        let head = ["Type", "Hits", "Avg", "Most"];
        for (at, words) in columns.iter().zip(head) {
            let r = Rect::new(x + w * at, y, w * 0.22, h);
            self.text(r, SMALL, self.t.dim, Align::Left, words);
        }
        y += h;
        for t in list.iter().take(5) {
            let average = t.total / u64::from(t.hits.max(1));
            let cells = [
                format!("{:?}", t.kind),
                t.hits.to_string(),
                average.to_string(),
                t.highest.to_string(),
            ];
            for (i, (at, words)) in columns.iter().zip(cells).enumerate() {
                let width = if i == 0 { 0.39 } else { 0.21 };
                let r = Rect::new(x + w * at, y, w * width, h);
                self.text(r, SMALL, self.t.text, Align::Left, &words);
            }
            y += h;
        }
        y
    }

    fn about_anything(&mut self, r: Rect) {
        let mut y = r.y;
        let f = self.data.facts.fight.clone();
        self.heading(r.x, &mut y, r.w, "Where a rule says nothing");
        let weapon = f.weapon.unwrap_or_else(|| "what you hold".to_owned());
        for line in [
            format!("Fought with {weapon}."),
            format!("Attack height {}, power {}.", f.height, f.power),
            format!("Off hand: {}.", f.off_hand),
        ] {
            self.plain(r.x, &mut y, r.w, self.t.text, &line);
        }
        y += self.u(8.0);
        self.heading(r.x, &mut y, r.w, "How DEFAULT is followed");
        for line in [
            "A monster with no rule of its own and no name rule",
            "fights by this one. A name rule or its own rule takes",
            "its place; a weapon, off hand or Prefer such a rule",
            "leaves at Default still comes from here.",
        ] {
            self.plain(r.x, &mut y, r.w, self.t.dim, line);
        }
        y += self.u(8.0);
        self.pets_and_kite(r, y);
    }

    fn about_rule(&mut self, r: Rect, rule: &RuleView) {
        let mut y = r.y;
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
                self.plain(r.x, &mut y, r.w, self.t.dim, line);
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
            self.plain(r.x, &mut y, r.w, self.t.dim, "None met yet.");
        }
        for name in covered.iter().take(20) {
            self.plain(r.x, &mut y, r.w, self.t.text, name);
        }
    }

    /// A field's label at the left of `r`; the room left for its control.
    pub(super) fn labelled(&mut self, r: Rect, label: &str) -> Rect {
        let lw = self.u(104.0);
        self.text(
            Rect::new(r.x, r.y, lw, r.h),
            TEXT,
            self.t.dim,
            Align::Left,
            label,
        );
        Rect::new(r.x + lw, r.y + self.u(3.0), r.w - lw, r.h - self.u(6.0))
    }

    /// A list's box on a field's line.
    fn field(&mut self, who: &Who, r: Rect, label: &str, value: &str, set: bool, field: Field) {
        let b = self.labelled(r, label);
        let colour = if set { self.t.accent } else { self.t.dim };
        if self.choice(label, b, value, colour) {
            self.open(Popup::new(Pop::Pick(who.clone(), field), b));
        }
    }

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
            let b = Rect::new(b.x, b.y, self.u(300.0), b.h);
            if let Some(new) = self.typed(
                "rule name",
                &format!("name {at}"),
                b,
                name,
                self.t.accent,
                Align::Left,
            ) {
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
        let half = (r.w - self.u(16.0)) / 2.0;
        let a = |y: f32, n: f32| Rect::new(r.x, y + line * n, half, line);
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
        let b =
            |y: f32, n: f32| Rect::new(r.x + half + self.p.scale * 16.0, y + line * n, half, line);
        let (b0, b1, b2, b3) = (b(y, 0.0), b(y, 1.0), b(y, 2.0), b(y, 3.0));
        let extra = shown
            .second_vulnerability
            .as_deref()
            .map_or("None", |k| model::named(&model::DAMAGE, k));
        self.field(
            who,
            b0,
            "Extra vuln",
            extra,
            set(|r| r.second_vulnerability.is_some()),
            Field::ExtraVuln,
        );
        let height = model::named(&model::HEIGHTS, shown.height.as_deref().unwrap_or(""));
        self.field(
            who,
            b1,
            "Height",
            height,
            set(|r| r.height.is_some()),
            Field::Height,
        );
        let pet = model::named(&model::DAMAGE, shown.pet_damage.as_deref().unwrap_or(""));
        self.field(
            who,
            b2,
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
            b3,
            "Kite",
            kite,
            set(|r| r.kite.is_some()),
            Field::Kite,
        );
        y += line * 4.0;
        let attack = self.labelled(Rect::new(r.x, y, half, line), "Attack it");
        let attack = Rect::new(attack.x, attack.y, self.u(110.0), attack.h);
        let (words, look) = if shown.attack {
            ("Attack", Look::Lit)
        } else {
            ("Debuff only", Look::Plain)
        };
        if self.button("attack", attack, words, look) {
            self.edit(who, |r| r.attack = !r.attack);
        }
        let e = Rect::new(r.x + half + self.u(16.0), y, half, line);
        match who {
            Who::Anything => {}
            Who::Monster(_) => {
                let e = self.labelled(e, "Match expr");
                self.greyed("Match expression", e, "By name only", NO_OWN_EXPRESSION);
            }
            Who::Rule { .. } => {
                let e = self.labelled(e, "Match expr");
                self.expression_box(who, &shown, e, "match expression");
            }
        }
        y += line;
        y = self.shapes(r, y, who, &shown);
        self.debuff_rows(r, y, who, &shown);
    }

    /// The "Rule" heading, whose rule it is, and Back to Default; where the fields start.
    fn rule_head(&mut self, r: Rect, who: &Who, mine: bool) -> f32 {
        let h = self.u(28.0);
        self.text(
            Rect::new(r.x, r.y, self.u(60.0), h),
            16.0,
            self.t.accent,
            Align::Left,
            "Rule",
        );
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
        let sr = Rect::new(r.x + self.u(64.0), r.y, r.w - self.u(240.0), h);
        self.text(sr, SMALL, self.t.dim, Align::Left, &says);
        if let Who::Monster(n) = who {
            if mine {
                let back = Rect::new(r.right() - self.u(160.0), r.y, self.u(160.0), h);
                if self.button("back to default", back, "Back to Default", Look::Plain) {
                    self.back_to_default(n);
                }
            }
        }
        r.y + h + self.u(4.0)
    }

    /// Priority: its label and the box it is typed into, then a slider the column's width.
    fn priority_field(&mut self, r: Rect, y: f32, who: &Who, value: i32, mine: bool) -> f32 {
        let line = self.u(30.0);
        let b = self.labelled(Rect::new(r.x, y, r.w, line), "Priority");
        let b = Rect::new(b.x, b.y, self.u(150.0), b.h);
        self.priority(who, b, value, mine);
        let note = Rect::new(
            b.right() + self.u(10.0),
            y,
            r.right() - b.right() - self.u(10.0),
            line,
        );
        self.text(
            note,
            SMALL,
            self.t.dim,
            Align::Left,
            "0 = never attacked or tracked",
        );
        let y = y + line;
        let track = Rect::new(r.x + self.u(6.0), y, r.w - self.u(12.0), self.u(20.0));
        self.note("priority slider", track);
        let value = match who {
            Who::Monster(n) => model::fought(&self.rules, n).priority,
            _ => self.resolve(who).map_or(value, |(_, r)| r.priority),
        };
        let most = value.max(SLIDER_PRIORITY);
        #[allow(clippy::cast_precision_loss)]
        // LINT-OK: priorities to 999.
        let at = value.max(0) as f32 / most as f32;
        if let Some(t) = kit::track_slider(self.p, self.ctx, track, at) {
            #[allow(clippy::cast_precision_loss)]
            // LINT-OK: priorities to 999.
            let n = pyreal_primitives::num::to_i32((t * most as f32).round());
            let n = if n <= 0 { -1 } else { n };
            if n != value {
                self.edit(who, |r| r.priority = n);
            }
        }
        y + self.u(24.0)
    }

    /// Power: its mode, the box a percent is typed into, then a slider the column's width.
    fn power_field(
        &mut self,
        r: Rect,
        y: f32,
        who: &Who,
        shown: &RuleView,
        own: Option<&RuleView>,
    ) -> f32 {
        let line = self.u(30.0);
        let b = self.labelled(Rect::new(r.x, y, r.w, line), "Power");
        let percent = shown.power.parse::<u8>().ok();
        let mode = if percent.is_some() {
            "A set percent".to_owned()
        } else {
            model::named(&model::POWER_MODES, &shown.power).to_owned()
        };
        let set = own.is_some_and(|r| !r.power.is_empty());
        let colour = if set { self.t.accent } else { self.t.dim };
        let list = Rect::new(b.x, b.y, self.u(190.0), b.h);
        if self.choice("Power", list, &mode, colour) {
            self.open(Popup::new(Pop::Pick(who.clone(), Field::Power), list));
        }
        let field = Rect::new(list.right() + self.u(8.0), b.y, self.u(64.0), b.h);
        if self.ctx.over_quiet(&field) {
            self.tip(
                "Power percent",
                &["Type 0 to 100 and press Enter. Empty is the fight's own power."],
            );
        }
        let words = percent.map_or_else(|| "fight".to_owned(), |p| p.to_string());
        if let Some(text) = self.typed(
            "power percent",
            &format!("power {}", who.key()),
            field,
            &words,
            colour,
            Align::Centre,
        ) {
            let text = text.trim().trim_end_matches('%').trim();
            if text.is_empty() {
                self.edit(who, |r| r.power.clear());
            } else if let Ok(n) = text.parse::<u32>() {
                self.edit(who, |r| r.power = n.min(100).to_string());
            }
        }
        let note = Rect::new(
            field.right() + self.u(8.0),
            y,
            r.right() - field.right() - self.u(8.0),
            line,
        );
        let fight = format!("percent (the fight's: {})", self.data.facts.fight.power);
        self.text(note, SMALL, self.t.dim, Align::Left, &fight);
        let y = y + line;
        let track = Rect::new(r.x + self.u(6.0), y, r.w - self.u(12.0), self.u(20.0));
        self.note("power slider", track);
        // With no percent of its own the knob stands at the fight's.
        let fights = self.data.facts.fight.power.split_whitespace().next();
        let at = percent
            .or_else(|| fights.and_then(|p| p.parse::<u8>().ok()))
            .map_or(1.0, |p| f32::from(p) / 100.0);
        if let Some(t) = kit::track_slider(self.p, self.ctx, track, at) {
            let n = pyreal_primitives::num::to_i32((t * 100.0).round()).clamp(0, 100);
            self.edit(who, |r| r.power = n.to_string());
        }
        y + self.u(24.0)
    }

    fn shapes(&mut self, r: Rect, y: f32, who: &Who, shown: &RuleView) -> f32 {
        let line = self.u(LINE);
        let b = self.labelled(Rect::new(r.x, y, r.w, line), "Shapes");
        let w = (b.w - self.u(5.0 * 6.0)) / 6.0;
        let mut x = b.x;
        for (key, name, says) in model::SHAPES {
            let at = Rect::new(x, b.y, w, b.h);
            let on = shown.shapes.iter().any(|s| s == key);
            let look = if on { Look::Lit } else { Look::Plain };
            if self.ctx.over_quiet(&at) {
                self.tip(name, &[says]);
            }
            if self.button(&format!("shape {name}"), at, name, look) {
                self.edit(who, |r| model::flip_shape(r, key));
            }
            x += w + self.u(6.0);
        }
        let y = y + line;
        let now = match who {
            Who::Monster(n) => model::fought(&self.rules, n),
            _ => self.resolve(who).map_or_else(|| shown.clone(), |(_, r)| r),
        };
        let h = self.u(18.0);
        let cr = Rect::new(b.x, y - self.u(2.0), b.w, h);
        self.text(cr, SMALL, self.t.dim, Align::Left, &model::casts_line(&now));
        y + h
    }

    fn debuff_rows(&mut self, r: Rect, mut y: f32, who: &Who, shown: &RuleView) {
        let line = self.u(LINE);
        for (label, list, n) in [
            ("Debuffs", &model::DEBUFFS[..], 6.0),
            ("Void", &model::VOID_DEBUFFS[..], 6.0),
        ] {
            let b = self.labelled(Rect::new(r.x, y, r.w, line), label);
            let w = (b.w - self.u((n - 1.0) * 6.0)) / n;
            let mut x = b.x;
            for d in list {
                self.debuff_check(who, shown, d, Rect::new(x, b.y, w, b.h));
                x += w + self.u(6.0);
            }
            y += line;
        }
        let b = self.labelled(Rect::new(r.x, y, r.w, line), "Your own");
        self.own_debuffs_box(who, shown, b, "Your own debuffs");
    }
}
