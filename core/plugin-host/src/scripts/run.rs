//! Starting, running and stopping scripts, and the words of `/lua`.

use std::collections::BTreeSet;
use std::time::Duration;

use pyreal_client_contract::chat::interface::ChatMessage;
use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_plugin_api::{Event, ScriptEngine, Value};

use super::{
    check_name, package, trimmed, Ability, Auto, Console, FoundScript, Past, ScriptAsk,
    ScriptFiles, ScriptFolder, ScriptRow, ScriptSlot, Scripts, Yes, EDITOR, EVENTS_MS, EXEC,
    EXEC_NAME, FRAME_MS, HUD, MAX_RUNNING, SCOPE, SETTLED_SECS, SOURCE_BYTES, START, STOP, TICK,
    TURN_MS,
};
use crate::slot::{SlotState, Status};
use crate::storage::PluginFiles;
use crate::{actions, open_scope, PluginHost, Slot, HOST_ID};

const USAGE: &str = "/lua list | start <script> | stop <script>|all | restart <script> | \
                     exec <code> | execin <script> <code> | \
                     autostart <script> none|global|character | hud list|show|hide|toggle";

/// The words of `/lua` that are Pyreal's, never a script's command.
const WORDS: [&str; 9] = [
    "run",
    "start",
    "restart",
    "stop",
    "exec",
    "execin",
    "autostart",
    "list",
    "hud",
];

/// What the window shows of the scripts, apart from their consoles.
#[derive(Debug, Clone, Default)]
pub struct ScriptsView {
    pub rows: Vec<ScriptRow>,
    pub question: Option<super::Question>,
    /// The scripts folder on the disk.
    pub folder: Option<std::path::PathBuf>,
    /// What came of the last thing asked, and whether it is an error.
    pub said: Option<(String, bool)>,
    /// A character is in the world, so a script may be set to start with it.
    pub character: bool,
}

/// Why a script did not start.
enum Not {
    /// The player is asked first.
    Asked,
    Why(String),
}

const fn millis(ms: f64) -> Duration {
    // Whole microseconds: the shares are written in milliseconds.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    // LINT-OK: a few milliseconds, never negative.
    Duration::from_micros((ms * 1000.0) as u64)
}

impl PluginHost {
    /// The same host, running the scripts of `folder` with `engine`, each script's data kept in
    /// `files` under the script's name.
    #[must_use]
    pub fn with_scripts(
        mut self,
        engine: Box<dyn ScriptEngine>,
        folder: Box<dyn ScriptFolder>,
        files: Box<dyn PluginFiles>,
    ) -> Self {
        let kept = self.storage.load(HOST_ID, SCOPE);
        self.scripts = Some(Box::new(Scripts::new(
            engine,
            folder,
            files,
            kept.as_deref(),
        )));
        self.claimed_once = false;
        self
    }

    /// The scripts as the window lists them; none in a host that runs none.
    #[must_use]
    pub fn scripts(&self) -> Option<ScriptsView> {
        let s = self.scripts.as_deref()?;
        let character = self.script_character();
        let mut rows: Vec<ScriptRow> = s
            .found
            .iter()
            .map(|f| {
                let hash = s.hashes.get(&f.name.to_lowercase());
                ScriptRow {
                    name: f.name.clone(),
                    found: Some(f.clone()),
                    running: false,
                    transient: false,
                    auto: s.auto(&f.name, character.as_deref()),
                    yes: hash.map_or(Yes::New, |h| s.yes(&f.name, h)),
                    ended: None,
                    error: None,
                    grants: s.grants(&f.name),
                    denied: BTreeSet::new(),
                    huds: Vec::new(),
                    console_seq: 0,
                }
            })
            .collect();
        // Code run from the window or `/lua exec` is listed while its console is there to read.
        let mut row = |name: &str, console: &Console, denied: &BTreeSet<Ability>| -> usize {
            let at = rows
                .iter()
                .position(|r| r.name.to_lowercase() == name.to_lowercase())
                .unwrap_or_else(|| {
                    rows.push(ScriptRow {
                        name: name.to_owned(),
                        found: None,
                        running: false,
                        transient: true,
                        auto: Auto::Off,
                        yes: Yes::Given,
                        ended: None,
                        error: None,
                        grants: s.grants(name),
                        denied: BTreeSet::new(),
                        huds: Vec::new(),
                        console_seq: 0,
                    });
                    rows.len() - 1
                });
            rows[at].console_seq = console.seq();
            rows[at].error = console.last_error().map(str::to_owned);
            rows[at].denied.clone_from(denied);
            at
        };
        let past: Vec<(usize, Option<String>)> = s
            .past
            .values()
            .map(|p| (row(&p.name, &p.console, &p.denied), p.ended.clone()))
            .collect();
        let running: Vec<(usize, &ScriptSlot)> = self
            .plugins
            .iter()
            .filter_map(|p| p.state.script.as_deref())
            .map(|sc| (row(&sc.name, &sc.console, &sc.denied), sc))
            .collect();
        for (at, ended) in past {
            rows[at].ended = ended;
        }
        for (at, sc) in running {
            let r = &mut rows[at];
            r.running = true;
            r.ended = None;
            r.transient = sc.transient;
            r.grants.clone_from(&sc.grants);
            r.huds.clone_from(&sc.huds);
        }
        Some(ScriptsView {
            rows,
            question: s.question.clone(),
            folder: s.folder.path(),
            said: s.said.clone(),
            character: character.is_some(),
        })
    }

    /// Script `name`'s console: the running script's, or what it left.
    #[must_use]
    pub fn script_console(&self, name: &str) -> Option<&Console> {
        if let Some(i) = self.script_index(name) {
            return self.plugins[i].state.script.as_deref().map(|s| &s.console);
        }
        self.scripts
            .as_deref()?
            .past
            .get(&name.to_lowercase())
            .map(|p| &p.console)
    }

    /// The text of script `name`'s entry file, for the editor.
    pub fn script_source(&mut self, name: &str) -> Option<String> {
        let s = self.scripts.as_deref_mut()?;
        let name = s.find(name)?.name.clone();
        let files = s.folder.read(&name)?;
        Some(String::from_utf8_lossy(files.source()).into_owned())
    }

    /// Ask something of the scripts, for the next frame: only ever the player's own press.
    pub fn script_ask(&mut self, ask: ScriptAsk) {
        if let Some(s) = self.scripts.as_deref_mut() {
            s.asks.push(ask);
        }
    }

    /// Whether the window is to open, for a question that waits in it.
    pub fn take_script_window(&mut self) -> bool {
        self.scripts
            .as_deref_mut()
            .is_some_and(|s| std::mem::take(&mut s.open_window))
    }

    /// The character scripts may start with: `server|character`.
    fn script_character(&self) -> Option<String> {
        let world = self.shared.world.as_deref()?;
        let name = self.shared.character.as_deref()?;
        Some(format!("{world}|{name}"))
    }

    pub(super) fn script_index(&self, name: &str) -> Option<usize> {
        let key = name.to_lowercase();
        self.plugins.iter().position(|p| {
            p.state
                .script
                .as_deref()
                .is_some_and(|s| s.name.to_lowercase() == key)
        })
    }

    /// The running scripts, in the order they started.
    fn running_scripts(&self) -> Vec<String> {
        self.plugins
            .iter()
            .filter_map(|p| p.state.script.as_deref())
            .map(|s| s.name.clone())
            .collect()
    }

    pub(super) fn keep_scripts(&mut self) {
        if let Some(s) = self.scripts.as_deref() {
            self.storage.save(HOST_ID, SCOPE, &s.kept());
        }
    }

    /// A line of the scripts' in the chat window.
    fn say_lua(&mut self, text: &str) {
        self.shared.printed.push(ChatMessage {
            feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
            ty: crate::observe::chat_type("system").unwrap_or(5),
            body: format!("[Lua] {}", crate::shown::one_line(text, 1000)),
            prefix: None,
            window: 0,
            spell_words: false,
        });
    }

    /// Whether script slot `i` may take an event now: its share, and the scripts' together.
    pub(crate) fn script_may_enter(&self, i: usize) -> bool {
        let most = millis(EVENTS_MS);
        self.plugins[i].state.frame_spent < most
            && self.scripts.as_deref().is_none_or(|s| s.spent < most)
    }

    /// Start script `name` from its files. The player's own word (`asked`) puts the question of
    /// what it may do, where there is one; nothing else does.
    fn start_script(
        &mut self,
        name: &str,
        asked: bool,
        frame: &HookFrame<'_>,
    ) -> Result<String, Not> {
        let none = || Not::Why("This client runs no Lua scripts.".to_owned());
        let s = self.scripts.as_deref_mut().ok_or_else(none)?;
        if s.find(name).is_none() {
            s.refresh();
        }
        let missing = || {
            let name = crate::shown::bounded(name, crate::shown::NAME);
            Not::Why(if name.is_empty() {
                "Which script? /lua list shows them.".to_owned()
            } else {
                format!("No script named '{name}'. /lua list shows them.")
            })
        };
        let found = s.find(name).cloned().ok_or_else(missing)?;
        let files = s
            .folder
            .read(&found.name)
            .ok_or_else(|| Not::Why(format!("{}'s file can't be read.", found.name)))?;
        let hash = files.hash();
        s.hashes.insert(found.name.to_lowercase(), hash.clone());
        if s.yes(&found.name, &hash) != Yes::Given {
            if asked {
                s.ask(&found.name, &files);
            }
            return Err(Not::Asked);
        }
        let grants = s.grants(&found.name);
        self.stop_script(&found.name, "restarted", frame);
        let name = found.name.clone();
        self.launch(&name, Some(&found), files, grants, false, frame)
            .map(|()| name)
            .map_err(Not::Why)
    }

    /// Run the player's own `code` as a script named `name`. What they ticked for the script of
    /// that name holds only while its files are the ones they said yes to.
    fn run_code(&mut self, name: &str, code: &str, frame: &HookFrame<'_>) -> Result<(), String> {
        let name = match trimmed(name) {
            "" => EDITOR,
            n => n,
        };
        check_name(name)?;
        let s = self
            .scripts
            .as_deref_mut()
            .ok_or("This client runs no Lua scripts.")?;
        let found = s.find(name).cloned();
        let name = found.as_ref().map_or(name, |f| f.name.as_str()).to_owned();
        let on_disk = found.as_ref().and_then(|f| s.folder.read(&f.name));
        let grants = match &on_disk {
            Some(f) if s.yes(&name, &f.hash()) != Yes::Given => BTreeSet::new(),
            _ => s.grants(&name),
        };
        let mut files = on_disk.unwrap_or_else(|| ScriptFiles {
            entry: format!("{name}.lua"),
            ..ScriptFiles::default()
        });
        files
            .files
            .insert(files.entry.clone(), code.as_bytes().to_vec());
        self.stop_script(&name, "replaced by a new run", frame);
        self.launch(&name, found.as_ref(), files, grants, true, frame)
    }

    /// Make script `name`'s VM and slot, and start its code.
    fn launch(
        &mut self,
        name: &str,
        found: Option<&FoundScript>,
        files: ScriptFiles,
        grants: BTreeSet<Ability>,
        transient: bool,
        frame: &HookFrame<'_>,
    ) -> Result<(), String> {
        if self.running_scripts().len() >= MAX_RUNNING {
            return Err(format!(
                "{MAX_RUNNING} scripts are running. Stop one first."
            ));
        }
        if files.source().len() > SOURCE_BYTES {
            return Err(format!("{name} is too long to run."));
        }
        let s = self
            .scripts
            .as_deref_mut()
            .ok_or("This client runs no Lua scripts.")?;
        s.past.remove(&name.to_lowercase());
        let kept_out = s.huds_out(name);
        let vm = s
            .engine
            .instantiate(Scripts::limits())
            .map_err(|e| e.to_string())?;
        let start = Value::map()
            .with("name", name)
            .with("file", files.entry.as_str())
            .with(
                "source",
                String::from_utf8_lossy(files.source()).into_owned(),
            )
            .with("folder", found.is_some_and(|f| f.folder));
        let (manifest, package) =
            package(name, found, files, &grants).ok_or("The script could not be read.")?;
        let id = manifest.id.to_string();
        let mut state = SlotState::new(manifest, package, self.now);
        state.active = true;
        state.script = Some(Box::new(ScriptSlot {
            name: name.to_owned(),
            grants,
            transient,
            kept_out,
            ..ScriptSlot::default()
        }));
        for key in self.shared.scope_keys() {
            open_scope(self.storage.as_mut(), &mut state, &key);
        }
        self.plugins.push(Slot {
            state,
            vm: Some(vm),
            prints: 0,
        });
        let i = self.plugins.len() - 1;
        self.tell_screen(id);
        self.deliver_script(i, &Event::new(START, start), frame);
        let Some(sc) = self.plugins[i].state.script.as_deref_mut() else {
            return Ok(());
        };
        if let Some(why) = sc.ended.take() {
            self.end_script(i, &why);
            return Err(format!(
                "{name} failed to start; see its console in the Lua window."
            ));
        }
        sc.console.print(&format!("--- running {name} ---"));
        Ok(())
    }

    /// Hand the script in slot `i` one of its own events, outside its share of events.
    pub(super) fn deliver_script(&mut self, i: usize, e: &Event, frame: &HookFrame<'_>) {
        let _ = self.enter(i, Some(frame), |vm, call| vm.deliver(call, e));
    }

    /// Stop script `name`: its `OnScriptEnd` runs, then all it holds goes. Whether it was running.
    fn stop_script(&mut self, name: &str, why: &str, frame: &HookFrame<'_>) -> bool {
        let Some(i) = self.script_index(name) else {
            return false;
        };
        self.deliver_script(i, &Event::new(STOP, Value::map()), frame);
        self.end_script(i, why);
        true
    }

    /// Take the script in slot `i` out, keeping its console to read.
    fn end_script(&mut self, i: usize, why: &str) {
        let mut slot = self.take_out(i);
        let Some(mut sc) = slot.state.script.take() else {
            return;
        };
        self.release_spells(&sc.name);
        sc.console.print(&format!("--- {why} ---"));
        if let Some(s) = self.scripts.as_deref_mut() {
            s.past.insert(
                sc.name.to_lowercase(),
                Past {
                    name: sc.name,
                    console: sc.console,
                    ended: Some(why.to_owned()),
                    denied: sc.denied,
                },
            );
        }
        // Where its windows stand.
        self.keep_scripts();
    }

    /// The scripts' part of a frame: what the player asked, the ones that start or stop with the
    /// character, each script's turn, and the ones that ended.
    pub(crate) fn step_scripts(&mut self, frame: &HookFrame<'_>) {
        let Some(s) = self.scripts.as_deref_mut() else {
            return;
        };
        let asks = std::mem::take(&mut s.asks);
        let lines = std::mem::take(&mut s.lines);
        let (login, logout) = (std::mem::take(&mut s.login), std::mem::take(&mut s.logout));
        for ask in asks {
            self.script_asked(ask, frame);
        }
        for line in lines {
            self.lua_line(&line, frame);
        }
        if logout {
            for name in self.running_scripts() {
                let global = self
                    .scripts
                    .as_deref()
                    .is_some_and(|s| s.auto(&name, None) == Auto::Global);
                if !global {
                    self.stop_script(&name, "stopped: logged out", frame);
                }
            }
            self.scripts_settled();
        }
        if login {
            self.autostart(frame);
        }
        if self
            .scripts
            .as_deref()
            .and_then(|s| s.settles)
            .is_some_and(|t| self.now >= t)
        {
            self.scripts_settled();
        }
        self.tick_scripts(frame);
        for i in (0..self.plugins.len()).rev() {
            let ended = self.plugins[i]
                .state
                .script
                .as_deref_mut()
                .and_then(|s| Some((s.name.clone(), s.ended.take()?)));
            if let Some((name, why)) = ended {
                self.end_script(i, &why);
                if why.starts_with("stopped: ") {
                    self.say_lua(&format!("{name} was {why}."));
                }
            }
        }
    }

    /// The scripts that started by themselves did so without harm.
    fn scripts_settled(&mut self) {
        if let Some(s) = self.scripts.as_deref_mut() {
            if s.settles.take().is_some() {
                s.set_starting(false);
                self.keep_scripts();
            }
        }
    }

    /// Start the scripts the player set to start with this character. Never one the player has
    /// not said yes to, nor any after a launch that ended while they started.
    fn autostart(&mut self, frame: &HookFrame<'_>) {
        let character = self.script_character();
        let Some(s) = self.scripts.as_deref_mut() else {
            return;
        };
        let due: Vec<String> = s
            .found
            .iter()
            .map(|f| f.name.clone())
            .filter(|n| s.auto(n, character.as_deref()) != Auto::Off)
            .collect();
        let crashed = std::mem::take(&mut s.crashed);
        if crashed {
            s.set_starting(false);
            self.keep_scripts();
            if !due.is_empty() {
                self.say_lua(
                    "Pyreal closed while your scripts were starting, so none were started this \
                     time. Start them from the Lua window.",
                );
            }
            return;
        }
        let due: Vec<String> = due
            .into_iter()
            .filter(|n| self.script_index(n).is_none())
            .collect();
        if due.is_empty() {
            return;
        }
        if let Some(s) = self.scripts.as_deref_mut() {
            s.set_starting(true);
            s.settles = Some(self.now + SETTLED_SECS);
        }
        self.keep_scripts();
        for name in due {
            match self.start_script(&name, false, frame) {
                Ok(_) => {}
                Err(Not::Asked) => self.say_lua(&format!(
                    "{name} did not start by itself because it is new or its files changed. Start \
                     it from the Lua window to look it over."
                )),
                Err(Not::Why(why)) => self.say_lua(&why),
            }
        }
    }

    /// Each script's turn of the frame, in turn, a different one first each frame.
    fn tick_scripts(&mut self, frame: &HookFrame<'_>) {
        let running: Vec<usize> = (0..self.plugins.len())
            .filter(|&i| self.plugins[i].state.script.is_some())
            .collect();
        if running.is_empty() {
            return;
        }
        let macro_running = self
            .shared
            .automation
            .as_ref()
            .is_some_and(|n| matches!(n.engine.phase(), pyreal_automation::Phase::Running));
        let first = match self.scripts.as_deref_mut() {
            Some(s) => {
                s.rotation = s.rotation.wrapping_add(1);
                s.rotation % running.len()
            }
            None => return,
        };
        for k in 0..running.len() {
            let i = running[(first + k) % running.len()];
            let spent = self
                .scripts
                .as_deref()
                .map_or(0.0, |s| s.spent.as_secs_f64() * 1000.0);
            let left = FRAME_MS - spent;
            if left <= 0.0 {
                break;
            }
            let turn = Value::map()
                .with("ms", left.min(TURN_MS))
                .with("macro", macro_running);
            if self.plugins[i].state.status == Status::Running {
                self.deliver_script(i, &Event::new(TICK, turn), frame);
            }
        }
    }

    /// Carry out what the player asked in the window.
    fn script_asked(&mut self, ask: ScriptAsk, frame: &HookFrame<'_>) {
        let said: Result<String, String> = match ask {
            ScriptAsk::Start(name) => match self.start_script(&name, true, frame) {
                Ok(_) | Err(Not::Asked) => Ok(String::new()),
                Err(Not::Why(why)) => Err(why),
            },
            ScriptAsk::Stop(name) => {
                self.stop_script(&name, "stopped", frame);
                Ok(String::new())
            }
            ScriptAsk::StopAll => {
                for name in self.running_scripts() {
                    self.stop_script(&name, "stopped", frame);
                }
                Ok(String::new())
            }
            ScriptAsk::Autostart(name, auto) => {
                self.set_autostart(&name, auto).map(|()| String::new())
            }
            ScriptAsk::Exec(name, code) => {
                if self.script_index(&name).is_some() {
                    self.exec_in(&name, &code, frame).map(|()| String::new())
                } else {
                    self.run_code(EXEC_NAME, &code, frame)
                        .map(|()| String::new())
                }
            }
            ScriptAsk::Run { name, code } => {
                self.run_code(&name, &code, frame).map(|()| String::new())
            }
            ScriptAsk::Save { name, code } => match self.scripts.as_deref_mut() {
                Some(s) => {
                    let saved = s.save(&name, &code);
                    self.keep_scripts();
                    saved.map(|n| format!("Saved {n}."))
                }
                None => return,
            },
            ScriptAsk::Delete(name) => self.delete_script(&name, frame),
            ScriptAsk::ClearConsole(name) => {
                self.clear_script_console(&name);
                return;
            }
            ScriptAsk::Allow(ticked) => {
                let name = self.scripts.as_deref_mut().and_then(|s| s.allow(ticked));
                self.keep_scripts();
                match name.map(|n| self.start_script(&n, true, frame)) {
                    Some(Err(Not::Why(why))) => Err(why),
                    _ => Ok(String::new()),
                }
            }
            ScriptAsk::Refuse => {
                if let Some(s) = self.scripts.as_deref_mut() {
                    s.question = None;
                }
                return;
            }
            ScriptAsk::Grant(name, ability, on) => {
                self.grant(&name, ability, on);
                return;
            }
            ScriptAsk::ShowHud(name, hud, on) => {
                self.show_script_hud(&name, hud, on, frame);
                return;
            }
            ScriptAsk::Refresh => {
                if let Some(s) = self.scripts.as_deref_mut() {
                    s.refresh();
                }
                return;
            }
        };
        if let Some(s) = self.scripts.as_deref_mut() {
            s.said = match said {
                Ok(text) if text.is_empty() => None,
                Ok(text) => Some((text, false)),
                Err(why) => Some((why, true)),
            };
        }
    }

    fn set_autostart(&mut self, name: &str, auto: Auto) -> Result<(), String> {
        let character = self.script_character();
        if let Some(s) = self.scripts.as_deref_mut() {
            s.set_auto(name, auto, character.as_deref())?;
        }
        self.keep_scripts();
        Ok(())
    }

    fn delete_script(&mut self, name: &str, frame: &HookFrame<'_>) -> Result<String, String> {
        self.stop_script(name, "stopped", frame);
        let Some(s) = self.scripts.as_deref_mut() else {
            return Ok(String::new());
        };
        s.folder.delete(name)?;
        s.kept.scripts.remove(&name.to_lowercase());
        s.past.remove(&name.to_lowercase());
        s.refresh();
        self.keep_scripts();
        Ok(format!("Deleted {name}."))
    }

    fn clear_script_console(&mut self, name: &str) {
        if let Some(i) = self.script_index(name) {
            if let Some(sc) = self.plugins[i].state.script.as_deref_mut() {
                sc.console.clear();
            }
        } else if let Some(p) = self
            .scripts
            .as_deref_mut()
            .and_then(|s| s.past.get_mut(&name.to_lowercase()))
        {
            p.console.clear();
        }
    }

    /// Tick or untick `ability` for script `name`, running or not.
    fn grant(&mut self, name: &str, ability: Ability, on: bool) {
        let Some(s) = self.scripts.as_deref_mut() else {
            return;
        };
        let grants = s.set_grant(name, ability, on);
        if let Some(p) = s.past.get_mut(&name.to_lowercase()) {
            p.denied.remove(&ability);
        }
        self.keep_scripts();
        if let Some(i) = self.script_index(name) {
            let st = &mut self.plugins[i].state;
            // The features it switched on go off with the tick they needed.
            if let Some(n) = self.shared.automation.as_mut().filter(|_| !on) {
                let id = st.manifest.id.to_string();
                for f in pyreal_plugin_api::BotFeature::ALL {
                    if ability == Ability::Act
                        || ability == Ability::Items && super::rules::feature_loses_items(f)
                    {
                        n.engine.release(&mut n.world, &id, f);
                    }
                }
            }
            st.manifest.permissions = super::permissions(&grants);
            if let Some(sc) = st.script.as_deref_mut() {
                sc.grants = grants;
                sc.denied.remove(&ability);
                if ability == Ability::Act && !on {
                    sc.chooses.clear();
                    self.release_spells(name);
                }
            }
        }
    }

    fn show_script_hud(&mut self, name: &str, hud: i64, on: bool, frame: &HookFrame<'_>) {
        if let Some(i) = self.script_index(name) {
            self.plugins[i].state.activation_until = self.now + actions::ACTIVATION_SECS;
            if let Some(sc) = self.plugins[i].state.script.as_deref_mut().filter(|_| on) {
                sc.closed.remove(&hud);
            }
            let e = Event::new(HUD, Value::map().with("id", hud).with("show", on));
            self.deliver_script(i, &e, frame);
        }
    }

    /// Run `code` in running script `name`, as one more of its threads.
    fn exec_in(&mut self, name: &str, code: &str, frame: &HookFrame<'_>) -> Result<(), String> {
        let i = self
            .script_index(name)
            .ok_or_else(|| format!("{name} isn't running."))?;
        let seq = |h: &Self| {
            h.plugins[i]
                .state
                .script
                .as_deref()
                .map_or(0, |s| s.console.seq())
        };
        let before = seq(self);
        if code.len() > SOURCE_BYTES {
            return Err("That is too long to run.".to_owned());
        }
        self.deliver_script(i, &Event::new(EXEC, Value::map().with("code", code)), frame);
        if seq(self) == before {
            return Ok(());
        }
        // Only what does not compile is told at once.
        let last = self.plugins[i]
            .state
            .script
            .as_deref()
            .and_then(|s| s.console.last_error())
            .unwrap_or_default();
        Err(format!("the code didn't run: {last}"))
    }

    // ---------------------------------------------------------------------------------------------
    // /lua
    // ---------------------------------------------------------------------------------------------

    /// One `/lua` line the player typed: what follows the word.
    fn lua_line(&mut self, line: &str, frame: &HookFrame<'_>) {
        let line = line.trim();
        let (word, rest) = split(line);
        let word = word.to_lowercase();
        // `/lua /demo` is taken as `/lua demo`.
        let word = word.strip_prefix('/').unwrap_or(&word);
        if !WORDS.contains(&word) && !word.is_empty() && self.script_command(word, rest, frame) {
            return;
        }
        let said = match word {
            "run" | "start" | "restart" => {
                let done = if word == "restart" {
                    "Restarted"
                } else {
                    "Running"
                };
                match self.start_script(rest, true, frame) {
                    Ok(name) => format!("{done} {name}."),
                    Err(Not::Asked) => format!(
                        "{} needs your OK before it runs. The Lua window asks what it may do.",
                        trimmed(rest)
                    ),
                    Err(Not::Why(why)) => why,
                }
            }
            "stop" => self.lua_stop(rest, frame),
            "exec" if rest.is_empty() => "Usage: /lua exec <code>".to_owned(),
            "exec" => match self.run_code(EXEC_NAME, rest, frame) {
                Ok(()) => "exec: started (its output is in the Lua window's console).".to_owned(),
                Err(_) => {
                    let why = self
                        .script_console(EXEC_NAME)
                        .and_then(Console::last_error)
                        .unwrap_or_default();
                    format!("exec: the code didn't run: {why}")
                }
            },
            "execin" => {
                let (name, code) = split(rest);
                if code.is_empty() {
                    "Usage: /lua execin <script> <code>".to_owned()
                } else {
                    match self.exec_in(name, code, frame) {
                        Ok(()) => {
                            format!("execin {name}: started (its output is in {name}'s console).")
                        }
                        Err(why) => format!("execin {name}: {why}"),
                    }
                }
            }
            "autostart" => {
                // The mode is the last word, so a script's name may have spaces.
                let (name, mode) = rest.rsplit_once(char::is_whitespace).unwrap_or((rest, ""));
                let found = self
                    .scripts
                    .as_deref()
                    .and_then(|s| s.find(name))
                    .map(|f| f.name.clone());
                match (found, Auto::parse(mode.trim())) {
                    (Some(name), Some(auto)) => match self.set_autostart(&name, auto) {
                        Ok(()) => format!("{name}: autostart {}.", auto.word()),
                        Err(why) => why,
                    },
                    _ => "Usage: /lua autostart <script> none|global|character".to_owned(),
                }
            }
            "list" => self.lua_list(),
            "hud" => self.lua_hud(rest, frame),
            _ => {
                let first = if matches!(word, "" | "help" | "?") {
                    USAGE.to_owned()
                } else {
                    let word = crate::shown::bounded(word, crate::shown::NAME);
                    format!("Unknown '/lua {word}'. {USAGE}")
                };
                self.say_lua(&first);
                format!(
                    "/lua <command> [args] runs a script's command. {}",
                    self.script_commands()
                )
            }
        };
        self.say_lua(&said);
    }

    /// Run a script's own command, as if the player had typed it alone. Whether there is one.
    fn script_command(&mut self, verb: &str, args: &str, frame: &HookFrame<'_>) -> bool {
        let Some(i) = self
            .plugins
            .iter()
            .position(|p| p.state.script.is_some() && p.state.commands.contains_key(verb))
        else {
            return false;
        };
        self.plugins[i].state.activation_until = self.now + actions::ACTIVATION_SECS;
        let words = pyreal_client_model::cmd::interp::find_all_words(args);
        let e = Event::new(
            "command",
            Value::map().with("name", verb).with("args", args).with(
                "words",
                Value::List(words.iter().map(|w| Value::from(w.as_str())).collect()),
            ),
        );
        self.shared.answering = true;
        self.deliver_script(i, &e, frame);
        self.shared.answering = false;
        true
    }

    fn script_commands(&self) -> String {
        let mut names: Vec<&str> = self
            .plugins
            .iter()
            .filter(|p| p.state.script.is_some())
            .flat_map(|p| p.state.commands.keys().map(String::as_str))
            .filter(|n| !WORDS.contains(n))
            .collect();
        names.sort_unstable();
        if names.is_empty() {
            "None are registered now.".to_owned()
        } else {
            format!("Registered: {}.", names.join(", "))
        }
    }

    fn lua_stop(&mut self, rest: &str, frame: &HookFrame<'_>) -> String {
        if rest.is_empty() || rest.eq_ignore_ascii_case("all") {
            let running = self.running_scripts();
            for name in &running {
                self.stop_script(name, "stopped", frame);
            }
            return match running.len() {
                0 => "No script is running.".to_owned(),
                n => format!("Stopped {n} script(s)."),
            };
        }
        let name = trimmed(rest);
        if self.stop_script(name, "stopped", frame) {
            format!("Stopped {name}.")
        } else {
            format!("{name} isn't running.")
        }
    }

    fn lua_list(&mut self) -> String {
        if let Some(s) = self.scripts.as_deref_mut() {
            s.refresh();
        }
        let view = self.scripts().unwrap_or_default();
        let found: Vec<String> = view
            .rows
            .iter()
            .filter(|r| r.found.is_some())
            .map(|r| {
                let running = if r.running { " [running]" } else { "" };
                let auto = match r.auto {
                    Auto::Off => String::new(),
                    a => format!(" [auto:{}]", a.word()),
                };
                format!("{}{running}{auto}", r.name)
            })
            .collect();
        if found.is_empty() {
            return match view.folder {
                Some(p) => format!("No scripts in {}.", p.display()),
                None => "No scripts.".to_owned(),
            };
        }
        format!("Scripts ({}): {}", found.len(), found.join(", "))
    }

    fn lua_hud(&mut self, rest: &str, frame: &HookFrame<'_>) -> String {
        let (word, name) = split(rest);
        let huds: Vec<(String, super::Hud)> = self
            .plugins
            .iter()
            .filter_map(|p| p.state.script.as_deref())
            .flat_map(|s| s.huds.iter().map(|h| (s.name.clone(), h.clone())))
            .collect();
        let list = || {
            if huds.is_empty() {
                return "No huds.".to_owned();
            }
            let each: Vec<String> = huds
                .iter()
                .map(|(s, h)| {
                    format!(
                        "{s}/{}{}{}{}",
                        h.name,
                        if h.shown { " [shown]" } else { "" },
                        if h.error.is_some() { " [error]" } else { "" },
                        if h.bar { "" } else { " [not in bar]" },
                    )
                })
                .collect();
            format!("Huds ({}): {}", huds.len(), each.join(", "))
        };
        const HUD_USAGE: &str = "/lua hud list | show|hide|toggle <script>/<hud>";
        match word.to_lowercase().as_str() {
            "list" => list(),
            verb @ ("show" | "hide" | "toggle") => {
                let key = name.trim().to_lowercase();
                if key.is_empty() {
                    return format!("Which hud? Use <script>/<hud>. {}", list());
                }
                let whole = huds
                    .iter()
                    .find(|(s, h)| format!("{s}/{}", h.name).to_lowercase() == key);
                let by_name: Vec<_> = huds
                    .iter()
                    .filter(|(_, h)| h.name.to_lowercase() == key)
                    .collect();
                let (script, hud) = match (whole, by_name.as_slice()) {
                    (Some(h), _) => h,
                    (None, [h]) => *h,
                    (None, []) => return format!("No hud named '{name}'. {}", list()),
                    _ => {
                        return format!(
                            "More than one hud is called '{name}'; use <script>/<hud>. {}",
                            list()
                        )
                    }
                };
                let on = verb == "show" || verb == "toggle" && !hud.shown;
                let (script, id) = (script.clone(), hud.id);
                let said = format!(
                    "{script}/{} {}{}",
                    hud.name,
                    if on { "shown" } else { "hidden" },
                    if hud.shown == on {
                        " (it already was)"
                    } else {
                        ""
                    }
                );
                self.show_script_hud(&script, id, on, frame);
                said
            }
            "" | "help" => HUD_USAGE.to_owned(),
            other => format!("Unknown '/lua hud {other}'. {HUD_USAGE}"),
        }
    }
}

/// The first word of `line`, and the rest.
fn split(line: &str) -> (&str, &str) {
    match line.split_once(char::is_whitespace) {
        Some((word, rest)) => (word, rest.trim()),
        None => (line, ""),
    }
}
