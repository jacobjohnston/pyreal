//! The player's hotkeys, ported from RynthCore's: a key with Ctrl, Alt and Shift runs a built-in
//! action (start or stop the macro, switch Combat, open a window) or any chat command. This is
//! RynthCore's `HotkeyService` over [`model`]: the bindings and master switch kept in one file for
//! the PC, a key press matched against them, a key captured for the Settings window's editor, and
//! the answers to `/rc hotkey`.
//!
//! A bound key fires on its first press only, in the world, with its exact modifiers, while
//! nobody types in a text box (an F key, Pause or Scroll Lock fires while typing too). The
//! keystroke that fires is the hotkey's: the game gets neither the press nor its repeats. The
//! bindings fired are carried out in the frame by the windows
//! ([`crate::ui::panels::Windows::follow_hotkeys`]).

pub mod model;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub use model::*;

/// The file in Pyreal's settings folder, RynthCore's `hotkeys.txt` in its format, so a copy of
/// that file reads as it is.
pub const FILE_NAME: &str = "hotkeys.txt";

/// How often the file is looked at for a change another client made, in seconds.
const FILE_CHECK_SECS: f64 = 2.0;
/// How long a capture waits for a key, in seconds.
const CAPTURE_SECS: f64 = 15.0;

/// A key asked for by the editor: the next key pressed with its modifiers.
#[derive(Debug, Clone, Default)]
struct Capture {
    on: bool,
    started: f64,
    captured: Option<KeyCombo>,
    cancelled: bool,
    note: String,
}

/// The Settings window's editor for one hotkey, while it is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Editor {
    /// The binding edited, by its place; `None` for a new one.
    pub index: Option<usize>,
    pub combo: KeyCombo,
    pub action: String,
    pub command: String,
    /// The action's parameter: the meta state.
    pub param: String,
    pub enabled: bool,
    /// Waiting for the key to be pressed.
    pub waiting: bool,
    /// The list of actions is open.
    pub picking: bool,
    /// The list of the loaded meta's states is open.
    pub picking_state: bool,
}

impl Editor {
    /// The editor for binding `index` as it is, or for a new one.
    #[must_use]
    pub fn open(index: Option<usize>, b: Option<&HotkeyBinding>) -> Self {
        let found = b.and_then(|b| find(&b.action));
        let has_param = found.is_some_and(HotkeyAction::has_param);
        Self {
            index,
            combo: b.map(|b| b.combo).unwrap_or_default(),
            // A folded action's old id opens as the action it is now.
            action: match (b, found) {
                (None, _) => "macro".to_owned(),
                (Some(_), Some(a)) => a.id.to_owned(),
                (Some(b), None) => b.action.clone(),
            },
            command: b
                .filter(|_| !has_param)
                .map(|b| b.command.clone())
                .unwrap_or_default(),
            param: b
                .filter(|_| has_param)
                .map(|b| b.command.clone())
                .unwrap_or_default(),
            enabled: b.is_none_or(|b| b.enabled),
            waiting: b.is_none(),
            picking: false,
            picking_state: false,
        }
    }

    #[must_use]
    pub fn is_command(&self) -> bool {
        self.action.eq_ignore_ascii_case(COMMAND)
    }

    /// The binding the editor would save, when it has all it needs; otherwise why not.
    ///
    /// # Errors
    /// What is missing, in words.
    pub fn binding(&self) -> Result<HotkeyBinding, &'static str> {
        if self.combo.is_empty() || self.waiting {
            return Err("Pick a key first.");
        }
        let cmd = self.command.trim();
        if self.is_command() {
            if !cmd.starts_with('/') {
                return Err("Type the chat command, starting with /.");
            }
            return Ok(HotkeyBinding {
                combo: self.combo,
                action: COMMAND.to_owned(),
                command: cmd.to_owned(),
                enabled: self.enabled,
            });
        }
        let action = find(&self.action);
        if action.is_some_and(|a| !a.offered()) {
            return Err("Pyreal can't do this action. Pick another.");
        }
        let has_param = action.is_some_and(HotkeyAction::has_param);
        let param = self.param.trim();
        if has_param && param.is_empty() {
            return Err("Pick the state first.");
        }
        Ok(HotkeyBinding {
            combo: self.combo,
            action: self.action.clone(),
            command: if has_param {
                param.to_owned()
            } else {
                String::new()
            },
            enabled: self.enabled,
        })
    }
}

/// The hotkeys: the file, the keys down and taken, the bindings fired for the frame to carry out,
/// a capture, and the Settings window's editor.
#[derive(Debug, Default)]
pub struct Hotkeys {
    file: HotkeyFile,
    path: Option<PathBuf>,
    /// The file's time when it was last read or written here.
    seen: Option<SystemTime>,
    next_check: f64,
    now: f64,
    pub tracker: KeyTracker,
    /// The bindings fired since the last frame, for it to carry out.
    pub fired: Vec<HotkeyBinding>,
    capture: Capture,
    /// Why the last bound key pressed was held back, or [`Gate::Fire`].
    pub last_gate: Gate,
    pub editor: Option<Editor>,
    /// The last write of the file failed.
    pub write_failed: bool,
}

/// The file's time, when it has one.
fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// The file's text: UTF-8, else one byte a character, as an editor that keeps no UTF-8 saves it.
fn text_of(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes)
        .unwrap_or_else(|e| e.into_bytes().into_iter().map(char::from).collect())
}

impl Hotkeys {
    /// The hotkeys kept in `path`, read now; none kept anywhere without one.
    pub fn load(&mut self, path: Option<PathBuf>) {
        self.path = path;
        self.read();
    }

    fn read(&mut self) {
        let Some(path) = &self.path else {
            return;
        };
        self.seen = modified(path);
        match std::fs::read(path) {
            Ok(b) => self.file = parse_file(&text_of(b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.file = HotkeyFile::default();
            }
            // The hotkeys held stay: the next change would write none over the player's.
            Err(e) => tracing::warn!("hotkeys: could not read {}: {e}", path.display()),
        }
    }

    /// Where the file is kept.
    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    #[must_use]
    pub fn file(&self) -> &HotkeyFile {
        &self.file
    }

    #[must_use]
    pub fn bindings(&self) -> &[HotkeyBinding] {
        &self.file.bindings
    }

    /// The master switch.
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.file.enabled
    }

    /// The file as it is now, kept and written.
    fn commit(&mut self, next: HotkeyFile) {
        self.file = next;
        let Some(path) = &self.path else {
            return;
        };
        let tmp = path.with_extension("txt.tmp");
        let wrote =
            std::fs::write(&tmp, serialize(&self.file)).and_then(|()| std::fs::rename(&tmp, path));
        self.write_failed = wrote.is_err();
        if let Err(e) = wrote {
            tracing::warn!("hotkeys: could not write {}: {e}", path.display());
        }
        self.seen = modified(path);
    }

    /// Each frame: a capture that waited too long ends, and the file is read again when another
    /// client changed it.
    pub fn follow(&mut self, now: f64) {
        self.now = now;
        if self.capture.on && now - self.capture.started > CAPTURE_SECS {
            self.cancel_capture();
        }
        if now < self.next_check {
            return;
        }
        self.next_check = now + FILE_CHECK_SECS;
        let Some(path) = &self.path else {
            return;
        };
        if modified(path) != self.seen {
            self.read();
        }
    }

    pub fn set_enabled(&mut self, on: bool) {
        if self.file.enabled != on {
            let mut f = self.file.clone();
            f.enabled = on;
            self.commit(f);
        }
    }

    pub fn add(&mut self, b: HotkeyBinding) {
        let mut f = self.file.clone();
        f.bindings.push(b);
        self.commit(f);
    }

    /// Binding `index` replaced; false when there is none there.
    pub fn replace(&mut self, index: usize, b: HotkeyBinding) -> bool {
        if index >= self.file.bindings.len() {
            return false;
        }
        let mut f = self.file.clone();
        f.bindings[index] = b;
        self.commit(f);
        true
    }

    pub fn remove_at(&mut self, index: usize) -> bool {
        if index >= self.file.bindings.len() {
            return false;
        }
        let mut f = self.file.clone();
        f.bindings.remove(index);
        self.commit(f);
        true
    }

    /// Binding `index` moved up (-1) or down (1): of two on one key, the higher fires.
    pub fn move_by(&mut self, index: usize, delta: isize) -> bool {
        let Some(to) = index.checked_add_signed(delta) else {
            return false;
        };
        let n = self.file.bindings.len();
        if index >= n || to >= n {
            return false;
        }
        let mut f = self.file.clone();
        f.bindings.swap(index, to);
        self.commit(f);
        true
    }

    fn remove_combo(&mut self, combo: KeyCombo) -> usize {
        let mut f = self.file.clone();
        f.bindings.retain(|b| b.combo != combo);
        let n = self.file.bindings.len() - f.bindings.len();
        if n > 0 {
            self.commit(f);
        }
        n
    }

    fn set_combo_enabled(&mut self, combo: KeyCombo, on: bool) -> usize {
        let mut f = self.file.clone();
        let mut n = 0;
        for b in &mut f.bindings {
            if b.combo == combo && b.enabled != on {
                b.enabled = on;
                n += 1;
            }
        }
        if n > 0 {
            self.commit(f);
        }
        n
    }

    // ── The capture ────────────────────────────────────────────────────

    #[must_use]
    pub fn capturing(&self) -> bool {
        self.capture.on
    }

    /// The next key pressed, with its modifiers, is taken for the editor.
    pub fn begin_capture(&mut self) {
        self.capture = Capture {
            on: true,
            started: self.now,
            ..Capture::default()
        };
    }

    pub fn cancel_capture(&mut self) {
        if self.capture.on {
            self.capture.on = false;
            self.capture.cancelled = true;
        }
    }

    /// A key pressed during the capture that can't be a hotkey, in words.
    #[must_use]
    pub fn capture_note(&self) -> &str {
        &self.capture.note
    }

    /// Once the capture has ended: the key taken, or `None` when it was cancelled.
    pub fn take_capture(&mut self) -> Option<Option<KeyCombo>> {
        if self.capture.on {
            return None;
        }
        if let Some(c) = self.capture.captured.take() {
            return Some(Some(c));
        }
        std::mem::take(&mut self.capture.cancelled).then_some(None)
    }

    // ── Keys ───────────────────────────────────────────────────────────

    /// A key went down (`pressed`) or up, a Win32 virtual key with its scan code and the
    /// modifiers held. True when it is a hotkey's or the capture's, so it goes neither to the game
    /// nor to the interface. A release is never taken. `in_world` and `typing` are the typing
    /// rule's; `may_fire` is false while nothing may fire (the HUD being laid out).
    #[allow(clippy::too_many_arguments)]
    pub fn key(
        &mut self,
        virtual_key: usize,
        scan_code: u16,
        pressed: bool,
        mods: Mods,
        in_world: bool,
        typing: bool,
        may_fire: bool,
    ) -> bool {
        let raw = u32::try_from(virtual_key).unwrap_or(u32::MAX);
        let vk = normalize_vk(raw, scan_code & 0xFF00 == 0xE000);
        if !pressed {
            self.tracker.release(vk);
            return false;
        }
        let repeat = self.tracker.press(vk);
        if self.capture.on {
            // Held for the combo, and let through.
            if is_modifier_key(vk) {
                return false;
            }
            self.tracker.took(vk);
            if vk == VK_ESCAPE {
                self.cancel_capture();
                return true;
            }
            if vk == 0 || !is_bindable(vk) {
                self.capture.note = if vk == 0 {
                    "The numpad's Enter can't be a hotkey. The game keeps it.".to_owned()
                } else {
                    format!("{} can't be a hotkey.", key_name(vk))
                };
                return true;
            }
            self.capture.captured = Some(KeyCombo::new(vk, mods));
            self.capture.on = false;
            return true;
        }
        // A repeat of a key a hotkey took is the hotkey's too.
        if self.tracker.is_eaten(vk) {
            return true;
        }
        if vk == 0 || is_modifier_key(vk) || repeat || !may_fire {
            return false;
        }
        if !self.file.enabled {
            return false;
        }
        let combo = KeyCombo::new(vk, mods);
        let Some(b) = find_binding(&self.file.bindings, combo) else {
            return false;
        };
        let g = gate(in_world, typing, combo);
        self.last_gate = g;
        if g != Gate::Fire {
            tracing::debug!("hotkeys: {combo} held back, as {}", g.says());
            return false;
        }
        self.tracker.took(vk);
        tracing::info!("hotkeys: {combo} runs {}", describe(b));
        self.fired.push(b.clone());
        true
    }

    // ── /rc hotkey ─────────────────────────────────────────────────────

    /// The answer to `/rc hotkey` with `args` after it, a line each. `game_keys` are Pyreal's own
    /// key bindings, where they can be read, for the warnings.
    pub fn command(&mut self, args: &str, game_keys: Option<&[(KeyCombo, String)]>) -> Vec<String> {
        let mut lines = Vec::new();
        match parse_command(args) {
            Verb::Help => lines.push(USAGE.to_owned()),
            Verb::Error(e) => lines.push(e),
            Verb::List => {
                let f = &self.file;
                if f.bindings.is_empty() {
                    lines.push("No hotkeys assigned. Open Hotkeys in Settings (/rc hotkeys) or type /rc hotkey add <combo> <action or /command>.".to_owned());
                    return lines;
                }
                lines.push(if f.enabled {
                    "Your hotkeys, which are on.".to_owned()
                } else {
                    "Your hotkeys, which are off. /rc hotkey on turns them on.".to_owned()
                });
                let shadowed = shadowed(&f.bindings);
                for (i, b) in f.bindings.iter().enumerate() {
                    let mut line = format!("  {} runs {}", b.combo, describe(b));
                    if !b.enabled {
                        line.push_str(" (off)");
                    }
                    if !b.available() {
                        line.push_str(" (Pyreal can't do this, so it never fires)");
                    }
                    if shadowed.contains(&i) {
                        line.push_str(" (never fires, as an earlier hotkey has this key)");
                    }
                    lines.push(line);
                }
            }
            Verb::Actions => {
                lines.push("Built-in actions, or any chat command starting with /.".to_owned());
                for group in ["", VTANK_GROUP] {
                    let mut line = if group.is_empty() {
                        "  ".to_owned()
                    } else {
                        format!("  {group} are ")
                    };
                    let mut first = true;
                    for a in built_ins().filter(|a| a.group == group && a.offered()) {
                        if line.len() > 150 {
                            lines.push(line.trim_end_matches([',', ' ']).to_owned());
                            line = "  ".to_owned();
                            first = true;
                        }
                        if !first {
                            line.push_str(", ");
                        }
                        first = false;
                        line.push_str(a.id);
                        if let Some(p) = a.param {
                            line.push_str(&format!(" <{}>", p.to_lowercase()));
                        }
                    }
                    lines.push(line);
                }
            }
            Verb::Status => {
                let f = &self.file;
                let kept = self.path.as_ref().map_or_else(
                    || "kept nowhere, as Pyreal has no settings folder here".to_owned(),
                    |p| format!("kept in {}", p.display()),
                );
                lines.push(format!(
                    "Hotkeys {}, {} bound, {kept}.",
                    if f.enabled { "on" } else { "off" },
                    f.bindings.len()
                ));
                lines.push(if self.last_gate == Gate::Fire {
                    "No hotkey was held back.".to_owned()
                } else {
                    format!(
                        "The last hotkey was blocked because {}.",
                        self.last_gate.says()
                    )
                });
            }
            Verb::On => {
                self.set_enabled(true);
                lines.push("Hotkeys on.".to_owned());
            }
            Verb::Off => {
                self.set_enabled(false);
                lines.push(
                    "Hotkeys disabled. Your bindings are saved. Type /rc hotkey on to enable them."
                        .to_owned(),
                );
            }
            Verb::Add {
                combo,
                action,
                command,
            } => {
                let b = HotkeyBinding::new(combo, &action, &command);
                let warn = warnings(&self.file.bindings, combo, None, game_keys);
                let off = !self.file.enabled;
                lines.push(format!("Hotkey added. {combo} runs {}.", describe(&b)));
                self.add(b);
                lines.extend(warn);
                if off {
                    lines.push("Hotkeys are off. /rc hotkey on turns them on.".to_owned());
                }
            }
            Verb::Remove(combo) => {
                let n = self.remove_combo(combo);
                lines.push(match n {
                    0 => format!("No hotkey on {combo}."),
                    1 => format!("Removed the hotkey on {combo}."),
                    n => format!("Removed {n} hotkeys on {combo}."),
                });
            }
            verb @ (Verb::Enable(_) | Verb::Disable(_)) => {
                let (combo, on) = match verb {
                    Verb::Enable(c) => (c, true),
                    Verb::Disable(c) => (c, false),
                    _ => return lines,
                };
                let word = if on { "on" } else { "off" };
                let n = self.set_combo_enabled(combo, on);
                lines.push(if n == 0 {
                    format!("No hotkey on {combo} to switch {word}.")
                } else {
                    format!("{combo} is switched {word}.")
                });
            }
        }
        lines
    }
}
