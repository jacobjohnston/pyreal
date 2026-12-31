//! What both dungeon maps draw, the Map's Dungeon tab and RynthSuite's Dungeon Map: the floors as
//! [`super::dungeon::picture`] draws them, zoomed, panned and turned as the map is looked at; the
//! stairs; what the game has sent, as the radar's marker settings show it; the player's corpse
//! where the corpse marker has it; the route open in the Navigation window, read only, which the
//! Navigation window's own map draws too ([`route_on`]); the hunt area; and the player's arrow. Each map draws the same controls over it in its own
//! kit, with [`Sight`] and [`Shows`] holding what they set.

use pyreal_primitives::num::math::{cosf, expf, hypotf, logf, sinf};

use crate::art::Family;
use crate::draw::{Argb, Rect, WHITE};
use crate::ui::awareness::{self as aw, Mark};
use crate::ui::corpse::{self as cp, Corpse};
use crate::ui::dungeon::{self, DungeonMap, Floors, Look};
use crate::ui::game::GameState;
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::panels::navigation::{MapSpot, NavEnd, NavKind, NavView};

/// The zoom, times the whole dungeon fitted: the least and the most.
pub const ZOOM: (f32, f32) = (1.0, 8.0);
/// How much a notch of the wheel zooms.
const WHEEL: f32 = 1.25;
/// Metres along one side of a landblock.
const BLOCK: f64 = 192.0;
/// A step farther than this from its level's floor, or from the dungeon's edges, is not of it.
const HEIGHT_GAP: f32 = 12.0;
const EDGE_MARGIN: f32 = 24.0;
/// Steps are numbered from this many pixels a metre.
const NUMBERS_FROM: f32 = 6.0;
/// How strongly a step or a leg on the levels next to the one shown is drawn, and beyond.
const NEAR_STEP: f32 = 0.35;
const FAR_STEP: f32 = 0.2;
/// How near the pointer a mark or a stair is named.
const NAMED_WITHIN: f32 = 10.0;
/// The player's arrow's height.
const ARROW: f32 = 22.0;
/// The corpse's stone's height, and how strongly it is drawn two or more levels away.
const STONE: f32 = 20.0;
const FAR_STONE: f32 = 0.3;

/// RynthAi's route colours.
const LEG: Argb = 0xD9FF_A733;
const POINT: Argb = 0xFFFF_C266;
pub const NEXT: Argb = 0xFFFF_F04D;
const BAD: Argb = 0xFFFF_4D4D;
const BADGE: Argb = 0xF014_1210;
/// How strongly a leg already walked is drawn.
const WALKED: f32 = 0.35;
/// A portal's landing nearer its stand than this many pixels is not drawn apart from it.
const LANDS_APART: f32 = 2.0;
/// How far a jump's arc bows out, times its length.
const BOW: f32 = 0.2;

/// A tooltip: its title and lines.
pub type Tip = (String, Vec<String>);

/// What a dungeon map shows, switched on the map itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shows {
    /// Every level behind the one shown, rather than those next to it alone.
    pub all_levels: bool,
    /// The rooms walked through lit and the rest dim; off, every room lit.
    pub explored: bool,
    /// The route open in the Navigation window.
    pub route: bool,
    /// The way the player faces is up, rather than north.
    pub rotate: bool,
}

impl Default for Shows {
    fn default() -> Self {
        Self {
            all_levels: false,
            explored: true,
            route: true,
            rotate: false,
        }
    }
}

/// Where a dungeon map looks: the level, the zoom and the middle.
#[derive(Debug, Clone, PartialEq)]
pub struct Sight {
    /// The level chosen with Up and Down; `None` is the player's.
    pub level: Option<usize>,
    /// Times the whole dungeon fitted.
    pub zoom: f32,
    /// The middle in landblock metres once dragged; `None` follows the player.
    pub centre: Option<(f32, f32)>,
}

impl Default for Sight {
    fn default() -> Self {
        Self {
            level: None,
            zoom: 1.0,
            centre: None,
        }
    }
}

impl Sight {
    /// Back to the player: their level, the whole dungeon fitted, following them.
    pub fn here(&mut self) {
        *self = Self::default();
    }

    /// On the player's level and following them.
    #[must_use]
    pub const fn is_here(&self) -> bool {
        self.level.is_none() && self.centre.is_none()
    }

    /// The level shown of `floors` with the player on `player`.
    #[must_use]
    pub fn level_shown(&self, floors: &Floors, player: usize) -> usize {
        self.level
            .map_or(player, |l| l.min(floors.levels.len().saturating_sub(1)))
    }

    /// One level up from `shown` (down where not `up`), of `count`.
    pub fn step(&mut self, shown: usize, up: bool, count: usize) {
        self.level = Some(if up {
            (shown + 1).min(count.saturating_sub(1))
        } else {
            shown.saturating_sub(1)
        });
    }

    /// Zoomed a notch in for a wheel turned forward, out for back.
    pub fn wheel(&mut self, turned: f32) {
        if turned != 0.0 {
            let by = if turned > 0.0 { WHEEL } else { 1.0 / WHEEL };
            self.zoom = (self.zoom * by).clamp(ZOOM.0, ZOOM.1);
        }
    }

    /// The zoom along a slider, 0 at the fit and 1 at the most, even for each notch.
    #[must_use]
    pub fn along(&self) -> f32 {
        (logf(self.zoom.clamp(ZOOM.0, ZOOM.1)) / logf(ZOOM.1)).clamp(0.0, 1.0)
    }

    /// The zoom at `t` along a slider.
    pub fn set_along(&mut self, t: f32) {
        self.zoom = expf(logf(ZOOM.1) * t.clamp(0.0, 1.0)).clamp(ZOOM.0, ZOOM.1);
    }

    /// Dragged `by` pixels on `view`: the map stays under the pointer and stops following.
    pub fn pan(&mut self, view: &View, by: (f32, f32)) {
        let (e, n) = view.metres(by);
        let c = self.centre.unwrap_or(view.centre);
        self.centre = Some((c.0 - e, c.1 - n));
    }
}

/// Where a map stands on the screen: landblock metres to pixels and back.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// The spot at the middle, in landblock metres.
    pub centre: (f32, f32),
    /// Pixels a metre.
    pub scale: f32,
    /// The middle on the screen.
    pub middle: (f32, f32),
    /// Degrees clockwise from north that is up.
    pub heading: f32,
    sin: f32,
    cos: f32,
}

impl View {
    /// A view with `heading` degrees clockwise from north up.
    #[must_use]
    pub fn new(centre: (f32, f32), scale: f32, middle: (f32, f32), heading: f32) -> Self {
        let turn = heading.to_radians();
        Self {
            centre,
            scale,
            middle,
            heading,
            sin: sinf(turn),
            cos: cosf(turn),
        }
    }

    /// `floors` in `area` about `centre`, `zoom` times the whole dungeon fitted.
    #[must_use]
    pub fn of(floors: &Floors, area: Rect, centre: (f32, f32), zoom: f32, heading: f32) -> Self {
        let (ppm, (w, h)) = floors.scale();
        #[allow(clippy::cast_precision_loss)] // LINT-OK: pixels.
        let fit = (area.w / w as f32).min(area.h / h as f32);
        Self::new(
            centre,
            ppm * fit * zoom.max(ZOOM.0),
            (area.x + area.w / 2.0, area.y + area.h / 2.0),
            heading,
        )
    }

    /// The pixel of `(east, north)`.
    #[must_use]
    pub fn on(&self, (x, y): (f32, f32)) -> (f32, f32) {
        let (e, n) = (x - self.centre.0, y - self.centre.1);
        (
            self.middle.0 + (e * self.cos - n * self.sin) * self.scale,
            self.middle.1 - (e * self.sin + n * self.cos) * self.scale,
        )
    }

    /// Metres east and north across a move of `(dx, dy)` pixels.
    #[must_use]
    pub fn metres(&self, (dx, dy): (f32, f32)) -> (f32, f32) {
        let (right, up) = (dx / self.scale, -dy / self.scale);
        (
            right * self.cos + up * self.sin,
            up * self.cos - right * self.sin,
        )
    }

    /// The spot under the pixel `at`.
    #[must_use]
    pub fn under(&self, at: (f32, f32)) -> (f32, f32) {
        let (e, n) = self.metres((at.0 - self.middle.0, at.1 - self.middle.1));
        (self.centre.0 + e, self.centre.1 + n)
    }
}

/// One frame of a map: the floors, where they stand, the level shown and what shows.
#[derive(Debug, Clone, Copy)]
pub struct Scene<'f> {
    pub floors: &'f Floors,
    pub view: View,
    pub area: Rect,
    /// The level shown, and the player's.
    pub level: usize,
    pub player: usize,
    pub shows: Shows,
    /// Pixels a layout unit, for the marks.
    pub k: f32,
    /// The pointer, where it is over the map and nothing covers it there.
    pub pointer: Option<(f32, f32)>,
}

impl Scene<'_> {
    /// Opacity for something `off` levels from the one shown, as the marks have it.
    fn fade(&self, off: isize, selected: bool) -> Option<f32> {
        dungeon::marker_opacity(off, self.shows.all_levels, selected)
    }

    /// How far the pointer is from `q`, where it is over the map.
    fn reach(&self, q: (f32, f32)) -> Option<f32> {
        self.pointer.map(|m| hypotf(m.0 - q.0, m.1 - q.1))
    }
}

/// The turned picture a map keeps: what it was turned from, and its key with the art.
#[derive(Debug, Default)]
pub struct Turned {
    kept: Option<(String, (u32, [i64; 6]))>,
}

impl Turned {
    /// Gives the turned picture back to the art.
    pub fn let_go(&mut self, art: &crate::art::Art) {
        if let Some((key, _)) = self.kept.take() {
            art.let_go(&key);
        }
    }
}

/// The floors of `scene`, the level shown whole and the others behind it, turned where the view
/// turns.
pub fn picture(
    p: &mut Painter<'_>,
    dungeon: &mut DungeonMap,
    scene: &Scene<'_>,
    turned: &mut Turned,
) {
    let look = Look {
        level: scene.level,
        all_levels: scene.shows.all_levels,
        all_lit: !scene.shows.explored,
    };
    let Some(sprite) = dungeon.picture_sprite(p.art, look) else {
        return;
    };
    let floors = scene.floors;
    let view = &scene.view;
    if view.heading == 0.0 {
        turned.let_go(p.art);
        let (ppm, (w, h)) = floors.scale();
        let corner = view.on(floors.origin());
        #[allow(clippy::cast_precision_loss)] // LINT-OK: pixels.
        let size = (w as f32 / ppm * view.scale, h as f32 / ppm * view.scale);
        p.sprite(
            &sprite,
            Rect::new(corner.0, corner.1, size.0, size.1),
            WHITE,
        );
        return;
    }
    // A turned picture can't be clipped, so the part the map shows is drawn already turned; a
    // large map's at fewer pixels than its layout units, as it is drawn again with each turn.
    let area = scene.area;
    let units = area.w * area.h / (p.scale * p.scale);
    let k = p.scale * (units / TURNED_MOST).max(1.0).sqrt();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: hundreds.
    let size = (
        (area.w / k).round().max(1.0) as usize,
        (area.h / k).round().max(1.0) as usize,
    );
    #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)] // LINT-OK: small.
    let of = (
        sprite.tex,
        [
            (view.centre.0 * 4.0).round() as i64,
            (view.centre.1 * 4.0).round() as i64,
            view.heading.round() as i64,
            (view.scale / k * 20.0).round() as i64,
            size.0 as i64,
            size.1 as i64,
        ],
    );
    if turned.kept.as_ref().is_none_or(|(_, was)| *was != of) {
        turned.let_go(p.art);
        let words: Vec<String> = of.1.iter().map(ToString::to_string).collect();
        turned.kept = Some((format!("dungeon.turned.{}.{}", of.0, words.join(".")), of));
    }
    let Some((key, _)) = &turned.kept else { return };
    let art = p.art;
    let small = View::new(
        view.centre,
        view.scale / k,
        (area.w / k / 2.0, area.h / k / 2.0),
        view.heading,
    );
    if let Some(sprite) = art.cached(key, || {
        let from = art.image(sprite.tex)?;
        Some(turn(floors, &from, &small, size))
    }) {
        p.sprite(&sprite, area, WHITE);
    }
}

/// The most pixels a turned picture has.
const TURNED_MOST: f32 = 400_000.0;

/// The part of the dungeon's picture `from` that `view` shows on `size` pixels.
fn turn(
    floors: &Floors,
    from: &crate::art::Image,
    view: &View,
    (w, h): (usize, usize),
) -> crate::art::Image {
    let (ppm, _) = floors.scale();
    let origin = floors.origin();
    let (iw, ih) = (from.width as usize, from.height as usize);
    let mut bgra = vec![0u8; w * h * 4];
    for row in 0..h {
        for col in 0..w {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: hundreds of pixels.
            let (x, y) = view.under((col as f32 + 0.5, row as f32 + 0.5));
            let (fx, fy) = ((x - origin.0) * ppm, (origin.1 - y) * ppm);
            if fx < 0.0 || fy < 0.0 {
                continue;
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: pixels.
            let (ix, iy) = (fx as usize, fy as usize);
            if ix >= iw || iy >= ih {
                continue;
            }
            let (src, dst) = ((iy * iw + ix) * 4, (row * w + col) * 4);
            bgra[dst..dst + 4].copy_from_slice(&from.bgra[src..src + 4]);
        }
    }
    crate::art::Image {
        width: u32::try_from(w).unwrap_or(0),
        height: u32::try_from(h).unwrap_or(0),
        bgra,
    }
}

/// The stairs from the level shown, each a sign turned the way they run and saying up or down,
/// unless Stairs is unticked under Marker Visibility; the name of the one under the pointer.
pub fn stairs(p: &mut Painter<'_>, scene: &Scene<'_>, shown: aw::Settings) -> Option<String> {
    if !shown.shows_stairs() {
        return None;
    }
    let mut named = None;
    for (stair, up) in scene.floors.stairs_from(scene.level) {
        let (from, toward) = if up {
            (stair.foot, stair.up_way)
        } else {
            (stair.top, stair.down_way)
        };
        let at = scene.view.on(from);
        // Only whole signs: a slanted bar isn't clipped to the map.
        let reach = 6.0 * scene.k;
        let inside = Rect::new(
            scene.area.x + reach,
            scene.area.y + reach,
            scene.area.w - 2.0 * reach,
            scene.area.h - 2.0 * reach,
        );
        if !inside.contains(at.0, at.1) {
            continue;
        }
        // The way the stairs run from here, on the screen; straight up where they don't.
        let end = scene.view.on((from.0 + toward.0, from.1 + toward.1));
        let length = hypotf(end.0 - at.0, end.1 - at.1);
        let way = if length > 1e-3 {
            ((end.0 - at.0) / length, (end.1 - at.1) / length)
        } else {
            (0.0, -1.0)
        };
        aw::stair_sign(p, at, scene.k, up, way);
        if scene.reach(at).is_some_and(|d| d <= 9.0 * scene.k) {
            named = Some(if up { "Stairs up" } else { "Stairs down" }.to_owned());
        }
    }
    named
}

/// What the game has sent of the dungeon, the kinds the radar's marker settings show: those on
/// other levels dimmed with a sign of which way, the selection whole and ringed, nearer levels
/// over farther, portals named. The player's corpses lying at `corpses` are left to [`corpses`]. The
/// tooltip of the one under the pointer, with its level.
pub fn marks(
    p: &mut Painter<'_>,
    scene: &Scene<'_>,
    state: &GameState,
    radar: aw::Settings,
    corpses: &[(f32, f32)],
) -> Option<(String, Vec<String>)> {
    let k = scene.k;
    let (x, y, z) = state.local.unwrap_or((0.0, 0.0, 0.0));
    let selected = state.target.as_ref().map(|t| t.id);
    let shown_at = isize::try_from(scene.level).unwrap_or(0);
    let own = cp::corpse_name(&state.name);
    #[allow(clippy::cast_possible_truncation)] // LINT-OK: tens of metres.
    let snap = cp::SNAP_METRES as f32;
    let mut all = Vec::new();
    for t in &state.targets {
        let bits = state.blip_bits.get(&t.id).copied().unwrap_or(0);
        let fellow = state.fellowship.iter().any(|f| f.0 == t.name);
        let mark = aw::mark_of(t.kind, bits, fellow);
        let chosen = selected == Some(t.id);
        let pet = state.pets_near.get(&t.id).copied();
        if !radar.shows_marker(mark, pet) && !chosen {
            continue;
        }
        let spot = dungeon::spot_of((x, y), state.heading, t.dx, t.dy);
        if t.name == own
            && corpses
                .iter()
                .any(|c| hypotf(c.0 - spot.0, c.1 - spot.1) <= snap)
        {
            continue;
        }
        let dz = state.heights.get(&t.id).copied().unwrap_or(0.0);
        let off = isize::try_from(scene.floors.level_at(spot, z + dz)).unwrap_or(0) - shown_at;
        let Some(a) = scene.fade(off, chosen) else {
            continue;
        };
        all.push((t, mark, spot, off, a, chosen));
    }
    all.sort_by_key(|m| std::cmp::Reverse(m.3.unsigned_abs()));
    let label = TextStyle::new(Family::Body, 12.0, 0xFFE8_D0FF).edge(0xFF00_0000);
    let mut under: Option<(f32, &str, isize)> = None;
    for (t, mark, spot, off, a, chosen) in all {
        let at = scene.view.on(spot);
        if !scene.area.contains(at.0, at.1) {
            continue;
        }
        let from = p.list.mark();
        if state.pets_near.get(&t.id) == Some(&true) {
            aw::own_ring(p, at, k);
        }
        aw::draw_mark(p, mark, at, k, aw::mark_colour(mark, t.colour));
        if chosen {
            aw::ring(p, at, 7.5 * k, 1.4 * k, 0xFFFF_E050, false);
        }
        if mark == Mark::Portal {
            p.text(&label, at.0 + 9.0 * k, at.1 - 9.0 * k, &t.name);
        }
        if off != 0 {
            aw::level_sign(p, at, k, (off > 0, off.unsigned_abs() > 1));
        }
        aw::fade_from(p, from, a);
        if let Some(d) = scene.reach(at) {
            if d <= NAMED_WITHIN * k && under.is_none_or(|(u, ..)| d < u) {
                under = Some((d, &t.name, off));
            }
        }
    }
    under.map(|(_, name, off)| {
        let lines = dungeon::level_phrase(off)
            .map(|l| vec![format!("{l}.")])
            .unwrap_or_default();
        (name.to_owned(), lines)
    })
}

/// Where `corpse` lies on `floors`, in landblock metres, and its level: a corpse in a dungeon, in
/// the part of it `floors` holds.
#[must_use]
pub fn corpse_spot(floors: &Floors, corpse: &Corpse) -> Option<((f32, f32), usize)> {
    let (block, spot) = corpse.local().filter(|_| corpse.in_dungeon)?;
    let cell = u16::try_from(corpse.cell? & 0xFFFF).ok()?;
    if block != floors.block || !floors.has(cell) {
        return None;
    }
    // Its room's level; by its height only where the room has no floor of its own.
    Some((spot, floors.level_of(cell, corpse.z.unwrap_or(f32::MAX))))
}

/// Where the corpses `marker` shows lie on `floors`, in landblock metres.
#[must_use]
pub fn corpse_spots(floors: &Floors, marker: &cp::CorpseMarker) -> Vec<(f32, f32)> {
    marker
        .shown()
        .filter_map(|m| Some(corpse_spot(floors, &m.corpse)?.0))
        .collect()
}

/// The player's corpses where the corpse markers have them, each as [`corpse`] draws it, the
/// newest over the others: their stones, and the number and tooltip of the one under the pointer.
pub fn corpses(
    p: &mut Painter<'_>,
    scene: &Scene<'_>,
    state: &GameState,
    marker: &cp::CorpseMarker,
    shown: aw::Settings,
) -> (Vec<Rect>, Option<(u64, Tip)>) {
    let mut stones = Vec::new();
    let mut under = None;
    for m in marker.shown() {
        if let Some((stone, tip)) = corpse(p, scene, state, &m.corpse, shown) {
            stones.push(stone);
            under = tip.map(|t| (m.id, t)).or(under);
        }
    }
    (stones, under)
}

/// The player's corpse where a corpse marker has it, unless Your Corpse is unticked under
/// Marker Visibility: the stone's foot on the place, or at the map's edge the way to it while the
/// place is off the map, dimmed with a sign of which way on another level and never left out. The
/// stone, and its tooltip while the pointer is on it.
fn corpse(
    p: &mut Painter<'_>,
    scene: &Scene<'_>,
    state: &GameState,
    c: &Corpse,
    shown: aw::Settings,
) -> Option<(Rect, Option<Tip>)> {
    if !shown.shows_your_corpse() {
        return None;
    }
    let (spot, level) = corpse_spot(scene.floors, c)?;
    let mark = p.art.cached(cp::MARK_KEY, || Some(cp::mark_image()))?;
    let off = isize::try_from(level).unwrap_or(0) - isize::try_from(scene.level).unwrap_or(0);
    let side = STONE * scene.k;
    let a = scene.area;
    let inner = (
        a.x + side / 2.0,
        a.y + side,
        a.right() - side / 2.0,
        a.bottom() - 2.0 * scene.k,
    );
    let at = to_edge(scene.view.middle, scene.view.on(spot), inner);
    let stone = Rect::new(at.0 - side / 2.0, at.1 - side * cp::MARK_FOOT, side, side);
    let from = p.list.mark();
    p.sprite(&mark, stone, WHITE);
    if off != 0 {
        let middle = (at.0, at.1 - side / 2.0);
        aw::level_sign(p, middle, scene.k, (off > 0, off.unsigned_abs() > 1));
    }
    aw::fade_from(p, from, scene.fade(off, false).unwrap_or(FAR_STONE));
    let over = scene.pointer.is_some_and(|m| {
        stone.contains(m.0, m.1) || hypotf(m.0 - at.0, m.1 - at.1) <= NAMED_WITHIN * scene.k
    });
    let tip = over.then(|| {
        let mut lines = Vec::new();
        if let Some(here) = state.here {
            let away = crate::ui::waypoint::distance_text(c.metres_from(here));
            lines.push(format!("{away} away."));
        }
        if let Some(l) = dungeon::level_phrase(off) {
            lines.push(format!("{l}."));
        }
        lines.push(cp::FORGET_TIP.to_owned());
        ("Your corpse".to_owned(), lines)
    });
    Some((stone, tip))
}

/// `to` brought in along the way from `from` to within `(left, top, right, bottom)`.
fn to_edge(from: (f32, f32), to: (f32, f32), (l, t, r, b): (f32, f32, f32, f32)) -> (f32, f32) {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let mut k: f32 = 1.0;
    if to.0 > r {
        k = k.min((r - from.0) / dx);
    } else if to.0 < l {
        k = k.min((l - from.0) / dx);
    }
    if to.1 > b {
        k = k.min((b - from.1) / dy);
    } else if to.1 < t {
        k = k.min((t - from.1) / dy);
    }
    let k = k.max(0.0);
    (from.0 + dx * k, from.1 + dy * k)
}

/// The player's arrow, turned to their heading on the map.
pub fn you(p: &mut Painter<'_>, scene: &Scene<'_>, state: &GameState) {
    let (x, y, _) = state.local.unwrap_or((0.0, 0.0, 0.0));
    let at = scene.view.on((x, y));
    if !scene.area.contains(at.0, at.1) {
        return;
    }
    arrow(
        p,
        at,
        scene.k,
        (state.heading - scene.view.heading).to_radians(),
    );
}

/// The radar's arrow at `at`, `k` pixels a layout unit, turned `turn` radians clockwise.
pub fn arrow(p: &mut Painter<'_>, at: (f32, f32), k: f32, turn: f32) {
    if let Some(arrow) = p.piece("minimap.arrow") {
        let tall = ARROW * k;
        let wide = tall * arrow.w / arrow.h.max(1.0);
        p.sprite_turned(
            &arrow,
            Rect::new(at.0 - wide / 2.0, at.1 - tall / 2.0, wide, tall),
            WHITE,
            turn,
        );
    }
}

/// A step of the route as a map has it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    /// Its place in the route.
    pub index: usize,
    pub spot: (f32, f32),
    /// How strongly it is drawn; nothing for one not on a level shown.
    pub alpha: f32,
    /// Its level and height, where it is of this dungeon.
    pub level: Option<(usize, f32)>,
    /// A portal step's landing, where it is on this map.
    pub exit: Option<(f32, f32)>,
    /// It stands for an underground portal step at its landing, where the route comes back up.
    pub rises: bool,
}

/// The landblock metres of `s` in the dungeon of landblock `block`, and its height.
#[must_use]
pub fn local(s: MapSpot, block: u16) -> ((f32, f32), f32) {
    let (east, north, up) = s.metres();
    #[allow(clippy::cast_possible_truncation)] // LINT-OK: metres inside a dungeon.
    (
        (
            (east - f64::from(block >> 8) * BLOCK) as f32,
            (north - f64::from(block & 0xFF) * BLOCK) as f32,
        ),
        up as f32,
    )
}

/// The spot of the world at `(x, y)` of landblock `block`, at height `z`.
#[must_use]
pub fn world(block: u16, (x, y): (f32, f32), z: f32) -> MapSpot {
    MapSpot::of(
        f64::from(block >> 8) * BLOCK + f64::from(x),
        f64::from(block & 0xFF) * BLOCK + f64::from(y),
        f64::from(z),
    )
}

/// The height of the floor under `spot` on the levels `scene` shows, the level shown first and
/// then the nearest.
#[must_use]
pub fn floor_under(scene: &Scene<'_>, spot: (f32, f32)) -> Option<f32> {
    floor_cell_under(scene, spot).map(|(_, z)| z)
}

/// The room (its low 16 bits) and floor height under `spot`, as [`floor_under`] picks the level.
#[must_use]
pub fn floor_cell_under(scene: &Scene<'_>, spot: (f32, f32)) -> Option<(u16, f32)> {
    let mut order: Vec<usize> = (0..scene.floors.levels.len())
        .filter(|l| {
            scene
                .fade(isize::try_from(l.abs_diff(scene.level)).unwrap_or(0), false)
                .is_some()
        })
        .collect();
    order.sort_by_key(|l| l.abs_diff(scene.level));
    order
        .into_iter()
        .find_map(|l| scene.floors.floor_cell(l, spot))
}

/// The steps of `nav` as they stand on the floors of `scene`; none while its route is off.
#[must_use]
pub fn placed(scene: &Scene<'_>, nav: &NavView) -> Vec<Placed> {
    if !scene.shows.route {
        return Vec::new();
    }
    let floors = scene.floors;
    let (west, south, east, north) = floors.bounds;
    nav.points
        .iter()
        .enumerate()
        .filter_map(|(index, s)| {
            let (spot, z) = local(s.spot?, floors.block);
            let inside = spot.0 >= west - EDGE_MARGIN
                && spot.0 <= east + EDGE_MARGIN
                && spot.1 >= south - EDGE_MARGIN
                && spot.1 <= north + EDGE_MARGIN;
            let level = inside.then(|| floors.level_at(spot, z)).filter(|l| {
                floors
                    .levels
                    .get(*l)
                    .is_some_and(|h| (z - h).abs() <= HEIGHT_GAP)
            });
            let alpha = level.map_or(0.0, |l| match l.abs_diff(scene.level) {
                0 => 1.0,
                1 => NEAR_STEP,
                _ if scene.shows.all_levels => FAR_STEP,
                _ => 0.0,
            });
            let exit = s.exit.map(|e| local(e, floors.block).0).filter(|e| {
                e.0 >= west - EDGE_MARGIN
                    && e.0 <= east + EDGE_MARGIN
                    && e.1 >= south - EDGE_MARGIN
                    && e.1 <= north + EDGE_MARGIN
            });
            Some(Placed {
                index,
                spot,
                alpha,
                level: level.map(|l| (l, z)),
                exit,
                rises: false,
            })
        })
        .collect()
}

/// The step drawn nearest `mouse`, within `reach` pixels.
#[must_use]
pub fn nearest(placed: &[Placed], view: &View, mouse: (f32, f32), reach: f32) -> Option<Placed> {
    placed
        .iter()
        .filter(|s| s.alpha > 0.0 && !s.rises)
        .map(|s| {
            let q = view.on(s.spot);
            (hypotf(q.0 - mouse.0, q.1 - mouse.1), *s)
        })
        .filter(|(d, _)| *d <= reach)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, s)| s)
}

/// Where a stretch of the route stands in a walk of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Walked {
    Done,
    /// Walked now, to the next step.
    Now,
    Ahead,
}

/// A stretch of the route as a map draws it, on the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Piece {
    pub from: (f32, f32),
    pub to: (f32, f32),
    /// A portal's or a recall's jump, drawn as a dashed arc; otherwise a walk.
    pub jump: bool,
    /// It ends at a portal's landing.
    pub lands: bool,
    /// A walk's in the route's colour, a jump's in its step's.
    pub colour: Argb,
    pub walked: Walked,
    pub alpha: f32,
}

/// The stretches of the route from `steps` (each step, where it is drawn and how strongly) as
/// `view` shows them: a walk from each step to the next, and after a portal with a known landing
/// its jump there and the walk on; nothing between a way down and where the route rises. While a
/// route walked once is hunted, those before the next step are done.
#[must_use]
pub fn pieces(nav: &NavView, steps: &[(Placed, (f32, f32), f32)], view: &View) -> Vec<Piece> {
    let n = steps.len();
    let legs = if nav.end == NavEnd::Loop && n > 2 {
        n
    } else {
        n.saturating_sub(1)
    };
    let once = nav.end == NavEnd::Once;
    let mut out = Vec::new();
    for i in 0..legs {
        let (a, b) = (&steps[i], &steps[(i + 1) % n]);
        let alpha = a.2.min(b.2);
        // The way from a way down to where the route rises again is underground.
        if alpha <= 0.0 || b.0.rises {
            continue;
        }
        let walked = match nav.next.filter(|_| nav.hunts) {
            Some(next) if next == b.0.index => Walked::Now,
            Some(next) if once && b.0.index < next => Walked::Done,
            _ => Walked::Ahead,
        };
        // Where the route rises it walks on.
        let kind = if a.0.rises {
            NavKind::Point
        } else {
            nav.points[a.0.index].kind
        };
        let landing =
            a.0.exit
                .filter(|_| kind == NavKind::Portal)
                .map(|e| view.on(e))
                .filter(|q| hypotf(q.0 - a.1 .0, q.1 - a.1 .1) >= LANDS_APART);
        let jumped = badge(kind).map_or(LEG, |(c, _)| c);
        let piece = |from, to, jump: bool, lands, walked| Piece {
            from,
            to,
            jump,
            lands,
            colour: if jump { jumped } else { LEG },
            walked,
            alpha,
        };
        match landing {
            Some(at) => {
                // The jump is behind once the walk on from its landing is begun.
                let hop = if walked == Walked::Ahead {
                    Walked::Ahead
                } else {
                    Walked::Done
                };
                out.push(piece(a.1, at, true, true, hop));
                out.push(piece(at, b.1, false, false, walked));
            }
            // After a recall, or a portal whose landing isn't known, there is no walk.
            None => out.push(piece(
                a.1,
                b.1,
                matches!(kind, NavKind::Recall | NavKind::Item | NavKind::Portal),
                false,
                walked,
            )),
        }
    }
    out
}

/// How the route is drawn this frame beyond what the route holds: the step selected, the one
/// held by the pointer and where, and the one under the pointer.
#[derive(Debug, Clone, Copy, Default)]
pub struct RouteMarks {
    pub selected: Option<u64>,
    pub held: Option<(u64, (f32, f32))>,
    pub hovered: Option<usize>,
}

/// A step's colour and letter where it is more than a place walked to.
const fn badge(kind: NavKind) -> Option<(Argb, &'static str)> {
    Some(match kind {
        NavKind::Point | NavKind::Checkpoint => return None,
        NavKind::Recall | NavKind::Item => (0xFF8C_B3FF, "R"),
        NavKind::Pause => (0xFFE6_E6E6, "W"),
        NavKind::Chat => (0xFF8C_FFB3, "C"),
        NavKind::Portal => (0xFFE6_73FF, "P"),
        NavKind::Npc => (0xFFFF_D933, "N"),
        NavKind::Vendor => (0xFFFF_B366, "V"),
        NavKind::Jump => (0xFF66_E6FF, "J"),
        NavKind::Other => (0xFFB0_B0B0, "?"),
    })
}

/// Where a map draws the route: its view, its area and pixels a layout unit.
#[derive(Debug, Clone, Copy)]
pub struct Sheet {
    pub view: View,
    pub area: Rect,
    pub k: f32,
}

/// The route, read only: its legs (a dashed arc after a portal or a recall, a portal's to its
/// ringed landing and a walk on from there; faint once walked), then its steps with their
/// badges, numbered when near enough, those on other levels fainter and the one held on top. The
/// steps drawn, by number, and where.
pub fn route(
    p: &mut Painter<'_>,
    scene: &Scene<'_>,
    nav: &NavView,
    placed: &[Placed],
    marks: RouteMarks,
) -> Vec<(u64, (f32, f32))> {
    let sheet = Sheet {
        view: scene.view,
        area: scene.area,
        k: scene.k,
    };
    let off_floor = |q: (f32, f32)| floor_under(scene, scene.view.under(q)).is_none();
    route_on(p, &sheet, nav, placed, marks, &off_floor)
}

/// [`route`] on any map, the world's too: a step held where `off_floor` says is ringed red.
pub fn route_on(
    p: &mut Painter<'_>,
    sheet: &Sheet,
    nav: &NavView,
    placed: &[Placed],
    marks: RouteMarks,
    off_floor: &dyn Fn((f32, f32)) -> bool,
) -> Vec<(u64, (f32, f32))> {
    let k = sheet.k;
    let area = sheet.area;
    let view = &sheet.view;
    // Each step, where it is drawn, how strongly, and whether the pointer holds it.
    let steps: Vec<(Placed, (f32, f32), f32, bool)> = placed
        .iter()
        .map(|s| match marks.held {
            Some((id, at)) if id == nav.points[s.index].id && !s.rises => (*s, at, 1.0, true),
            _ => (*s, view.on(s.spot), s.alpha, false),
        })
        .collect();
    // Legs, from each step to the next, and back to the first on a loop.
    let at: Vec<(Placed, (f32, f32), f32)> = steps.iter().map(|s| (s.0, s.1, s.2)).collect();
    let pieces = pieces(nav, &at, view);
    for piece in &pieces {
        let fade = if piece.walked == Walked::Done {
            WALKED
        } else {
            1.0
        };
        let colour = crate::draw::with_alpha(piece.colour, piece.alpha * fade);
        let width = if piece.walked == Walked::Now {
            2.8 * k
        } else {
            1.6 * k
        };
        leg(p, area, (piece.from, piece.to), (width, colour), piece.jump);
    }
    // Each portal's landing, ringed in the portal's colour; where the route rises too.
    if let Some((colour, _)) = badge(NavKind::Portal) {
        let rises = steps.iter().filter(|s| s.0.rises).map(|s| (s.1, s.2));
        let lands = pieces.iter().filter(|q| q.lands).map(|q| (q.to, q.alpha));
        for (at, alpha) in lands.chain(rises) {
            if alpha > 0.0 && area.contains(at.0, at.1) {
                let c = crate::draw::with_alpha(colour, alpha);
                aw::ring(p, at, 4.0 * k, 1.3 * k, c, false);
            }
        }
    }
    let numbers = view.scale / p.scale >= NUMBERS_FROM;
    let mut drawn = Vec::new();
    for top in [false, true] {
        for (s, q, alpha, held) in &steps {
            if *held != top || *alpha <= 0.0 || s.rises || !area.contains(q.0, q.1) {
                continue;
            }
            let step = &nav.points[s.index];
            let fade = |c: Argb| crate::draw::with_alpha(c, *alpha);
            if nav.hunts && nav.next == Some(s.index) {
                aw::ring(p, *q, 9.5 * k, 2.0 * k, fade(NEXT), false);
            }
            if marks.selected == Some(step.id) {
                aw::ring(p, *q, 12.5 * k, 1.5 * k, fade(WHITE), false);
            }
            let big = marks.hovered == Some(s.index);
            match badge(step.kind) {
                None => {
                    aw::disc(p, *q, if big { 4.5 } else { 3.5 } * k, fade(POINT));
                    if step.kind == NavKind::Checkpoint {
                        aw::ring(p, *q, 6.0 * k, 1.2 * k, fade(POINT), false);
                    }
                }
                Some((colour, sign)) => {
                    let r = if big { 8.0 } else { 7.0 } * k;
                    aw::disc(p, *q, r, fade(BADGE));
                    aw::ring(p, *q, r, 1.3 * k, fade(colour), false);
                    let style = TextStyle::new(Family::Body, 10.0 * k / p.scale, fade(colour));
                    let over = Rect::new(q.0 - r, q.1 - r, 2.0 * r, 2.0 * r);
                    p.text_in(&style, over, Align::Centre, sign);
                }
            }
            if *held && off_floor(*q) {
                aw::ring(p, *q, 9.0 * k, 2.0 * k, BAD, false);
            }
            if numbers {
                let style = TextStyle::new(Family::Body, 11.0 * k / p.scale, fade(0xFFFF_E8C0))
                    .edge(fade(0xFF00_0000));
                p.text(
                    &style,
                    q.0 + 7.0 * k,
                    q.1 - 15.0 * k,
                    &(s.index + 1).to_string(),
                );
            }
            drawn.push((step.id, *q));
        }
    }
    drawn
}

/// The hunt area: a shaded circle of `radius` metres about `centre`, ringed in `colour`.
pub fn hunt_ring(
    p: &mut Painter<'_>,
    sheet: &Sheet,
    centre: (f32, f32),
    radius: f32,
    colour: Argb,
) {
    let at = sheet.view.on(centre);
    let r = radius * sheet.view.scale;
    if r < 1.0 {
        return;
    }
    aw::disc(p, at, r, crate::draw::with_alpha(colour, 0.14));
    aw::ring(
        p,
        at,
        r,
        1.6 * sheet.k,
        crate::draw::with_alpha(colour, 0.9),
        false,
    );
}

/// The tooltip of the step `s` of `nav`: its number and label, what it holds, whether it is
/// walked to next, and its level of `floors`.
#[must_use]
pub fn step_tip(nav: &NavView, floors: &Floors, s: &Placed) -> (String, Vec<String>) {
    let step = &nav.points[s.index];
    let mut lines = vec![step.detail.clone()];
    if nav.hunts && nav.next == Some(s.index) {
        lines.push("Walking here next.".to_owned());
    }
    if let Some((l, z)) = s.level {
        lines.push(format!(
            "Level {}, height {z:.1} meters.",
            floors.levels.len() - l
        ));
    }
    lines.retain(|l| !l.is_empty());
    (format!("Step {}, {}", s.index + 1, step.label), lines)
}

/// The rotate switch's place at the map's top right, `side` pixels square.
#[must_use]
pub fn rotate_rect(area: Rect, side: f32, gap: f32) -> Rect {
    Rect::new(area.right() - side - gap, area.y + gap, side, side)
}

/// The part of the line from `a` to `b` inside `r`.
fn inside(r: Rect, a: (f32, f32), b: (f32, f32)) -> Option<((f32, f32), (f32, f32))> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut from, mut to) = (0.0f32, 1.0f32);
    for (step, room) in [
        (-dx, a.0 - r.x),
        (dx, r.right() - a.0),
        (-dy, a.1 - r.y),
        (dy, r.bottom() - a.1),
    ] {
        if step.abs() < 1e-6 {
            if room < 0.0 {
                return None;
            }
        } else if step < 0.0 {
            from = from.max(room / step);
        } else {
            to = to.min(room / step);
        }
    }
    (from <= to).then_some((
        (a.0 + dx * from, a.1 + dy * from),
        (a.0 + dx * to, a.1 + dy * to),
    ))
}

/// A leg of the route: straight where it is walked, a dashed arc where it is jumped; with an
/// arrowhead at its middle when long.
fn leg(
    p: &mut Painter<'_>,
    area: Rect,
    (a, b): ((f32, f32), (f32, f32)),
    (width, colour): (f32, Argb),
    jump: bool,
) {
    let k = p.scale;
    let length = hypotf(b.0 - a.0, b.1 - a.1);
    if length < 1e-3 {
        return;
    }
    let (ux, uy) = ((b.0 - a.0) / length, (b.1 - a.1) / length);
    // The arc bows to the right of the way it goes, its middle the bow's half out.
    let bow = if jump { BOW * length } else { 0.0 };
    let middle = (
        (a.0 + b.0) / 2.0 - uy * bow / 2.0,
        (a.1 + b.1) / 2.0 + ux * bow / 2.0,
    );
    if jump {
        let control = ((a.0 + b.0) / 2.0 - uy * bow, (a.1 + b.1) / 2.0 + ux * bow);
        let path = arc(a, control, b);
        dashed(p, area, &path, (width, colour));
    } else if let Some((from, to)) = inside(area, a, b) {
        aw::stroke(p, from, to, width, colour);
    }
    if length < 48.0 * k {
        return;
    }
    let tip = (middle.0 + ux * 4.0 * k, middle.1 + uy * 4.0 * k);
    if !area.contains(tip.0, tip.1) {
        return;
    }
    for side in [-1.0, 1.0] {
        let back = (
            tip.0 - ux * 7.0 * k - uy * 4.0 * k * side,
            tip.1 - uy * 7.0 * k + ux * 4.0 * k * side,
        );
        aw::stroke(p, back, tip, width.max(2.0 * k), colour);
    }
}

/// The curve from `a` to `b` drawn towards `control`, as a few straight pieces.
fn arc(a: (f32, f32), control: (f32, f32), b: (f32, f32)) -> Vec<(f32, f32)> {
    const PARTS: u8 = 24;
    (0..=PARTS)
        .map(|i| {
            let t = f32::from(i) / f32::from(PARTS);
            let (s, u) = ((1.0 - t) * (1.0 - t), 2.0 * (1.0 - t) * t);
            let v = t * t;
            (
                s * a.0 + u * control.0 + v * b.0,
                s * a.1 + u * control.1 + v * b.1,
            )
        })
        .collect()
}

/// `path` in dashes, the parts inside `area`.
fn dashed(p: &mut Painter<'_>, area: Rect, path: &[(f32, f32)], (width, colour): (f32, Argb)) {
    let k = p.scale;
    let (dash, gap) = (5.0 * k, 4.0 * k);
    // How far along the dash or the gap begun at the start of each piece.
    let mut along = 0.0f32;
    for w in path.windows(2) {
        let (a, b) = (w[0], w[1]);
        let length = hypotf(b.0 - a.0, b.1 - a.1);
        let point = |d: f32| {
            let f = d / length.max(1e-6);
            (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f)
        };
        let mut d = 0.0;
        while d < length {
            let into = along % (dash + gap);
            let left = if into < dash {
                dash - into
            } else {
                dash + gap - into
            }
            .max(0.01);
            let end = (d + left).min(length);
            if into < dash {
                if let Some((from, to)) = inside(area, point(d), point(end)) {
                    aw::stroke(p, from, to, width, colour);
                }
            }
            along += end - d;
            d = end;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::panels::navigation::NavPointView;

    /// A step with its kind, where it is and a portal's landing; a step placed and drawn; and a
    /// route of them as [`walk`] lays it.
    type Step = (NavKind, (f32, f32), Option<(f32, f32)>);
    type Drawn = (Placed, (f32, f32), f32);
    type Walk = (NavView, Vec<Drawn>, View);

    /// A route walked once of `kinds`, each step at its `(east, north)` metres with a portal's
    /// landing, and the steps placed on a view one pixel a metre, north up.
    fn walk(kinds: &[Step]) -> Walk {
        let view = View::new((0.0, 0.0), 1.0, (0.0, 0.0), 0.0);
        let nav = NavView {
            end: NavEnd::Once,
            to_waypoint: true,
            points: kinds
                .iter()
                .map(|(kind, ..)| NavPointView {
                    kind: *kind,
                    ..NavPointView::default()
                })
                .collect(),
            ..NavView::default()
        };
        let steps = kinds
            .iter()
            .enumerate()
            .map(|(index, (_, spot, exit))| {
                let placed = Placed {
                    index,
                    spot: *spot,
                    alpha: 1.0,
                    level: None,
                    exit: *exit,
                    rises: false,
                };
                (placed, view.on(*spot), 1.0)
            })
            .collect();
        (nav, steps, view)
    }

    /// The pieces as `(from, to, jump, lands, walked)`.
    #[allow(clippy::type_complexity)]
    fn drawn(
        nav: &NavView,
        steps: &[(Placed, (f32, f32), f32)],
        view: &View,
    ) -> Vec<((f32, f32), (f32, f32), bool, bool, Walked)> {
        pieces(nav, steps, view)
            .iter()
            .map(|p| (p.from, p.to, p.jump, p.lands, p.walked))
            .collect()
    }

    /// Navigate's way through Far Claw Villas Portal: a walk to the portal, the portal, whose
    /// landing is 500 m north, and the waypoint 50 m back south of it.
    fn far_claw() -> Walk {
        walk(&[
            (NavKind::Point, (0.0, 0.0), None),
            (NavKind::Portal, (0.0, 10.0), Some((0.0, 500.0))),
            (NavKind::Point, (5.0, 450.0), None),
        ])
    }

    #[test]
    fn a_portal_is_drawn_as_its_jump_to_its_landing_and_the_walk_on_from_there() {
        let (nav, steps, view) = far_claw();
        let (stand, landing, goal) = ((0.0, -10.0), (0.0, -500.0), (5.0, -450.0));
        assert_eq!(
            drawn(&nav, &steps, &view),
            vec![
                ((0.0, -0.0), stand, false, false, Walked::Ahead),
                (stand, landing, true, true, Walked::Ahead),
                (landing, goal, false, false, Walked::Ahead),
            ]
        );
        // The jump in the portal's purple, the walks in the route's colour.
        let colours: Vec<Argb> = pieces(&nav, &steps, &view)
            .iter()
            .map(|p| p.colour)
            .collect();
        let purple = badge(NavKind::Portal).map(|(c, _)| c);
        assert_eq!(colours, vec![LEG, purple.unwrap_or(0), LEG]);
    }

    #[test]
    fn each_leg_is_drawn_done_or_walked_now_as_the_hunt_goes_along_it() {
        let (mut nav, steps, view) = far_claw();
        nav.hunts = true;
        let walked = |nav: &NavView| -> Vec<Walked> {
            pieces(nav, &steps, &view)
                .iter()
                .map(|p| p.walked)
                .collect()
        };
        nav.next = Some(1);
        assert_eq!(
            walked(&nav),
            vec![Walked::Now, Walked::Ahead, Walked::Ahead],
            "walking to the portal"
        );
        nav.next = Some(2);
        assert_eq!(
            walked(&nav),
            vec![Walked::Done, Walked::Done, Walked::Now],
            "through the portal, walking from its landing"
        );
        // A loop starts over, so only the jump just taken is behind.
        nav.end = NavEnd::Loop;
        assert_eq!(
            walked(&nav),
            vec![Walked::Ahead, Walked::Done, Walked::Now, Walked::Ahead]
        );
    }

    #[test]
    fn a_recall_or_a_portal_whose_landing_isnt_known_jumps_straight_to_the_next_step() {
        let (nav, steps, view) = walk(&[
            (NavKind::Recall, (0.0, 0.0), None),
            (NavKind::Portal, (0.0, 10.0), None),
            (NavKind::Portal, (0.0, 20.0), Some((0.5, 20.0))),
            (NavKind::Point, (0.0, 30.0), None),
        ]);
        assert_eq!(
            drawn(&nav, &steps, &view),
            vec![
                ((0.0, -0.0), (0.0, -10.0), true, false, Walked::Ahead),
                ((0.0, -10.0), (0.0, -20.0), true, false, Walked::Ahead),
                ((0.0, -20.0), (0.0, -30.0), true, false, Walked::Ahead),
            ]
        );
    }

    #[test]
    fn a_way_through_a_dungeon_leaves_a_gap_and_walks_on_from_where_it_rises() {
        // A walk to a portal into a hub, the hub's portal out standing at its landing far
        // away, and the waypoint by it.
        let (mut nav, mut steps, view) = walk(&[
            (NavKind::Point, (0.0, 0.0), None),
            (NavKind::Portal, (0.0, 10.0), None),
            (NavKind::Portal, (-9000.0, -6000.0), None),
            (NavKind::Point, (-9000.0, -6100.0), None),
        ]);
        steps[2].0.rises = true;
        nav.hunts = true;
        nav.next = Some(3);
        assert_eq!(
            drawn(&nav, &steps, &view),
            vec![
                ((0.0, -0.0), (0.0, -10.0), false, false, Walked::Done),
                (
                    (-9000.0, 6000.0),
                    (-9000.0, 6100.0),
                    false,
                    false,
                    Walked::Now
                ),
            ]
        );
    }

    #[test]
    fn a_view_turned_puts_the_way_faced_up_and_reads_a_pixel_back_to_its_spot() {
        let v = View::new((10.0, 20.0), 4.0, (100.0, 100.0), 90.0);
        // Facing east, a spot east of the middle is straight up.
        let up = v.on((15.0, 20.0));
        assert!(
            (up.0 - 100.0).abs() < 1e-3 && (up.1 - 80.0).abs() < 1e-3,
            "{up:?}"
        );
        let back = v.under(up);
        assert!((back.0 - 15.0).abs() < 1e-3 && (back.1 - 20.0).abs() < 1e-3);
        // A drag to the right moves the middle the other way along the map.
        let mut sight = Sight::default();
        sight.pan(&v, (8.0, 0.0));
        let c = sight.centre.expect("no longer following");
        assert!(
            (c.0 - 10.0).abs() < 1e-3 && (c.1 - 22.0).abs() < 1e-3,
            "{c:?}"
        );
    }

    #[test]
    fn a_stair_sign_lies_across_the_way_the_stairs_run_narrowing_up_and_widening_down() {
        let length = |(a, b): ((f32, f32), (f32, f32))| hypotf(b.0 - a.0, b.1 - a.1);
        // Stairs running east on the screen: the bars stand upright, the far one east.
        let up = aw::stair_bars((50.0, 50.0), 1.0, (true, (1.0, 0.0)), 0.0);
        assert!(up[0].0 .0 > up[2].0 .0, "the far bar is east");
        assert!(
            (up[0].0 .0 - up[0].1 .0).abs() < 1e-4,
            "upright across the way east"
        );
        assert!(length(up[0]) < length(up[1]) && length(up[1]) < length(up[2]));
        let down = aw::stair_bars((50.0, 50.0), 1.0, (false, (1.0, 0.0)), 0.0);
        assert!(length(down[0]) > length(down[1]) && length(down[1]) > length(down[2]));
    }

    #[test]
    fn slanted_stairs_keep_their_bars_as_thin_as_straight_ones() {
        let art = crate::art::Art::empty();
        let mut list = crate::draw::DrawList::default();
        let mut p = Painter {
            list: &mut list,
            art: &art,
            scale: 1.0,
            screen: (200.0, 200.0),
            fade: 1.0,
        };
        let way = (
            std::f32::consts::FRAC_1_SQRT_2,
            -std::f32::consts::FRAC_1_SQRT_2,
        );
        aw::stair_sign(&mut p, (100.0, 100.0), 2.0, true, way);
        aw::stair_sign(&mut p, (100.0, 100.0), 2.0, true, (0.0, -1.0));
        let (slanted, straight) = list.quads.split_at(6);
        for (s, t) in slanted.iter().zip(straight) {
            let turn = std::f32::consts::FRAC_PI_4;
            assert!(
                (s.turn.abs() - turn).abs() < 1e-4,
                "one turned rectangle a bar"
            );
            assert!((s.dst.h - t.dst.h).abs() < 1e-3, "as thick as straight");
            assert!((s.dst.w - t.dst.w).abs() < 1e-3, "as long as straight");
            assert!(t.turn == 0.0);
        }
    }

    #[test]
    fn the_zoom_runs_from_the_fit_to_eight_times_by_the_wheel_and_the_slider() {
        let mut s = Sight::default();
        assert!((s.along() - 0.0).abs() < 1e-6);
        s.wheel(-1.0);
        assert!((s.zoom - 1.0).abs() < 1e-6, "no less than the fit");
        for _ in 0..20 {
            s.wheel(1.0);
        }
        assert!((s.zoom - 8.0).abs() < 1e-6);
        s.set_along(0.5);
        assert!((s.zoom - 8f32.sqrt()).abs() < 1e-3);
        assert!((s.along() - 0.5).abs() < 1e-4);
        s.centre = Some((1.0, 2.0));
        s.step(2, true, 4);
        assert_eq!(s.level, Some(3));
        s.step(3, true, 4);
        assert_eq!(s.level, Some(3), "no higher than the top");
        assert!(!s.is_here());
        s.here();
        assert_eq!(s, Sight::default());
    }
}
