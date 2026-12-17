//! The player's keys as the plugins reach them (`bindings`), carried out on the key map Horizon's
//! key page edits.
//!
//! The plugins never see a key. Each frame the plugin host is handed what they may read
//! ([`View`]): the names of the keys on each action the key page lists and on each plugin command
//! key, and for each key the player pressed for a plugin, what giving it to each would take it
//! from. While a plugin asks for a key, its prompt is the host's question; the player's next key
//! reaches nothing else, Esc cancels, and the key is kept here under a token the plugin may give
//! to an action or to one of its commands. A key given goes into the key map and is saved as the
//! key page saves it, taken from whatever action had it.
//!
//! A plugin never takes a key from what the player set up outside the key map: a RynthCore hotkey
//! or a plugin's own hotkey holds its key, and so do the automation's keys (Stop All Automation,
//! Panic, Navigate, RynthSuite).

use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};

use pyreal_client_contract::actions::pyreal as own;
use pyreal_input::binding::{Capture, Conflict, DO_NOTHING};
use pyreal_input::presentation;
use pyreal_input::pyreal::INPUT_MAP as OWN_MAP;
use pyreal_input::spec::activation;
use pyreal_input::{ActionId, ControlChord, InputMapId};
use pyreal_plugin_api::Value;
use pyreal_plugin_host::bindings::{Check, Holder, Request, Target, TokenChecks, View};
use pyreal_plugin_host::PluginHost;

use super::horizon_keys::Labels;
use super::{ClientShell, Cx};
use crate::input::InputShell;
use crate::platform::host::Host;

/// How many keys an action holds on the key page: a key given beyond them takes the first's place.
const KEY_SLOTS: usize = 3;

/// The automation's own keys, which a plugin never takes.
const KEPT: [ActionId; 4] = [
    own::STOP_ALL_AUTOMATION,
    own::AUTOMATION_PANIC,
    own::NAVIGATE,
    own::TOGGLE_RYNTHSUITE,
];

/// A key as the keyboard named it: its virtual key, and Ctrl, Shift and Alt.
pub(super) type KeyPress = (u32, bool, bool, bool);

/// One key the player pressed for a plugin.
#[derive(Debug, Clone)]
struct Held {
    chord: ControlChord,
    /// The keyboard's key and modifiers, when it was a key.
    press: Option<KeyPress>,
}

/// What the shell keeps of the player's keys for the plugins.
#[derive(Debug, Default)]
pub(crate) struct PluginKeys {
    /// The keys the player pressed for plugins, by the token each was given.
    held: BTreeMap<u64, Held>,
    next: u64,
    /// The capture whose key is being taken.
    capturing: Option<i64>,
    /// The last key pressed, for the capture's key.
    pub(super) last_key: Option<KeyPress>,
    /// The game's string tables, for the keys' names.
    strings: pyreal_horizon::strings::Strings,
    /// What the plugins were last told was made from, to tell them again only when it changes.
    told: Option<u64>,
}

/// The rows of Horizon's key page, as the actions a plugin may give a key.
fn rows() -> impl Iterator<Item = &'static presentation::Row> {
    presentation::ROWS.iter().filter(|r| r.listed(None))
}

/// The maps `action` is bound in on the key page.
fn maps_of(action: ActionId) -> Vec<InputMapId> {
    let mut maps: Vec<InputMapId> = rows()
        .filter(|r| r.action() == action)
        .map(|r| r.map)
        .collect();
    maps.dedup();
    maps
}

/// What has a key, by a conflict's action: an action's name, a plugin command key, or a key of
/// the automation's.
fn holder(action: ActionId) -> Holder {
    if KEPT.contains(&action) {
        return Holder::Client(
            pyreal_client_contract::actions::names::enum_name_for_action(action),
        );
    }
    match own::plugin_command_index(action) {
        Some(i) => Holder::Command(i),
        None => {
            Holder::Action(pyreal_client_contract::actions::names::enum_name_for_action(action))
        }
    }
}

/// The plugin command action with no key, to ask what a key given to a new command would do.
fn spare_command(input: &InputShell) -> ActionId {
    (0..own::PLUGIN_COMMANDS)
        .rev()
        .filter_map(own::plugin_command)
        .find(|a| input.keys_for_action(*a, OWN_MAP).is_empty())
        .unwrap_or(own::PLUGIN_COMMAND_FIRST)
}

/// What giving `chord` to `action` in each of `maps` would do, as the key page's capture says,
/// with `kept` the player's other keys that hold it (never taken).
fn check(
    input: &InputShell,
    maps: &[InputMapId],
    action: ActionId,
    chord: ControlChord,
    kept: &[Holder],
) -> Check {
    let mut holders: Vec<Holder> = kept.to_vec();
    let mut refused = !kept.is_empty();
    let mut unchanged = !maps.is_empty();
    // Asked as the key's release, as a key pressed reaches the capture: a held key is kept as a
    // click, which the capture would take for the key going down and pass over.
    let released = ControlChord::new(chord.control, chord.meta_mode, activation::UP);
    for map in maps {
        let conflicts: Vec<Conflict> = match input.capture_key_hit(*map, action, released, false) {
            Capture::Unchanged => continue,
            Capture::Refused(c) => {
                refused |= c.iter().any(|x| x.action != DO_NOTHING);
                c
            }
            Capture::NeedsConfirmation { conflicts, .. } | Capture::Ready { conflicts, .. } => {
                conflicts
            }
            Capture::Ignored | Capture::Rejected | Capture::Cancelled => Vec::new(),
        };
        unchanged = false;
        for c in conflicts.iter().filter(|c| c.action != DO_NOTHING) {
            let h = holder(c.action);
            refused |= matches!(h, Holder::Client(_));
            if !holders.contains(&h) {
                holders.push(h);
            }
        }
    }
    if unchanged && holders.is_empty() {
        Check::Unchanged
    } else if refused {
        Check::Refused(holders)
    } else if holders.is_empty() {
        Check::Free
    } else {
        Check::Taken(holders)
    }
}

/// The player's keys outside the key map that hold the key `held` was: the plugins' hotkeys, and
/// RynthCore's hotkeys (`rynthcore`, each its key and modifiers and what it does).
fn kept_holding(host: &PluginHost, rynthcore: &[(KeyPress, String)], held: &Held) -> Vec<Holder> {
    let Some((vk, ctrl, shift, alt)) = held.press else {
        return Vec::new();
    };
    let mut out: Vec<Holder> = rynthcore
        .iter()
        .filter(|(k, _)| *k == (vk, ctrl, shift, alt))
        .map(|(_, what)| Holder::Client(format!("RynthCore hotkey: {what}")))
        .collect();
    let name = key_name(vk);
    out.extend(
        host.hotkeys()
            .into_iter()
            .filter(|h| {
                h.key
                    .as_deref()
                    .and_then(pyreal_plugin_api::ui::chord)
                    .is_some_and(|c| {
                        name.as_ref()
                            .is_some_and(|n| c == (ctrl, shift, alt, n.clone()))
                    })
            })
            .map(|h| Holder::Hotkey {
                plugin: h.plugin,
                command: h.command,
            }),
    );
    out
}

/// A key's name as a plugin's hotkey spells it.
fn key_name(vk: u32) -> Option<String> {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(vk).map(|c| c.to_string()),
        0x70..=0x87 => Some(format!("F{}", vk - 0x6F)),
        _ => None,
    }
}

impl PluginKeys {
    /// The names of `keys`, as the key page names them.
    fn names(
        &mut self,
        input: &InputShell,
        store: &pyreal_dat::RetailDatStore,
        keys: &[ControlChord],
    ) -> Vec<String> {
        let labels = Labels {
            strings: std::cell::RefCell::new(&mut self.strings),
            store,
        };
        let map = &input.manager.keymap;
        keys.iter()
            .filter(|k| k.control != pyreal_input::spec::ControlCode::INVALID)
            .map(|k| pyreal_input::labels::binding_label(map, *k, &labels))
            .collect()
    }

    /// What the plugins may read of the keys now.
    fn view(
        &mut self,
        input: &InputShell,
        host: &PluginHost,
        store: &pyreal_dat::RetailDatStore,
        rynthcore: &[(KeyPress, String)],
    ) -> View {
        let mut view = View::default();
        for r in rows() {
            let keys = input.keys_for_action(r.action(), r.map);
            let names = self.names(input, store, &keys);
            let entry = view.actions.entry(r.action_name.to_owned()).or_default();
            for n in names {
                if !entry.contains(&n) {
                    entry.push(n);
                }
            }
        }
        for action in (0..own::PLUGIN_COMMANDS).filter_map(own::plugin_command) {
            let keys = input.keys_for_action(action, OWN_MAP);
            if let Some(i) = own::plugin_command_index(action).filter(|_| !keys.is_empty()) {
                let names = self.names(input, store, &keys);
                view.commands.insert(i, names);
            }
        }
        let spare = spare_command(input);
        let actions: Vec<(String, ActionId)> = view
            .actions
            .keys()
            .filter_map(|n| {
                pyreal_client_contract::actions::names::action_for_enum_name(n)
                    .map(|a| (n.clone(), a))
            })
            .collect();
        for (token, held) in &self.held {
            let kept = kept_holding(host, rynthcore, held);
            let mut checks = TokenChecks {
                command: check(input, &[OWN_MAP], spare, held.chord, &kept),
                ..TokenChecks::default()
            };
            for (name, action) in &actions {
                let refused = KEPT.contains(action).then(|| holder(*action));
                let kept: Vec<Holder> = kept.iter().cloned().chain(refused).collect();
                checks.actions.insert(
                    name.clone(),
                    check(input, &maps_of(*action), *action, held.chord, &kept),
                );
            }
            view.tokens.insert(*token, checks);
        }
        view
    }

    /// A fingerprint of what the view is made from: the key map, the keys held, the plugins'
    /// hotkeys and command keys, and RynthCore's hotkeys.
    fn fingerprint(
        &self,
        input: &InputShell,
        host: &PluginHost,
        rynthcore: &[(KeyPress, String)],
    ) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for s in &input.manager.keymap.sections {
            s.input_map_id.hash(&mut h);
            for (chord, action) in s.bindings() {
                chord.hash(&mut h);
                action.0.hash(&mut h);
            }
        }
        for (token, held) in &self.held {
            token.hash(&mut h);
            held.chord.hash(&mut h);
            held.press.hash(&mut h);
        }
        for k in host.hotkeys() {
            (k.plugin, k.node, k.command, k.key).hash(&mut h);
        }
        host.command_keys().hash(&mut h);
        rynthcore.hash(&mut h);
        h.finish()
    }

    /// Take the player's key for the capture the host has up, if one came: Esc cancels it, and
    /// anything else becomes a key held under a new token.
    fn serve_capture(
        &mut self,
        input: &mut InputShell,
        host: &mut PluginHost,
        store: &pyreal_dat::RetailDatStore,
    ) {
        let Some(id) = host.bindings_capturing() else {
            if self.capturing.take().is_some() {
                input.set_plugin_capture(false);
            }
            return;
        };
        if self.capturing != Some(id) {
            if self.capturing.is_some() {
                // Another capture in place of the last: it takes only keys pressed from now on.
                input.set_plugin_capture(false);
            }
            self.capturing = Some(id);
            self.last_key = None;
        }
        input.set_plugin_capture(true);
        let probe = spare_command(input);
        for hit in input.take_plugin_key_hits() {
            let chord = match input.capture_key_hit(OWN_MAP, probe, hit, false) {
                Capture::Ignored | Capture::Rejected => continue,
                Capture::Cancelled => {
                    host.bindings_captured(id, None);
                    self.capturing = None;
                    input.set_plugin_capture(false);
                    return;
                }
                _ => ControlChord::new(hit.control, hit.meta_mode, activation::CLICK),
            };
            self.next += 1;
            let token = self.next;
            let name = self.names(input, store, &[chord]).pop().unwrap_or_default();
            self.held.insert(
                token,
                Held {
                    chord,
                    press: self.last_key.take(),
                },
            );
            host.bindings_captured(id, Some((name, token)));
            self.capturing = None;
            input.set_plugin_capture(false);
            return;
        }
    }

    /// Give `target` the key `token` stands for, taken from whatever action has it: what it was
    /// taken from.
    fn bind(
        &self,
        input: &mut InputShell,
        host: &PluginHost,
        rynthcore: &[(KeyPress, String)],
        target: &Target,
        token: u64,
    ) -> Result<Value, String> {
        let held = self
            .held
            .get(&token)
            .ok_or_else(|| "that key is no longer held".to_owned())?;
        let (maps, action) = target_maps(target)?;
        if KEPT.contains(&action) {
            return Err(format!(
                "refused: {} keeps its keys",
                host.bindings_holders(&[holder(action)]).to_json()
            ));
        }
        let kept = kept_holding(host, rynthcore, held);
        let taken = match check(input, &maps, action, held.chord, &kept) {
            Check::Refused(h) => {
                return Err(format!(
                    "refused: {} keeps the key",
                    host.bindings_holders(&h).to_json()
                ))
            }
            Check::Unchanged => return Ok(Value::List(Vec::new())),
            Check::Free => Vec::new(),
            Check::Taken(h) => h,
        };
        let mut bound = false;
        for map in &maps {
            let keys = input.keys_for_action(action, *map);
            if keys.iter().any(|k| k.is_exactly_equal(&held.chord)) {
                continue;
            }
            if keys.len() >= KEY_SLOTS {
                if let Some(head) = keys.first().copied() {
                    input.manager.unbind_by_key(&head, *map);
                    if !held.chord.is_conflicting(&head) {
                        input.manager.bind_action(head, DO_NOTHING, *map);
                    }
                }
            }
            bound |= input.set_binding(*map, action, None, held.chord);
        }
        if bound {
            if let Err(e) = input.save_keymap() {
                tracing::warn!("the keymap was not saved: {e}");
            }
        }
        Ok(host.bindings_holders(&taken))
    }

    /// Take the key named `key` off `target`.
    fn unbind(
        &mut self,
        input: &mut InputShell,
        store: &pyreal_dat::RetailDatStore,
        target: &Target,
        key: &str,
    ) -> Result<Value, String> {
        let (maps, action) = target_maps(target)?;
        if KEPT.contains(&action) {
            return Err("refused: the automation's keys are the player's own".to_owned());
        }
        let mut found = false;
        for map in &maps {
            let keys = input.keys_for_action(action, *map);
            let names = self.names(input, store, &keys);
            for (k, n) in keys.iter().zip(names) {
                if n == key {
                    input.manager.unbind_by_key(k, *map);
                    // Freed, not left absent, so a key the shipped map gives it stays off after
                    // the map is saved and read back.
                    input.manager.bind_action(*k, DO_NOTHING, *map);
                    found = true;
                }
            }
        }
        if !found {
            return Err(format!("it has no key {key}"));
        }
        if let Err(e) = input.save_keymap() {
            tracing::warn!("the keymap was not saved: {e}");
        }
        Ok(Value::Nil)
    }
}

/// The maps a target is bound in on the key page, and its action.
fn target_maps(target: &Target) -> Result<(Vec<InputMapId>, ActionId), String> {
    match target {
        Target::Action(name) => {
            let action = pyreal_client_contract::actions::names::action_for_enum_name(name)
                .ok_or_else(|| format!("there is no action {name:?}"))?;
            let maps = maps_of(action);
            if maps.is_empty() {
                return Err(format!("{name} has no key on the key page"));
            }
            Ok((maps, action))
        }
        Target::Command(i) => own::plugin_command(*i)
            .map(|a| (vec![OWN_MAP], a))
            .ok_or_else(|| "no such key for plugins' commands".to_owned()),
    }
}

impl<H: Host> ClientShell<H> {
    /// The plugins' side of the player's keys, each frame: the key a plugin asked for taken, what
    /// they asked done, and what they may read handed over when it changed.
    pub(super) fn serve_plugin_keys(&mut self, cx: &mut Cx<'_, H>) {
        let store = std::sync::Arc::clone(cx.store());
        // RynthCore's hotkeys, each its key and modifiers and what it does, while switched on.
        let rynthcore: Vec<(KeyPress, String)> = self
            .horizon
            .ui
            .as_ref()
            .map(|ui| &ui.ui.windows.hotkeys)
            .filter(|h| h.enabled())
            .map(|h| {
                h.bindings()
                    .iter()
                    .filter(|b| b.enabled)
                    .map(|b| {
                        let m = b.combo.mods;
                        let has = |x: pyreal_horizon::ui::hotkeys::Mods| m.0 & x.0 != 0;
                        (
                            (
                                b.combo.vk,
                                has(pyreal_horizon::ui::hotkeys::Mods::CTRL),
                                has(pyreal_horizon::ui::hotkeys::Mods::SHIFT),
                                has(pyreal_horizon::ui::hotkeys::Mods::ALT),
                            ),
                            if b.command.is_empty() {
                                b.action.clone()
                            } else {
                                b.command.clone()
                            },
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let Some(host) = super::plugins::host_mut(cx) else {
            return;
        };
        let Some(input) = self.shared.input.as_mut() else {
            return;
        };
        let keys = &mut self.plugins.keys;
        keys.serve_capture(input, host, &store);
        for r in host.take_bindings_requests() {
            let (id, result) = match r {
                Request::Bind { id, target, token } => {
                    (id, keys.bind(input, host, &rynthcore, &target, token))
                }
                Request::Unbind { id, target, key } => {
                    (id, keys.unbind(input, &store, &target, &key))
                }
            };
            host.bindings_answer(id, result);
        }
        let now = keys.fingerprint(input, host, &rynthcore);
        if keys.told != Some(now) {
            keys.told = Some(now);
            let view = keys.view(input, host, &store, &rynthcore);
            host.set_bindings_view(view);
        }
    }
}
