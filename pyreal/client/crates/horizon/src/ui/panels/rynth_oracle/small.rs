//! The Void and Fellowship tabs, and the Quest Timers and Void windows.

use pyreal_rynth_oracle::catalog::Quest;
use pyreal_rynth_oracle::time;
use pyreal_rynth_oracle::timer::{sort_key, state as timer_state, TimerState};
use pyreal_rynth_oracle::void::{Family, SURGE_OF_DESTRUCTION};
use pyreal_rynthai_panel::theme::fixed;

use super::character::one;
use super::page::{Column, Page};
use super::state::{knows, Pane, Want};

/// The most a fellowship holds in the game's own rules.
const FELLOWS: usize = 9;
const VOID_MAGIC: u32 = 43;

impl Page<'_, '_, '_, '_> {
    pub fn void(&mut self) {
        let t = self.t();
        let open = self.o.shown.void;
        let says = if open {
            "Hide the Void window"
        } else {
            "Show the Void window"
        };
        if self.key("void window", says, "A small window with your Corrosion, Corruption and Destructive Curse timers on the selected target.") {
            self.o.wants.push(if open {
                Want::Close(Pane::Void)
            } else {
                Want::Open(Pane::Void)
            });
        }
        self.end_row();
        if !knows(self.g, VOID_MAGIC) {
            self.line(t.dim, "This character hasn't trained Void Magic.");
        }
        self.fields(&[("Destruction", one(self.g, SURGE_OF_DESTRUCTION))]);
        self.section("Your spells on targets");
        let now = self.o.now_ms;
        let dots: Vec<_> = self
            .o
            .void
            .dots()
            .iter()
            .filter(|d| d.seconds_left(now) > 0)
            .cloned()
            .collect();
        if dots.is_empty() {
            self.line(
                t.dim,
                "None running. Cast Corrosion, Corruption or Destructive Curse on something.",
            );
            return;
        }
        let columns = [
            Column("Target", 0.0),
            Column("Spell", 0.0),
            Column("Left", 60.0),
        ];
        let at = self.columns(&columns);
        self.table_head(&columns, &at);
        for (i, d) in dots.iter().enumerate() {
            let Some((y, _)) = self.table_row(&format!("dot {i}"), i, false) else {
                continue;
            };
            self.cell(&at[0], y, t.text, &d.target_name);
            let color = if d.destruction { fixed::VIOLET } else { t.text };
            self.cell(&at[1], y, color, &d.spell_name);
            self.cell(&at[2], y, t.text, &format!("{}s", d.seconds_left(now)));
        }
    }

    /// The Void window: the selected target's spells.
    pub fn void_window(&mut self) {
        let t = self.t();
        if !self.o.in_world {
            self.line(t.dim, "Not in the world.");
            return;
        }
        let target = self.g.target.as_ref().map(|t| (t.id.0, t.name.as_str()));
        self.line(
            t.text,
            target.map_or("No target selected", |(_, name)| name),
        );
        for (label, family) in [
            ("Corrosion", Family::Corrosion),
            ("Corruption", Family::Corruption),
            ("Curse", Family::Curse),
        ] {
            let left = target
                .and_then(|(id, name)| self.o.void.on_target(id, name, family, self.o.now_ms));
            match left {
                Some((s, true)) => self.field(label, fixed::VIOLET, &format!("{s}s")),
                Some((s, false)) => self.field(label, t.text, &format!("{s}s")),
                None => self.field(label, t.dim, "-"),
            }
        }
        let surge = one(self.g, SURGE_OF_DESTRUCTION);
        let color = if surge == "-" { t.dim } else { fixed::VIOLET };
        self.field("Destruction", color, &surge);
    }

    /// The Quest Timers window: the quests tracked, the soonest first.
    pub fn timers_window(&mut self) {
        let t = self.t();
        if !self.o.in_world {
            self.line(t.dim, "Not in the world.");
            return;
        }
        if !self.o.book.loaded() {
            self.line(t.dim, "Waiting for the character...");
            return;
        }
        let rest = self.rest();
        self.scrolled("quest timers", rest);
        if self.o.book.tracked().is_empty() {
            self.line(t.dim, "No quests tracked.");
            self.para(
                t.text,
                "Click * beside a quest on Oracle's Quests tab (/ro) to list it here.",
            );
            return;
        }
        let now = self.o.now;
        let mut rows: Vec<Quest> = self
            .o
            .book
            .tracked()
            .iter()
            .map(|flag| self.o.catalog.get_or_unknown(flag))
            .collect();
        rows.sort_by_cached_key(|q| (sort_key(q, &self.o.flags, now), q.label().to_lowercase()));
        let at = self.columns(&[Column("", 0.0), Column("", 84.0), Column("", 22.0)]);
        for (i, q) in rows.iter().enumerate() {
            let Some(y) = self.keyed_row(i, false) else {
                continue;
            };
            self.cell(&at[0], y, t.text, &q.short_label());
            let (state, text) = timer_state(q, &self.o.flags, now);
            let held = self.o.flags.get(&q.flag).is_some();
            let (color, says) = match state {
                TimerState::Ready if !held => (fixed::ST_TEXT, "not done"),
                TimerState::Ready => (fixed::ST_TEXT, text.as_str()),
                TimerState::InProgress => (fixed::GOLD, text.as_str()),
                TimerState::Done => (t.dim, text.as_str()),
                TimerState::Waiting => (t.text, text.as_str()),
            };
            self.cell(&at[1], y, color, says);
            let x = crate::draw::Rect::new(at[2].x, y, at[2].w, at[2].h);
            let off = self.ui.hit(&format!("untrack {}", q.flag), x, true);
            self.cell(&at[2], y, if off.over { t.accent } else { t.dim }, "x");
            if off.over {
                self.ui.clear_tip();
                self.ui.tip("Stop tracking this quest", &[]);
            }
            let reward = self.o.book.reward_text(&q.flag);
            let reward = if reward.is_empty() {
                reward
            } else {
                format!("Rewards: {reward}")
            };
            self.row_tip(
                y,
                &q.label(),
                &[&q.flag, &reward, "Click to print its texts in chat."],
            );
            if off.click {
                self.o.book.set_tracked(&q.flag, false);
            } else if self.row_click(&format!("timer {}", q.flag), y) {
                self.o.print_quest(q);
            }
        }
        self.gap(4.0);
        if self.o.flags.loading() {
            self.line(fixed::GOLD, "Reading quest flags...");
        } else if self.o.flags.last_read.is_none() {
            self.line(t.dim, "Quest flags not read yet.");
        }
        if self.key("timers refresh", "Refresh", "Sends /myquests and reads the reply. The timers count down by themselves between reads.") {
            self.o.request();
        }
        if let Some(at) = self.o.flags.last_read {
            let says = format!("read {}", time::hour_minute(at, self.o.offset));
            self.say(t.dim, &says);
        }
    }

    pub fn fellowship(&mut self) {
        let t = self.t();
        let g = self.g;
        let Some(f) = g.fellowship_view.as_ref().filter(|f| !f.members.is_empty()) else {
            self.line(t.text, "Not in a fellowship.");
            return;
        };
        let count = f.members.len();
        let leader = f.members.iter().find(|m| m.id == f.leader);
        self.section(if f.name.is_empty() {
            "Fellowship"
        } else {
            &f.name
        });
        let yes = |on: bool| if on { "yes" } else { "no" }.to_owned();
        // Some servers take more than the game's nine, and don't say how many.
        let members = if count > FELLOWS {
            count.to_string()
        } else {
            format!("{count} / {FELLOWS}")
        };
        let recruit = if count == FELLOWS {
            "fellowship full"
        } else if f.open_fellow || g.player_id == Some(f.leader) {
            "you can recruit"
        } else {
            "must be open or leader"
        };
        self.fields(&[
            (
                "Leader",
                leader.map_or_else(|| "-".into(), |m| m.name.clone()),
            ),
            ("Members", members),
            ("Open", yes(f.open_fellow)),
            ("Locked", yes(f.locked)),
            (
                "Experience",
                if f.share_xp { "shared" } else { "not shared" }.into(),
            ),
            ("Recruit", recruit.into()),
        ]);
        self.section("Members");
        let mut rows: Vec<_> = f.members.iter().filter(|m| !m.name.is_empty()).collect();
        rows.sort_by_key(|m| (m.id != f.leader, m.name.to_lowercase()));
        let at = self.columns(&[Column("", 0.0), Column("", 90.0)]);
        for (i, m) in rows.into_iter().enumerate() {
            let Some((y, _)) = self.table_row(&format!("fellow {}", m.name), i, false) else {
                continue;
            };
            if m.id == f.leader {
                self.cell(&at[0], y, fixed::GOLD, &format!("{} (leader)", m.name));
            } else {
                self.cell(&at[0], y, t.text, &m.name);
            }
            if m.level > 0 {
                self.cell(&at[1], y, t.dim, &format!("level {}", m.level));
            }
        }
    }
}
