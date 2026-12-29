//! RynthLua's window and the host's scripts: what the player asks goes to the host, and the
//! scripts, the question that waits and the console shown come back.

use std::collections::BTreeSet;
use std::sync::Arc;

use pyreal_horizon::runtime::HorizonFrontEnd;
use pyreal_horizon::ui::panels::lua_window::{
    LuaAuto, LuaConsole, LuaQuestion, LuaRequest, LuaRow, LuaView, ScriptStripView, ScriptWindow,
};
use pyreal_plugin_host::immediate::Rect;
use pyreal_plugin_host::scripts::{Ability, Auto, ScriptAsk, ScriptRow, ScriptStrip};
use pyreal_plugin_host::PluginHost;

/// What the window was last given.
#[derive(Debug, Default)]
pub(crate) struct ScriptSurface {
    open: bool,
    console: Option<Arc<LuaConsole>>,
}

const fn auto_of(a: LuaAuto) -> Auto {
    match a {
        LuaAuto::Off => Auto::Off,
        LuaAuto::Global => Auto::Global,
        LuaAuto::Character => Auto::Character,
    }
}

fn abilities(keys: &[&'static str]) -> BTreeSet<Ability> {
    keys.iter().filter_map(|k| Ability::parse(k)).collect()
}

fn keys(of: &BTreeSet<Ability>) -> Vec<&'static str> {
    of.iter().map(|a| a.key()).collect()
}

fn row_view(r: ScriptRow) -> LuaRow {
    let found = r.found.unwrap_or_default();
    LuaRow {
        file: !found.name.is_empty(),
        folder: found.folder,
        description: found.description,
        name: r.name,
        running: r.running,
        auto: match r.auto {
            Auto::Off => LuaAuto::Off,
            Auto::Global => LuaAuto::Global,
            Auto::Character => LuaAuto::Character,
        },
        ended: r.ended,
        error: r.error,
        may: keys(&r.grants),
        denied: keys(&r.denied),
    }
}

/// The strip over a script's window, for Horizon to draw. The scripts' windows are drawn at the
/// screen's own pixels.
/// Strip `s` as the interface draws it on a window whose corner is at `origin` of the plugins'
/// area, at `k` of its pixels to one there.
pub(crate) fn strip_view(s: ScriptStrip, origin: (f32, f32), k: f32) -> ScriptStripView {
    let rect = |r: Rect| {
        let (x, y) = ((r.x - origin.0) * k, (r.y - origin.1) * k);
        pyreal_horizon::draw::Rect::new(x, y, r.w * k, r.h * k)
    };
    ScriptStripView {
        rect: rect(s.rect),
        close: rect(s.close),
        over_close: s.over_close,
        pop: s.pop.map(rect),
        over_pop: s.over_pop,
        out: s.out,
        name: s.name,
        script: s.script,
    }
}

/// The running scripts' own windows that ask for a place in the list.
fn windows_of(host: &PluginHost) -> Vec<ScriptWindow> {
    let listed = host.script_huds().filter(|(_, h)| h.bar);
    listed
        .map(|(script, h)| ScriptWindow {
            script: script.to_owned(),
            id: h.id,
            name: h.name.clone(),
            shown: h.shown,
            error: h.error.clone(),
        })
        .collect()
}

impl ScriptSurface {
    /// Carry the window's asks to `host` and the scripts back to `ui`.
    pub(crate) fn carry(&mut self, host: &mut PluginHost, ui: &mut HorizonFrontEnd) {
        for r in ui.take_lua_requests() {
            let ask = match r {
                LuaRequest::Start(name) => ScriptAsk::Start(name),
                LuaRequest::Stop(name) => ScriptAsk::Stop(name),
                LuaRequest::StopAll => ScriptAsk::StopAll,
                LuaRequest::Autostart(name, auto) => ScriptAsk::Autostart(name, auto_of(auto)),
                LuaRequest::Exec { name, code } => ScriptAsk::Exec(name, code),
                LuaRequest::Run { name, code } => ScriptAsk::Run { name, code },
                LuaRequest::Save { name, code } => ScriptAsk::Save { name, code },
                LuaRequest::Delete(name) => ScriptAsk::Delete(name),
                LuaRequest::Clear(name) => ScriptAsk::ClearConsole(name),
                LuaRequest::Allow(ticked) => ScriptAsk::Allow(abilities(&ticked)),
                LuaRequest::Refuse => ScriptAsk::Refuse,
                LuaRequest::Grant { name, key, on } => match Ability::parse(key) {
                    Some(a) => ScriptAsk::Grant(name, a, on),
                    None => continue,
                },
                LuaRequest::ShowWindow { script, id, on } => ScriptAsk::ShowHud(script, id, on),
                LuaRequest::Refresh => ScriptAsk::Refresh,
                LuaRequest::Folder => {
                    if let Some(dir) = host.scripts().and_then(|s| s.folder) {
                        let _ = std::fs::create_dir_all(&dir);
                        pyreal_client_runtime::hitch::open_folder(&dir);
                    }
                    continue;
                }
                LuaRequest::Open(name) => {
                    let text = host.script_source(&name);
                    ui.lua_loaded(&name, text);
                    continue;
                }
            };
            host.script_ask(ask);
        }
        ui.set_script_windows(windows_of(host));
        let asked = host.take_script_window();
        let open = ui.lua_shown() || asked;
        if !open {
            self.open = false;
            return;
        }
        if !std::mem::replace(&mut self.open, true) {
            // Files put in the folder since it was last shown.
            host.script_ask(ScriptAsk::Refresh);
        }
        let Some(view) = host.scripts() else {
            ui.set_lua(LuaView::default());
            return;
        };
        ui.set_lua(LuaView {
            rows: view.rows.into_iter().map(row_view).collect(),
            question: view.question.map(|q| LuaQuestion {
                name: q.name,
                changed: q.changed,
                ticked: keys(&q.ticked),
            }),
            abilities: Ability::ALL.iter().map(|a| (a.key(), a.label())).collect(),
            said: view.said,
            character: view.character,
            console: self.console(host, &ui.lua_console_wanted()),
        });
        if asked {
            ui.show_lua_question();
        }
    }

    /// Script `name`'s console, copied only when it has changed.
    fn console(&mut self, host: &PluginHost, name: &str) -> Option<Arc<LuaConsole>> {
        let now = host.script_console(name);
        let same = |c: &Arc<LuaConsole>| c.name == name && now.is_some_and(|n| n.seq() == c.seq);
        if !self.console.as_ref().is_some_and(same) {
            self.console = now.map(|c| {
                Arc::new(LuaConsole {
                    name: name.to_owned(),
                    seq: c.seq(),
                    lines: c.lines().map(str::to_owned).collect(),
                })
            });
        }
        self.console.clone()
    }
}
