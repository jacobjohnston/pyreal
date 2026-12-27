//! A model that wakes: dull until its object's state says otherwise, waking once, then glowing for
//! good. An ordinary model (`[[model]]`) whose nearest level's glTF animates its nodes.
//!
//! **The clips**, by name: `dull` (its first frame held; without it, `waking`'s), `waking`, which
//! makes the model one that wakes, and `glowing`, each channel of which loops at its own last key.
//! The nodes rest as `glowing` begins, which is what a client that reads no animations draws.
//!
//! **The glow** is one value from 0 to 1 for its materials' glow, its object's lights and its
//! particles, rising over `waking` between the seconds of its `extras.glow` (all of it without).
//! What hangs under a node of `extras.glows` shows by it too. A material that blends keeps its glow.
//!
//! **Pieces** are the nodes that move or glow, each named. A primitive is kept where it rests with
//! the piece it moves with, found in every level by name.

use glam::Mat4;

use crate::skin::{Clip, Rig, RigNode, UPRIGHT};

/// How far a model has woken.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum State {
    Dull,
    /// That many seconds into its waking.
    Waking(f32),
    /// That many seconds after it.
    Glowing(f32),
}

/// One node that moves or glows, and what hangs under it down to the next.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub name: String,
    node: u16,
    /// Undoes where its node rests, glTF's axes.
    from_rest: Mat4,
    /// Not drawn while dull, and shown by the glow.
    pub glows: bool,
}

/// A model's states.
#[derive(Debug, Clone, PartialEq)]
pub struct Waking {
    pub pieces: Vec<Piece>,
    rig: Rig,
    dull: Option<Clip>,
    waking: Clip,
    glowing: Option<Clip>,
    /// The seconds of the waking its glow rises between.
    glow: [f32; 2],
}

impl Waking {
    /// The states of a model of `nodes` (parents first), those of `glows` shown by the glow, moved
    /// by `clips`.
    ///
    /// # Errors
    /// No clip named `waking`, or a piece with no name of its own or that rests flattened.
    pub fn new(
        nodes: Vec<RigNode>,
        glows: &[bool],
        mut clips: Vec<Clip>,
        glow: Option<[f32; 2]>,
    ) -> Result<Self, String> {
        let mut take = |name: &str| {
            let k = clips.iter().position(|c| c.name == name)?;
            Some(clips.swap_remove(k))
        };
        let waking = take("waking").ok_or("no animation is named waking")?;
        let (dull, glowing) = (take("dull"), take("glowing"));
        let rig = Rig {
            nodes,
            joints: Vec::new(),
        };
        let mut moves = vec![false; rig.nodes.len()];
        for c in [&dull, &Some(waking.clone()), &glowing]
            .into_iter()
            .flatten()
            .flat_map(|c| &c.channels)
        {
            if let Some(m) = moves.get_mut(usize::from(c.node)) {
                *m = true;
            }
        }
        let rests = rig.globals(&rig.rest(), &[]);
        let mut shown_by_glow = vec![false; rig.nodes.len()];
        let mut pieces: Vec<Piece> = Vec::new();
        for (k, n) in rig.nodes.iter().enumerate() {
            let own = glows.get(k).copied().unwrap_or(false);
            shown_by_glow[k] = own || n.parent.is_some_and(|p| shown_by_glow[usize::from(p)]);
            if !own && !moves[k] {
                continue;
            }
            if n.name.is_empty() || pieces.iter().any(|p| p.name == n.name) {
                return Err(format!(
                    "node {:?} moves or glows, and has no name of its own",
                    n.name
                ));
            }
            if rests[k].determinant().abs() < 1e-9 {
                return Err(format!("node {:?} rests flattened to nothing", n.name));
            }
            pieces.push(Piece {
                name: n.name.clone(),
                node: u16::try_from(k).map_err(|_| "too many nodes")?,
                from_rest: rests[k].inverse(),
                glows: shown_by_glow[k],
            });
        }
        let glow = glow.unwrap_or([0.0, waking.duration]);
        Ok(Self {
            pieces,
            rig,
            dull,
            waking,
            glowing,
            glow,
        })
    }

    /// The piece a primitive under the nodes named `under` (nearest first) moves with.
    #[must_use]
    pub fn piece_of(&self, under: &[String]) -> Option<u16> {
        under.iter().find_map(|n| {
            let k = self.pieces.iter().position(|p| p.name == *n)?;
            u16::try_from(k).ok()
        })
    }

    /// Seconds its waking takes.
    #[must_use]
    pub fn seconds(&self) -> f32 {
        self.waking.duration
    }

    /// `state` `dt` seconds on: a waking ends glowing.
    #[must_use]
    pub fn step(&self, state: State, dt: f32) -> State {
        match state {
            State::Dull => State::Dull,
            State::Waking(t) if t + dt < self.seconds() => State::Waking(t + dt),
            State::Waking(t) => State::Glowing(t + dt - self.seconds()),
            State::Glowing(t) => State::Glowing(t + dt),
        }
    }

    /// How much it glows, 0 to 1.
    #[must_use]
    pub fn glow(&self, state: State) -> f32 {
        match state {
            State::Dull => 0.0,
            State::Glowing(_) => 1.0,
            State::Waking(t) => {
                let [from, to] = self.glow;
                let x = ((t - from) / (to - from).max(1e-3)).clamp(0.0, 1.0);
                x * x * (3.0 - 2.0 * x)
            }
        }
    }

    /// How each piece has moved from where it rests, model space with height up.
    pub fn pose(&self, state: State, out: &mut Vec<Mat4>) {
        let mut locals = self.rig.rest();
        match state {
            State::Dull => self
                .dull
                .as_ref()
                .unwrap_or(&self.waking)
                .sample(0.0, &mut locals),
            State::Waking(t) => self.waking.sample(t, &mut locals),
            State::Glowing(t) => {
                if let Some(c) = &self.glowing {
                    c.sample_looped(t, &mut locals);
                }
            }
        }
        let globals = self.rig.globals(&locals, &[]);
        out.clear();
        out.extend(
            self.pieces
                .iter()
                .map(|p| UPRIGHT * globals[usize::from(p.node)] * p.from_rest * UPRIGHT.inverse()),
        );
    }
}

#[cfg(test)]
mod tests {
    use glam::Vec3;

    use super::*;
    use crate::packed::{self, PackedFile};
    use crate::ArtPack;

    /// A triangle at the foot, another under `globe`, which rests 2 m up and wakes from 1 m up in
    /// two seconds, and a third under `runes`, a child of it that glows; the glow rises in the
    /// waking's second second. The coarser level has the globe alone, and no animations.
    fn model(level: usize) -> String {
        let nodes = if level == 0 {
            r#"{"mesh": 0, "children": [1]},
               {"name": "globe", "mesh": 0, "translation": [0, 2, 0], "children": [2]},
               {"name": "runes", "mesh": 0, "extras": {"glows": true}}"#
        } else {
            r#"{"mesh": 0, "children": [1]}, {"name": "globe", "mesh": 0, "translation": [0, 2, 0]}"#
        };
        let animations = if level == 0 {
            r#", "animations": [
                {"name": "waking", "extras": {"glow": [1, 2]},
                 "samplers": [{"input": 1, "output": 2}],
                 "channels": [{"sampler": 0, "target": {"node": 1, "path": "translation"}}]},
                {"name": "glowing",
                 "samplers": [{"input": 1, "output": 3}],
                 "channels": [{"sampler": 0, "target": {"node": 1, "path": "translation"}}]}]"#
        } else {
            ""
        };
        format!(
            r#"{{"asset": {{"version": "2.0"}}, "scenes": [{{"nodes": [0]}}], "nodes": [{nodes}],
            "meshes": [{{"primitives": [{{"attributes": {{"POSITION": 0}}}}]}}],
            "buffers": [{{"uri": "tri.bin", "byteLength": 92}}],
            "bufferViews": [{{"buffer": 0, "byteLength": 92}}],
            "accessors": [
                {{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}},
                {{"bufferView": 0, "byteOffset": 36, "componentType": 5126, "count": 2, "type": "SCALAR"}},
                {{"bufferView": 0, "byteOffset": 44, "componentType": 5126, "count": 2, "type": "VEC3"}},
                {{"bufferView": 0, "byteOffset": 68, "componentType": 5126, "count": 2, "type": "VEC3"}}
            ]{animations}}}"#
        )
    }

    const MANIFEST: &str = r#"
        [pack]
        name = "waking"
        format = 1

        [[model]]
        id = "0x0200187F"
        author = "a"
        tool = "t"
        license = "CC0-1.0"
        [[model.lod]]
        file = "near.gltf"
        distance = 25.0
        [[model.lod]]
        file = "far.gltf"
    "#;

    /// The pack's folder, `near` its nearest level.
    fn folder(name: &str, near: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("pyreal-waking-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        let floats: [f32; 23] = [
            0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, // the triangle
            0.0, 2.0, // seconds
            0.0, 1.0, 0.0, 0.0, 2.0, 0.0, // woken from 1 m up
            0.0, 2.0, 0.0, 0.0, 3.0, 0.0, // then rising
        ];
        let bin: Vec<u8> = floats.iter().flat_map(|f| f.to_le_bytes()).collect();
        for (file, bytes) in [
            ("tri.bin", bin.as_slice()),
            ("near.gltf", near.as_bytes()),
            ("far.gltf", model(1).as_bytes()),
            ("manifest.toml", MANIFEST.as_bytes()),
        ] {
            std::fs::write(dir.join(file), bytes).expect("written");
        }
        dir
    }

    fn height(w: &Waking, state: State) -> f32 {
        let mut pose = Vec::new();
        w.pose(state, &mut pose);
        // Where the globe, which rests 2 m up, stands.
        pose[0].transform_point3(Vec3::Z * 2.0).z
    }

    #[test]
    fn a_models_states_are_read_and_its_pieces_found_in_each_level() {
        let dir = folder("read", &model(0));
        let pack = ArtPack::open_dir(&dir).expect("a pack");
        assert!(pack.problems.is_empty(), "{:?}", pack.problems);
        let m = &pack.models[0];
        let w = m.waking.as_ref().expect("a model that wakes");
        let pieces: Vec<_> = w
            .pieces
            .iter()
            .map(|p| (p.name.as_str(), p.glows))
            .collect();
        assert_eq!(pieces, [("globe", false), ("runes", true)]);
        let of = |level: usize| {
            let mut p: Vec<_> = m.lods[level].primitives.iter().map(|p| p.piece).collect();
            p.sort_unstable();
            p
        };
        assert_eq!(of(0), [None, Some(0), Some(1)]);
        assert_eq!(of(1), [None, Some(0)]);
        // Kept where it rests, for a client that reads no animations.
        let top = m.lods[1]
            .primitives
            .iter()
            .find(|p| p.piece == Some(0))
            .map(|p| {
                let (v, _) = p.vertices.as_chunks::<{ crate::VERTEX_FLOATS }>();
                v.iter().map(|v| v[2]).fold(0.0, f32::max)
            });
        assert_eq!(top, Some(3.0));
        std::fs::remove_dir_all(&dir).expect("cleared");
    }

    #[test]
    fn the_globe_rises_as_it_wakes_and_then_goes_round_its_glowing() {
        let dir = folder("states", &model(0));
        let pack = ArtPack::open_dir(&dir).expect("a pack");
        let w = pack.models[0].waking.clone().expect("a model that wakes");
        let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-4, "{a} is not {b}");
        near(height(&w, State::Dull), 1.0);
        near(height(&w, State::Waking(1.0)), 1.5);
        near(height(&w, State::Glowing(0.0)), 2.0);
        near(height(&w, State::Glowing(1.0)), 2.5);
        near(height(&w, State::Glowing(3.0)), 2.5);
        for (state, glow) in [
            (State::Dull, 0.0),
            (State::Waking(1.0), 0.0),
            (State::Waking(1.5), 0.5),
            (State::Waking(2.0), 1.0),
            (State::Glowing(9.0), 1.0),
        ] {
            near(w.glow(state), glow);
        }
        assert_eq!(w.step(State::Dull, 9.0), State::Dull);
        assert_eq!(w.step(State::Waking(0.5), 1.0), State::Waking(1.5));
        assert_eq!(w.step(State::Waking(1.5), 1.0), State::Glowing(0.5));
        std::fs::remove_dir_all(&dir).expect("cleared");
    }

    #[test]
    fn the_states_survive_packing() {
        let dir = folder("packed", &model(0));
        let packed = packed::pack(
            MANIFEST,
            &mut |p| std::fs::read(dir.join(p)).map_err(|e| e.to_string()),
            packed::COMPRESSED,
        )
        .expect("packed");
        let file = PackedFile::from_storage("test.dat", Box::new(packed.bytes)).expect("opened");
        let (read, own) = (
            ArtPack::from_packed(&file).expect("read"),
            ArtPack::open_dir(&dir).expect("a pack"),
        );
        assert_eq!(read.hash, own.hash);
        assert_eq!(read.models[0].waking, own.models[0].waking);
        assert!(read.models[0].waking.is_some());
        std::fs::remove_dir_all(&dir).expect("cleared");
    }

    /// A moving node with no name has no part in the coarser level: the model is drawn as it rests.
    #[test]
    fn a_model_whose_states_do_not_read_is_drawn_whole() {
        let dir = folder("nameless", &model(0).replace(r#""name": "globe", "#, ""));
        let pack = ArtPack::open_dir(&dir).expect("a pack");
        let m = &pack.models[0];
        assert!(m.waking.is_none());
        assert!(m.lods[0].primitives.iter().all(|p| p.piece.is_none()));
        assert_eq!(m.lods[0].primitives.len(), 3);
        assert!(
            pack.problems
                .iter()
                .any(|p| p.contains("no name of its own")),
            "{:?}",
            pack.problems
        );
        std::fs::remove_dir_all(&dir).expect("cleared");
    }
}
