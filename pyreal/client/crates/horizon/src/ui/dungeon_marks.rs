//! What stands in a dungeon, marked on the Map's Dungeon tab: where one arrives, the ways out and
//! on, doors, what opens them, chests, traps, harmful floors, pools, people, notable creatures
//! with what they carry, and where the others are.
//! The marks come from the era's list, built in ([`file_of`]) and written by
//! `tools/dungeon-lists/build.py`; a dungeon the list lacks is drawn without marks.

use pyreal_primitives::num::math::{cosf, hypotf, sinf};

use crate::art::Family;
use crate::draw::{Argb, Rect, WHITE};
use crate::ui::awareness as aw;
use crate::ui::dungeon::Doorway;
use crate::ui::dungeon_view::{Scene, Tip, View, ZOOM};
use crate::ui::paint::{Painter, TextStyle};
use pyreal_ui_kit::vector::{rasterise, Canvas};

/// What a mark is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// The dungeon itself: its name, and as the note where its entrance is.
    Name,
    /// What getting in asks for, as the name.
    Need,
    Arrive,
    Exit,
    /// A way to another part of the dungeon.
    Way,
    Boss,
    Item,
    Person,
    Lock,
    Lever,
    Plate,
    Chest,
    Trap,
    /// A floor or air that harms.
    Hazard,
    /// What restores health, stamina or mana.
    Pool,
    Lifestone,
    /// A thing that takes or gives something, or that a tool works on.
    Use,
    Door,
    Spawn,
}

impl Kind {
    fn read(word: &str) -> Option<Self> {
        Some(match word {
            "need" => Self::Need,
            "arrive" => Self::Arrive,
            "exit" => Self::Exit,
            "way" => Self::Way,
            "boss" => Self::Boss,
            "item" => Self::Item,
            "person" => Self::Person,
            "lock" => Self::Lock,
            "lever" => Self::Lever,
            "plate" => Self::Plate,
            "chest" => Self::Chest,
            "trap" => Self::Trap,
            "hazard" => Self::Hazard,
            "pool" => Self::Pool,
            "lifestone" => Self::Lifestone,
            "use" => Self::Use,
            "door" => Self::Door,
            "spawn" => Self::Spawn,
            _ => return None,
        })
    }

    /// The word a list has for it.
    const fn word(self) -> Option<&'static str> {
        Some(match self {
            Self::Name => return None,
            Self::Need => "need",
            Self::Arrive => "arrive",
            Self::Exit => "exit",
            Self::Way => "way",
            Self::Boss => "boss",
            Self::Item => "item",
            Self::Person => "person",
            Self::Lock => "lock",
            Self::Lever => "lever",
            Self::Plate => "plate",
            Self::Chest => "chest",
            Self::Trap => "trap",
            Self::Hazard => "hazard",
            Self::Pool => "pool",
            Self::Lifestone => "lifestone",
            Self::Use => "use",
            Self::Door => "door",
            Self::Spawn => "spawn",
        })
    }

    /// The colour of its disc.
    const fn color(self) -> Argb {
        match self {
            Self::Arrive => 0xFF7F_B2B8,
            Self::Exit | Self::Way => 0xFFB4_9AD6,
            Self::Boss => 0xFFC8_5038,
            Self::Item => 0xFFF1_E3BC,
            Self::Person | Self::Lock => 0xFFE3_B64F,
            Self::Lever | Self::Plate => 0xFF8F_B573,
            Self::Trap | Self::Hazard => 0xFFD9_7A3A,
            Self::Pool | Self::Lifestone => 0xFF6F_A3D8,
            Self::Use => 0xFFD8_A6B8,
            _ => 0xFFC9_9355,
        }
    }

    /// What the legend calls it.
    const fn meaning(self) -> &'static str {
        match self {
            Self::Name | Self::Need => "",
            Self::Arrive => "Where You Arrive",
            Self::Exit => "Portal",
            Self::Way => "Way to Another Part",
            Self::Boss => "Notable Creature",
            Self::Item => "Item",
            Self::Person => "Person",
            Self::Lock => "Locked Door",
            Self::Lever => "Lever",
            Self::Plate => "Pressure Plate",
            Self::Chest => "Chest",
            Self::Trap => "Trap",
            Self::Hazard => "Harmful Floor",
            Self::Pool => "Restoring Pool",
            Self::Lifestone => "Lifestone",
            Self::Use => "Usable Object",
            Self::Door => "Door",
            Self::Spawn => "Creature Spawn",
        }
    }

    /// Whether its name is written beside it, zoomed in close and where there is room.
    const fn labelled(self) -> bool {
        matches!(
            self,
            Self::Arrive
                | Self::Exit
                | Self::Way
                | Self::Boss
                | Self::Item
                | Self::Person
                | Self::Lock
                | Self::Use
        )
    }
}

/// Something that stands in a dungeon.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub block: u16,
    pub kind: Kind,
    pub cell: u16,
    /// Landblock metres, and its height.
    pub at: (f32, f32),
    pub z: f32,
    /// Degrees clockwise it is turned.
    pub turn: f32,
    pub name: String,
    pub note: String,
    /// Where it leads or what it opens: the spot and its cell.
    pub to: Option<((f32, f32), u16)>,
}

/// The lists built in.
pub const FILES: [&str; 2] = ["dungeons-infiltration.tsv", "dungeons-eor.tsv"];

/// The list built in for `era`, where there is one.
#[must_use]
pub const fn file_of(era: pyreal_primitives::EraId) -> Option<&'static str> {
    match era {
        pyreal_primitives::EraId::Launch => None,
        pyreal_primitives::EraId::Infiltration => Some(FILES[0]),
        pyreal_primitives::EraId::Eor => Some(FILES[1]),
    }
}

/// The text of the list built in for `era`, where there is one.
pub fn text_of(art: &crate::art::Art, era: pyreal_primitives::EraId) -> Option<&str> {
    file_of(era)
        .and_then(|f| art.file(f))
        .and_then(|b| std::str::from_utf8(b).ok())
}

/// The servers that fill the original game's dungeons their own way, by id, the note their maps
/// carry, and the Dungeon Atlas's, which marks the original dungeons there too. The lists built in
/// are wrong there.
const OWN_WAY: [(&str, &str, &str); 1] = [(
    pyreal_client_runtime::known_servers::DREAMWEAVE,
    "DreamWeave fills dungeons its own way, so the map marks the portals, people and chests you have come across.",
    "These are the original dungeon's marks. DreamWeave may have changed what is there.",
)];

/// Why the lists built in don't hold on the server `id`; `None` where they do.
#[must_use]
pub fn own_way(id: Option<&str>) -> Option<&'static str> {
    OWN_WAY.iter().find(|s| id == Some(s.0)).map(|s| s.1)
}

/// [`own_way`] of the Dungeon Atlas, which shows the lists' marks all the same.
#[must_use]
pub fn original_way(id: Option<&str>) -> Option<&'static str> {
    OWN_WAY.iter().find(|s| id == Some(s.0)).map(|s| s.2)
}

/// Whether the lists built in say what is in the dungeons `state`'s world has.
#[must_use]
pub fn listed(state: &crate::ui::game::GameState) -> bool {
    file_of(state.era_id).is_some() && own_way(state.server_id.as_deref()).is_none()
}

/// `places`, which are landblock `block`'s, as [`read`] takes them.
#[must_use]
pub fn to_text(block: u16, places: &[Place]) -> String {
    use std::fmt::Write as _;
    let mut text = format!("#{block:04X}\n");
    for m in places {
        let Some(word) = m.kind.word() else { continue };
        let _ = writeln!(
            text,
            "{word}\t{}\t{}\t{:X} {:.1} {:.1} {:.1} {:.0}",
            m.name, m.note, m.cell, m.at.0, m.at.1, m.z, m.turn
        );
    }
    text
}

/// What the list `text` has of the dungeon in landblock `block`: under its line `#XXYY`, with its
/// name and its entrance's place, a line for each kind, name and note by tabs, then every spot
/// one stands at. What can't be read is left out.
#[must_use]
pub fn read(text: &str, block: u16) -> Vec<Place> {
    let head = format!("#{block:04X}");
    let mut lines = text
        .lines()
        .skip_while(|l| l.split('\t').next() != Some(&head));
    let mut places = Vec::new();
    let mut title = lines.next().unwrap_or("").split('\t').skip(1);
    if let Some(name) = title.next() {
        places.push(Place {
            block,
            kind: Kind::Name,
            cell: 0,
            at: (0.0, 0.0),
            z: 0.0,
            turn: 0.0,
            name: name.to_owned(),
            note: title.next().unwrap_or("").to_owned(),
            to: None,
        });
    }
    for line in lines.take_while(|l| !l.starts_with('#')) {
        let mut fields = line.split('\t');
        let (Some(kind), Some(name), Some(note)) = (
            fields.next().and_then(Kind::read),
            fields.next(),
            fields.next(),
        ) else {
            continue;
        };
        places.extend(fields.filter_map(|spot| {
            let (from, to) = spot
                .split_once('>')
                .map_or((spot, None), |(a, b)| (a, Some(b)));
            let mut from = from.split(' ');
            let cell = u16::from_str_radix(from.next()?, 16).ok()?;
            let mut number = || from.next().and_then(|n| n.parse::<f32>().ok());
            let (x, y, z) = (number()?, number()?, number()?);
            Some(Place {
                block,
                kind,
                cell,
                at: (x, y),
                z,
                turn: number().unwrap_or(0.0),
                name: name.to_owned(),
                note: note.to_owned(),
                to: to.and_then(|to| {
                    let mut to = to.split(' ');
                    let cell = u16::from_str_radix(to.next()?, 16).ok()?;
                    let mut number = || to.next().and_then(|n| n.parse::<f32>().ok());
                    Some(((number()?, number()?), cell))
                }),
            })
        }));
    }
    places
}

/// The ways `places` has between parts of landblock `block`.
#[must_use]
pub fn ways(places: &[Place], block: u16) -> Vec<Doorway> {
    places
        .iter()
        .filter(|m| m.block == block && m.kind == Kind::Way)
        .filter_map(|m| {
            let (out, to) = m.to?;
            Some(Doorway {
                from: m.cell,
                to,
                at: m.at,
                out,
                wide: 0.0,
                one_way: true,
            })
        })
        .collect()
}

const INK: Argb = 0xFF2C_2018;
/// A door's leaf.
const LEAF: Argb = 0xFF9A_5A34;
/// A mark's radius, in layout units.
const RADIUS: f32 = 8.0;
/// Creatures of a name this near each other are written as one group, in metres.
const GROUP: f32 = 16.0;

/// What a label is written over: every box taken so far.
#[derive(Default)]
struct Taken(Vec<Rect>);

impl Taken {
    fn free(&self, r: &Rect, area: &Rect) -> bool {
        r.x >= area.x
            && r.y >= area.y
            && r.right() <= area.right()
            && r.bottom() <= area.bottom()
            && self.0.iter().all(|t| {
                r.right() <= t.x || t.right() <= r.x || r.bottom() <= t.y || t.bottom() <= r.y
            })
    }
}

/// Behind the dungeon's name and what stands under it.
const BACKING: Argb = 0xA01A_1512;

/// The narrowest map the dungeon's name fits on beside the map's buttons.
const TITLED: f32 = 360.0;
/// Names are written on a map at least so close, in layout units a metre: a room fills most of it.
const NAMED: f32 = 16.0;
/// Whether marks are named at `scale` layout units a metre on a map that zooms in to `most`: a
/// large dungeon's nearest view has its names from half as close.
fn close(scale: f32, most: f32) -> bool {
    scale >= NAMED.min(most * 0.98).max(NAMED / 2.0)
}

/// A thing the game has sent this near a mark of its name is the same one, in metres.
const SAME: f32 = 4.0;
/// The most other marks a mark's tooltip names.
const ALSO: usize = 4;

/// The marks of `places` on the level `scene` shows, and the dungeon's name at the top left; under
/// the fog, what is explored alone. Zoomed in close their names are written where they fit, and
/// those of `live`, what the game has sent. The tooltip of the one under the pointer, with the way
/// there drawn from `you`, the player's cell and spot.
pub fn draw(
    p: &mut Painter<'_>,
    scene: &Scene<'_>,
    places: &[Place],
    live: &[Live],
    you: Option<(u16, (f32, f32))>,
) -> Option<Tip> {
    let k = scene.k;
    let here: Vec<&Place> = places
        .iter()
        .filter(|m| m.block == scene.floors.block && !matches!(m.kind, Kind::Name | Kind::Need))
        .filter(|m| scene.floors.has(m.cell) && scene.floors.level_of(m.cell, m.z) == scene.level)
        .filter(|m| scene.explored(m.cell))
        .collect();
    let mut taken = Taken::default();
    if let Some(name) = places
        .iter()
        .find(|m| m.block == scene.floors.block && m.kind == Kind::Name)
        .filter(|_| scene.area.w >= TITLED * k)
    {
        let need = places
            .iter()
            .find(|m| m.block == scene.floors.block && m.kind == Kind::Need)
            .map(|m| m.name.as_str());
        taken.0.push(title(p, scene, name, need));
    }
    for m in &here {
        if matches!(m.kind, Kind::Door | Kind::Lock) {
            leaf(p, scene, m);
        }
    }
    for m in &here {
        if let Some((to, cell)) = m.to {
            if scene.floors.has(cell)
                && scene.explored(cell)
                && scene.floors.level_of(cell, m.z) == scene.level
            {
                lead(p, scene.view.on(m.at), scene.view.on(to), k, m.kind.color());
            }
        }
    }
    let spawns: Vec<&Place> = here
        .iter()
        .copied()
        .filter(|m| m.kind == Kind::Spawn)
        .collect();
    for m in &spawns {
        spawn(p, scene.view.on(m.at), k);
    }
    let mut discs: Vec<&Place> = here
        .iter()
        .copied()
        .filter(|m| !matches!(m.kind, Kind::Door | Kind::Spawn))
        .collect();
    discs.sort_by_key(|m| std::cmp::Reverse(rank(m.kind)));
    for m in &discs {
        let at = scene.view.on(m.at);
        icon(p, m.kind, at, k);
        let r = RADIUS * k;
        taken
            .0
            .push(Rect::new(at.0 - r, at.1 - r, 2.0 * r, 2.0 * r));
    }
    discs.reverse();
    let most = View::of(scene.floors, scene.area, scene.view.centre, ZOOM.1, 0.0).scale;
    if close(scene.view.scale / k, most / k) {
        for m in discs.iter().filter(|m| m.kind.labelled()) {
            label(p, scene, m, &mut taken);
        }
        let style = TextStyle::new(Family::Body, 12.0, 0xFFE8_D0FF).edge(0xF01E_1712);
        for (spot, name) in live {
            if !discs.iter().any(|m| same(m, *spot, name)) {
                write(p, scene, *spot, &[(style, name.clone())], &mut taken);
            }
        }
        groups(p, scene, &spawns, &mut taken);
    }
    let mut near: Vec<(f32, &Place)> = here
        .iter()
        .filter_map(|m| Some((scene.reach(scene.view.on(m.at))?, *m)))
        .filter(|(d, _)| *d <= RADIUS * k)
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let first = near.first()?.1;
    if let Some(you) = you {
        way(p, scene, you, first);
    }
    let mut lines = vec![first.note.clone()];
    lines.retain(|l| !l.is_empty());
    let mut others: Vec<String> = Vec::new();
    for (_, m) in near.iter().skip(1) {
        // Spawns under a spawn are its like.
        let name = if first.kind == Kind::Spawn && m.kind == Kind::Spawn {
            m.name.clone()
        } else {
            called(m)
        };
        if m.name != first.name && !others.contains(&name) {
            others.push(name);
        }
    }
    if !others.is_empty() {
        let more = others.len().saturating_sub(ALSO);
        others.truncate(ALSO);
        let rest = if more > 0 {
            format!(" and {more} more")
        } else {
            String::new()
        };
        lines.push(format!("Also here: {}{rest}.", others.join(", ")));
    }
    Some((called(first), lines))
}

/// What a mark says of itself: its name, a creature's as where it spawns.
fn called(m: &Place) -> String {
    if m.kind == Kind::Spawn {
        format!("Spawn: {}", m.name)
    } else {
        m.name.clone()
    }
}

/// Something the game has sent whose name a map writes: where it stands in landblock metres.
pub type Live = ((f32, f32), String);

/// Whether what stands at `spot` under `name` is what `m` marks.
fn same(m: &Place, spot: (f32, f32), name: &str) -> bool {
    m.name == name && hypotf(m.at.0 - spot.0, m.at.1 - spot.1) <= SAME
}

/// The signs of the legend: a mark, a stair's shading, something the game has sent, or the player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sign {
    Mark(Kind),
    Stair,
    Live(aw::Mark),
    You,
}

/// What the maps' symbols mean, in a box under the maps' keys, `corner` its top right: those of
/// `places` that are explored and the stairs of `scene`'s dungeon, then what `radar` shows of what
/// the game sends, and `note` under them. The box.
pub fn legend(
    p: &mut Painter<'_>,
    scene: &Scene<'_>,
    places: &[Place],
    radar: aw::Settings,
    corner: (f32, f32),
    note: Option<&str>,
) -> Rect {
    const ORDER: [Kind; 17] = [
        Kind::Arrive,
        Kind::Exit,
        Kind::Way,
        Kind::Boss,
        Kind::Spawn,
        Kind::Person,
        Kind::Item,
        Kind::Chest,
        Kind::Door,
        Kind::Lock,
        Kind::Lever,
        Kind::Plate,
        Kind::Trap,
        Kind::Hazard,
        Kind::Pool,
        Kind::Lifestone,
        Kind::Use,
    ];
    let k = scene.k;
    let has = |kind: Kind| {
        places.iter().any(|m| {
            m.kind == kind
                && m.block == scene.floors.block
                && scene.floors.has(m.cell)
                && scene.explored(m.cell)
        })
    };
    let mut marks: Vec<(Sign, &str)> = ORDER
        .into_iter()
        .filter(|kind| has(*kind))
        .map(|kind| (Sign::Mark(kind), kind.meaning()))
        .collect();
    if !scene.floors.stairs.is_empty() {
        marks.push((Sign::Stair, "Stairs"));
    }
    let mut near = vec![(Sign::You, "You")];
    near.extend(
        aw::SHOWN
            .into_iter()
            .filter(|(mark, ..)| radar.shows_marker(*mark, None))
            .map(|(mark, name, _)| (Sign::Live(mark), name)),
    );
    let head = TextStyle::new(Family::Heading, 14.0, 0xFFF3_EAD6);
    let text = TextStyle::new(Family::Body, 12.0, 0xFFE9_DCC0);
    let columns = [("On the Map", marks), ("Near You", near)];
    let (row, pad, sign_w, gap) = (19.0 * k, 10.0 * k, 24.0 * k, 16.0 * k);
    let widths: Vec<f32> = columns
        .iter()
        .map(|(title, rows)| {
            rows.iter()
                .map(|(_, name)| sign_w + p.measure(&text, name))
                .fold(p.measure(&head, title), f32::max)
        })
        .collect();
    let shown = columns.iter().filter(|c| !c.1.is_empty()).count();
    #[allow(clippy::cast_precision_loss)] // LINT-OK: two columns of a dozen rows.
    let (between, tall) = (
        gap * shown.saturating_sub(1) as f32,
        columns.iter().map(|c| c.1.len()).max().unwrap_or(0) as f32,
    );
    let across: f32 = columns
        .iter()
        .zip(&widths)
        .filter(|(c, _)| !c.1.is_empty())
        .map(|(_, w)| *w)
        .sum::<f32>()
        + between;
    let notes = note.map_or_else(Vec::new, |n| wrapped(p, &text, n, across));
    #[allow(clippy::cast_precision_loss)] // LINT-OK: a few lines.
    let under = notes.len() as f32 * p.line_height(&text);
    let head_h = p.line_height(&head) + 4.0 * k;
    let (w, h) = (
        across + 2.0 * pad,
        head_h + tall * row + 2.0 * pad + under + if under > 0.0 { 4.0 * k } else { 0.0 },
    );
    let r = Rect::new(
        (corner.0 - w).max(scene.area.x).round(),
        corner.1.round(),
        w.round(),
        h.round(),
    );
    p.fill(r.inset(-k.max(1.0)), 0xFF6B_5A3C);
    p.fill(r, 0xF21C_1713);
    let mut x = r.x + pad;
    for ((title, rows), w) in columns.iter().zip(widths) {
        if rows.is_empty() {
            continue;
        }
        p.text(&head, x, r.y + pad, title);
        let mut y = r.y + pad + head_h;
        for (sign, name) in rows {
            let at = (x + 9.0 * k, y + row / 2.0);
            draw_sign(p, *sign, at, k);
            let ty = y + (row - p.line_height(&text)) / 2.0;
            p.text(&text, x + sign_w, ty.round(), name);
            y += row;
        }
        x += w + gap;
    }
    let mut y = r.bottom() - pad - under;
    for line in &notes {
        p.text(&text, r.x + pad, y.round(), line);
        y += p.line_height(&text);
    }
    r
}

/// The legend's `sign` about `at`.
fn draw_sign(p: &mut Painter<'_>, sign: Sign, at: (f32, f32), k: f32) {
    match sign {
        Sign::Mark(Kind::Spawn) => spawn(p, at, k),
        Sign::Mark(Kind::Door) => {
            aw::stroke(
                p,
                (at.0 - 7.0 * k, at.1),
                (at.0 + 7.0 * k, at.1),
                4.0 * k,
                INK,
            );
            aw::stroke(
                p,
                (at.0 - 7.0 * k, at.1),
                (at.0 + 7.0 * k, at.1),
                2.2 * k,
                LEAF,
            );
        }
        Sign::Mark(kind) => icon(p, kind, at, k * 0.85),
        Sign::Stair => {
            const STEPS: u8 = 6;
            let wide = 16.0 * k / f32::from(STEPS);
            for i in 0..STEPS {
                let light = 0.62 + 0.62 * f32::from(i) / f32::from(STEPS - 1);
                let part = |v: f32| {
                    u32::try_from(pyreal_primitives::num::to_i32((v * light).min(255.0)))
                        .unwrap_or(0)
                };
                let color = 0xFF00_0000 | part(182.0) << 16 | part(150.0) << 8 | part(98.0);
                let x = at.0 - 8.0 * k + f32::from(i) * wide;
                p.fill(Rect::new(x, at.1 - 5.0 * k, wide + 0.5, 10.0 * k), color);
            }
        }
        Sign::Live(mark) => aw::draw_mark(p, mark, at, k, aw::mark_colour(mark, 0)),
        Sign::You => crate::ui::dungeon_view::arrow(p, at, k * 0.8, 0.0),
    }
}

/// A creature's dot.
fn spawn(p: &mut Painter<'_>, at: (f32, f32), k: f32) {
    aw::disc(p, at, 2.6 * k, 0xB02C_2018);
    aw::disc(p, at, 1.8 * k, 0xE0A2_3B28);
}

/// The way from `you` to `m`, dashed, where it is on the level shown.
fn way(p: &mut Painter<'_>, scene: &Scene<'_>, you: (u16, (f32, f32)), m: &Place) {
    const COLOR: Argb = 0xFFF6_EBC8;
    let k = scene.k;
    let steps = scene.floors.way(you, m.cell, scene.seen);
    if steps.is_empty() && you.0 != m.cell {
        return;
    }
    let on = |cell: u16| scene.floors.level_of(cell, f32::MAX) == scene.level;
    let mut from = you.1;
    let mut legs = Vec::new();
    for d in &steps {
        legs.push((from, d.at, on(d.from)));
        from = d.out;
    }
    legs.push((from, m.at, on(m.cell)));
    let mut past = 0.0;
    for (a, b, _) in legs.into_iter().filter(|l| l.2) {
        let (a, b) = (scene.view.on(a), scene.view.on(b));
        past = dashes(p, a, b, past, k, COLOR);
    }
}

/// Dashes from `a` to `b`, `past` pixels into the run of them; how far into it they end.
fn dashes(
    p: &mut Painter<'_>,
    a: (f32, f32),
    b: (f32, f32),
    past: f32,
    k: f32,
    color: Argb,
) -> f32 {
    let (dash, every) = (6.0 * k, 10.0 * k);
    let len = hypotf(b.0 - a.0, b.1 - a.1);
    let along = |d: f32| {
        let t = d / len.max(1e-3);
        (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
    };
    let mut d = -past;
    while d < len {
        let (from, to) = (d.max(0.0), (d + dash).min(len));
        if to > from {
            aw::stroke(p, along(from), along(to), 4.0 * k, 0xA02C_2018);
            aw::stroke(p, along(from), along(to), 2.0 * k, color);
        }
        d += every;
    }
    len - (d - every)
}

/// Which marks are over the others and are named first, lowest first.
const fn rank(kind: Kind) -> u8 {
    match kind {
        Kind::Arrive => 0,
        Kind::Way => 1,
        Kind::Boss => 2,
        Kind::Exit => 3,
        Kind::Item => 4,
        Kind::Use => 5,
        Kind::Person => 6,
        Kind::Lock => 7,
        _ => 8,
    }
}

/// The dungeon's name, where its entrance is and what getting in asks for, at the map's top left;
/// the box they fill.
fn title(p: &mut Painter<'_>, scene: &Scene<'_>, m: &Place, need: Option<&str>) -> Rect {
    let k = scene.k;
    let (x, y) = (scene.area.x + 14.0 * k, scene.area.y + 10.0 * k);
    let big = TextStyle::new(Family::Heading, 22.0, 0xFFF3_EAD6).edge(0xE01A_1512);
    let small = TextStyle::new(Family::Body, 13.0, 0xFFCF_C0A0).edge(0xE01A_1512);
    let mut lines = Vec::new();
    if !m.note.is_empty() {
        lines.push(format!("Entrance at {}", m.note));
    }
    lines.extend(wrapped(p, &small, need.unwrap_or(""), TITLED * 0.6 * k));
    let (top, step) = (p.line_height(&big), p.line_height(&small));
    let w = lines
        .iter()
        .map(|l| p.measure(&small, l))
        .fold(p.measure(&big, &m.name), f32::max);
    let h = lines.iter().fold(top, |h, _| h + step);
    // Floors lie under it close up.
    let pad = 5.0 * k;
    p.fill(
        Rect::new(x - pad, y - pad, w + 2.0 * pad, h + 2.0 * pad),
        BACKING,
    );
    p.text(&big, x, y, &m.name);
    let mut at = y + top;
    for line in &lines {
        p.text(&small, x, at, line);
        at += step;
    }
    Rect::new(x - pad, y - pad, w + 2.0 * pad, h + 2.0 * pad)
}

/// A door's leaf across its doorway.
fn leaf(p: &mut Painter<'_>, scene: &Scene<'_>, m: &Place) {
    let a = m.turn.to_radians();
    let (e, n) = (cosf(a) * 1.3, -sinf(a) * 1.3);
    let from = scene.view.on((m.at.0 - e, m.at.1 - n));
    let to = scene.view.on((m.at.0 + e, m.at.1 + n));
    let k = scene.k;
    aw::stroke(p, from, to, 4.0 * k, INK);
    let color = if m.kind == Kind::Lock {
        Kind::Lock.color()
    } else {
        LEAF
    };
    aw::stroke(p, from, to, 2.2 * k, color);
}

/// A dashed line from a mark to where it leads, with a ring there.
fn lead(p: &mut Painter<'_>, from: (f32, f32), to: (f32, f32), k: f32, color: Argb) {
    let len = hypotf(to.0 - from.0, to.1 - from.1);
    let ring = 5.0 * k;
    let along = |d: f32| {
        let t = d / len.max(1e-3);
        (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t)
    };
    let mut d = RADIUS * k;
    while d < len - ring {
        let end = (d + 5.0 * k).min(len - ring);
        aw::stroke(p, along(d), along(end), 3.2 * k, 0x902C_2018);
        aw::stroke(p, along(d), along(end), 1.6 * k, color);
        d += 9.0 * k;
    }
    aw::ring(p, to, ring, 1.6 * k, color, false);
}

/// The mark of `kind` at `at`: a disc of its colour with its sign.
fn icon(p: &mut Painter<'_>, kind: Kind, at: (f32, f32), k: f32) {
    let side = (2.0 * (RADIUS + 1.5) * k).ceil().max(8.0);
    let px = u32::try_from(pyreal_primitives::num::to_i32(side)).unwrap_or(8);
    let key = format!("dungeon.mark.{kind:?}.{px}");
    let Some(sprite) = p.art.cached(&key, || {
        let mut c = Canvas::new();
        sign(&mut c, kind, side / 2.0, side / 2.0 / (RADIUS + 1.5));
        Some(rasterise(&c.ops, (0.0, 0.0), px, px))
    }) else {
        return;
    };
    let corner = ((at.0 - side / 2.0).round(), (at.1 - side / 2.0).round());
    p.sprite(&sprite, Rect::new(corner.0, corner.1, side, side), WHITE);
}

/// The disc and sign of `kind` about `(m, m)`, `k` pixels a layout unit.
fn sign(c: &mut Canvas, kind: Kind, m: f32, k: f32) {
    let at = |x: f32, y: f32| (m + x * k, m + y * k);
    c.add_circle_filled((m, m), (RADIUS + 0.8) * k, INK, 40);
    c.add_circle_filled((m, m), (RADIUS - 0.8) * k, kind.color(), 40);
    let line = |c: &mut Canvas, pts: &[(f32, f32)], w: f32| {
        let pts: Vec<_> = pts.iter().map(|q| at(q.0, q.1)).collect();
        c.add_polyline(&pts, INK, false, w * k);
    };
    match kind {
        Kind::Arrive => {
            line(c, &[(0.0, -4.4), (0.0, 3.0)], 1.8);
            line(c, &[(-3.0, 0.4), (0.0, 3.6), (3.0, 0.4)], 1.8);
        }
        Kind::Way => {
            line(c, &[(-4.2, 0.0), (3.0, 0.0)], 1.8);
            line(c, &[(0.4, -3.0), (3.6, 0.0), (0.4, 3.0)], 1.8);
        }
        Kind::Exit => {
            c.add_rect_filled(at(-2.8, -1.2), at(2.8, 4.0), INK, 0.0);
            c.add_circle_filled(at(0.0, -1.2), 2.8 * k, INK, 24);
        }
        Kind::Boss => {
            c.add_circle_filled(at(0.0, -0.9), 3.7 * k, INK, 24);
            c.add_rect_filled(at(-2.0, 1.4), at(2.0, 4.4), INK, 0.6 * k);
            for x in [-1.5, 1.5] {
                c.add_circle_filled(at(x, -0.7), 1.05 * k, kind.color(), 16);
            }
        }
        Kind::Item => c.add_quad_filled(
            at(0.0, -4.4),
            at(3.6, 0.0),
            at(0.0, 4.4),
            at(-3.6, 0.0),
            INK,
        ),
        Kind::Person => {
            c.add_circle_filled(at(0.0, -2.2), 2.0 * k, INK, 20);
            c.add_rect_filled(at(-3.2, 0.6), at(3.2, 4.2), INK, 1.6 * k);
        }
        Kind::Lock => {
            c.add_rect_filled(at(-3.2, -0.6), at(3.2, 4.0), INK, 0.6 * k);
            c.add_circle(at(0.0, -1.2), 2.6 * k, INK, 24, 1.4 * k);
        }
        Kind::Lever => {
            c.add_rect_filled(at(-3.4, 2.0), at(3.4, 4.0), INK, 0.4 * k);
            line(c, &[(0.0, 2.6), (2.6, -3.0)], 1.8);
            c.add_circle_filled(at(2.6, -3.2), 1.6 * k, INK, 16);
        }
        Kind::Plate => c.add_rect(at(-3.4, -3.4), at(3.8, 3.8), INK, 0.6 * k, 1.8 * k),
        Kind::Trap => {
            line(c, &[(-3.0, -3.0), (3.0, 3.0)], 2.0);
            line(c, &[(-3.0, 3.0), (3.0, -3.0)], 2.0);
        }
        Kind::Hazard => {
            c.add_rect_filled(at(-1.0, -4.4), at(1.0, 1.2), INK, 0.4 * k);
            c.add_circle_filled(at(0.0, 3.4), 1.3 * k, INK, 16);
        }
        Kind::Pool => {
            c.add_triangle_filled(at(0.0, -4.8), at(2.7, 0.4), at(-2.7, 0.4), INK);
            c.add_circle_filled(at(0.0, 1.3), 2.9 * k, INK, 24);
        }
        Kind::Lifestone => {
            let stone = [
                at(0.0, -5.2),
                at(2.3, -1.0),
                at(1.2, 2.6),
                at(-1.2, 2.6),
                at(-2.3, -1.0),
            ];
            c.add_convex_poly_filled(&stone, INK);
            c.add_rect_filled(at(-3.4, 3.4), at(3.4, 4.8), INK, 0.0);
        }
        Kind::Use => {
            c.add_circle(at(0.0, 0.0), 3.4 * k, INK, 24, 1.6 * k);
            c.add_circle_filled(at(0.0, 0.0), 1.3 * k, INK, 16);
        }
        _ => {
            c.add_rect_filled(at(-3.8, -3.0), at(3.8, 3.4), INK, 1.2 * k);
            c.add_line(at(-3.8, -0.2), at(3.8, -0.2), Kind::Chest.color(), 1.0 * k);
        }
    }
}

/// `text` in lines no wider than `most`.
fn wrapped(p: &Painter<'_>, style: &TextStyle, text: &str, most: f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(l) if p.measure(style, &format!("{l} {word}")) <= most => {
                l.push(' ');
                l.push_str(word);
            }
            _ => lines.push(word.to_owned()),
        }
    }
    lines
}

/// The name and note of `m` beside it, on the first side of it with room; the name alone where
/// only that fits. A door that opens elsewhere says its note alone.
fn label(p: &mut Painter<'_>, scene: &Scene<'_>, m: &Place, taken: &mut Taken) {
    let k = scene.k;
    let bold = TextStyle::new(Family::Body, 13.0, 0xFFFF_F8E6).edge(0xF01E_1712);
    let small = TextStyle::new(Family::Body, 11.0, 0xFFE9_DCC0).edge(0xF01E_1712);
    let name = if m.kind == Kind::Lock {
        m.note.trim_end_matches('.')
    } else {
        &m.name
    };
    let note = if m.kind == Kind::Lock { "" } else { &m.note };
    let mut lines = vec![(bold, name.to_owned())];
    lines.extend(
        wrapped(p, &small, note, 170.0 * k)
            .into_iter()
            .map(|l| (small, l)),
    );
    if !write(p, scene, m.at, &lines, taken) && lines.len() > 1 {
        write(p, scene, m.at, &lines[..1], taken);
    }
}

/// `lines` written on the first free side of the mark at `spot`; whether one was.
fn write(
    p: &mut Painter<'_>,
    scene: &Scene<'_>,
    spot: (f32, f32),
    lines: &[(TextStyle, String)],
    taken: &mut Taken,
) -> bool {
    let k = scene.k;
    let at = scene.view.on(spot);
    let widths: Vec<f32> = lines.iter().map(|(s, l)| p.measure(s, l)).collect();
    let w = widths.iter().copied().fold(0.0, f32::max);
    let h: f32 = lines.iter().map(|(s, _)| p.line_height(s)).sum();
    let (gap, first) = (
        (RADIUS + 4.0) * k,
        lines.first().map_or(0.0, |(s, _)| p.line_height(s)),
    );
    // Right, left, below, above, then the corners: how the lines stand, 0 from the left.
    let sides = [
        (at.0 + gap, at.1 - first / 2.0, 0.0),
        (at.0 - gap - w, at.1 - first / 2.0, 1.0),
        (at.0 - w / 2.0, at.1 + gap - 2.0 * k, 0.5),
        (at.0 - w / 2.0, at.1 - gap - h + 2.0 * k, 0.5),
        (at.0 + gap * 0.7, at.1 + gap * 0.6, 0.0),
        (at.0 - gap * 0.7 - w, at.1 + gap * 0.6, 1.0),
        (at.0 + gap * 0.7, at.1 - gap * 0.6 - h, 0.0),
        (at.0 - gap * 0.7 - w, at.1 - gap * 0.6 - h, 1.0),
    ];
    let Some((x, mut y, lean)) = sides
        .into_iter()
        .find(|(x, y, _)| taken.free(&Rect::new(*x, *y, w, h), &scene.area))
    else {
        return false;
    };
    taken.0.push(Rect::new(x, y, w, h));
    for ((style, line), lw) in lines.iter().zip(widths) {
        p.text(style, (x + (w - lw) * lean).round(), y.round(), line);
        y += p.line_height(style);
    }
    true
}

/// Each group of creatures of one name written once by its middle, the largest groups first.
fn groups(p: &mut Painter<'_>, scene: &Scene<'_>, spawns: &[&Place], taken: &mut Taken) {
    let style = TextStyle::new(Family::Body, 11.0, 0xFFF0_B8A4).edge(0xF01E_1712);
    let mut left: Vec<&Place> = spawns.to_vec();
    let mut all: Vec<Vec<&Place>> = Vec::new();
    while let Some(first) = left.pop() {
        let mut group = vec![first];
        let mut next = 0;
        while let Some(of) = group.get(next).copied() {
            let (near, far): (Vec<&Place>, Vec<&Place>) = left.into_iter().partition(|m| {
                m.name == of.name && hypotf(m.at.0 - of.at.0, m.at.1 - of.at.1) <= GROUP
            });
            group.extend(near);
            left = far;
            next += 1;
        }
        all.push(group);
    }
    all.sort_by_key(|g| std::cmp::Reverse(g.len()));
    for g in all {
        #[allow(clippy::cast_precision_loss)] // LINT-OK: hundreds of creatures.
        let n = g.len() as f32;
        let mid = g
            .iter()
            .fold((0.0, 0.0), |(x, y), m| (x + m.at.0 / n, y + m.at.1 / n));
        // By the one nearest the middle, as the middle itself can be rock.
        let by = g.iter().min_by(|a, b| {
            let d = |m: &Place| hypotf(m.at.0 - mid.0, m.at.1 - mid.1);
            d(a).total_cmp(&d(b))
        });
        if let Some(by) = by {
            let words = if g.len() > 1 {
                format!("{} ({})", called(by), g.len())
            } else {
                called(by)
            };
            write(p, scene, by.at, &[(style, words)], taken);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dungeon_is_read_alone_with_where_its_ways_lead_and_a_broken_spot_left_out() {
        let text = "#00CF\nspawn\tCow\t\t100 1 2 3\n\
                    #00D0\tHideout\t25.3S, 56.6E\n\
                    way\tChambers\tOpens.\t110 79.7 -140.3 -6>113 80 -150\n\
                    door\tDoor\t\t111 nope\t112 1 2 3 90\n\
                    #00D1\nspawn\tCow\t\t100 1 2 3\n";
        let all = read(text, 0x00D0);
        assert_eq!(all.len(), 3);
        assert_eq!(
            (all[0].kind, all[0].note.as_str()),
            (Kind::Name, "25.3S, 56.6E")
        );
        assert_eq!(all[1].to, Some(((80.0, -150.0), 0x0113)));
        assert_eq!((all[2].cell, all[2].turn), (0x0112, 90.0));
        let way = ways(&all, 0x00D0);
        assert_eq!((way[0].from, way[0].to), (0x0110, 0x0113));
        assert_eq!(read(text, 0x00D1).len(), 1);
        assert!(read(text, 0x00D2).is_empty());
    }

    /// The hall whose tuskers carry the tusk is marked, and what getting in asks for is no mark.
    #[test]
    fn what_a_dungeon_is_for_is_in_the_list_built_in() {
        let pieces = crate::pieces::Pieces::built_in();
        let text = std::str::from_utf8(pieces.get(FILES[1]).expect("a list")).expect("text");
        let has = |block: u16, kind: Kind, name: &str, note: &str| {
            read(text, block)
                .iter()
                .any(|m| m.kind == kind && m.name.contains(name) && m.note.contains(note))
        };
        assert!(has(
            0x5748,
            Kind::Boss,
            "Female Tusker",
            "Female Tusker Tusk"
        ));
        assert!(has(0x0163, Kind::Item, "Antique Mug", "Give it to Worcer"));
        assert!(has(0x0163, Kind::Chest, "Hope Chest", "Wedding Band"));
        assert!(has(
            0x5749,
            Kind::Need,
            "Only level 5 or higher can enter.",
            ""
        ));
        assert!(has(0x000D, Kind::Hazard, "Acid Damage", ""));
        assert!(has(0x01F5, Kind::Pool, "Fountain", "restore stamina"));
        assert!(has(0x01F5, Kind::Lock, "", "Lockpick difficulty 242."));
        // A lock that has no key is one too.
        assert!(has(0x0032, Kind::Lock, "", "Lockpick difficulty 600."));
        assert_eq!(Kind::Need.meaning(), "");
        assert!(!text.contains("Stopgap") && !text.contains("K'nath Key opens"));
    }

    #[test]
    fn a_creature_s_dot_says_it_is_where_one_spawns() {
        let all = read(
            "#00CF\nspawn\tCow\t\t100 1 2 3\nchest\tChest\t\t100 1 2 3\n",
            0x00CF,
        );
        let says: Vec<String> = all.iter().map(called).collect();
        assert_eq!(says, ["Spawn: Cow", "Chest"]);
        assert_eq!(Kind::Spawn.meaning(), "Creature Spawn");
    }

    #[test]
    fn marks_are_named_only_close_up_in_a_large_dungeon_too() {
        assert!(!close(6.0, 48.0));
        assert!(close(NAMED, 48.0));
        // One whose nearest view is not that close names them there, and there alone.
        assert!(!close(8.5, 10.0));
        assert!(close(10.0, 10.0));
        assert!(!close(5.0, 5.0));
    }

    #[test]
    fn the_lists_built_in_are_left_out_where_a_server_fills_dungeons_its_own_way() {
        let on = |id: Option<&str>| crate::ui::game::GameState {
            server_id: id.map(str::to_owned),
            ..Default::default()
        };
        assert!(listed(&on(None)));
        assert!(listed(&on(Some("coldeve"))));
        let dreamweave = pyreal_client_runtime::known_servers::DREAMWEAVE;
        assert!(!listed(&on(Some(dreamweave))));
        assert!(own_way(Some(dreamweave)).is_some() && own_way(None).is_none());
        assert!(original_way(Some(dreamweave)).is_some() && original_way(None).is_none());
    }

    #[test]
    fn marks_written_out_are_read_back() {
        let text = "#00D0\nexit\tDrift Network\t\t110 79.7 -140.3 -6 0\n\
                    chest\tOld Chest\t\t111 1 2 3 0\n";
        let all = read(text, 0x00D0);
        assert_eq!(all.len(), 2);
        assert_eq!(read(&to_text(0x00D0, &all), 0x00D0), all);
    }

    /// Every line of the lists built in is read whole.
    #[test]
    fn the_lists_built_in_are_read_whole() {
        let pieces = crate::pieces::Pieces::built_in();
        for file in FILES {
            let text = std::str::from_utf8(pieces.get(file).expect(file)).expect("text");
            let mut blocks = std::collections::BTreeSet::new();
            for line in text.lines() {
                let fields: Vec<&str> = line.split('\t').collect();
                if let Some(block) = line.strip_prefix('#') {
                    let block = block.split('\t').next().unwrap_or("");
                    assert!(blocks.insert(u16::from_str_radix(block, 16).expect(line)));
                    continue;
                }
                let block = *blocks.last().expect("a dungeon first");
                let alone = format!("#{block:04X}\n{line}");
                assert_eq!(
                    read(&alone, block).len(),
                    fields.len() - 3,
                    "{file}: {line}"
                );
            }
            assert!(blocks.len() > 1000, "{file}");
        }
    }
}
