//! The Clients list drawn ([`crate::clients::ClientsView`]): a row for each Pyreal on this machine
//! with its character and world, what it is doing, its CPU, memory and power, and its Show,
//! Low-Power and Log Out buttons, or Retry for a refused sign-in; under the rows Play Several's
//! switch for every client. The front door draws it under Play Several, and each client in its
//! Clients window.

use pyreal_client_runtime::monitor;

use crate::art::Family;
use crate::clients::{ClientRow, ClientsRequest, ClientsView};
use crate::draw::Rect;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};

/// The list's first line.
pub const INTRO: &str = "Every Pyreal running on this computer.";
/// Play Several's switch.
pub const SWITCH: &str = "Low-Power Mode for every client that isn't the active window.";
/// The Low-Power button's tip.
pub const LOW_POWER_TIP: &str =
    "Puts this client in Low-Power Mode until you press Leave Low-Power Mode in its window.";
/// The height of a row, unscaled.
pub const ROW_H: f32 = 46.0;
/// The height of the column names, unscaled.
pub const HEAD_H: f32 = 22.0;

/// The row's first line: its character, else where it is.
#[must_use]
pub fn who_text(row: &ClientRow) -> String {
    let who = if row.character.trim().is_empty() {
        "At the server list".to_owned()
    } else {
        row.character.clone()
    };
    if row.this_client {
        format!("{who} (this window)")
    } else {
        who
    }
}

/// What it is doing, with Low-Power when it shows.
#[must_use]
pub fn doing_text(row: &ClientRow) -> String {
    let doing = row.doing.trim().trim_end_matches('.');
    match (doing.is_empty(), row.low_power) {
        (true, true) => "Low-Power".to_owned(),
        (true, false) => String::new(),
        (false, true) => format!("{doing}. Low-Power"),
        (false, false) => doing.to_owned(),
    }
}

/// Its CPU now: "31%".
#[must_use]
pub fn cpu_text(row: &ClientRow) -> String {
    row.cpu.map(monitor::percent).unwrap_or_default()
}

/// Its memory in use: "1.4 GB".
#[must_use]
pub fn memory_text(row: &ClientRow) -> String {
    row.memory.map(monitor::memory_words).unwrap_or_default()
}

/// Its power as a word, an estimate saying so: "High", "Low, estimated".
#[must_use]
pub fn power_text(row: &ClientRow) -> String {
    row.power.map_or_else(String::new, |w| {
        let level = monitor::power_level(w);
        if row.power_estimated {
            format!("{level}, estimated")
        } else {
            level.to_owned()
        }
    })
}

/// Where each column starts across a list `w` wide at `k`: name, doing, CPU, memory, power and
/// the buttons.
fn columns(x: f32, w: f32, k: f32) -> [f32; 6] {
    let buttons = 258.0 * k;
    let figures = 268.0 * k;
    let text = (w - buttons - figures - 16.0 * k).max(120.0 * k);
    let name = text * 0.5;
    let doing = x + 8.0 * k + name;
    let cpu = doing + text - name + 8.0 * k;
    [
        x + 8.0 * k,
        doing,
        cpu,
        cpu + 56.0 * k,
        cpu + 140.0 * k,
        x + w - buttons,
    ]
}

/// What a list drew this frame: every line, and each button by name ("Show 4242"), for tests.
#[derive(Debug, Clone, Default)]
pub struct Drawn {
    pub texts: Vec<String>,
    pub controls: Vec<(String, Rect)>,
}

/// The rows across `area`, scrolled by `scroll`, with the column names over them: the player's
/// presses go to `requests`, and what was drawn to `drawn`.
pub fn rows(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    area: Rect,
    view: &ClientsView,
    scroll: &mut f32,
    requests: &mut Vec<ClientsRequest>,
    drawn: &mut Drawn,
) {
    let texts = &mut drawn.texts;
    let controls = &mut drawn.controls;
    let k = p.scale;
    let name_style = TextStyle::new(Family::Body, 15.0, 0xFFFF_FFFF).edge(0xFF00_0000);
    let dim = TextStyle::new(Family::Body, 13.0, ctx.colours.dim()).edge(0xFF00_0000);
    let text = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(0xFF00_0000);
    let warn = TextStyle::new(Family::Body, 13.0, 0xFFFF_9A6A).edge(0xFF00_0000);
    let [c_name, c_doing, c_cpu, c_mem, c_power, c_buttons] = columns(area.x, area.w, k);
    for (x, label) in [
        (c_name, "Character"),
        (c_doing, "Doing"),
        (c_cpu, "CPU"),
        (c_mem, "Memory"),
        (c_power, "Power"),
    ] {
        p.text(&dim, x, area.y, label);
        texts.push(label.to_owned());
    }
    let list = Rect::new(area.x, area.y + HEAD_H * k, area.w, area.h - HEAD_H * k);
    let row_h = ROW_H * k;
    #[allow(clippy::cast_precision_loss)]
    let content = row_h * view.rows.len() as f32;
    let offset = kit::scroll(p, ctx, list, content, scroll);
    let inside = ctx.input.hover(&list);
    p.list.push_clip(list);
    for (i, row) in view.rows.iter().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let r = Rect::new(
            list.x,
            list.y + row_h * i as f32 - offset,
            list.w - 12.0 * k,
            row_h - 4.0 * k,
        );
        if r.bottom() < list.y || r.y > list.bottom() {
            continue;
        }
        p.fill(
            r,
            if row.this_client {
                0x9018_3050
            } else {
                0x8010_1830
            },
        );
        let who = who_text(row);
        let name_w = c_doing - c_name - 8.0 * k;
        p.text(
            &name_style,
            c_name,
            r.y + 4.0 * k,
            &p.fit(&name_style, &who, name_w),
        );
        p.text(
            &dim,
            c_name,
            r.y + 23.0 * k,
            &p.fit(&dim, &row.world, name_w),
        );
        texts.push(who);
        texts.push(row.world.clone());
        let middle = |h: f32| r.y + (r.h - h) / 2.0;
        let line = 18.0 * k;
        let b = |x: f32, w: f32| Rect::new(x, middle(28.0 * k), w * k, 28.0 * k);
        if let Some(why) = &row.refused {
            let room = c_buttons - c_doing - 12.0 * k;
            let lines = p.wrap(&warn, why, room);
            #[allow(clippy::cast_precision_loss)]
            let mut y = middle(line * lines.len().min(2) as f32);
            for l in lines.iter().take(2) {
                p.text(&warn, c_doing, y, l);
                y += line;
            }
            texts.push(why.clone());
            let retry = b(c_buttons + 182.0 * k, 76.0);
            controls.push((format!("Retry {}", row.pid), retry));
            if kit::button(p, ctx, retry, "Retry", true) && inside {
                requests.push(ClientsRequest::Retry(row.pid));
            }
            texts.push("Retry".to_owned());
            continue;
        }
        let doing = doing_text(row);
        let doing_w = c_cpu - c_doing - 8.0 * k;
        p.text(&text, c_doing, middle(line), &p.fit(&text, &doing, doing_w));
        for (x, w, v) in [
            (c_cpu, c_mem - c_cpu, cpu_text(row)),
            (c_mem, c_power - c_mem, memory_text(row)),
            (c_power, c_buttons - c_power, power_text(row)),
        ] {
            p.text_in(
                &text,
                Rect::new(x, r.y, w - 6.0 * k, r.h),
                Align::Left,
                &p.fit(&text, &v, w - 6.0 * k),
            );
            texts.push(v);
        }
        texts.push(doing);
        let show = b(c_buttons, 70.0);
        let low = b(c_buttons + 76.0 * k, 100.0);
        let out = b(c_buttons + 182.0 * k, 76.0);
        controls.push((format!("Show {}", row.pid), show));
        controls.push((format!("Low-Power {}", row.pid), low));
        controls.push((format!("Log Out {}", row.pid), out));
        if kit::button(p, ctx, show, "Show", true) && inside {
            requests.push(ClientsRequest::Show(row.pid));
        }
        if kit::button(p, ctx, low, "Low-Power", !row.low_power) && inside {
            requests.push(ClientsRequest::LowPower(row.pid));
        }
        if inside && ctx.input.hover(&low) {
            kit::tooltip(p, ctx, "Low-Power", &[LOW_POWER_TIP.to_owned()]);
        }
        if kit::button(p, ctx, out, "Log Out", row.signed_in) && inside {
            requests.push(ClientsRequest::LogOut(row.pid));
        }
        texts.extend(["Show", "Low-Power", "Log Out"].map(str::to_owned));
    }
    p.list.pop_clip();
}

/// Play Several's switch in `r`, its line beside it.
pub fn switch(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    view: &ClientsView,
    requests: &mut Vec<ClientsRequest>,
    drawn: &mut Drawn,
) {
    let k = p.scale;
    let label = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(0xFF00_0000);
    let tick = Rect::new(r.x, r.y, 22.0 * k, 22.0 * k);
    drawn.controls.push(("switch".to_owned(), tick));
    if let Some(on) = kit::checkbox(p, ctx, tick, view.background_low_power) {
        requests.push(ClientsRequest::BackgroundLowPower(on));
    }
    p.text(&label, tick.right() + 8.0 * k, r.y + 2.0 * k, SWITCH);
    drawn.texts.push(SWITCH.to_owned());
}

/// Whether any client has a character to log out.
#[must_use]
pub fn any_signed_in(view: &ClientsView) -> bool {
    view.rows.iter().any(|r| r.signed_in)
}
