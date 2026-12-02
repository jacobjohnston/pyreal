//! Names the player gives side packs, kept for each character by the pack's id so a name stays
//! with its pack wherever it is moved. A pack with no name of its own is called what the game
//! calls it, numbered by its place in the column where another pack has the same name.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use pyreal_primitives::ObjectId;

use super::Windows;
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Painter, TextStyle};

/// The longest name a pack takes, in characters.
pub const LONGEST: usize = 24;

/// The keyboard focus id of the Rename box's text.
const RENAME_FIELD: u32 = 190;

/// The names the player gave side packs, and where they are kept.
#[derive(Debug, Default)]
pub struct PackNames {
    names: BTreeMap<ObjectId, String>,
    path: Option<PathBuf>,
    loaded_for: Option<String>,
}

impl PackNames {
    /// The name the player gave `pack`, if any.
    #[must_use]
    pub fn get(&self, pack: ObjectId) -> Option<&str> {
        self.names.get(&pack).map(String::as_str)
    }

    /// Call `pack` `name`; an empty name takes the player's name away.
    pub fn set(&mut self, pack: ObjectId, name: &str) {
        let name: String = name.trim().chars().take(LONGEST).collect();
        if name.is_empty() {
            self.names.remove(&pack);
        } else {
            self.names.insert(pack, name);
        }
        self.save();
    }

    /// The names for character `name` on the world at `address`, read from `dir` once per
    /// character.
    pub fn load_for(&mut self, dir: Option<&Path>, address: &str, name: &str) {
        let key = format!("{address}|{name}");
        if name.is_empty() || self.loaded_for.as_deref() == Some(key.as_str()) {
            return;
        }
        self.path = dir.map(|d| d.join(file_name(address, name)));
        self.names = self
            .path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|t| parse(&t))
            .unwrap_or_default();
        self.loaded_for = Some(key);
    }

    fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let text: String = self
            .names
            .iter()
            .map(|(id, name)| format!("{:08x} {name}\n", id.0))
            .collect();
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(path, text));
        if let Err(e) = written {
            tracing::warn!("the pack names were not kept: {e}");
        }
    }
}

/// The file a character's pack names are kept in, beside its marks.
#[must_use]
pub fn file_name(address: &str, name: &str) -> String {
    super::marks::file_name(address, name).replacen("horizon-marks-", "horizon-packs-", 1)
}

/// The names in a file's text: `pack Name`, a line each.
fn parse(text: &str) -> BTreeMap<ObjectId, String> {
    text.lines()
        .filter_map(|line| {
            let (id, name) = line.trim_end().split_once(' ')?;
            let id = ObjectId(u32::from_str_radix(id, 16).ok()?);
            (!name.trim().is_empty()).then(|| (id, name.trim().to_owned()))
        })
        .collect()
}

/// The open Rename box: the pack, the name being typed, and the tile it stands beside.
#[derive(Debug, Clone, PartialEq)]
pub struct RenameBox {
    pub pack: ObjectId,
    pub name: String,
    pub at: Rect,
}

impl Windows {
    /// What side pack `pack` is called: the player's name for it; else the game's, with its
    /// place among the packs of that name where there are several ("Sack (2)").
    #[must_use]
    pub fn pack_label(&self, state: &GameState, pack: ObjectId) -> String {
        if let Some(name) = self.pack_names.get(pack) {
            return name.to_owned();
        }
        let Some((it, _)) = state.side_packs.iter().find(|(p, _)| p.id == pack) else {
            return "Pack".to_owned();
        };
        let alike: Vec<ObjectId> = state
            .side_packs
            .iter()
            .filter(|(p, _)| p.name == it.name && self.pack_names.get(p.id).is_none())
            .map(|(p, _)| p.id)
            .collect();
        match alike.iter().position(|id| *id == pack) {
            Some(n) if alike.len() > 1 => format!("{} ({})", it.name, n + 1),
            _ => it.name.clone(),
        }
    }

    /// Open the Rename box on `pack`, beside its tile `at`.
    pub(super) fn open_rename(&mut self, pack: ObjectId, at: Rect) {
        let name = self.pack_names.get(pack).unwrap_or_default().to_owned();
        self.rename_box = Some(RenameBox { pack, name, at });
        self.typing_field = RENAME_FIELD;
    }

    /// The Rename box: the pack's name to type, with Save and Cancel. An empty name gives the
    /// pack back the game's name.
    pub(super) fn rename_box(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, state: &GameState) {
        let Some(mut rename) = self.rename_box.clone() else {
            return;
        };
        if !state.side_packs.iter().any(|(p, _)| p.id == rename.pack) {
            self.rename_box = None;
            return;
        }
        let k = p.scale;
        let w = 280.0 * k;
        let h = 104.0 * k;
        let x = (rename.at.right() + 8.0 * k).min(p.screen.0 - w).max(0.0);
        let y = rename.at.y.min(p.screen.1 - h).max(0.0);
        let rect = Rect::new(x, y, w, h);
        ctx.input.popup(rect);
        p.fill(rect, 0xFF12_161C);
        kit::plain_ground(p, rect);
        let heading =
            TextStyle::new(Family::Body, 14.0, ctx.colours.heading()).edge(ctx.colours.edge());
        let small = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        p.text(&heading, x + 12.0 * k, y + 8.0 * k, "Rename Pack");
        let field = Rect::new(x + 12.0 * k, y + 34.0 * k, w - 24.0 * k, 26.0 * k);
        let entered = kit::text_box(
            p,
            ctx,
            field,
            &mut rename.name,
            &mut self.typing_field,
            RENAME_FIELD,
        );
        if rename.name.chars().count() > LONGEST {
            rename.name = rename.name.chars().take(LONGEST).collect();
        }
        if rename.name.is_empty() && self.typing_field != RENAME_FIELD {
            p.text(
                &small,
                field.x + 6.0 * k,
                field.y + 5.0 * k,
                "The game's name",
            );
        }
        let save = kit::button(
            p,
            ctx,
            Rect::new(x + 12.0 * k, y + 68.0 * k, 90.0 * k, 26.0 * k),
            "Save",
            true,
        );
        let cancel = kit::button(
            p,
            ctx,
            Rect::new(x + 110.0 * k, y + 68.0 * k, 90.0 * k, 26.0 * k),
            "Cancel",
            true,
        );
        if save || entered {
            self.pack_names.set(rename.pack, &rename.name);
            self.rename_box = None;
            self.typing_field = 0;
        } else if cancel {
            self.rename_box = None;
            self.typing_field = 0;
        } else {
            if ctx.input.hover(&rect) && (ctx.input.pressed[0] || ctx.input.pressed[1]) {
                ctx.input.captured = true;
            }
            self.rename_box = Some(rename);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_kept_as_text_and_read_back() {
        let mut names = PackNames::default();
        names.names.insert(ObjectId(0x8000_0205), "Gem Sack".into());
        let text: String = names
            .names
            .iter()
            .map(|(id, name)| format!("{:08x} {name}\n", id.0))
            .collect();
        assert_eq!(text, "80000205 Gem Sack\n");
        assert_eq!(parse(&text), names.names);
        names.set(ObjectId(0x8000_0205), "   ");
        assert_eq!(names.get(ObjectId(0x8000_0205)), None);
    }
}
