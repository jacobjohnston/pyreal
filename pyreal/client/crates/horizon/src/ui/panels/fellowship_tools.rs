//! DreamWeave's fellowship tools in the Fellowship window, shown with the DreamWeave interface:
//! a finder of the fellowships that can be joined, read from the reply to `/fship list`, with
//! Join; the leader's leech prevention and join password; Invite Nearby; and a notice when the
//! server warns the character that leech prevention is about to remove them.
//! Each command goes on the player's click and its reply is read from the chat as it comes:
//! nothing is asked on a timer, and what is shown says how old it is.

use pyreal_client_contract::view::FellowshipView;
use pyreal_client_contract::UiRequest;

use super::Windows;
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::game::{ChatLine, GameState};
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::Outcome;

/// The text boxes a join password is typed in: the finder's, and the leader's.
const JOIN_FIELD: u32 = 0x0C4B_3000;
const PASSWORD_FIELD: u32 = 0x0C4B_3001;

/// How tall the strip of the server's tools is over the fellowship's options, in layout units.
pub(super) const STRIP_H: f32 = 34.0;

/// How tall a row of the finder's list and a button along its foot are, in layout units.
const ROW_H: f32 = 30.0;
const BUTTON_H: f32 = 30.0;

/// How long after a reply's first line its other lines are taken as part of it, in seconds.
const REPLY_SECONDS: f64 = 2.0;

/// How long Refresh rests after a press, in seconds.
const REFRESH_REST: f64 = 3.0;

/// How long the server makes Invite Nearby wait, in seconds, until it says otherwise.
const INVITE_REST: f64 = 60.0;

/// The most characters of a join password, which is one word.
const PASSWORD_MAX: usize = 32;

/// How long a leech prevention notice stays up, in seconds.
pub const NOTICE_SECONDS: f64 = 10.0;

/// The fellowship chat type, which the server's own fellowship lines come in beside the fellows'.
const FELLOWSHIP_CHAT: u8 = 19;

/// A fellowship the server lists as one that can be joined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub name: String,
    /// Who leads it, the player a join names; `?` when the server does not know.
    pub leader: String,
    pub members: usize,
    pub max: usize,
    /// How many of its members are near the character, for one listed as near.
    pub here: Option<usize>,
    /// Closed, and joined with its password.
    pub password: bool,
}

impl Listed {
    /// Whether the server would take another member.
    #[must_use]
    pub const fn has_room(&self) -> bool {
        self.members < self.max
    }
}

/// One fellowship's row of the reply to `/fship list`:
/// `{name}[ [password]] - leader {leader}, {n}/{max} member(s)[ ({here} here)]`.
#[must_use]
pub fn listed_row(line: &str) -> Option<Listed> {
    let (name, rest) = line.trim().rsplit_once(" - leader ")?;
    let (leader, counts) = rest.split_once(", ")?;
    let here = counts
        .strip_suffix(" here)")
        .and_then(|c| c.rsplit_once('('))
        .and_then(|(_, n)| n.parse().ok());
    let (members, max) = counts.split_whitespace().next()?.split_once('/')?;
    let (name, password) = match name.strip_suffix(" [password]") {
        Some(n) => (n, true),
        None => (name, false),
    };
    Some(Listed {
        name: name.trim().to_owned(),
        leader: leader.trim().to_owned(),
        members: members.parse().ok()?,
        max: max.parse().ok()?,
        here,
        password,
    })
}

/// What one of the server's lines says about fellowships.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heard {
    /// The reply to `/fship list` begins.
    ListBegins,
    /// The server has no fellowship to join.
    NoneListed,
    Row(Listed),
    /// The reply to `/fship` begins.
    StatusBegins,
    /// The fellowship's members and the most it holds, from the reply to `/fship`.
    Members(usize),
    /// Leech prevention is on, or off.
    Leech(bool),
    /// The fellowship has a join password, or has none.
    Password(bool),
    /// Invite Nearby is refused for this many seconds.
    InviteRests(u32),
    /// Leech prevention removes the character in this many minutes.
    Warning(Option<u32>),
    /// Leech prevention removed the character, who may rejoin in this many minutes.
    Removed(Option<u32>),
}

/// The first whole number in `text`.
fn first_number(text: &str) -> Option<u32> {
    let from = text.find(|c: char| c.is_ascii_digit())?;
    let digits: String = text[from..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// What `line`, one line of a message of the server's, says about fellowships.
#[must_use]
pub fn heard(line: &str) -> Option<Heard> {
    let line = line.trim();
    let after = |prefix: &str| line.strip_prefix(prefix);
    if line == "Joinable fellowships:" {
        return Some(Heard::ListBegins);
    }
    if line.starts_with("There are no joinable fellowships") {
        return Some(Heard::NoneListed);
    }
    if after("Fellowship: ").is_some() {
        return Some(Heard::StatusBegins);
    }
    if let Some(counts) = after("Members: ") {
        let max = counts.split_whitespace().next()?.split_once('/')?.1;
        return max.parse().ok().map(Heard::Members);
    }
    if let Some(state) =
        after("Leech prevention: ").or_else(|| after("Leech prevention is currently "))
    {
        return match state.get(..2) {
            Some("ON") => Some(Heard::Leech(true)),
            Some("OF") => Some(Heard::Leech(false)),
            _ => None,
        };
    }
    if line.starts_with("Leech management enabled") {
        return Some(Heard::Leech(true));
    }
    if line.starts_with("Leech management disabled") {
        return Some(Heard::Leech(false));
    }
    if line.starts_with("Join password set")
        || line.starts_with("The fellowship leader set a join password")
        || line.starts_with("This fellowship's join password is")
        || line.starts_with("Join password: ")
    {
        return Some(Heard::Password(true));
    }
    if line.starts_with("Join password removed")
        || line.starts_with("The fellowship join password was removed")
        || line.starts_with("This fellowship has no join password")
    {
        return Some(Heard::Password(false));
    }
    if let Some(rest) = after("You can use /fship addlandblock again in ") {
        return first_number(rest).map(Heard::InviteRests);
    }
    if let Some(rest) = after("Fellowship inactivity warning") {
        return Some(Heard::Warning(first_number(rest)));
    }
    if let Some(rest) = after("You have been removed from the fellowship for inactivity") {
        let rejoin = rest.split_once("rejoin").and_then(|(_, r)| first_number(r));
        return Some(Heard::Removed(rejoin));
    }
    listed_row(line).map(Heard::Row)
}

/// `n` of `one`, or of `one` with an s.
fn counted(n: u32, one: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {one}s")
    }
}

/// The notice a leech prevention warning raises.
#[must_use]
pub fn warning_notice(minutes: Option<u32>) -> String {
    match minutes {
        Some(m) => format!(
            "Add experience to the fellowship within {} to stay in it.",
            counted(m, "minute")
        ),
        None => "Add experience to the fellowship soon to stay in it.".to_owned(),
    }
}

/// The notice a removal by leech prevention raises.
#[must_use]
pub fn removed_notice(rejoin: Option<u32>) -> String {
    let removed = "Leech prevention removed you from the fellowship.";
    match rejoin {
        Some(m) => format!("{removed} You can rejoin in {}.", counted(m, "minute")),
        None => removed.to_owned(),
    }
}

/// Whether `word` can be a join password: one word of up to 32 characters, and never `off`,
/// which takes the password away.
#[must_use]
pub fn password_fits(word: &str) -> bool {
    !word.is_empty()
        && word.chars().count() <= PASSWORD_MAX
        && !word.chars().any(char::is_whitespace)
        && !word.eq_ignore_ascii_case("off")
}

/// How long ago `then` was at `now`, as the finder says it.
fn ago(now: f64, then: f64) -> String {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let minutes = ((now - then).max(0.0) / 60.0) as u32;
    if minutes == 0 {
        "Listed just now".to_owned()
    } else {
        format!("Listed {} ago", counted(minutes, "minute"))
    }
}

/// What the tools drew this frame: each line, and each control with its place.
#[derive(Debug, Clone, Default)]
pub struct Drawn {
    pub texts: Vec<String>,
    pub controls: Vec<(String, Rect)>,
}

/// What the server has said of fellowships this login, and the tools' own choices.
#[derive(Debug, Default)]
pub struct Tools {
    /// Who the readings are for.
    who: String,
    /// The fellowships listed, and when, once the server has answered `/fship list`.
    pub listed: Option<(Vec<Listed>, f64)>,
    /// When a reply's first line came, while its other lines may follow.
    list_open: Option<f64>,
    status_open: Option<f64>,
    /// The most a fellowship holds, as the server last said.
    pub limit: Option<usize>,
    /// Whether leech prevention is on and a join password set, once the server has said.
    pub leech: Option<bool>,
    pub password: Option<bool>,
    /// The row chosen in the finder, the password typed for it, and how far it is scrolled.
    chosen: Option<usize>,
    join_password: String,
    scroll: f32,
    /// The leader's password box is open, with what is typed in it.
    editing: bool,
    typed: String,
    /// When Refresh was last pressed, and when Invite Nearby may be pressed again.
    refreshed: Option<f64>,
    invite_ready: f64,
    /// The notices waiting for the HUD.
    notices: Vec<String>,
    pub drawn: Drawn,
}

impl Tools {
    /// Follow the session: another character or server starts over, and leaving a fellowship
    /// forgets what was said of it.
    fn follow(&mut self, state: &GameState) {
        let who = if state.in_world {
            format!("{}|{}", state.address, state.name)
        } else {
            String::new()
        };
        if who != self.who {
            *self = Self {
                who,
                ..Self::default()
            };
        }
        match &state.fellowship_view {
            None => {
                (self.leech, self.password) = (None, None);
                self.editing = false;
                self.typed.clear();
            }
            // Opening a fellowship takes its password away.
            Some(f) if f.open_fellow => self.password = Some(false),
            Some(_) => {}
        }
    }

    /// This frame's chat at `now`: the server's fellowship lines read. A line in the fellowship
    /// chat is the server's only when it starts as none of a fellow's does, and is read for
    /// what the server says there alone.
    pub fn hear(&mut self, lines: &[ChatLine], now: f64) {
        for line in lines {
            let text = crate::ui::hud::chat_links(&line.text).0;
            if super::dreamweave::from_server(line.chat_type) {
                for h in text.lines().filter_map(heard) {
                    self.take(h, now);
                }
            } else if line.chat_type == FELLOWSHIP_CHAT {
                let said = text.lines().next().and_then(heard).filter(|h| {
                    matches!(
                        h,
                        Heard::Leech(_)
                            | Heard::Password(_)
                            | Heard::Warning(_)
                            | Heard::Removed(_)
                    )
                });
                if let Some(h) = said {
                    self.take(h, now);
                }
            }
        }
    }

    fn take(&mut self, heard: Heard, now: f64) {
        let open = |at: Option<f64>| at.is_some_and(|t| now - t <= REPLY_SECONDS);
        let list_open = open(self.list_open);
        match heard {
            Heard::ListBegins => {
                self.listed = Some((Vec::new(), now));
                self.list_open = Some(now);
                self.chosen = None;
            }
            Heard::NoneListed => {
                self.listed = Some((Vec::new(), now));
                self.list_open = None;
                self.chosen = None;
            }
            Heard::Row(row) => {
                if let Some((rows, _)) = self.listed.as_mut().filter(|_| list_open) {
                    self.limit = Some(row.max);
                    rows.push(row);
                }
            }
            Heard::StatusBegins => {
                self.status_open = Some(now);
            }
            Heard::Members(max) => {
                if open(self.status_open) {
                    self.limit = Some(max);
                }
            }
            Heard::Leech(on) => {
                self.leech = Some(on);
                // The reply to `/fship` names a password after this line, when there is one.
                if open(self.status_open) {
                    self.password = Some(false);
                }
            }
            Heard::Password(set) => self.password = Some(set),
            Heard::InviteRests(seconds) => self.invite_ready = now + f64::from(seconds),
            Heard::Warning(minutes) => self.notices.push(warning_notice(minutes)),
            Heard::Removed(rejoin) => self.notices.push(removed_notice(rejoin)),
        }
    }
}

/// A chat line sent for the player's click.
fn send(out: &mut Outcome, text: String) {
    out.requests
        .push(UiRequest::ChatLineOnBehalf { text, window: 0 });
}

impl Windows {
    /// This frame's chat on DreamWeave at `now`; the notices it raises, for the top of the
    /// screen.
    pub fn hear_fellowship(&mut self, state: &GameState, now: f64) -> Vec<String> {
        let t = &mut self.fellowship_tools;
        t.follow(state);
        t.hear(&state.new_chat, now);
        std::mem::take(&mut t.notices)
    }

    /// The most a fellowship holds on the session's server: what DreamWeave last said, else the
    /// server's known rules, else retail's nine.
    pub(super) fn fellowship_limit(&self, state: &GameState) -> usize {
        let known =
            pyreal_client_runtime::known_servers::fellowship_rules(state.server_id.as_deref())
                .max_members;
        self.fellowship_tools
            .limit
            .filter(|_| super::dreamweave::on_dreamweave(state))
            .unwrap_or(known)
    }

    /// Whether the fellowship `f` has the strip of the server's tools: on DreamWeave, for its
    /// leader, and for a member of an open one, who may invite.
    pub(super) fn fellowship_strip_shown(&self, state: &GameState, f: &FellowshipView) -> bool {
        self.dreamweave_shown(state) && (state.player_id == Some(f.leader) || f.open_fellow)
    }

    /// The finder over `r`, for a character in no fellowship: the fellowships listed, Refresh,
    /// and Join with the chosen one's password.
    pub(super) fn fellowship_finder(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let now = ctx.time;
        let name = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let mut drawn = Drawn::default();
        let mut tip = None;
        let t = &mut self.fellowship_tools;
        let head = "Fellowships you can join";
        p.text(&dim, r.x + 8.0 * k, r.y, head);
        drawn.texts.push(head.to_owned());
        if let Some((_, at)) = &t.listed {
            let age = ago(now, *at);
            p.text_in(
                &dim,
                Rect::new(r.x, r.y, r.w - 8.0 * k, 18.0 * k),
                Align::Right,
                &age,
            );
            drawn.texts.push(age);
        }
        let foot = r.bottom() - BUTTON_H * k;
        let list = Rect::new(
            r.x,
            r.y + 22.0 * k,
            r.w,
            (foot - 8.0 * k - r.y - 22.0 * k).max(0.0),
        );
        let rows: &[Listed] = t.listed.as_ref().map_or(&[], |(rows, _)| rows);
        let empty = match &t.listed {
            None => Some("Select Refresh to list the fellowships you can join."),
            Some((rows, _)) if rows.is_empty() => Some("No fellowship can be joined right now."),
            Some(_) => None,
        };
        if let Some(text) = empty {
            p.text(&dim, list.x + 8.0 * k, list.y + 4.0 * k, text);
            drawn.texts.push(text.to_owned());
        }
        let scroller =
            kit::ScrollList::begin(p, ctx, list, rows.len(), (ROW_H + 2.0) * k, &mut t.scroll);
        for (i, f) in rows.iter().enumerate() {
            let Some(row) = scroller.row(i, ROW_H * k) else {
                continue;
            };
            let on = t.chosen == Some(i);
            if on || ctx.input.hover(&row) {
                crate::ui::pregame::list_highlight(p, row, on);
            }
            let mut facts = vec![
                format!("Led by {}", f.leader),
                format!("{} of {}", f.members, f.max),
            ];
            if let Some(here) = f.here {
                facts.push(format!("{here} nearby"));
            }
            if f.password {
                facts.push("Password".to_owned());
            }
            let facts = facts.join("  ·  ");
            let facts_w = p.measure(&dim, &facts);
            let title = p.fit(&name, &f.name, row.w - facts_w - 32.0 * k);
            p.text_in(
                &name,
                Rect::new(row.x + 8.0 * k, row.y, row.w - 16.0 * k, row.h),
                Align::Left,
                &title,
            );
            p.text_in(
                &dim,
                Rect::new(row.x, row.y, row.w - 8.0 * k, row.h),
                Align::Right,
                &facts,
            );
            drawn.texts.push(format!("{} | {facts}", f.name));
            drawn.controls.push((f.name.clone(), row));
            if ctx.over(&row) && ctx.input.clicked(&row) {
                t.chosen = Some(i);
                t.join_password.clear();
            }
        }
        scroller.end(p, ctx);
        let bw = 96.0 * k;
        let bh = BUTTON_H * k;
        let refresh = Rect::new(r.x, foot, bw, bh);
        let rested = t.refreshed.is_none_or(|at| now - at >= REFRESH_REST);
        if kit::button(p, ctx, refresh, "Refresh", rested) {
            t.refreshed = Some(now);
            send(out, "/fship list".to_owned());
        }
        drawn.controls.push(("Refresh".to_owned(), refresh));
        if ctx.input.hover(&refresh) {
            tip = Some((
                "Refresh".to_owned(),
                vec![
                    "Asks the server which fellowships you can join. Its answer comes in the \
                     chat as well."
                        .to_owned(),
                ],
            ));
        }
        let chosen = t.chosen.and_then(|i| rows.get(i)).cloned();
        let join = Rect::new(r.right() - bw, foot, bw, bh);
        let needs_password = chosen.as_ref().is_some_and(|f| f.password);
        if needs_password {
            let label = "Password";
            let lw = p.measure(&dim, label);
            let field = Rect::new(
                refresh.right() + 24.0 * k + lw,
                foot,
                (join.x - 8.0 * k - refresh.right() - 24.0 * k - lw).max(0.0),
                bh,
            );
            p.text_in(
                &dim,
                Rect::new(refresh.right() + 16.0 * k, foot, lw, bh),
                Align::Left,
                label,
            );
            kit::text_box_holding(
                p,
                ctx,
                field,
                &mut t.join_password,
                &mut self.typing_field,
                JOIN_FIELD,
                Align::Left,
                PASSWORD_MAX,
            );
            drawn.controls.push((label.to_owned(), field));
        }
        let word = t.join_password.trim().to_owned();
        let why_not = match &chosen {
            None => Some("Select a fellowship to join."),
            Some(f) if f.leader == "?" => {
                Some("The server does not know who leads that fellowship.")
            }
            Some(f) if !f.has_room() => Some("That fellowship is full."),
            Some(f) if f.password && !password_fits(&word) => {
                Some("Type the fellowship's password to join.")
            }
            Some(_) => None,
        };
        if kit::button(p, ctx, join, "Join", why_not.is_none()) {
            if let Some(f) = &chosen {
                let mut line = format!("/fship join {}", f.leader);
                if f.password {
                    line.push(' ');
                    line.push_str(&word);
                }
                send(out, line);
                t.join_password.clear();
            }
        }
        drawn.controls.push(("Join".to_owned(), join));
        if let Some(why) = why_not.filter(|_| ctx.input.hover(&join)) {
            tip = Some(("Join".to_owned(), vec![why.to_owned()]));
        }
        t.drawn = drawn;
        if tip.is_some() {
            self.tip = tip;
        }
    }

    /// The strip of the server's tools over `r`, for the fellowship `f`: Invite Nearby, and for
    /// its leader leech prevention and the join password.
    #[allow(clippy::too_many_lines)]
    pub(super) fn fellowship_strip(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        f: &FellowshipView,
        r: Rect,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let now = ctx.time;
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let leader = state.player_id == Some(f.leader);
        let full = f.members.len() >= self.fellowship_limit(state);
        let mut drawn = Drawn::default();
        let mut tip = None;
        let t = &mut self.fellowship_tools;
        let gap = 8.0 * k;
        let wide = |p: &Painter<'_>, label: &str| kit::button_label_width(p, label) + 28.0 * k;
        if t.editing && leader {
            let (set, remove, done) = ("Set", "Remove", "Done");
            let (sw, rw, dw) = (wide(p, set), wide(p, remove), wide(p, done));
            let label = "Join Password";
            let lw = p.measure(&dim, label);
            p.text_in(
                &dim,
                Rect::new(r.x + 8.0 * k, r.y, lw, r.h),
                Align::Left,
                label,
            );
            let field = Rect::new(
                r.x + 16.0 * k + lw,
                r.y,
                (r.w - 16.0 * k - lw - sw - rw - dw - 3.0 * gap).max(0.0),
                r.h,
            );
            let entered = kit::text_box_holding(
                p,
                ctx,
                field,
                &mut t.typed,
                &mut self.typing_field,
                PASSWORD_FIELD,
                Align::Left,
                PASSWORD_MAX,
            );
            drawn.controls.push((label.to_owned(), field));
            let word = t.typed.trim().to_owned();
            let fits = password_fits(&word);
            let set_r = Rect::new(field.right() + gap, r.y, sw, r.h);
            let remove_r = Rect::new(set_r.right() + gap, r.y, rw, r.h);
            let done_r = Rect::new(remove_r.right() + gap, r.y, dw, r.h);
            if (kit::button(p, ctx, set_r, set, fits) || entered) && fits {
                send(out, format!("/fship password {word}"));
                t.typed.clear();
                t.editing = false;
            }
            if kit::button(p, ctx, remove_r, remove, t.password != Some(false)) {
                send(out, "/fship password off".to_owned());
                t.typed.clear();
                t.editing = false;
            }
            if kit::button(p, ctx, done_r, done, true) {
                t.typed.clear();
                t.editing = false;
            }
            for (label, at) in [(set, set_r), (remove, remove_r), (done, done_r)] {
                drawn.controls.push((label.to_owned(), at));
            }
            if ctx.input.hover(&field) || ctx.input.hover(&set_r) {
                tip = Some((
                    label.to_owned(),
                    vec![
                        "One word of up to 32 characters.".to_owned(),
                        "Setting it closes the fellowship. Players join with it, and your fellows \
                         can read it."
                            .to_owned(),
                        "Never use your account password.".to_owned(),
                    ],
                ));
            }
            t.drawn = drawn;
            if tip.is_some() {
                self.tip = tip;
            }
            return;
        }
        t.editing = false;
        let invite = "Invite Nearby";
        let invite_r = Rect::new(r.x, r.y, wide(p, invite), r.h);
        let rests = (t.invite_ready - now).ceil();
        if kit::button(p, ctx, invite_r, invite, !full && rests <= 0.0) {
            t.invite_ready = now + INVITE_REST;
            send(out, "/fship addlandblock".to_owned());
        }
        drawn.controls.push((invite.to_owned(), invite_r));
        if ctx.input.hover(&invite_r) {
            let mut lines =
                vec!["Invites the players near you who are in no fellowship.".to_owned()];
            if full {
                lines.push("The fellowship is full.".to_owned());
            } else if rests > 0.0 {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let seconds = rests as u32;
                lines.push(format!("Ready again in {}.", counted(seconds, "second")));
            }
            tip = Some((invite.to_owned(), lines));
        }
        if leader {
            let leech = "Leech Prevention";
            let leech_r = Rect::new(
                invite_r.right() + 2.0 * gap,
                r.y,
                28.0 * k + p.measure(&dim, leech),
                r.h,
            );
            let on = t.leech.unwrap_or(false);
            if let Some(on) = kit::check_row(p, ctx, leech_r, on, &dim, leech) {
                let word = if on { "on" } else { "off" };
                send(out, format!("/fship noleech {word}"));
            }
            drawn.controls.push((leech.to_owned(), leech_r));
            if ctx.input.hover(&leech_r) {
                tip = Some((
                    leech.to_owned(),
                    vec![
                        "Removes a fellow who adds no experience to the fellowship for a while."
                            .to_owned(),
                        "The server warns them first, and never removes the leader.".to_owned(),
                    ],
                ));
            }
            let password = "Join Password";
            let pw = wide(p, password);
            let password_r = Rect::new(r.right() - pw, r.y, pw, r.h);
            if kit::button_lit(p, ctx, password_r, password, true, t.password == Some(true)) {
                t.editing = true;
            }
            drawn.controls.push((password.to_owned(), password_r));
            if ctx.input.hover(&password_r) {
                let set = match t.password {
                    Some(true) => "A join password is set.",
                    Some(false) => "No join password is set.",
                    None => "Set or remove the password players join with.",
                };
                tip = Some((password.to_owned(), vec![set.to_owned()]));
            }
        }
        t.drawn = drawn;
        if tip.is_some() {
            self.tip = tip;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(chat_type: u8, text: &str) -> ChatLine {
        ChatLine {
            chat_type,
            text: text.into(),
            window: 0,
        }
    }

    #[test]
    fn a_listed_fellowship_s_row_reads_its_name_leader_counts_and_password() {
        assert_eq!(
            listed_row("  Marsh Runners - leader Alder Fenn, 7/20 member(s) (3 here)"),
            Some(Listed {
                name: "Marsh Runners".into(),
                leader: "Alder Fenn".into(),
                members: 7,
                max: 20,
                here: Some(3),
                password: false,
            })
        );
        let closed = listed_row("  Late - Night Crew [password] - leader Bram, 20/20 member(s)")
            .expect("a row");
        assert_eq!(
            (closed.name.as_str(), closed.leader.as_str()),
            ("Late - Night Crew", "Bram")
        );
        assert!(closed.password && closed.here.is_none() && !closed.has_room());
        // The counts are read by their numbers, whatever words follow them.
        assert_eq!(
            listed_row("Dawn - leader ?, 2/25 members").map(|l| (l.members, l.max)),
            Some((2, 25))
        );
        for other in [
            "-- On your landblock --",
            "Joinable fellowships:",
            "Bram - leader of the pack",
            "Usage: /fship <create|add|join>",
        ] {
            assert_eq!(listed_row(other), None, "{other}");
        }
    }

    #[test]
    fn the_reply_to_fship_list_fills_the_finder_and_gives_the_server_s_limit() {
        let mut t = Tools::default();
        let reply = "Joinable fellowships:\n-- On your landblock --\n  Marsh Runners - leader \
                     Alder Fenn, 7/25 member(s) (3 here)\n-- Elsewhere --\n  Night Crew \
                     [password] - leader Bram, 2/25 member(s)";
        t.hear(&[line(5, reply)], 10.0);
        let (rows, at) = t.listed.clone().expect("listed");
        assert_eq!(at, 10.0);
        assert_eq!(
            rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
            ["Marsh Runners", "Night Crew"]
        );
        assert_eq!(t.limit, Some(25), "the server's own number");
        // A row long after the reply is no part of it; a new reply starts over.
        t.hear(&[line(5, "  Stray - leader Cole, 1/25 member(s)")], 60.0);
        assert_eq!(t.listed.as_ref().map(|(r, _)| r.len()), Some(2));
        t.hear(
            &[line(5, "There are no joinable fellowships on the server.")],
            70.0,
        );
        assert_eq!(t.listed, Some((Vec::new(), 70.0)));
    }

    /// The reply's lines may come as lines of their own.
    #[test]
    fn a_reply_that_comes_line_by_line_is_read_as_one() {
        let mut t = Tools::default();
        t.hear(
            &[
                line(5, "Joinable fellowships:"),
                line(5, "-- Elsewhere --"),
                line(5, "  Dawn - leader Cole, 4/20 member(s)"),
            ],
            5.0,
        );
        assert_eq!(t.listed.map(|(rows, _)| rows.len()), Some(1));
    }

    #[test]
    fn a_player_s_words_are_never_read_as_the_server_s() {
        let mut t = Tools::default();
        // A tell, and a fellow's line with the server's words inside it.
        t.hear(
            &[
                line(
                    3,
                    "Joinable fellowships:\n  Trap - leader Cole, 1/99 member(s)",
                ),
                line(
                    19,
                    "[Fellowship] Cole says, \"Fellowship inactivity warning: contribute XP \
                     within 1 minute(s)\"",
                ),
                line(19, "[Fellowship] Cole says, \"Leech management enabled\""),
                line(
                    19,
                    "[Fellowship] Cole says, \"hi\nLeech management enabled\"",
                ),
                line(
                    19,
                    "Joinable fellowships:\n  Trap - leader Cole, 1/99 member(s)",
                ),
            ],
            1.0,
        );
        assert!(t.listed.is_none() && t.limit.is_none() && t.leech.is_none());
        assert!(t.notices.is_empty());
    }

    #[test]
    fn the_leech_warnings_and_the_removal_raise_notices() {
        let mut t = Tools::default();
        t.hear(
            &[
                line(
                    19,
                    "Fellowship inactivity warning: contribute XP to the fellowship within 5 \
                     minute(s) or you will be removed for inactivity.",
                ),
                line(
                    19,
                    "Fellowship inactivity warning: contribute XP to the fellowship within 1 \
                     minute(s) or you will be removed for inactivity.",
                ),
                line(
                    19,
                    "You have been removed from the fellowship for inactivity - no XP \
                     contribution to the fellowship for over 20 minute(s). You may not rejoin \
                     this fellowship for 60 minute(s).",
                ),
            ],
            1.0,
        );
        assert_eq!(
            t.notices,
            [
                "Add experience to the fellowship within 5 minutes to stay in it.",
                "Add experience to the fellowship within 1 minute to stay in it.",
                "Leech prevention removed you from the fellowship. You can rejoin in 60 minutes.",
            ]
        );
        // The stable part alone still warns.
        assert_eq!(
            heard("Fellowship inactivity warning: act soon."),
            Some(Heard::Warning(None))
        );
        assert_eq!(
            warning_notice(None),
            "Add experience to the fellowship soon to stay in it."
        );
    }

    #[test]
    fn the_server_s_lines_tell_the_leech_prevention_and_the_password() {
        let mut t = Tools::default();
        let says = |t: &mut Tools, ty, text: &str, now| t.hear(&[line(ty, text)], now);
        says(
            &mut t,
            19,
            "Leech management enabled: members who do not contribute XP to the fellowship for \
             over 20 minute(s) will be removed and locked out for 60 minute(s).",
            1.0,
        );
        assert_eq!(t.leech, Some(true));
        says(&mut t, 19, "Leech management disabled.", 2.0);
        assert_eq!(t.leech, Some(false));
        says(
            &mut t,
            19,
            "The fellowship leader set a join password.",
            3.0,
        );
        assert_eq!(t.password, Some(true));
        says(&mut t, 5, "Join password removed.", 4.0);
        assert_eq!(t.password, Some(false));
        // The reply to `/fship`: its members line gives the limit, and no password line means
        // none is set.
        t.password = Some(true);
        says(
            &mut t,
            5,
            "Fellowship: Marsh Runners\n  Leader: Alder Fenn\n  Members: 3/20\n  Leech \
             prevention: ON\nUsage: /fship <create|add|join>",
            10.0,
        );
        assert_eq!(
            (t.limit, t.leech, t.password),
            (Some(20), Some(true), Some(false))
        );
        says(
            &mut t,
            5,
            "Fellowship: Marsh Runners\n  Members: 3/20\n  Leech prevention: OFF\n  Join \
             password: heron",
            20.0,
        );
        assert_eq!((t.leech, t.password), (Some(false), Some(true)));
        says(
            &mut t,
            5,
            "You can use /fship addlandblock again in 42 second(s).",
            30.0,
        );
        assert_eq!(t.invite_ready, 72.0);
    }

    #[test]
    fn a_join_password_is_one_word_of_up_to_thirty_two_characters() {
        assert!(password_fits("heron"));
        assert!(password_fits(&"a".repeat(32)));
        for bad in ["", "two words", "OFF", &"a".repeat(33)] {
            assert!(!password_fits(bad), "{bad:?}");
        }
    }

    #[test]
    fn leaving_the_fellowship_or_the_character_forgets_what_was_said() {
        let mut state = GameState {
            in_world: true,
            name: "Tester".into(),
            address: "play.example:9000".into(),
            fellowship_view: Some(FellowshipView::default()),
            ..GameState::default()
        };
        let mut t = Tools::default();
        t.follow(&state);
        t.hear(
            &[
                line(19, "Leech management enabled: members"),
                line(
                    5,
                    "Joinable fellowships:\n  Dawn - leader Cole, 4/20 member(s)",
                ),
            ],
            1.0,
        );
        t.follow(&state);
        assert_eq!(t.leech, Some(true));
        // Open, the fellowship has no password.
        state.fellowship_view = Some(FellowshipView {
            open_fellow: true,
            ..FellowshipView::default()
        });
        t.follow(&state);
        assert_eq!(t.password, Some(false));
        state.fellowship_view = None;
        t.follow(&state);
        assert_eq!((t.leech, t.password), (None, None));
        assert!(t.listed.is_some(), "the list is the server's, kept");
        state.name = "Another".into();
        t.follow(&state);
        assert!(t.listed.is_none() && t.limit.is_none());
    }

    #[test]
    fn the_finder_says_how_old_its_list_is() {
        assert_eq!(ago(30.0, 0.0), "Listed just now");
        assert_eq!(ago(61.0, 0.0), "Listed 1 minute ago");
        assert_eq!(ago(600.0, 0.0), "Listed 10 minutes ago");
    }
}
