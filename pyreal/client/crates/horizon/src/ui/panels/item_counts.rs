//! Item Counts on the HUD: items the player chose, each with how many they carry, under the
//! Quest Tracker. An item is added from its menu (Count on Screen) and taken off with a
//! right-click on its row. The list is kept per world and character in a small text file.

use std::path::{Path, PathBuf};

use pyreal_client_contract::view::SlotDecoration;

use super::{tracker, Windows};
use crate::art::{AcArt as _, Family};
use crate::draw::Rect;
use crate::ui::game::{GameState, Item};
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};

/// The world policy's key for this feature.
pub const FEATURE: &str = "item_counts";

/// Its name on the HUD and in HUD Layout.
pub const TITLE: &str = "Item Counts";

/// The most items counted.
pub const MOST: usize = 20;

/// The panel's width and a row's height, in layout units.
const WIDTH: f32 = 250.0;
const ROW: f32 = 24.0;

/// The colour of a count of none.
pub const NONE_LEFT: u32 = 0xFFE8_A040;

/// One counted item: its name, and the picture and kind last seen, for its icon when none is
/// carried.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Counted {
    pub name: String,
    pub icon: u32,
    pub obj_type: u32,
}

/// The counted items, in the order they were added, and where they are kept.
#[derive(Debug, Default)]
pub struct ItemCounts {
    pub counted: Vec<Counted>,
    path: Option<PathBuf>,
    loaded_for: Option<String>,
}

impl ItemCounts {
    /// Whether `name` is counted.
    #[must_use]
    pub fn has(&self, name: &str) -> bool {
        self.counted
            .iter()
            .any(|c| c.name.eq_ignore_ascii_case(name))
    }

    /// The names counted, for the runtime to count.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.counted.iter().map(|c| c.name.as_str())
    }

    /// Count `item`'s name, if it is not counted already and there is room. Answers whether it
    /// was added.
    pub fn add(&mut self, item: &Item) -> bool {
        if self.has(&item.name) || self.counted.len() >= MOST || item.name.trim().is_empty() {
            return false;
        }
        self.counted.push(Counted {
            name: item.name.trim().to_owned(),
            icon: item.ac_icon.unwrap_or(0),
            obj_type: item.decoration.as_ref().map_or(0, |d| d.obj_type),
        });
        self.save();
        true
    }

    /// Stop counting `name`.
    pub fn remove(&mut self, name: &str) {
        self.counted.retain(|c| !c.name.eq_ignore_ascii_case(name));
        self.save();
    }

    /// The list for character `name` on the world at `address`, read from `dir` once per
    /// character.
    pub fn load_for(&mut self, dir: Option<&Path>, address: &str, name: &str) {
        let key = format!("{address}|{name}");
        if name.is_empty() || self.loaded_for.as_deref() == Some(key.as_str()) {
            return;
        }
        self.path = dir.map(|d| d.join(file_name(address, name)));
        self.counted = self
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
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(path, to_text(&self.counted)));
        if let Err(e) = written {
            tracing::warn!("the item counts were not kept: {e}");
        }
    }
}

/// The file a character's counted items are kept in, beside its marks.
#[must_use]
pub fn file_name(address: &str, name: &str) -> String {
    super::marks::file_name(address, name).replacen("horizon-marks-", "horizon-counts-", 1)
}

/// The list as the file keeps it: `icon kind name`, a line each.
#[must_use]
pub fn to_text(counted: &[Counted]) -> String {
    counted
        .iter()
        .map(|c| format!("{:08x} {:x} {}\n", c.icon, c.obj_type, c.name))
        .collect()
}

/// The list in a file's text; a line it cannot read is passed over.
#[must_use]
pub fn parse(text: &str) -> Vec<Counted> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.trim().splitn(3, ' ');
            let icon = u32::from_str_radix(parts.next()?, 16).ok()?;
            let obj_type = u32::from_str_radix(parts.next()?, 16).ok()?;
            let name = parts.next()?.trim().to_owned();
            (!name.is_empty()).then_some(Counted {
                name,
                icon,
                obj_type,
            })
        })
        .take(MOST)
        .collect()
}

/// The words at the inventory's foot while a search is typed: how many of what matches are
/// carried in the packs, and in how many stacks.
#[must_use]
pub fn search_total<'a>(matching: impl Iterator<Item = &'a Item>) -> String {
    let (mut total, mut stacks) = (0u32, 0u32);
    for it in matching {
        total += it.stack.unwrap_or(1).max(1);
        stacks += 1;
    }
    match stacks {
        0 => "None carried".to_owned(),
        1 => format!("{} carried", thousands(total)),
        n => format!("{} carried, in {n} stacks", thousands(total)),
    }
}

/// A count with commas between its thousands.
#[must_use]
pub fn thousands(n: u32) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Where the panel stands while nothing moves it: under the Quest Tracker and the Experience
/// Tracker, or where the Quest Tracker would stand when they show nothing.
#[must_use]
pub fn panel_origin(scale: f32, screen: (f32, f32), tracker_bottom: Option<f32>) -> (f32, f32) {
    let (x, y) = tracker::panel_origin(scale, screen);
    (x, tracker_bottom.map_or(y, |b| b + 8.0 * scale))
}

impl Windows {
    /// Whether Item Counts shows: the world allows it and the setting is on.
    #[must_use]
    pub fn counts_shown(&self, state: &GameState) -> bool {
        self.show_item_counts && state.allows_feature(FEATURE)
    }

    /// Item Counts on the HUD: a row for each counted item with its icon and how many are
    /// carried, none in amber. A right-click takes a row off. With nothing counted it is not
    /// drawn, but for a placeholder while the HUD layout is being arranged. Returns the tooltip
    /// asked for.
    pub fn item_counts(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        dir: Option<&Path>,
    ) -> Option<(String, Vec<String>)> {
        self.item_counts.load_for(dir, &state.address, &state.name);
        let k = p.scale;
        let (x, y) = panel_origin(k, p.screen, self.tracker_bottom);
        let heading =
            TextStyle::new(Family::Body, 12.0, ctx.colours.heading()).edge(ctx.colours.edge());
        if !self.counts_shown(state) || self.item_counts.counted.is_empty() {
            if self.is_open(super::WindowId::Layout) {
                crate::ui::layout::stand_in(p, Rect::new(x, y, WIDTH * k, 30.0 * k));
            }
            return None;
        }
        let rows = self.item_counts.counted.clone();
        #[allow(clippy::cast_precision_loss)]
        let h = (24.0 + ROW * rows.len() as f32 + 6.0) * k;
        let ground = Rect::new(x, y, WIDTH * k, h);
        kit::plain_ground(p, ground);
        if ctx.over(&ground) && (ctx.input.pressed[0] || ctx.input.pressed[1]) {
            ctx.input.captured = true;
        }
        p.text_in(
            &heading,
            Rect::new(x + 10.0 * k, y + 4.0 * k, ground.w - 20.0 * k, 18.0 * k),
            Align::Left,
            TITLE,
        );
        let mut tip = None;
        let mut removed = None;
        for (i, row) in rows.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let r = Rect::new(
                x + 4.0 * k,
                y + (24.0 + ROW * i as f32) * k,
                ground.w - 8.0 * k,
                ROW * k,
            );
            let n = state
                .item_counts
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(&row.name))
                .map_or(0, |(_, n)| *n);
            let hover = ctx.over(&r);
            if hover {
                p.fill(r, 0x30C8_9646);
            }
            // The icon of one carried, else as it was last seen.
            let look = super::marks::carried(state)
                .find(|i| i.name.eq_ignore_ascii_case(&row.name))
                .cloned()
                .unwrap_or_else(|| Item {
                    name: row.name.clone(),
                    ac_icon: Some(row.icon).filter(|i| *i != 0),
                    decoration: Some(SlotDecoration {
                        obj_type: row.obj_type,
                        icon_id: row.icon,
                        ..SlotDecoration::default()
                    }),
                    ..Item::default()
                });
            let icon = Rect::new(r.x + 4.0 * k, r.y + 1.0 * k, 22.0 * k, 22.0 * k);
            if let Some(s) = p.art.ac_item(&look) {
                p.sprite(&s, icon, 0xFFFF_FFFF);
            }
            let (name_colour, count_colour) = if n == 0 {
                (ctx.colours.dim(), NONE_LEFT)
            } else {
                (ctx.colours.text(), ctx.colours.text())
            };
            let name_style =
                TextStyle::new(Family::Body, 13.0, name_colour).edge(ctx.colours.edge());
            let count_style =
                TextStyle::new(Family::Body, 13.0, count_colour).edge(ctx.colours.edge());
            let shown = thousands(n);
            let count_w = p.measure(&count_style, &shown);
            let count_r = Rect::new(r.right() - count_w - 6.0 * k, r.y, count_w, r.h);
            p.text_in(&count_style, count_r, Align::Left, &shown);
            let name_r = Rect::new(
                icon.right() + 8.0 * k,
                r.y,
                count_r.x - icon.right() - 16.0 * k,
                r.h,
            );
            let name = p.fit(&name_style, &row.name, name_r.w);
            p.text_in(&name_style, name_r, Align::Left, &name);
            if hover {
                let first = if n == 0 {
                    "You carry none.".to_owned()
                } else {
                    format!("You carry {}.", thousands(n))
                };
                tip = Some((
                    row.name.clone(),
                    vec![first, "Right-click to stop counting it.".to_owned()],
                ));
            }
            if ctx.input.right_clicked(&r) {
                removed = Some(row.name.clone());
            }
        }
        if let Some(name) = removed {
            self.item_counts.remove(&name);
        }
        tip
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_kept_as_text_and_read_back() {
        let counted = vec![
            Counted {
                name: "Prismatic Taper".into(),
                icon: 0x0600_1056,
                obj_type: 0x1000,
            },
            Counted {
                name: "Mana Potion".into(),
                icon: 0x0600_32E1,
                obj_type: 0x20,
            },
        ];
        let text = to_text(&counted);
        assert_eq!(
            text,
            "06001056 1000 Prismatic Taper\n060032e1 20 Mana Potion\n"
        );
        assert_eq!(parse(&text), counted);
        assert!(parse("nonsense\n").is_empty());
    }

    #[test]
    fn the_search_total_adds_stacks_and_says_how_many() {
        let stack = |n| Item {
            stack: Some(n),
            ..Item::default()
        };
        let items = [stack(3), stack(1)];
        assert_eq!(search_total(items.iter()), "4 carried, in 2 stacks");
        assert_eq!(search_total(items[..1].iter()), "3 carried");
        assert_eq!(search_total([].iter()), "None carried");
        assert_eq!(thousands(1_204), "1,204");
        assert_eq!(thousands(250), "250");
    }
}
