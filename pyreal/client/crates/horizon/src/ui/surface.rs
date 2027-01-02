//! The surfaces of the world's interface in drawing order, for the popups each opens: a popup
//! takes the pointer from every surface under the one that opened it.

use pyreal_ui_kit::input::Surface;

use crate::ui::panels::WindowId;

/// Where the pre-game screens draw: their boxes block nothing.
pub const SCREEN: Surface = Surface { key: 0, z: 0 };
/// The HUD's elements, each a surface of its own.
pub const HUD_Z: u32 = 1;
/// The chat log's popped-out tabs and menus, and the HUD Layout window, over the HUD.
pub const OVERLAYS: Surface = Surface {
    key: key("overlays"),
    z: 2,
};
/// The bottom window; each window over it one higher.
const WINDOWS_Z: u32 = 3;
/// The parts of the HUD the player keeps always on top ([`on_top`]).
pub const ON_TOP_Z: u32 = u32::MAX - 3;
/// The menus and lists the HUD opens ([`menu`]), over every window and every part on top.
pub const MENUS_Z: u32 = u32::MAX - 2;
/// What stands over every window: the item menu and its boxes, the questions, the game's boxes.
pub const OVER_WINDOWS: Surface = Surface {
    key: key("over windows"),
    z: u32::MAX - 1,
};
/// The plugin host's own windows and question, over everything.
pub const HOST: Surface = Surface {
    key: key("host"),
    z: u32::MAX,
};

/// A surface's key from its name (FNV-1a).
#[must_use]
pub const fn key(name: &str) -> u64 {
    let bytes = name.as_bytes();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut i = 0;
    while i < bytes.len() {
        h ^= bytes[i] as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
        i += 1;
    }
    h
}

/// HUD element `name`.
#[must_use]
pub const fn hud(name: &str) -> Surface {
    Surface {
        key: key(name) ^ 0x4855_4400,
        z: HUD_Z,
    }
}

/// HUD element `name`, kept always on top: over every window, the same surface otherwise.
#[must_use]
pub const fn on_top(name: &str) -> Surface {
    Surface {
        key: hud(name).key,
        z: ON_TOP_Z,
    }
}

/// The HUD's open menu `name`.
#[must_use]
pub const fn menu(name: &str) -> Surface {
    Surface {
        key: hud(name).key,
        z: MENUS_Z,
    }
}

/// Window `id`, `place` windows up from the bottom one.
#[must_use]
pub fn window(id: WindowId, place: usize) -> Surface {
    let n = match id {
        WindowId::Plugin(n) => 0x1_0000 + u64::from(n),
        _ => key(id.title()),
    };
    Surface {
        key: n ^ 0x5749_4E00,
        z: WINDOWS_Z + u32::try_from(place).unwrap_or(u32::MAX / 2),
    }
}
