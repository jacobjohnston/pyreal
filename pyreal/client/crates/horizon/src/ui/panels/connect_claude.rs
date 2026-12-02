//! Connect Claude: the owner's own Claude API key for Buff Others' AI answers, pasted, tested and
//! kept in the system keychain, the model, the daily limit and the answers per player, and the
//! fixed line players are told. The window never holds the key: Paste asks the client to read the
//! clipboard, and the client hands back only its last four characters ([`ConnectView`]).

use super::{WindowId, Windows};
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::Outcome;

/// How the last test of the key went, as the window says it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum TestShown {
    #[default]
    Untested,
    Testing,
    Works,
    /// Anthropic refused it, and why.
    Refused(String),
    /// The test could not tell, and why.
    Failed(String),
}

/// What the client tells the window each frame.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConnectView {
    /// This client can reach Claude at all.
    pub reach: bool,
    /// The key pasted or kept, as dots and its last four characters.
    pub shown: Option<String>,
    /// A key was pasted and not saved yet.
    pub pasted: bool,
    /// A key is kept in the keychain.
    pub kept: bool,
    pub tested: TestShown,
    /// What went wrong with the keychain or the paste.
    pub problem: Option<String>,
    /// The model chosen: 0 Claude Haiku 5.5, 1 Claude Sonnet 5.5.
    pub model: usize,
    pub daily_cents: u32,
    pub per_player_hour: u32,
    /// Today's answers and spend, and this month's spend, in words.
    pub today: String,
    pub month: String,
}

/// What the window asks of the client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectRequest {
    /// Read the clipboard as the key.
    Paste,
    Test,
    /// Keep the pasted key in the keychain.
    Save,
    /// Delete the key from the keychain.
    Remove,
    Model(usize),
    DailyCents(u32),
    PerPlayerHour(u32),
    /// The window closed: a key pasted and not saved is forgotten.
    Closed,
}

/// The models offered, as the picker names them.
pub const MODELS: [&str; 2] = ["Claude Haiku 5.5, the cheapest", "Claude Sonnet 5.5"];
/// The daily limits offered, in cents.
pub const DAILY_CENTS: [u32; 8] = [10, 25, 50, 100, 200, 500, 1000, 2000];
/// The answers per player an hour offered.
pub const PER_PLAYER: [u32; 6] = [3, 5, 10, 15, 20, 30];

/// Where players get a key.
pub const CONSOLE_URL: &str = "https://platform.claude.com";

/// The window's words.
pub const INTRO: &str = "Buff Others can answer requests it does not recognise with Claude. It \
     uses your own Claude API key, and Anthropic bills your account for each reply.";
pub const KEPT_LINE: &str = "Your key is kept in the system keychain. Plugins can't read it, and \
     it never goes in a bug report.";
pub const TOLD_NOTE: &str = "The bot says this in its first AI reply to each player. It can't be \
     turned off.";
pub const CONSOLE_NOTE: &str =
    "Set a spend limit in the Claude Console too, so a mistake can't cost more than you chose.";
pub const NO_REACH: &str = "This copy of Pyreal can't reach Claude, so the key can't be used here.";
pub const NO_KEY: &str = "No key yet. Copy your key, then press Paste.";

/// A limit in cents as the picker says it.
#[must_use]
pub fn cents_words(c: u32) -> String {
    match c {
        100 => "1 dollar".to_owned(),
        c if c % 100 == 0 => format!("{} dollars", c / 100),
        c => format!("{c} cents"),
    }
}

/// The window's own state, and its way to the client.
#[derive(Debug, Default)]
pub struct ConnectWindow {
    /// Written by the client each frame.
    pub view: ConnectView,
    /// Emptied by the client each frame.
    pub requests: Vec<ConnectRequest>,
    /// Each control drawn last frame, by its label, for tests.
    pub controls: Vec<(String, Rect)>,
    /// Every line of text drawn last frame, for tests.
    pub texts: Vec<String>,
    /// Remove was pressed once and must be pressed again.
    remove_armed: bool,
    was_open: bool,
}

impl Windows {
    /// Every frame: the window closing forgets a key pasted and not saved.
    pub(super) fn follow_connect_claude(&mut self) {
        let open = self.is_open(WindowId::ConnectClaude);
        let c = &mut self.connect_claude;
        if c.was_open && !open {
            c.requests.push(ConnectRequest::Closed);
            c.remove_armed = false;
        }
        c.was_open = open;
    }

    #[allow(clippy::too_many_lines)]
    pub(super) fn connect_claude_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        body: Rect,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let text = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let head =
            TextStyle::new(Family::Body, 13.0, ctx.colours.heading()).edge(ctx.colours.edge());
        let pad = 14.0 * k;
        let x = body.x + pad;
        let w = body.w - 2.0 * pad;
        let c = &mut self.connect_claude;
        c.controls.clear();
        c.texts.clear();
        let v = c.view.clone();
        let mut y = body.y + 10.0 * k;
        y = para(p, &mut c.texts, &text, x, y, w, INTRO) + 10.0 * k;

        // The key: its dots and last four, Paste and Test, and how the test went.
        let bh = 26.0 * k;
        let paste_w = kit::button_label_width(p, "Paste") + 28.0 * k;
        let test_w = kit::button_label_width(p, "Test") + 28.0 * k;
        let field = Rect::new(x, y, w - paste_w - test_w - 16.0 * k - 90.0 * k, bh);
        p.fill(field, 0x6010_0C08);
        let shown = v.shown.clone().unwrap_or_else(|| NO_KEY.to_owned());
        let style = if v.shown.is_some() { text } else { dim };
        p.text_in(&style, field.offset(8.0 * k, 0.0), Align::Left, &shown);
        c.texts.push(shown);
        c.controls.push(("key".into(), field));
        let paste = Rect::new(field.right() + 8.0 * k, y, paste_w, bh);
        let test = Rect::new(paste.right() + 8.0 * k, y, test_w, bh);
        if button(&mut c.controls, p, ctx, paste, "Paste", v.reach) {
            c.requests.push(ConnectRequest::Paste);
        }
        if button(
            &mut c.controls,
            p,
            ctx,
            test,
            "Test",
            v.reach && v.shown.is_some(),
        ) {
            c.requests.push(ConnectRequest::Test);
        }
        let (said, colour) = match &v.tested {
            TestShown::Untested => (String::new(), ctx.colours.dim()),
            TestShown::Testing => ("Testing...".to_owned(), ctx.colours.dim()),
            TestShown::Works => ("Works".to_owned(), super::automation::OK),
            TestShown::Refused(_) => ("Refused".to_owned(), 0xFFE0_6A58),
            TestShown::Failed(_) => ("Not tested".to_owned(), super::automation::AT),
        };
        if !said.is_empty() {
            p.text_in(
                &text.colour(colour),
                Rect::new(test.right() + 10.0 * k, y, 90.0 * k, bh),
                Align::Left,
                &said,
            );
            c.texts.push(said);
        }
        y += bh + 6.0 * k;
        let why = match &v.tested {
            TestShown::Refused(w) | TestShown::Failed(w) => Some(w.clone()),
            _ => None,
        }
        .or_else(|| v.problem.clone())
        .or_else(|| (!v.reach).then(|| NO_REACH.to_owned()));
        if let Some(why) = why {
            y = para(
                p,
                &mut c.texts,
                &text.colour(super::automation::AT),
                x,
                y,
                w,
                &why,
            );
            y += 4.0 * k;
        }
        y = para(p, &mut c.texts, &dim, x, y, w, KEPT_LINE) + 12.0 * k;

        // The model and the limits.
        let label_w = 150.0 * k;
        let pick_w = (300.0 * k).min(w - label_w);
        let picker = |c: &mut ConnectWindow,
                      p: &mut Painter<'_>,
                      ctx: &mut Ctx<'_>,
                      y: f32,
                      label: &str,
                      names: &[String],
                      at: usize|
         -> Option<usize> {
            p.text_in(&text, Rect::new(x, y, label_w, bh), Align::Left, label);
            c.texts.push(label.to_owned());
            let r = Rect::new(x + label_w, y, pick_w, bh);
            c.controls.push((label.to_owned(), r));
            c.texts.push(names[at].clone());
            let refs: Vec<&str> = names.iter().map(String::as_str).collect();
            kit::stepper(p, ctx, r, &refs, at)
        };
        let models: Vec<String> = MODELS.iter().map(|m| (*m).to_owned()).collect();
        if let Some(i) = picker(c, p, ctx, y, "Model", &models, v.model.min(1)) {
            c.view.model = i;
            c.requests.push(ConnectRequest::Model(i));
        }
        y += bh + 8.0 * k;
        let limits: Vec<String> = DAILY_CENTS.iter().map(|c| cents_words(*c)).collect();
        let at = DAILY_CENTS
            .iter()
            .position(|d| *d >= v.daily_cents)
            .unwrap_or(DAILY_CENTS.len() - 1);
        if let Some(i) = picker(c, p, ctx, y, "Daily limit", &limits, at) {
            c.view.daily_cents = DAILY_CENTS[i];
            c.requests.push(ConnectRequest::DailyCents(DAILY_CENTS[i]));
        }
        y += bh + 8.0 * k;
        let per: Vec<String> = PER_PLAYER.iter().map(|n| format!("{n} an hour")).collect();
        let at = PER_PLAYER
            .iter()
            .position(|d| *d >= v.per_player_hour)
            .unwrap_or(PER_PLAYER.len() - 1);
        if let Some(i) = picker(c, p, ctx, y, "Replies per player", &per, at) {
            c.view.per_player_hour = PER_PLAYER[i];
            c.requests
                .push(ConnectRequest::PerPlayerHour(PER_PLAYER[i]));
        }
        y += bh + 8.0 * k;
        if !v.today.is_empty() {
            let spent = format!("Spent today: {}. This month: {}.", v.today, v.month);
            y = para(p, &mut c.texts, &dim, x, y, w, &spent);
        }
        y = para(p, &mut c.texts, &dim, x, y, w, CONSOLE_NOTE) + 12.0 * k;

        // What players are told.
        p.text(&head, x, y, "What Players Are Told");
        c.texts.push("What Players Are Told".into());
        y += 20.0 * k;
        let told = format!("\"{DISCLOSURE}\"");
        y = para(p, &mut c.texts, &text, x, y, w, &told) + 4.0 * k;
        para(p, &mut c.texts, &dim, x, y, w, TOLD_NOTE);

        // The foot.
        let fy = body.bottom() - bh - 12.0 * k;
        let get = "Get a Key at platform.claude.com";
        let gr = Rect::new(x, fy, kit::button_label_width(p, get) + 28.0 * k, bh);
        if button(&mut c.controls, p, ctx, gr, get, true) {
            out.requests
                .push(pyreal_client_contract::UiRequest::ChatLinkClicked(
                    CONSOLE_URL.to_owned(),
                ));
        }
        let save_w = kit::button_label_width(p, "Save") + 36.0 * k;
        let save = Rect::new(body.right() - pad - save_w, fy, save_w, bh);
        if button(&mut c.controls, p, ctx, save, "Save", v.reach && v.pasted) {
            c.requests.push(ConnectRequest::Save);
        }
        let remove_label = if c.remove_armed {
            "Press Again to Remove"
        } else {
            "Remove Key"
        };
        let rw = kit::button_label_width(p, remove_label) + 28.0 * k;
        let remove = Rect::new(save.x - 8.0 * k - rw, fy, rw, bh);
        if button(
            &mut c.controls,
            p,
            ctx,
            remove,
            remove_label,
            v.kept || v.pasted,
        ) {
            if c.remove_armed {
                c.requests.push(ConnectRequest::Remove);
                c.remove_armed = false;
            } else {
                c.remove_armed = true;
            }
        }
    }
}

/// What Buff Others tells every player in its first AI reply: the engine's own line, word for
/// word (the client's tests hold the two the same).
pub const DISCLOSURE: &str =
    "I am automated and cast buffs on request. I use AI to answer, and your message is sent to Anthropic.";

fn button(
    controls: &mut Vec<(String, Rect)>,
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    label: &str,
    enabled: bool,
) -> bool {
    controls.push((label.to_owned(), r));
    kit::button(p, ctx, r, label, enabled)
}

fn para(
    p: &mut Painter<'_>,
    texts: &mut Vec<String>,
    style: &TextStyle,
    x: f32,
    y: f32,
    w: f32,
    t: &str,
) -> f32 {
    let lh = p.line_height(style);
    let mut y = y;
    for line in p.wrap(style, t, w) {
        p.text_in(style, Rect::new(x, y, w, lh), Align::Left, &line);
        y += lh;
    }
    texts.push(t.to_owned());
    y
}
