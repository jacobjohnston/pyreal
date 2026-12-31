//! The Police Box coming, standing and going: the art pack's model of it, thrown out of a portal.
//!
//! A blue portal opens where it will stand. A thin bent line draws out of the portal's middle and,
//! in the one motion, straightens and widens into the box, and the portal closes behind it. It goes
//! the same way backwards. When and where it comes is its caller's: the clock's visits, or a server's
//! own object of [`SETUP`] ([`Called`]), which comes as it is made and goes as it is deleted.
//!
//! No era's files but 2005's hold the box, so it is the pack's model alone: with no pack that has
//! one, nothing is drawn.

use glam::{Affine3A, Quat, Vec3};
use pyreal_dat::RetailDatStore;
use pyreal_primitives::DataId;

use crate::asset::mesh::{MeshData, Vertex};
use crate::gates::Gate;
use crate::scene::{Instance, MeshId};
use crate::world::AssetLoader;
use crate::Engine;

/// The box's setup, by which the pack names its model and its lights.
pub const SETUP: DataId = DataId(0x0200_09ED);
/// Seconds it takes to come, and to go.
pub const COMES: f32 = 4.0;

/// Its portal's radius (metres), how high its middle stands, and its colour and its heart's.
const RADIUS: f32 = 3.4;
const MIDDLE: f32 = 2.1;
const COLOUR: Vec3 = Vec3::new(0.06, 0.30, 1.0);
const HEART: Vec3 = Vec3::new(0.35, 0.85, 1.0);
/// The blue portal's script, whose picture the portal's dust is drawn with.
const DUST: DataId = DataId(0x3300_06FA);
/// Seconds into its coming at which its portal is open, the box begins to draw out of it and
/// stands whole, and the portal begins to close and is closed.
const OPEN: f32 = 0.9;
const STRETCHES: [f32; 2] = [0.8, 2.6];
const CLOSES: [f32; 2] = [2.5, 3.8];
/// How far through that the line has its whole height, and starts to widen.
const TALL_BY: f32 = 0.6;
const WIDENS: f32 = 0.35;
/// The line's width, a share of the box's.
const LINE: f32 = 0.075;
/// How far round it no cover grows, metres.
const CLEARING: f32 = 1.2;

/// How it looks at a moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// How wide its portal stands open, 0 to 1.
    pub open: f32,
    /// Its height and its width as shares of its own, about the portal's middle.
    pub tall: f32,
    pub wide: f32,
    /// How far it is bent and drawn to a point at its ends, 0 to 1 (`drawn_out`, gbuffer.wgsl).
    pub bent: f32,
}

/// Its look `age` seconds after it began to come and `left` before it is gone.
#[must_use]
pub fn look(age: f32, left: f32) -> Look {
    // Its going is its coming backwards.
    let t = age.min(left).max(0.0);
    let along = (t - STRETCHES[0]) / (STRETCHES[1] - STRETCHES[0]);
    let tall = smooth(along / TALL_BY);
    let filled = smooth((along - WIDENS) / (1.0 - WIDENS));
    Look {
        open: smooth(t / OPEN) * (1.0 - smooth((t - CLOSES[0]) / (CLOSES[1] - CLOSES[0]))),
        tall,
        wide: tall * (LINE + (1.0 - LINE) * filled * filled),
        bent: tall * (1.0 - filled),
    }
}

/// How high the bands its model is cut into are, metres, so that it bends as one line.
const BAND: f32 = 0.12;

/// Cuts `mesh`'s triangles where they cross from one band of its height into the next.
pub fn band(mesh: &mut MeshData) {
    let old = std::mem::take(&mut mesh.indices);
    for s in &mut mesh.submeshes {
        let (from, count) = (s.first_index as usize, s.index_count as usize);
        let first = mesh.indices.len();
        for t in old
            .get(from..from + count)
            .unwrap_or_default()
            .as_chunks::<3>()
            .0
        {
            let mut rest: Vec<Vertex> = t.iter().map(|&i| mesh.vertices[i as usize]).collect();
            let low = rest.iter().map(|v| v.position[2]).fold(f32::MAX, f32::min);
            let mut top = ((low / BAND).floor() + 1.0) * BAND;
            while rest.len() > 2 {
                let (under, over) = cut(&rest, top);
                fan(&under, &mut mesh.vertices, &mut mesh.indices);
                rest = over;
                top += BAND;
            }
        }
        s.first_index = u32::try_from(first).unwrap_or(0);
        s.index_count = u32::try_from(mesh.indices.len() - first).unwrap_or(0);
    }
}

/// Convex polygon `p`'s part under height `z`, and its part over it.
fn cut(p: &[Vertex], z: f32) -> (Vec<Vertex>, Vec<Vertex>) {
    let (mut under, mut over) = (Vec::new(), Vec::new());
    for (i, &a) in p.iter().enumerate() {
        let b = p[(i + 1) % p.len()];
        let (da, db) = (a.position[2] - z, b.position[2] - z);
        if da <= 0.0 {
            under.push(a);
        }
        if da >= 0.0 {
            over.push(a);
        }
        if da * db < 0.0 {
            let v = between(a, b, da / (da - db));
            under.push(v);
            over.push(v);
        }
    }
    // What only touches the cut has no area over it.
    if over.iter().all(|v| v.position[2] <= z) {
        over.clear();
    }
    (under, over)
}

fn between(a: Vertex, b: Vertex, t: f32) -> Vertex {
    let mix = |a: f32, b: f32| a + (b - a) * t;
    Vertex {
        position: std::array::from_fn(|k| mix(a.position[k], b.position[k])),
        normal: std::array::from_fn(|k| mix(a.normal[k], b.normal[k])),
        uv: std::array::from_fn(|k| mix(a.uv[k], b.uv[k])),
        extra: a.extra,
    }
}

fn fan(p: &[Vertex], vertices: &mut Vec<Vertex>, indices: &mut Vec<u32>) {
    let Ok(base) = u32::try_from(vertices.len()) else {
        return;
    };
    if p.len() < 3 {
        return;
    }
    vertices.extend_from_slice(p);
    for (k, _) in (1_u32..).zip(&p[2..]) {
        indices.extend_from_slice(&[base, base + k, base + k + 1]);
    }
}

/// The sway word of a box `bent` so far.
fn drawn_out(bent: f32) -> u32 {
    let share = pyreal_primitives::num::to_i32(bent.clamp(0.0, 1.0) * 127.0);
    match u32::try_from(share) {
        Ok(share) if share > 0 => crate::appear::APPEAR | share << 8,
        _ => 0,
    }
}

/// A box a server made: how long it has stood here, and how long it has yet once it is let go.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Called {
    age: f32,
    left: Option<f32>,
}

impl Called {
    /// One just made, which comes, or one that stood before it was seen when `stands`.
    #[must_use]
    pub const fn new(stands: bool) -> Self {
        Self {
            age: if stands { COMES } else { 0.0 },
            left: None,
        }
    }

    /// Its object is deleted: it goes, from as far as it had come.
    pub fn let_go(&mut self) {
        self.left.get_or_insert(self.age.min(COMES));
    }

    /// Whether its object is deleted.
    #[must_use]
    pub const fn going(&self) -> bool {
        self.left.is_some()
    }

    /// `dt` seconds on; whether there is still anything of it.
    pub fn step(&mut self, dt: f32) -> bool {
        match &mut self.left {
            Some(left) => {
                *left -= dt;
                *left > 0.0
            }
            None => {
                self.age += dt;
                true
            }
        }
    }

    /// Its [`look`]'s `age` and `left`.
    #[must_use]
    pub fn times(&self) -> (f32, f32) {
        (self.age, self.left.unwrap_or(f32::INFINITY))
    }
}

/// A box to draw: its foot and facing in render space, its cell slot, its object number, and its
/// [`look`]'s `age` and `left`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stood {
    pub at: Affine3A,
    pub cell: u32,
    pub number: u32,
    pub age: f32,
    pub left: f32,
}

/// The box as drawn: its model and its instance.
#[derive(Debug, Default)]
pub struct PoliceBox {
    drawn: Option<(MeshId, u32)>,
}

impl PoliceBox {
    /// Draws it as `stood` says for an eye at `eye`, or takes it away.
    pub fn draw(
        &mut self,
        engine: &mut Engine,
        loader: &mut AssetLoader,
        store: &RetailDatStore,
        stood: Option<Stood>,
        eye: Vec3,
    ) {
        let Some((s, mesh)) =
            stood.and_then(|s| Some((s, loader.pack_object(engine, store, SETUP, 0, None)?)))
        else {
            self.remove(engine);
            return;
        };
        let look = look(s.age, s.left);
        let foot = Vec3::from(s.at.translation);
        if look.open > 0.0 {
            Self::stand_portal(engine, loader, store, (foot, s.cell), look.open, eye);
        }
        if look.tall <= 0.0 {
            self.remove(engine);
            return;
        }
        let at = s.at
            * Affine3A::from_scale_rotation_translation(
                Vec3::new(look.wide, look.wide, look.tall),
                Quat::IDENTITY,
                Vec3::Z * MIDDLE * (1.0 - look.tall),
            );
        if self.drawn.is_some_and(|(m, _)| m != mesh) {
            self.remove(engine);
        }
        match self.drawn {
            Some((_, i)) => engine.scene.set_transform(i, at),
            None => {
                let new = Instance::at(mesh, at, s.number, s.cell);
                self.drawn = engine.scene.add_dynamic(new).ok().map(|i| (mesh, i));
            }
        }
        if let Some((_, i)) = self.drawn {
            engine.scene.set_sway(i, drawn_out(look.bent));
        }
        if look.wide > 0.5 {
            engine.clearings.push(foot.truncate().extend(CLEARING));
        }
        let lamps = loader.lamps_at(store, SETUP, &s.at, s.cell, s.number, false, true);
        engine.lamps.extend(lamps.into_iter().map(|mut l| {
            crate::appear::dim(&mut l, look.wide);
            l
        }));
    }

    /// Its portal at `foot` in its cell, `open` of it, turned to the eye.
    fn stand_portal(
        engine: &mut Engine,
        loader: &mut AssetLoader,
        store: &RetailDatStore,
        (foot, cell): (Vec3, u32),
        open: f32,
        eye: Vec3,
    ) {
        let Some(sprite) = engine
            .particles
            .assets
            .as_ref()
            .and_then(|a| crate::gates::picture_of(&**a, DUST))
        else {
            return;
        };
        crate::particles::prepare_sprite(engine, loader, store, sprite);
        let centre = foot + Vec3::Z * MIDDLE;
        let gate = Gate {
            centre,
            axis: (eye - centre).with_z(0.0).normalize_or(Vec3::Y),
            radius: RADIUS * open,
            base: foot.z,
            colour: COLOUR,
            heart: HEART,
            seed: SETUP.0,
            sprite: sprite.0,
            spread: 1.0,
        };
        engine.particles.stand_gate(&gate, cell, eye, open * open);
    }

    /// Takes it out of the scene.
    pub fn remove(&mut self, engine: &mut Engine) {
        if let Some((_, i)) = self.drawn.take() {
            engine.scene.remove_instance(i);
        }
    }
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// It starts and ends unseen with its portal shut, and stands whole and straight between.
    #[test]
    fn it_comes_stands_and_goes() {
        let stands = Look {
            open: 0.0,
            tall: 1.0,
            wide: 1.0,
            bent: 0.0,
        };
        for (age, left) in [(0.0, 308.0), (308.0, 0.0)] {
            let l = look(age, left);
            assert_eq!((l.open, l.tall, l.wide), (0.0, 0.0, 0.0));
        }
        for (age, left) in [(COMES, 304.0), (150.0, 158.0), (304.0, COMES)] {
            assert_eq!(look(age, left), stands);
        }
        assert_eq!(drawn_out(0.0), 0);
    }

    /// A server's box comes as it is made and goes as it is deleted, back from as far as it had
    /// come; one that stood there already is whole at once.
    #[test]
    fn a_servers_box_comes_and_goes_with_its_object() {
        let see = |c: &Called| {
            let (age, left) = c.times();
            look(age, left)
        };
        let mut c = Called::new(false);
        assert_eq!(see(&c).tall, 0.0);
        assert!(c.step(1.8));
        let part = see(&c);
        c.let_go();
        assert!(c.going());
        assert_eq!(see(&c), part);
        assert!(c.step(0.5));
        c.let_go();
        assert!(see(&c).tall < part.tall && !c.step(1.5));

        let mut c = Called::new(true);
        assert_eq!((see(&c).open, see(&c).wide), (0.0, 1.0));
        assert!(c.step(1e6));
        c.let_go();
        assert_eq!(see(&c).wide, 1.0);
        assert!(c.step(COMES - 0.1) && !c.step(0.2));
    }

    /// Cut in bands, a triangle keeps its area and its facing, and no piece spans two bands.
    #[test]
    fn its_model_is_cut_in_bands() {
        let at = |x: f32, z: f32| Vertex {
            position: [x, 0.0, z],
            ..Vertex::default()
        };
        let mut m = MeshData {
            vertices: vec![at(0.0, 0.0), at(1.0, 0.0), at(0.0, 2.3)],
            indices: vec![0, 1, 2],
            submeshes: vec![crate::asset::mesh::SubMesh {
                surface_index: 0,
                surface: None,
                sides: crate::asset::mesh::Sides::One,
                first_index: 0,
                index_count: 3,
            }],
            ..MeshData::default()
        };
        band(&mut m);
        assert_eq!(m.submeshes[0].index_count as usize, m.indices.len());
        let mut area = 0.0;
        for t in m.indices.as_chunks::<3>().0 {
            let p = [0, 1, 2].map(|k| m.vertices[t[k] as usize].position);
            let (u, v) = (
                [p[1][0] - p[0][0], p[1][2] - p[0][2]],
                [p[2][0] - p[0][0], p[2][2] - p[0][2]],
            );
            let twice = u[0] * v[1] - u[1] * v[0];
            assert!(twice > -1e-6, "{p:?}");
            area += twice / 2.0;
            let z = p.map(|q| q[2]);
            let tall = z.iter().copied().fold(f32::MIN, f32::max)
                - z.iter().copied().fold(f32::MAX, f32::min);
            assert!(tall < BAND + 1e-3, "{p:?}");
        }
        assert!((area - 1.15).abs() < 1e-3, "{area}");
    }

    /// It only ever grows as it comes: one motion, out of a portal that is open.
    #[test]
    fn it_comes_in_one_motion() {
        let mut before = look(0.0, 300.0);
        for i in 1..400_u16 {
            let l = look(f32::from(i) * 0.01, 300.0);
            assert!(l.tall >= before.tall && l.wide >= before.wide, "{i}: {l:?}");
            assert!(l.tall <= 0.0 || l.wide > 0.95 || l.open > 0.7, "{i}: {l:?}");
            before = l;
        }
    }
}
