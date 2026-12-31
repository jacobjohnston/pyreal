//! Sense: names to look for, and what the game has sent whose name has one within [`REACH`],
//! nearest first. That is more than the radar shows, so a world can turn it off ([`FEATURE`]), and
//! a world that keeps plugins to the radar's reach (`read_parity`) keeps Sense to it too. A new
//! find can be told in chat.

use std::collections::HashMap;
use std::path::PathBuf;

use pyreal_primitives::ObjectId;

use crate::ui::awareness::{mark_of, Mark};
use crate::ui::game::GameState;

/// The world policy's key for Sense.
pub const FEATURE: &str = "sense";
/// How far Sense looks, in metres across the ground from the player, height left out.
pub const REACH: f32 = 250.0;
/// How long before the same thing is told in chat again, in seconds.
const ALERT_AGAIN: f64 = 120.0;
/// How long after a portal nothing is told, so a new place does not flood the chat.
const QUIET_AFTER_PORTAL: f64 = 3.0;
/// The most finds told at once.
const ALERT_LINES: usize = 3;
/// The most names on the list, and the longest name.
pub const MOST_NAMES: usize = 250;
pub const LONGEST_NAME: usize = 64;

/// One thing found.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub id: ObjectId,
    pub name: String,
    pub mark: Mark,
    /// Metres east and north of the player.
    pub dx: f32,
    pub dy: f32,
    pub distance: f32,
}

/// The most finds marked over the world, the nearest.
pub const MARKED: usize = 3;

/// Where a find marked over the world stands for the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Spot {
    /// In front of the camera, where its middle falls: outside the window for one off to a side.
    At(f32, f32),
    /// Off screen: the way to it, degrees clockwise from straight up the screen.
    Off(f32),
}

/// A find marked over the world: where it stands, if the world could place it, and its picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Marked {
    pub id: ObjectId,
    pub spot: Option<Spot>,
    /// The object as an item tile shows it, and the icon it shows in lists.
    pub look: Option<crate::ui::game::Item>,
    pub icon: Option<u32>,
}

/// Sense's names, its finds told so far, and where the names are kept.
#[derive(Debug)]
pub struct Sense {
    /// The names to look for, each on or off.
    pub names: Vec<(String, bool)>,
    /// New finds are told in chat.
    pub chat_alerts: bool,
    /// The nearest finds are marked over the world.
    pub in_world: bool,
    /// The name being typed, and the text box's focus.
    pub typing: String,
    pub focus: u32,
    pub scroll: f32,
    told: HashMap<ObjectId, f64>,
    quiet_until: f64,
    path: Option<PathBuf>,
    loaded: bool,
}

impl Default for Sense {
    fn default() -> Self {
        Self {
            names: Vec::new(),
            chat_alerts: true,
            in_world: true,
            typing: String::new(),
            focus: 0,
            scroll: 0.0,
            told: HashMap::new(),
            quiet_until: 0.0,
            path: None,
            loaded: false,
        }
    }
}

impl Sense {
    /// Read the names kept in `dir`, once.
    pub fn load(&mut self, dir: Option<&std::path::Path>) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        self.path = dir.map(|d| d.join("horizon-sense.txt"));
        if let Some(text) = self
            .path
            .as_ref()
            .and_then(|p| pyreal_client_runtime::platform::files::read_to_string(p).ok())
        {
            let kept = parse(&text);
            self.names = kept.names;
            self.chat_alerts = kept.chat;
            self.in_world = kept.in_world;
        }
    }

    /// Keep the names.
    pub fn save(&self) {
        if let Some(path) = &self.path {
            let kept = Kept {
                names: self.names.clone(),
                chat: self.chat_alerts,
                in_world: self.in_world,
            };
            if let Err(e) = std::fs::write(path, to_text(&kept)) {
                tracing::warn!("the Sense names were not kept: {e}");
            }
        }
    }

    /// Add `name` to the list, on, unless it is there already (in any case) or the list is full.
    pub fn add(&mut self, name: &str) -> bool {
        let name: String = name.trim().chars().take(LONGEST_NAME).collect();
        if name.is_empty()
            || self.names.len() >= MOST_NAMES
            || self
                .names
                .iter()
                .any(|(n, _)| n.eq_ignore_ascii_case(&name))
        {
            return false;
        }
        self.names.push((name, true));
        self.save();
        true
    }

    /// Add a name typed as `@sense <name>`, or turn it on where it is on the list switched off;
    /// the line to print.
    pub fn add_typed(&mut self, name: &str) -> String {
        let name = name.trim();
        if name.chars().count() > LONGEST_NAME {
            return format!(
                "That name is too long for Sense. A name can have up to {LONGEST_NAME} characters."
            );
        }
        if let Some((kept, on)) = self
            .names
            .iter_mut()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
        {
            if *on {
                return format!("{kept} is already on your Sense list.");
            }
            *on = true;
            let line =
                format!("{kept} was on your Sense list but switched off. It is switched on again.");
            self.save();
            return line;
        }
        if self.add(name) {
            format!("Added {name} to your Sense list.")
        } else {
            format!(
                "Your Sense list is full. It holds {MOST_NAMES} names. Remove one in the Journal's \
                 Sense tab first."
            )
        }
    }

    /// What the game has sent whose name has a name on the list, within [`REACH`], nearest first;
    /// none where the world turns Sense off. A world that keeps plugins to the radar's reach keeps
    /// Sense to it.
    #[must_use]
    pub fn found(&self, state: &GameState) -> Vec<Found> {
        if !state.allows_feature(FEATURE) {
            return Vec::new();
        }
        let terms: Vec<&str> = self
            .names
            .iter()
            .filter(|(_, on)| *on)
            .map(|(n, _)| n.as_str())
            .collect();
        if terms.is_empty() {
            return Vec::new();
        }
        let reach = if state.world_policy.read_parity {
            state.radar_range.clamp(1.0, REACH)
        } else {
            REACH
        };
        // The blips come in the player's frame, right and ahead; turned to east and north.
        let h = state.heading.to_radians();
        let (s, c) = (
            pyreal_primitives::num::math::sinf(h),
            pyreal_primitives::num::math::cosf(h),
        );
        let mut out: Vec<Found> = state
            .targets
            .iter()
            .filter(|t| terms.iter().any(|term| matches(term, &t.name)))
            .map(|t| Found {
                id: t.id,
                name: t.name.clone(),
                mark: mark_of(
                    t.kind,
                    state.blip_bits.get(&t.id).copied().unwrap_or(0),
                    false,
                ),
                dx: t.dx * c + t.dy * s,
                dy: t.dy * c - t.dx * s,
                // Flat, in the player's frame: the offset holds across a dungeon's cells.
                distance: pyreal_primitives::num::math::hypotf(t.dx, t.dy),
            })
            .filter(|f| f.distance <= reach)
            .collect();
        out.sort_by(|a, b| a.distance.total_cmp(&b.distance));
        out
    }

    /// The lines to tell in chat this frame: the finds not told in the last two minutes, the
    /// nearest few, while the player has asked for them and not just come through a portal. A find
    /// that left the list while the game still has it is told again when it comes back.
    pub fn follow(&mut self, state: &GameState, time: f64) -> Vec<String> {
        if state.teleporting || !state.in_world {
            self.quiet_until = time + QUIET_AFTER_PORTAL;
        }
        let found = self.found(state);
        self.told.retain(|id, at| {
            time - *at < ALERT_AGAIN
                && (found.iter().any(|f| f.id == *id) || !state.targets.iter().any(|t| t.id == *id))
        });
        let new: Vec<&Found> = found
            .iter()
            .filter(|f| !self.told.contains_key(&f.id))
            .collect();
        for f in &new {
            self.told.insert(f.id, time);
        }
        if !self.chat_alerts || time < self.quiet_until || new.is_empty() {
            return Vec::new();
        }
        let mut lines: Vec<String> = new
            .iter()
            .take(ALERT_LINES)
            .map(|f| {
                format!(
                    "You sense the presence of {} to the {}.",
                    f.name,
                    direction(f.dx, f.dy)
                )
            })
            .collect();
        if new.len() > ALERT_LINES {
            lines.push(format!(
                "You sense the presence of {} more.",
                new.len() - ALERT_LINES
            ));
        }
        lines
    }
}

/// Whether `name` has `term`: anywhere in it, in any case; with `*` or `?` in the term, the whole
/// name must match it, `*` standing for any letters and `?` for one.
#[must_use]
pub fn matches(term: &str, name: &str) -> bool {
    let (term, name) = (term.to_lowercase(), name.to_lowercase());
    if !term.contains(['*', '?']) {
        return name.contains(&term);
    }
    let (t, n): (Vec<char>, Vec<char>) = (term.chars().collect(), name.chars().collect());
    // Backing up to the last `*` only, so a term of many stars cannot stall the frame.
    let (mut ni, mut ti, mut star, mut mark) = (0, 0, None, 0);
    while ni < n.len() {
        if t.get(ti) == Some(&'*') {
            star = Some(ti);
            ti += 1;
            mark = ni;
        } else if t.get(ti).is_some_and(|c| *c == '?' || *c == n[ni]) {
            ni += 1;
            ti += 1;
        } else if let Some(s) = star {
            ti = s + 1;
            mark += 1;
            ni = mark;
        } else {
            return false;
        }
    }
    t[ti..].iter().all(|c| *c == '*')
}

/// The compass direction of a spot `dx` metres east and `dy` north: north, north-east and so on.
#[must_use]
pub fn direction(dx: f32, dy: f32) -> &'static str {
    const WORDS: [&str; 8] = [
        "north",
        "north-east",
        "east",
        "south-east",
        "south",
        "south-west",
        "west",
        "north-west",
    ];
    let bearing = pyreal_primitives::num::math::atan2f(dx, dy)
        .to_degrees()
        .rem_euclid(360.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: 0 to 8.
    let i = ((bearing + 22.5) / 45.0) as usize % 8;
    WORDS[i]
}

/// The kind of thing a find is, in a word.
#[must_use]
pub const fn kind_word(mark: Mark) -> &'static str {
    match mark {
        Mark::Monster => "Creature",
        Mark::Person => "Person",
        Mark::Vendor => "Vendor",
        Mark::Player => "Player",
        Mark::Fellow => "Fellow",
        Mark::Portal => "Portal",
        Mark::LifeStone => "Lifestone",
        Mark::Corpse => "Corpse",
        Mark::Door => "Door",
        Mark::Thing => "Thing",
    }
}

/// What the names' file keeps: the names, each on or off, and the two switches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    pub names: Vec<(String, bool)>,
    pub chat: bool,
    pub in_world: bool,
}

/// The names' file: `chat=`, `world=` and a line a name, `on` or `off` and the name after a tab.
#[must_use]
pub fn to_text(kept: &Kept) -> String {
    let mut text = format!("chat={}\nworld={}\n", kept.chat, kept.in_world);
    for (n, on) in &kept.names {
        text.push_str(if *on { "on\t" } else { "off\t" });
        text.push_str(n);
        text.push('\n');
    }
    text
}

/// What a names' file holds; lines it cannot read are passed over, and a switch it lacks is on.
#[must_use]
pub fn parse(text: &str) -> Kept {
    let mut chat = true;
    let mut in_world = true;
    let mut names = Vec::new();
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("chat=") {
            chat = v.trim() == "true";
        } else if let Some(v) = line.strip_prefix("world=") {
            in_world = v.trim() == "true";
        } else if let Some((on, name)) = line.split_once('\t') {
            if !name.trim().is_empty() {
                names.push((name.trim().to_owned(), on == "on"));
            }
        }
    }
    Kept {
        names,
        chat,
        in_world,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::game::{Blip, BlipKind};

    fn thing(id: u32, name: &str, dx: f32, dy: f32) -> Blip {
        Blip {
            id: ObjectId(id),
            dx,
            dy,
            kind: BlipKind::Creature,
            colour: 0,
            shape: 0,
            name: name.into(),
        }
    }

    #[test]
    fn a_plain_name_matches_anywhere_and_a_wildcard_the_whole_name() {
        assert!(matches("drake", "Dragon's Isle Drake"));
        assert!(matches("DRAKE", "drake"));
        assert!(matches("Drake*", "Drake Hatchling"));
        assert!(!matches("Drake*", "Dragon's Isle Drake"));
        assert!(matches("Gold ?olem", "Gold Golem"));
        assert!(!matches("Golem", "Drudge"));
    }

    #[test]
    fn finds_come_nearest_first_and_a_strict_world_keeps_them_to_the_radar() {
        use pyreal_plugin_api::WorldPolicy;
        let sense = Sense {
            names: vec![("olthoi".into(), true), ("golem".into(), false)],
            ..Sense::default()
        };
        let mut state = GameState {
            radar_range: 75.0,
            targets: vec![
                thing(1, "Olthoi Soldier", 0.0, 210.0),
                thing(2, "Olthoi Soldier", 30.0, 40.0),
                thing(3, "Gold Golem", 5.0, 5.0),
            ],
            ..GameState::default()
        };
        let found = sense.found(&state);
        assert_eq!(found.iter().map(|f| f.id.0).collect::<Vec<_>>(), [2, 1]);
        assert_eq!(found[0].distance, 50.0);
        let mut policy = WorldPolicy::published(std::collections::BTreeMap::new());
        policy.read_parity = true;
        state.world_policy = std::sync::Arc::new(policy);
        assert_eq!(sense.found(&state).len(), 1);
    }

    #[test]
    fn a_find_beyond_250_metres_leaves_the_list_and_is_told_again_when_it_comes_back() {
        let mut sense = Sense {
            names: vec![("olthoi".into(), true)],
            ..Sense::default()
        };
        let mut state = GameState {
            in_world: true,
            targets: vec![thing(1, "Olthoi Soldier", 0.0, 249.0)],
            ..GameState::default()
        };
        // Across the ground at 249 m, a slant to the side included: found and told.
        assert_eq!(sense.found(&state).len(), 1);
        assert_eq!(sense.follow(&state, 10.0).len(), 1);
        state.targets = vec![thing(1, "Olthoi Soldier", 150.0, -199.0)];
        assert!(sense.found(&state)[0].distance < REACH);
        assert!(sense.follow(&state, 11.0).is_empty(), "told once");
        // At 251 m it leaves the list, and nothing is told.
        state.targets = vec![thing(1, "Olthoi Soldier", 0.0, 251.0)];
        assert!(sense.found(&state).is_empty());
        assert!(sense.follow(&state, 12.0).is_empty());
        // Back at 249 m, well within two minutes: listed and told again.
        state.targets = vec![thing(1, "Olthoi Soldier", 0.0, 249.0)];
        assert_eq!(sense.found(&state).len(), 1);
        assert_eq!(
            sense.follow(&state, 13.0),
            ["You sense the presence of Olthoi Soldier to the north."]
        );
    }

    #[test]
    fn a_find_is_told_once_in_two_minutes_and_not_just_after_a_portal() {
        let mut sense = Sense {
            names: vec![("olthoi".into(), true)],
            ..Sense::default()
        };
        let mut state = GameState {
            in_world: true,
            teleporting: true,
            targets: vec![thing(1, "Olthoi Soldier", 0.0, 48.0)],
            ..GameState::default()
        };
        // Through a portal: seen, not told.
        assert!(sense.follow(&state, 0.0).is_empty());
        state.teleporting = false;
        state.targets.push(thing(2, "Olthoi Noble", 48.0, 0.0));
        assert!(sense.follow(&state, 1.0).is_empty());
        state.targets.push(thing(3, "Olthoi Grub", -10.0, 0.0));
        assert_eq!(
            sense.follow(&state, 10.0),
            ["You sense the presence of Olthoi Grub to the west."]
        );
        assert!(sense.follow(&state, 20.0).is_empty());
        // Two minutes on, all three are new again.
        assert_eq!(sense.follow(&state, 200.0).len(), 3);
        // Past three at once, the rest are counted.
        state
            .targets
            .push(thing(4, "Olthoi Eviscerator", 60.0, 0.0));
        let told = sense.follow(&state, 400.0);
        assert_eq!(told.len(), 4);
        assert_eq!(told[3], "You sense the presence of 1 more.");
    }

    #[test]
    fn a_find_is_told_by_the_compass_whichever_way_the_player_faces() {
        let mut sense = Sense {
            names: vec![("olthoi".into(), true)],
            ..Sense::default()
        };
        // Ahead of a player facing east.
        let mut state = GameState {
            in_world: true,
            heading: 90.0,
            targets: vec![thing(1, "Olthoi Soldier", 0.0, 40.0)],
            ..GameState::default()
        };
        assert_eq!(
            sense.follow(&state, 0.0),
            ["You sense the presence of Olthoi Soldier to the east."]
        );
        // To the right of a player facing north.
        state.heading = 0.0;
        state.targets = vec![thing(2, "Olthoi Noble", 40.0, 0.0)];
        assert_eq!(
            sense.follow(&state, 1.0),
            ["You sense the presence of Olthoi Noble to the east."]
        );
        // Behind a player facing west.
        state.heading = 270.0;
        state.targets = vec![thing(3, "Olthoi Grub", 0.0, -40.0)];
        assert_eq!(
            sense.follow(&state, 2.0),
            ["You sense the presence of Olthoi Grub to the east."]
        );
    }

    #[test]
    fn the_names_read_back_as_they_were_kept() {
        let kept = Kept {
            names: vec![("Olthoi".to_owned(), true), ("Drake*".to_owned(), false)],
            chat: false,
            in_world: false,
        };
        assert_eq!(parse(&to_text(&kept)), kept);
        // A file kept before the world marks has them on.
        let old = parse("chat=false\non\tOlthoi\n");
        assert!(old.in_world && !old.chat);
        let mut sense = Sense::default();
        assert!(sense.add(" Olthoi "));
        assert!(!sense.add("olthoi"));
        assert!(!sense.add("   "));
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pyreal-sense-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        dir
    }

    #[test]
    fn a_typed_name_is_added_with_its_spaces_and_kept() {
        let dir = folder("added");
        let mut sense = Sense::default();
        sense.load(Some(&dir));
        assert_eq!(
            sense.add_typed(" Olthoi Queen "),
            "Added Olthoi Queen to your Sense list."
        );
        assert_eq!(
            sense.add_typed("olthoi queen"),
            "Olthoi Queen is already on your Sense list."
        );
        assert_eq!(sense.names, [("Olthoi Queen".to_owned(), true)]);
        let mut again = Sense::default();
        again.load(Some(&dir));
        assert_eq!(again.names, sense.names);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_typed_name_switched_off_on_the_list_is_switched_on_again() {
        let dir = folder("off");
        let mut sense = Sense::default();
        sense.load(Some(&dir));
        sense.add("Drudge");
        sense.names[0].1 = false;
        assert_eq!(
            sense.add_typed("drudge"),
            "Drudge was on your Sense list but switched off. It is switched on again."
        );
        let mut again = Sense::default();
        again.load(Some(&dir));
        assert_eq!(again.names, [("Drudge".to_owned(), true)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_typed_name_too_long_or_past_a_full_list_is_refused() {
        let mut sense = Sense::default();
        let longest = "x".repeat(LONGEST_NAME);
        assert_eq!(
            sense.add_typed(&format!("{longest}x")),
            "That name is too long for Sense. A name can have up to 64 characters."
        );
        assert!(sense.names.is_empty());
        assert!(sense.add_typed(&longest).starts_with("Added "));
        for i in 1..MOST_NAMES {
            assert!(sense.add(&format!("name {i}")));
        }
        assert_eq!(
            sense.add_typed("Olthoi"),
            "Your Sense list is full. It holds 250 names. Remove one in the Journal's Sense tab \
             first."
        );
        assert_eq!(sense.names.len(), MOST_NAMES);
        // One already there is still found on a full list.
        assert_eq!(
            sense.add_typed("Name 1"),
            "name 1 is already on your Sense list."
        );
    }
}
