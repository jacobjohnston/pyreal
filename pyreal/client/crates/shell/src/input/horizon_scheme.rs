//! The Horizon interface's key map: its own layout, the few of the game's keys the interface plays
//! with (combat, spells, the shortcut and spell slots, zoom), and the game's
//! mechanics underneath (the pointer, text editing, the boxes), kept in a file of its own so its
//! keys never change the other interfaces'.

use super::InputShell;
use pyreal_horizon::options::KeyLayout;
use pyreal_input::{ActionId, MasterInputMap};
use std::path::PathBuf;

/// The Horizon interface's key map file, beside the others.
pub const HORIZON_KEYMAP_FILE: &str = "dereth-horizon.keymap";

/// The name the map is saved under. A file so named holds the player's own keys over the layout as
/// it is now; one with another name, from an earlier layout, is brought up to date as it is read.
/// A layout change that must move saved keys gives the map a new name.
pub const HORIZON_KEYMAP_NAME: &str = "Pyreal Horizon Keymap";

/// Shift, as a key's modifier mask: the first of the key map's meta keys, the word's top bit.
pub const SHIFT: u32 = 0x8000_0000;

/// Ctrl, as a key's modifier mask: the second of the key map's meta keys.
pub const CTRL: u32 = 0x4000_0000;

/// Alt, as a key's modifier mask: the third of the key map's meta keys.
const ALT: u32 = 0x2000_0000;

/// What earlier layouts gave as Shift: the word's bottom bit, which no meta key sets, so the key
/// was never pressed with it and showed as the bare key.
const EARLIER_SHIFT: u32 = 1;

/// The Horizon layout's keys, each a key's scan code, its modifiers and the action it does, by the
/// name a key map file gives it. Each takes its key from whatever the shipped map gave it; a key
/// listed more than once does each of its actions, each in its own map.
///
/// Movement: W forward, S back, A and D turn (camera-based movement makes them step sideways),
/// Q and E step sideways, Space jumps, R runs on, Shift held walks (either Shift, as in the original
/// game), X stops. The arrows and the keypad's 4, 6, 8 and 2 turn and tilt the camera, the keypad's
/// `-` and `+` bring it closer and farther, its 5 looks down at the floor, its `/` held is the
/// alternate camera, its `*` takes a screenshot, its `.` goes to the character's eyes and back, and
/// its 0 (or Alt+V) puts the camera back behind them. Windows: C character, I or B inventory,
/// M map, J or L journal, K settings, `;` allegiance, P spellbook, and for an administrator
/// Ctrl+Shift+A the Admin window. Tab and Shift-Tab pick the next
/// and the previous creature, Ctrl-Tab and Ctrl-Shift-Tab the next and the previous thing on the
/// radar; `'` the closest creature, as in the original game; `\`, `[` and `]` the closest, the
/// previous and the next item. V held looks
/// at the character's front, G examines, F uses the selection and Shift+F picks it up. Enter opens the chat line, `/` opens it with a `/` in
/// it. 0, `-` and `=` are the tenth to twelfth shortcuts, and the spell bar's in a spell stance;
/// with Ctrl they are the shortcuts', as Ctrl with 1 to 9 is. The spell bar's later rows take the
/// number row with Alt (the second), Shift (the third), Ctrl+Alt (the fourth) and Alt+Shift (the
/// fifth); on a Mac, Ctrl is Command and Alt is Option.
/// F12 takes a screenshot, and Ctrl+Shift+P shows or hides the performance panel. Ctrl+K and
/// Ctrl+J mark the selected item as Keep and as Junk.
///
/// The original game's other keys: T splits the selected stack, Home selects the last attacker,
/// Backspace the closest thing on the radar, `,` the previous player and N the previous fellow, and
/// Y stands and H crouches. Alt is held where the layout uses the key itself: with P the previous
/// selection, `/` the closest player, `.` the next player, M the next fellow, G to sit, B to lie
/// down and J, I, K, O and U for the emotes. `,` and N do the same with Alt, beside `.` and M.
pub const HORIZON_KEYS: &[(u16, u32, &str)] = &[
    (0x11, 0, "MovementForward"),
    (0x1F, 0, "MovementBackup"),
    (0x1E, 0, "MovementTurnLeft"),
    (0x20, 0, "MovementTurnRight"),
    (0x10, 0, "MovementStrafeLeft"),
    (0x12, 0, "MovementStrafeRight"),
    (0x39, 0, "MovementJump"),
    (0x13, 0, "MovementRunLock"),
    (0x2A, 0, "MovementWalkMode"),
    (0x2D, 0, "MovementStop"),
    (0xCB, 0, "CameraRotateLeft"),
    (0xCD, 0, "CameraRotateRight"),
    (0xC8, 0, "CameraRotateUp"),
    (0xD0, 0, "CameraRotateDown"),
    (0x4B, 0, "CameraRotateLeft"),
    (0x4D, 0, "CameraRotateRight"),
    (0x48, 0, "CameraRotateUp"),
    (0x50, 0, "CameraRotateDown"),
    (0x4A, 0, "CameraMoveToward"),
    (0x4E, 0, "CameraMoveAway"),
    (0x4C, 0, "CameraViewLookDown"),
    (0xB5, 0, "CameraActivateAlternateMode"),
    (0x37, 0, "CaptureScreenshot"),
    (0x53, 0, "CameraViewFirstPerson"),
    (0x9C, 0, "CameraViewMapMode"),
    (0x52, 0, "CameraViewDefault"),
    (0x2F, ALT, "CameraViewDefault"),
    (0x21, 0, "USE"),
    (0x21, SHIFT, "SelectionPickUp"),
    (0x34, 0, "USE"),
    (0x2E, 0, "ToggleCharacterInfoPanel"),
    (0x17, 0, "ToggleInventoryPanel"),
    (0x30, 0, "ToggleInventoryPanel"),
    (0x32, 0, "ToggleMapPanel"),
    (0x24, 0, "ToggleJournalPanel"),
    (0x26, 0, "ToggleJournalPanel"),
    (0x25, 0, "ToggleOptionsPanel"),
    (0x27, 0, "ToggleAllegiancePanel"),
    (0x19, 0, "ToggleSpellbookPanel"),
    (0x0F, 0, "SelectionNextMonster"),
    (0x0F, SHIFT, "SelectionPreviousMonster"),
    (0x0F, CTRL, "SelectionNextCompassItem"),
    (0x0F, CTRL | SHIFT, "SelectionPreviousCompassItem"),
    (0x2B, 0, "SelectionClosestItem"),
    (0x28, 0, "SelectionClosestMonster"),
    (0x1A, 0, "SelectionPreviousItem"),
    (0x1B, 0, "SelectionNextItem"),
    (0x14, 0, "SelectionSplitStack"),
    (0xC7, 0, "SelectionLastAttacker"),
    (0x0E, 0, "SelectionClosestCompassItem"),
    (0x19, ALT, "SelectionPreviousSelection"),
    (0x35, ALT, "SelectionClosestPlayer"),
    (0x33, 0, "SelectionPreviousPlayer"),
    (0x33, ALT, "SelectionPreviousPlayer"),
    (0x34, ALT, "SelectionNextPlayer"),
    (0x31, 0, "SelectionPreviousFellow"),
    (0x31, ALT, "SelectionPreviousFellow"),
    (0x32, ALT, "SelectionNextFellow"),
    (0x15, 0, "Ready"),
    (0x23, 0, "Crouch"),
    (0x22, ALT, "Sitting"),
    (0x30, ALT, "Sleeping"),
    (0x24, ALT, "Wave"),
    (0x17, ALT, "Laugh"),
    (0x25, ALT, "PointState"),
    (0x18, ALT, "Cheer"),
    (0x16, ALT, "Cry"),
    (0x2F, 0, "LookAtFront"),
    (0x22, 0, "SelectionExamine"),
    (0x1C, 0, "EnterChatMode"),
    (0x35, 0, "START_COMMAND"),
    (0x0B, 0, "UseQuickSlot_10"),
    (0x0C, 0, "UseQuickSlot_11"),
    (0x0D, 0, "UseQuickSlot_12"),
    (0x0B, CTRL, "UseQuickSlot_10"),
    (0x0C, CTRL, "UseQuickSlot_11"),
    (0x0D, CTRL, "UseQuickSlot_12"),
    (0x0B, 0, "UseSpellSlot_10"),
    (0x0C, 0, "UseSpellSlot_11"),
    (0x0D, 0, "UseSpellSlot_12"),
    (0x58, 0, "CaptureScreenshot"),
    (0x18, 0, "ToggleSocialPanel"),
    (0x1E, CTRL | SHIFT, "ToggleAdminWindow"),
    (0x19, CTRL | SHIFT, "TogglePerformancePanel"),
    (0x25, CTRL, "MarkKeep"),
    (0x24, CTRL, "MarkJunk"),
    (0x02, ALT, "UseSpellSlot_13"),
    (0x03, ALT, "UseSpellSlot_14"),
    (0x04, ALT, "UseSpellSlot_15"),
    (0x05, ALT, "UseSpellSlot_16"),
    (0x06, ALT, "UseSpellSlot_17"),
    (0x07, ALT, "UseSpellSlot_18"),
    (0x08, ALT, "UseSpellSlot_19"),
    (0x09, ALT, "UseSpellSlot_20"),
    (0x0A, ALT, "UseSpellSlot_21"),
    (0x0B, ALT, "UseSpellSlot_22"),
    (0x0C, ALT, "UseSpellSlot_23"),
    (0x0D, ALT, "UseSpellSlot_24"),
    (0x02, SHIFT, "UseSpellSlot_25"),
    (0x03, SHIFT, "UseSpellSlot_26"),
    (0x04, SHIFT, "UseSpellSlot_27"),
    (0x05, SHIFT, "UseSpellSlot_28"),
    (0x06, SHIFT, "UseSpellSlot_29"),
    (0x07, SHIFT, "UseSpellSlot_30"),
    (0x08, SHIFT, "UseSpellSlot_31"),
    (0x09, SHIFT, "UseSpellSlot_32"),
    (0x0A, SHIFT, "UseSpellSlot_33"),
    (0x0B, SHIFT, "UseSpellSlot_34"),
    (0x0C, SHIFT, "UseSpellSlot_35"),
    (0x0D, SHIFT, "UseSpellSlot_36"),
    (0x02, CTRL | ALT, "UseSpellSlot_37"),
    (0x03, CTRL | ALT, "UseSpellSlot_38"),
    (0x04, CTRL | ALT, "UseSpellSlot_39"),
    (0x05, CTRL | ALT, "UseSpellSlot_40"),
    (0x06, CTRL | ALT, "UseSpellSlot_41"),
    (0x07, CTRL | ALT, "UseSpellSlot_42"),
    (0x08, CTRL | ALT, "UseSpellSlot_43"),
    (0x09, CTRL | ALT, "UseSpellSlot_44"),
    (0x0A, CTRL | ALT, "UseSpellSlot_45"),
    (0x0B, CTRL | ALT, "UseSpellSlot_46"),
    (0x0C, CTRL | ALT, "UseSpellSlot_47"),
    (0x0D, CTRL | ALT, "UseSpellSlot_48"),
    (0x02, ALT | SHIFT, "UseSpellSlot_49"),
    (0x03, ALT | SHIFT, "UseSpellSlot_50"),
    (0x04, ALT | SHIFT, "UseSpellSlot_51"),
    (0x05, ALT | SHIFT, "UseSpellSlot_52"),
    (0x06, ALT | SHIFT, "UseSpellSlot_53"),
    (0x07, ALT | SHIFT, "UseSpellSlot_54"),
    (0x08, ALT | SHIFT, "UseSpellSlot_55"),
    (0x09, ALT | SHIFT, "UseSpellSlot_56"),
    (0x0A, ALT | SHIFT, "UseSpellSlot_57"),
    (0x0B, ALT | SHIFT, "UseSpellSlot_58"),
    (0x0C, ALT | SHIFT, "UseSpellSlot_59"),
    (0x0D, ALT | SHIFT, "UseSpellSlot_60"),
];

/// The wheel, turned up and down, as the camera map binds it: closer and farther. Each turn is a
/// click of its own virtual button.
const HORIZON_WHEEL: [(u32, &str); 2] = [
    (0x0008_0101, "CameraMoveToward"),
    (0x0008_0201, "CameraMoveAway"),
];

/// Bindings earlier layouts gave that this one does not: a saved map still holding one exactly
/// as the layout gave it never had it from the player, and takes the layout's key now. X examined,
/// O opened the friends list, Shift+R walked, and Shift, Ctrl and Ctrl+Shift with the number row
/// used an earlier layout's hotbar rows.
const RETIRED_KEYS: &[(u16, u32, &str)] = &[
    (0x2D, 0, "SelectionExamine"),
    (0x18, 0, "ToggleFriendsPanel"),
    (0x13, SHIFT, "MovementWalkMode"),
    (0x02, SHIFT, "UseHotbarSlot_13"),
    (0x03, SHIFT, "UseHotbarSlot_14"),
    (0x04, SHIFT, "UseHotbarSlot_15"),
    (0x05, SHIFT, "UseHotbarSlot_16"),
    (0x06, SHIFT, "UseHotbarSlot_17"),
    (0x07, SHIFT, "UseHotbarSlot_18"),
    (0x08, SHIFT, "UseHotbarSlot_19"),
    (0x09, SHIFT, "UseHotbarSlot_20"),
    (0x0A, SHIFT, "UseHotbarSlot_21"),
    (0x0B, SHIFT, "UseHotbarSlot_22"),
    (0x0C, SHIFT, "UseHotbarSlot_23"),
    (0x0D, SHIFT, "UseHotbarSlot_24"),
    (0x02, CTRL, "UseHotbarSlot_25"),
    (0x03, CTRL, "UseHotbarSlot_26"),
    (0x04, CTRL, "UseHotbarSlot_27"),
    (0x05, CTRL, "UseHotbarSlot_28"),
    (0x06, CTRL, "UseHotbarSlot_29"),
    (0x07, CTRL, "UseHotbarSlot_30"),
    (0x08, CTRL, "UseHotbarSlot_31"),
    (0x09, CTRL, "UseHotbarSlot_32"),
    (0x0A, CTRL, "UseHotbarSlot_33"),
    (0x0B, CTRL, "UseHotbarSlot_34"),
    (0x0C, CTRL, "UseHotbarSlot_35"),
    (0x0D, CTRL, "UseHotbarSlot_36"),
    (0x02, CTRL | SHIFT, "UseHotbarSlot_37"),
    (0x03, CTRL | SHIFT, "UseHotbarSlot_38"),
    (0x04, CTRL | SHIFT, "UseHotbarSlot_39"),
    (0x05, CTRL | SHIFT, "UseHotbarSlot_40"),
    (0x06, CTRL | SHIFT, "UseHotbarSlot_41"),
    (0x07, CTRL | SHIFT, "UseHotbarSlot_42"),
    (0x08, CTRL | SHIFT, "UseHotbarSlot_43"),
    (0x09, CTRL | SHIFT, "UseHotbarSlot_44"),
    (0x0A, CTRL | SHIFT, "UseHotbarSlot_45"),
    (0x0B, CTRL | SHIFT, "UseHotbarSlot_46"),
    (0x0C, CTRL | SHIFT, "UseHotbarSlot_47"),
    (0x0D, CTRL | SHIFT, "UseHotbarSlot_48"),
];

/// The game's keys the layout does not keep for the actions it does: Alt with 1, 2 and 3 used the
/// tenth to twelfth shortcuts, which 0, `-` and `=` use here.
const DROPPED_GAME_KEYS: &[(u16, u32, &str)] = &[
    (0x02, ALT, "UseQuickSlot_10"),
    (0x03, ALT, "UseQuickSlot_11"),
    (0x04, ALT, "UseQuickSlot_12"),
];

/// Keys the Horizon interface answers itself, which the shipped map's bindings are taken from: F1
/// to F9 select the fellowship's members. Classic's are Shift with them, which no game key uses.
pub const HORIZON_OWN_KEYS: &[u16] = &[0x3B, 0x3C, 0x3D, 0x3E, 0x3F, 0x40, 0x41, 0x42, 0x43];

/// The keys the Classic layout lays over the game's own: the original windows' F-keys on the
/// windows the interface has (F4 the fellowship's Social window, F8 and F9 the Character window,
/// F10 the map, F7 the journal), Tab for the chat line, and the interface's own actions on keys the
/// game left free. Ctrl+0, `-` and `=` are the tenth to twelfth shortcuts, as in Modern.
pub const CLASSIC_KEYS: &[(u16, u32, &str)] = &[
    (0x3E, 0, "ToggleSocialPanel"),
    (0x41, 0, "ToggleJournalPanel"),
    (0x42, 0, "ToggleCharacterInfoPanel"),
    (0x43, 0, "ToggleCharacterInfoPanel"),
    (0x44, 0, "ToggleMapPanel"),
    (0x0F, 0, "EnterChatMode"),
    (0x58, CTRL, "CaptureScreenshot"),
    (0x2F, 0, "LookAtFront"),
    (0x0B, CTRL, "UseQuickSlot_10"),
    (0x0C, CTRL, "UseQuickSlot_11"),
    (0x0D, CTRL, "UseQuickSlot_12"),
    (0x1E, CTRL | SHIFT, "ToggleAdminWindow"),
    (0x19, CTRL | SHIFT, "TogglePerformancePanel"),
    (0x25, CTRL, "MarkKeep"),
    (0x24, CTRL, "MarkJunk"),
];

/// The keys Inverted Camera Keys turns round: the keypad's 4, 6, 8 and 2, and Modern's arrows.
const MODERN_CAMERA_KEYS: &[u16] = &[0xCB, 0xCD, 0xC8, 0xD0, 0x4B, 0x4D, 0x48, 0x50];
const CLASSIC_CAMERA_KEYS: &[u16] = &[0x4B, 0x4D, 0x48, 0x50];

/// Classic's keypad with Inverted Camera Keys on: 4 and 6 turn the camera, and 8 and 2 tilt it,
/// the opposite ways to the original game's ([`moves_the_camera`]).
pub const CLASSIC_INVERTED_KEYS: &[(u16, u32, &str)] = &[
    (0x4B, 0, "CameraRotateRight"),
    (0x4D, 0, "CameraRotateLeft"),
    (0x48, 0, "CameraRotateDown"),
    (0x50, 0, "CameraRotateUp"),
];

/// The camera action that turns or tilts the other way; any other action as it is.
fn inverted(name: &'static str) -> &'static str {
    match name {
        "CameraRotateLeft" => "CameraRotateRight",
        "CameraRotateRight" => "CameraRotateLeft",
        "CameraRotateUp" => "CameraRotateDown",
        "CameraRotateDown" => "CameraRotateUp",
        other => other,
    }
}

/// The look `action` is under the orbit camera, which reads Rotate Left as the view turning left,
/// where the original game's Rotate Left moved the camera left, swinging the view right, and its
/// Rotate Up raised the camera, looking down. Any other action is as it is.
#[must_use]
pub fn moves_the_camera(action: ActionId) -> ActionId {
    use pyreal_client_contract::actions::camera as c;
    match action {
        c::ROTATE_LEFT => c::ROTATE_RIGHT,
        c::ROTATE_RIGHT => c::ROTATE_LEFT,
        c::ROTATE_UP => c::ROTATE_DOWN,
        c::ROTATE_DOWN => c::ROTATE_UP,
        other => other,
    }
}

/// [`HORIZON_KEYS`], with the arrows and the keypad's 4, 6, 8 and 2 turned round when
/// `inverted_camera`.
#[must_use]
pub fn modern_keys(inverted_camera: bool) -> Vec<(u16, u32, &'static str)> {
    HORIZON_KEYS
        .iter()
        .map(|&(scan, meta, name)| {
            if inverted_camera && meta == 0 && MODERN_CAMERA_KEYS.contains(&scan) {
                (scan, meta, inverted(name))
            } else {
                (scan, meta, name)
            }
        })
        .collect()
}

/// The Classic layout's spell keys, bound in the spell stance's own maps beside what the same key
/// does elsewhere: 0, `-` and `=` are the tenth to twelfth spell slots there and the compass keys
/// otherwise, and the spell bar's later rows take the number row with modifiers, as in Modern.
fn classic_spell_keys() -> impl Iterator<Item = &'static (u16, u32, &'static str)> {
    const SLOTS: &[(u16, u32, &str)] = &[
        (0x0B, 0, "UseSpellSlot_10"),
        (0x0C, 0, "UseSpellSlot_11"),
        (0x0D, 0, "UseSpellSlot_12"),
    ];
    SLOTS.iter().chain(
        HORIZON_KEYS
            .iter()
            .filter(|(_, meta, name)| *meta != 0 && name.starts_with("UseSpellSlot_")),
    )
}

/// The game's keys the Classic layout does not keep: Alt with 1 to 9 used the tenth to eighteenth
/// shortcuts, and Alt with the number row is the spell bar's second row here.
const CLASSIC_DROPPED_KEYS: &[(u16, u32, &str)] = &[
    (0x02, ALT, "UseQuickSlot_10"),
    (0x03, ALT, "UseQuickSlot_11"),
    (0x04, ALT, "UseQuickSlot_12"),
    (0x05, ALT, "UseQuickSlot_13"),
    (0x06, ALT, "UseQuickSlot_14"),
    (0x07, ALT, "UseQuickSlot_15"),
    (0x08, ALT, "UseQuickSlot_16"),
    (0x09, ALT, "UseQuickSlot_17"),
    (0x0A, ALT, "UseQuickSlot_18"),
];

/// The default key map of `layout`, its camera keys turned round when `inverted_camera`.
#[must_use]
pub fn layout_map(
    layout: KeyLayout,
    inverted_camera: bool,
    template: &MasterInputMap,
    action_map: &pyreal_input::ActionMap,
    shipped: &[&MasterInputMap],
) -> MasterInputMap {
    match layout {
        KeyLayout::Modern => default_map(template, action_map, shipped, inverted_camera),
        KeyLayout::Classic => classic_map(template, action_map, shipped, inverted_camera),
    }
}

/// The Classic layout's default key map: every key the game gives an action the key page lists and
/// its Escape, with [`CLASSIC_KEYS`] (and [`CLASSIC_INVERTED_KEYS`] when `inverted_camera`) and the
/// spell keys laid over them.
#[must_use]
pub fn classic_map(
    template: &MasterInputMap,
    action_map: &pyreal_input::ActionMap,
    shipped: &[&MasterInputMap],
    inverted_camera: bool,
) -> MasterInputMap {
    let mut map = pyreal_input::InputManager::load_over_defaults(None, shipped, Some(action_map));
    // The windows and views the interface has no place for keep no key. The alternate camera's
    // own keys, the arrows while its key is held, are on no page and stay, and so does Escape,
    // which the interface hands on as in Modern.
    for section in &mut map.sections {
        let id = section.input_map_id;
        if is_page_map(id) && id != pyreal_input::ALTERNATE_CAMERA_MAP {
            section.retain(|_, action| {
                on_page(id, action) || action == pyreal_client_contract::actions::mapped::ESCAPE_KEY
            });
        }
    }
    drop_keys(&mut map, template, CLASSIC_DROPPED_KEYS);
    let inverted_keys: &[_] = if inverted_camera {
        CLASSIC_INVERTED_KEYS
    } else {
        &[]
    };
    lay_keys(
        &mut map,
        template,
        action_map,
        shipped,
        CLASSIC_KEYS.iter().chain(inverted_keys),
    );
    for (key, action) in layout_keys(template, classic_spell_keys()) {
        let home = pyreal_input::scheme::home_map(action_map, shipped, action);
        let section = map.create_input_map(home);
        section.unbind_by_key(&key);
        section.add_mapping(key, action);
    }
    map
}

/// Whether the key page lists `action` in `map`.
fn on_page(map: pyreal_input::InputMapId, action: ActionId) -> bool {
    pyreal_input::presentation::page_rows().any(|r| r.map == map && r.action() == action)
}

/// `table`'s keys that the keyboard and the action names know, as keys and actions.
fn layout_keys<'t>(
    template: &MasterInputMap,
    table: impl IntoIterator<Item = &'t (u16, u32, &'t str)>,
) -> Vec<(pyreal_input::ControlChord, ActionId)> {
    table
        .into_iter()
        .filter_map(|(scan, meta, name)| {
            Some((
                pyreal_input::scheme::keyboard_key(template, *scan, *meta)?,
                pyreal_client_contract::actions::names::action_for_enum_name(name)?,
            ))
        })
        .collect()
}

/// Take `key` off the maps a key page lists; the text-editing maps keep it.
fn unbind_on_pages(map: &mut MasterInputMap, key: &pyreal_input::ControlChord) {
    for section in &mut map.sections {
        if is_page_map(section.input_map_id) {
            section.unbind_by_key(key);
        }
    }
}

/// Take each of `dropped`, exactly as named, off `map`.
fn drop_keys(map: &mut MasterInputMap, template: &MasterInputMap, dropped: &[(u16, u32, &str)]) {
    for (key, dropped) in layout_keys(template, dropped) {
        for section in &mut map.sections {
            section.retain(|k, action| !(k.is_exactly_equal(&key) && action == dropped));
        }
    }
}

/// Lay `table` and the wheel over `map`: each key is taken off the page maps first, so a key named
/// twice keeps both actions, then bound in its action's home map.
fn lay_keys<'t>(
    map: &mut MasterInputMap,
    template: &MasterInputMap,
    action_map: &pyreal_input::ActionMap,
    shipped: &[&MasterInputMap],
    table: impl IntoIterator<Item = &'t (u16, u32, &'t str)>,
) {
    let layout: Vec<_> = layout_keys(template, table)
        .into_iter()
        .chain(HORIZON_WHEEL.iter().filter_map(|(wheel, name)| {
            Some((
                pyreal_input::ControlChord::new(
                    pyreal_input::spec::ControlCode(*wheel),
                    0,
                    pyreal_input::spec::activation::CLICK,
                ),
                pyreal_client_contract::actions::names::action_for_enum_name(name)?,
            ))
        }))
        .collect();
    for (key, _) in &layout {
        unbind_on_pages(map, key);
    }
    for (key, action) in layout {
        let home = pyreal_input::scheme::home_map(action_map, shipped, action);
        map.create_input_map(home).add_mapping(key, action);
    }
}

/// The Horizon interface's default key map: the shipped maps, with [`HORIZON_KEYS`] laid over them and
/// [`HORIZON_OWN_KEYS`] taken off them, the camera keys turned round when `inverted_camera`.
#[must_use]
pub fn default_map(
    template: &MasterInputMap,
    action_map: &pyreal_input::ActionMap,
    shipped: &[&MasterInputMap],
    inverted_camera: bool,
) -> MasterInputMap {
    let mut map = pyreal_input::InputManager::load_over_defaults(None, shipped, Some(action_map));
    // Of the maps a key page lists, only the game's keys the interface plays with are kept; the
    // others (the pointer, text editing, the boxes) are mechanics, kept whole.
    for section in &mut map.sections {
        if !is_page_map(section.input_map_id) {
            continue;
        }
        section.retain(|_, action| kept_from_game(action));
    }
    drop_keys(&mut map, template, DROPPED_GAME_KEYS);
    // A key the layout takes leaves the maps a key page lists; the text-editing maps, walked only
    // while a text box has the keyboard, keep it (the arrows still move the chat line's cursor).
    for scan in HORIZON_OWN_KEYS {
        if let Some(key) = pyreal_input::scheme::keyboard_key(template, *scan, 0) {
            unbind_on_pages(&mut map, &key);
        }
    }
    lay_keys(
        &mut map,
        template,
        action_map,
        shipped,
        &modern_keys(inverted_camera),
    );
    map
}

/// The game's actions whose shipped keys the Horizon layout keeps: fighting (combat mode, the
/// attack's height and power, aim), the spells (cast, step, turn the tab: Insert, Page Up, Delete,
/// Page Down, End), the shortcut and spell slots on the number keys, mouse look, the game's
/// Escape, which the interface hands on when it has nothing of its own to close or let go of (an
/// attack charging or repeating, which it stops), and this client's Alt+Z, Shift+F12, Ctrl+R
/// and Ctrl+D. The thirteenth to eighteenth shortcuts keep no key: they are on the bar's second row, whose
/// slots have none until the player gives them one.
const KEPT_FROM_GAME: &[&str] = &[
    "EscapeKey",
    "HideInterface",
    "ToggleBugReport",
    "ToggleRynthSuite",
    "ToggleDreamWeave",
    "CombatToggleCombat",
    "CombatDecreaseAttackPower",
    "CombatIncreaseAttackPower",
    "CombatLowAttack",
    "CombatMediumAttack",
    "CombatHighAttack",
    "CombatDecreaseMissileAccuracy",
    "CombatIncreaseMissileAccuracy",
    "CombatAimLow",
    "CombatAimMedium",
    "CombatAimHigh",
    "CombatCastCurrentSpell",
    "CombatPrevSpell",
    "CombatNextSpell",
    "CombatPrevSpellTab",
    "CombatNextSpellTab",
    "CombatFirstSpell",
    "CombatLastSpell",
    "CombatFirstSpellTab",
    "CombatLastSpellTab",
    "UseSpellSlot_1",
    "UseSpellSlot_2",
    "UseSpellSlot_3",
    "UseSpellSlot_4",
    "UseSpellSlot_5",
    "UseSpellSlot_6",
    "UseSpellSlot_7",
    "UseSpellSlot_8",
    "UseSpellSlot_9",
    "UseSpellSlot_10",
    "UseSpellSlot_11",
    "UseSpellSlot_12",
    "UseQuickSlot_1",
    "UseQuickSlot_2",
    "UseQuickSlot_3",
    "UseQuickSlot_4",
    "UseQuickSlot_5",
    "UseQuickSlot_6",
    "UseQuickSlot_7",
    "UseQuickSlot_8",
    "UseQuickSlot_9",
    "UseQuickSlot_10",
    "UseQuickSlot_11",
    "UseQuickSlot_12",
    "SelectQuickSlot_1",
    "SelectQuickSlot_2",
    "SelectQuickSlot_3",
    "SelectQuickSlot_4",
    "SelectQuickSlot_5",
    "SelectQuickSlot_6",
    "SelectQuickSlot_7",
    "SelectQuickSlot_8",
    "SelectQuickSlot_9",
    "CameraInstantMouseLook",
];

/// Whether the game's shipped binding of `action` is one the Horizon layout keeps.
fn kept_from_game(action: ActionId) -> bool {
    KEPT_FROM_GAME.iter().any(|name| {
        pyreal_client_contract::actions::names::action_for_enum_name(name) == Some(action)
    })
}

/// Whether a key page lists the actions of `map`, as against the maps of the game's mechanics.
fn is_page_map(map: pyreal_input::InputMapId) -> bool {
    pyreal_input::presentation::ROWS
        .iter()
        .any(|r| r.map == map)
}

/// Take from a saved Horizon key map the game's own bindings it was given before the layout stopped
/// inheriting them: a binding the game's map has, word for word, in a map a key page lists, that
/// the layout no longer has. A binding the player made is theirs and stays. The maps no key page
/// lists (the pointer, text editing, the boxes) the player cannot have changed: they are taken
/// from the layout as they are.
pub fn drop_inherited(
    map: &mut MasterInputMap,
    shipped: &[&MasterInputMap],
    defaults: &MasterInputMap,
) {
    let game = pyreal_input::InputManager::load_over_defaults(None, shipped, None);
    let has = |m: &MasterInputMap, id, key: &pyreal_input::ControlChord, action| {
        m.section(id).is_some_and(|s| {
            s.bindings()
                .iter()
                .any(|(k, a)| k.is_exactly_equal(key) && *a == action)
        })
    };
    for section in &mut map.sections {
        let id = section.input_map_id;
        if !is_page_map(id) {
            section.retain(|_, _| false);
            for (key, action) in defaults.section(id).map_or(&[][..], |s| s.bindings()) {
                section.add_mapping(*key, *action);
            }
            continue;
        }
        section
            .retain(|key, action| !has(&game, id, key, action) || has(defaults, id, key, action));
    }
}

/// Mend a saved Horizon key map's Shift keys from an earlier layout, given with [`EARLIER_SHIFT`]:
/// each binding takes Shift in place of what the key with Shift did in its map, and a freed one
/// (bound to nothing) goes.
pub fn mend_shift(map: &mut MasterInputMap) {
    if map.used_meta_keys & EARLIER_SHIFT != 0 {
        return;
    }
    for section in &mut map.sections {
        let earlier: Vec<_> = section
            .bindings()
            .iter()
            .filter(|(k, _)| k.meta_mode == EARLIER_SHIFT)
            .copied()
            .collect();
        section.retain(|k, _| k.meta_mode != EARLIER_SHIFT);
        for (key, action) in earlier {
            if action == pyreal_input::binding::DO_NOTHING {
                continue;
            }
            let shifted = pyreal_input::ControlChord::new(key.control, SHIFT, key.activation);
            section.unbind_by_key(&shifted);
            section.add_mapping(shifted, action);
        }
    }
}

/// Take from a Horizon key map the freed keys (bound to nothing) its layout does not bind in the
/// same map. Such a key holds nothing back, as the layout gives it nothing there, but it is found
/// first and so hides what the key does in the maps under it: the camera's arrows under the
/// movement keys'.
pub fn drop_needless_frees(map: &mut MasterInputMap, defaults: &MasterInputMap) {
    for section in &mut map.sections {
        let id = section.input_map_id;
        section.retain(|key, action| {
            action != pyreal_input::binding::DO_NOTHING
                || defaults.section(id).is_some_and(|s| {
                    s.bindings().iter().any(|(k, a)| {
                        k.is_exactly_equal(key) && *a != pyreal_input::binding::DO_NOTHING
                    })
                })
        });
    }
}

/// What `key` does in `map`: each input map it is bound in and the action, in order.
fn bound_to(map: &MasterInputMap, key: &pyreal_input::ControlChord) -> Vec<(u32, u32)> {
    let mut out: Vec<(u32, u32)> = pyreal_input::scheme::keyboard_bindings(map)
        .filter(|(_, k, _)| k.is_exactly_equal(key))
        .map(|(m, _, a)| (m.0, a.0))
        .collect();
    out.sort_unstable();
    out
}

/// Bring a saved Horizon key map up to the layout as it is now: a key of the layout (or one the
/// interface answers itself, or one an earlier layout bound) that the saved map still binds
/// exactly as the game's own map does, or as the earlier layout did, was never the player's
/// choice, and takes the layout's binding. A key the player rebound is left as they bound it.
pub fn bring_up_to_date(
    map: &mut MasterInputMap,
    template: &MasterInputMap,
    shipped: &[&MasterInputMap],
    defaults: &MasterInputMap,
) {
    let game = pyreal_input::InputManager::load_over_defaults(None, shipped, None);
    let keys = HORIZON_KEYS
        .iter()
        .chain(RETIRED_KEYS)
        .map(|(scan, meta, _)| (*scan, *meta))
        .chain(HORIZON_OWN_KEYS.iter().map(|scan| (*scan, 0)));
    for (scan, meta) in keys {
        let Some(key) = pyreal_input::scheme::keyboard_key(template, scan, meta) else {
            continue;
        };
        let saved = bound_to(map, &key);
        let wanted = bound_to(defaults, &key);
        let retired = RETIRED_KEYS
            .iter()
            .filter(|(s, m, _)| (*s, *m) == (scan, meta))
            .filter_map(|(_, _, name)| {
                pyreal_client_contract::actions::names::action_for_enum_name(name)
            })
            .any(|action| saved.iter().map(|(_, a)| *a).eq([action.0]));
        if saved == wanted || (saved != bound_to(&game, &key) && !retired) {
            continue;
        }
        for section in &mut map.sections {
            section.unbind_by_key(&key);
        }
        for (input_map, action) in wanted {
            map.create_input_map(pyreal_input::InputMapId(input_map))
                .add_mapping(key, pyreal_input::ActionId(action));
        }
    }
}

/// The Horizon interface's key map: its file read over its default layout.
#[derive(Debug, Clone)]
pub struct HorizonKeymap {
    /// The map as it is now.
    pub map: MasterInputMap,
    /// The default layout it is read over.
    pub defaults: MasterInputMap,
    /// Its file, `None` when the client keeps no files or the file did not parse.
    pub path: Option<PathBuf>,
}

impl InputShell {
    /// The Horizon interface's default layout, over the same keyboard as the retail map.
    #[must_use]
    pub fn horizon_defaults(&self) -> MasterInputMap {
        let shipped: Vec<&MasterInputMap> = self
            .manager
            .shipped_maps
            .as_ref()
            .map(|m| vec![&m.0, &m.1])
            .unwrap_or_default();
        layout_map(
            self.horizon_layout,
            self.camera_keys_inverted,
            self.modern_map(),
            &self.manager.action_map,
            &shipped,
        )
    }

    /// The layout the Horizon interface's key map is read from.
    #[must_use]
    pub fn horizon_layout(&self) -> KeyLayout {
        self.horizon_layout
    }

    /// Play with `layout`'s keys. Before the map is read this only says which defaults its file is
    /// read over; once it is read, the map becomes `layout`'s defaults and is saved. Returns
    /// whether the layout changed.
    pub fn set_horizon_layout(&mut self, layout: KeyLayout) -> bool {
        if layout == self.horizon_layout {
            return false;
        }
        let Some(path) = self.horizon.as_ref().map(|h| h.path.clone()) else {
            self.horizon_layout = layout;
            return true;
        };
        // The keys held are let go as the old layout reads them.
        let active = self.horizon_active;
        if active {
            self.manager.release_pressed_keys();
            self.activate_horizon(false);
        }
        self.horizon_layout = layout;
        let defaults = self.horizon_defaults();
        self.horizon = Some(HorizonKeymap {
            map: defaults.clone(),
            defaults,
            path,
        });
        if active {
            self.activate_horizon(true);
        }
        if let Err(e) = self.save_horizon_keymap() {
            tracing::warn!("the key map was not saved: {e}");
        }
        true
    }

    /// Turn the layout's camera keys round, or back. Before the map is read this only says which
    /// defaults its file is read over; once it is read, each camera key still bound as the layout
    /// bound it takes the new binding, and the map is saved. Returns whether the setting changed.
    pub fn set_inverted_camera_keys(&mut self, inverted_camera: bool) -> bool {
        if inverted_camera == self.camera_keys_inverted {
            return false;
        }
        self.camera_keys_inverted = inverted_camera;
        if self.horizon.is_none() {
            return true;
        }
        let active = self.horizon_active;
        if active {
            self.activate_horizon(false);
        }
        let defaults = self.horizon_defaults();
        let scans = match self.horizon_layout {
            KeyLayout::Modern => MODERN_CAMERA_KEYS,
            KeyLayout::Classic => CLASSIC_CAMERA_KEYS,
        };
        let keys: Vec<_> = scans
            .iter()
            .filter_map(|scan| pyreal_input::scheme::keyboard_key(self.modern_map(), *scan, 0))
            .collect();
        let horizon = self.horizon.as_mut().expect("read");
        for key in keys {
            // A key the player rebound stays theirs.
            if bound_to(&horizon.map, &key) != bound_to(&horizon.defaults, &key) {
                continue;
            }
            for section in &mut horizon.map.sections {
                section.unbind_by_key(&key);
            }
            for (input_map, action) in bound_to(&defaults, &key) {
                horizon
                    .map
                    .create_input_map(pyreal_input::InputMapId(input_map))
                    .add_mapping(key, pyreal_input::ActionId(action));
            }
        }
        horizon.defaults = defaults;
        if active {
            self.activate_horizon(true);
        }
        if let Err(e) = self.save_horizon_keymap() {
            tracing::warn!("the key map was not saved: {e}");
        }
        true
    }

    /// Whether the layout's camera keys are turned round.
    #[must_use]
    pub fn camera_keys_inverted(&self) -> bool {
        self.camera_keys_inverted
    }

    /// The keys the Horizon layout in use gives `action` in `map`, once its map has been read.
    #[must_use]
    pub fn horizon_layout_keys(
        &self,
        action: ActionId,
        map: pyreal_input::InputMapId,
    ) -> Option<Vec<pyreal_input::ControlChord>> {
        let horizon = self.horizon.as_ref()?;
        Some(
            horizon
                .defaults
                .section(map)
                .map(|s| s.keys_for_action(action))
                .unwrap_or_default(),
        )
    }

    /// The Horizon interface's key map, read the first time it is wanted: its file over its default
    /// layout, the layout alone when there is no file yet.
    pub fn horizon_keymap(&mut self) -> &mut HorizonKeymap {
        if self.horizon.is_none() {
            let defaults = self.horizon_defaults();
            let path = self
                .keymap_path
                .as_deref()
                .and_then(std::path::Path::parent)
                .map(|dir| dir.join(HORIZON_KEYMAP_FILE));
            let file = path
                .as_ref()
                .and_then(|p| pyreal_client_runtime::platform::files::read_to_string(p).ok());
            let unreadable = file
                .as_deref()
                .is_some_and(|text| super::keymap_files::unreadable(path.as_ref(), text));
            let path = path.filter(|_| !unreadable);
            let mut map = pyreal_input::InputManager::load_over_defaults(
                file.as_deref(),
                &[&defaults],
                Some(&self.manager.action_map),
            );
            // A named file holds the player's own keys, the game's among them; an older one may
            // still hold keys an earlier layout gave.
            let earlier = file.as_deref().is_some_and(|text| {
                MasterInputMap::from_keymap_text(text).is_ok_and(|m| m.name != HORIZON_KEYMAP_NAME)
            });
            // The earlier layouts' mending is Modern's; Classic has had one layout.
            if file.is_some() && self.horizon_layout == KeyLayout::Classic {
                drop_needless_frees(&mut map, &defaults);
            } else if file.is_some() {
                if earlier {
                    let shipped: Vec<&MasterInputMap> = self
                        .manager
                        .shipped_maps
                        .as_ref()
                        .map(|m| vec![&m.0, &m.1])
                        .unwrap_or_default();
                    mend_shift(&mut map);
                    bring_up_to_date(&mut map, self.modern_map(), &shipped, &defaults);
                    drop_inherited(&mut map, &shipped, &defaults);
                }
                drop_needless_frees(&mut map, &defaults);
            }
            self.horizon = Some(HorizonKeymap {
                map,
                defaults,
                path,
            });
        }
        if self.horizon_active {
            self.horizon.as_mut().expect("active map").map = self.manager.keymap.clone();
        }
        self.horizon.as_mut().expect("just made")
    }

    /// Put the Horizon interface's key map in use, or back to the modern one, after the outgoing
    /// actions have been delivered.
    pub fn activate_horizon(&mut self, horizon: bool) {
        if horizon == self.horizon_active {
            return;
        }
        let next = if horizon {
            self.modern = self.manager.keymap.clone();
            self.horizon_keymap().map.clone()
        } else {
            self.horizon.as_mut().expect("active Horizon map").map = self.manager.keymap.clone();
            self.modern.clone()
        };
        self.set_focused_input_maps(&[]);
        self.set_active_input_maps(&[]);
        self.set_mode_input_maps(&[]);
        self.manager.set_text_mode(false);
        let released = self.fired();
        self.events.extend(released);
        self.manager.keymap = next;
        // In the Horizon interface Ctrl and Alt make a key a different command: Ctrl+C is not C.
        self.manager.exact_command_modifiers = horizon;
        self.horizon_active = horizon;
    }

    /// Whether the Horizon interface's key map is the one in use.
    #[must_use]
    pub fn horizon_keys_active(&self) -> bool {
        self.horizon_active
    }

    /// Write the key map in use to its file, after a key of it was changed: the Horizon interface's
    /// to its own while it is in use, the modern one's otherwise. When the file cannot be written
    /// the change is kept for this run, and the player is owed a word
    /// ([`Self::take_unsaved_keys_notice`]).
    pub fn save_active_keymap(&mut self) {
        let path = if self.horizon_active {
            self.horizon.as_ref().and_then(|h| h.path.clone())
        } else {
            self.keymap_path.clone()
        };
        let Some(path) = path else {
            return;
        };
        let saved = if super::keymap_files::read_only(&path) {
            Ok(super::SaveKeymapAs::ReadOnly)
        } else if self.horizon_active {
            self.save_horizon_keymap()
                .map(|_| super::SaveKeymapAs::Saved)
        } else {
            self.save_keymap().map(|_| super::SaveKeymapAs::Saved)
        };
        self.unsaved_keys.note(path, saved);
    }

    /// What to tell the player of a key map that could not be written, once.
    pub fn take_unsaved_keys_notice(&mut self) -> Option<String> {
        self.unsaved_keys.take()
    }

    /// Write the Horizon interface's key map to its file, when it has been read and the client keeps
    /// files, first dropping from the map in use the keys freed where the layout leaves them free
    /// ([`drop_needless_frees`]).
    ///
    /// # Errors
    /// [`pyreal_input::InputError::Io`] if the file cannot be written.
    pub fn save_horizon_keymap(&mut self) -> Result<bool, pyreal_input::InputError> {
        let Some(horizon) = self.horizon.as_ref() else {
            return Ok(false);
        };
        // A key freed in a map the layout leaves it free in would hide the maps under it.
        if self.horizon_active {
            drop_needless_frees(&mut self.manager.keymap, &horizon.defaults);
        }
        let horizon = self.horizon_keymap();
        let Some(path) = horizon.path.clone() else {
            return Ok(false);
        };
        let mut map = horizon.map.clone();
        map.name = HORIZON_KEYMAP_NAME.to_owned();
        pyreal_client_runtime::platform::files::write(&path, map.to_keymap_text())?;
        Ok(true)
    }

    /// The keys the Horizon layout gives `action` in `map`.
    pub fn horizon_default_keys(
        &mut self,
        action: ActionId,
        map: pyreal_input::InputMapId,
    ) -> Vec<pyreal_input::ControlChord> {
        self.horizon_keymap()
            .defaults
            .section(map)
            .map(|s| s.keys_for_action(action))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layout_leaves_the_game_s_spell_keys_as_they_are() {
        // Insert and Page Up turn the spell bar's tab, Delete and Page Down step through its
        // spells, End casts: the game's own keys, which the layout neither takes nor rebinds.
        for scan in [0xD2, 0xC9, 0xD3, 0xD1, 0xCF] {
            assert!(
                !HORIZON_KEYS.iter().any(|(s, _, _)| *s == scan),
                "{scan:#x} is rebound"
            );
            assert!(!HORIZON_OWN_KEYS.contains(&scan), "{scan:#x} is taken");
        }
    }

    #[test]
    fn only_the_radar_keys_are_chords_a_mac_keeps_for_command() {
        use pyreal_input::labels::KEPT_WITH_COMMAND;
        let kept: Vec<_> = HORIZON_KEYS
            .iter()
            .filter(|(scan, meta, _)| meta & CTRL != 0 && KEPT_WITH_COMMAND.contains(scan))
            .map(|(_, _, name)| *name)
            .collect();
        assert_eq!(
            kept,
            ["SelectionNextCompassItem", "SelectionPreviousCompassItem"]
        );
    }

    /// The actions `table` binds to `scan` with no modifier.
    fn on(table: &[(u16, u32, &'static str)], scan: u16) -> Vec<&'static str> {
        table
            .iter()
            .filter(|(s, m, _)| (*s, *m) == (scan, 0))
            .map(|(_, _, name)| *name)
            .collect()
    }

    #[test]
    fn the_modern_arrows_and_keypad_turn_and_tilt_the_camera_as_named_until_inverted() {
        assert_eq!(modern_keys(false), HORIZON_KEYS);
        let inverted = modern_keys(true);
        for (arrow, keypad, named, turned) in [
            (0xCB, 0x4B, "CameraRotateLeft", "CameraRotateRight"),
            (0xCD, 0x4D, "CameraRotateRight", "CameraRotateLeft"),
            (0xC8, 0x48, "CameraRotateUp", "CameraRotateDown"),
            (0xD0, 0x50, "CameraRotateDown", "CameraRotateUp"),
        ] {
            for scan in [arrow, keypad] {
                assert_eq!(on(HORIZON_KEYS, scan), [named], "{scan:#x}");
                assert_eq!(on(&inverted, scan), [turned], "{scan:#x} inverted");
            }
        }
        // Only the arrows and the keypad's four change.
        let changed = HORIZON_KEYS
            .iter()
            .zip(&inverted)
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(changed, 8);
    }

    #[test]
    fn inverted_the_modern_arrows_and_keypad_turn_and_tilt_the_camera_as_the_classic_keypad_does() {
        let modern = modern_keys(true);
        // Left, Right, Up and Down beside the keypad's 4, 6, 8 and 2.
        for (arrow, keypad) in [(0xCB, 0x4B), (0xCD, 0x4D), (0xC8, 0x48), (0xD0, 0x50)] {
            for scan in [arrow, keypad] {
                assert_eq!(
                    on(&modern, scan),
                    on(CLASSIC_INVERTED_KEYS, keypad),
                    "{scan:#x}"
                );
            }
        }
        assert!(
            CLASSIC_KEYS
                .iter()
                .all(|(scan, _, _)| !CLASSIC_CAMERA_KEYS.contains(scan)),
            "Classic keeps the original game's keypad until inverted"
        );
    }

    #[test]
    fn neither_layout_gives_an_item_action_a_key() {
        use pyreal_input::presentation::{Group, ROWS};
        for row in ROWS.iter().filter(|r| r.group == Group::Items) {
            let mut given = HORIZON_KEYS.iter().chain(CLASSIC_KEYS);
            assert!(given.all(|k| k.2 != row.action_name), "{}", row.label);
        }
    }

    #[test]
    fn every_key_of_the_layout_names_a_known_action_once() {
        let mut keys = std::collections::BTreeSet::new();
        for (scan, meta, name) in HORIZON_KEYS {
            assert!(
                pyreal_client_contract::actions::names::action_for_enum_name(name).is_some(),
                "{name}"
            );
            assert!(keys.insert((*scan, *meta, *name)), "{scan:#x} {name} twice");
        }
    }
}
