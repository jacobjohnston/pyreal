//! Objects drawn as a pack model that wakes ([`pyreal_art_pack::waking`]): its still part drawn
//! as any whole model is, and each piece that moves or glows an instance of its own, posed by how
//! far the object has woken. Nothing here says why an object wakes; its caller does.

use std::sync::Arc;

use glam::{Affine3A, Mat4};
pub use pyreal_art_pack::waking::{State, Waking};

use crate::appear::show_word;
use crate::scene::{Instance, MeshId};
use crate::Engine;

/// A model that wakes, in the pools ([`crate::world::AssetLoader::pack_waking`]).
#[derive(Debug, Clone)]
pub struct WakingMeshes {
    pub model: Arc<Waking>,
    /// What stands still.
    pub still: MeshId,
    /// Each of [`Waking::pieces`].
    pub pieces: Arc<[Option<MeshId>]>,
}

/// One object's pieces and how far it has woken.
#[derive(Debug)]
pub struct Woken {
    pub state: State,
    glow: f32,
    instances: Vec<Option<u32>>,
    poses: Vec<Mat4>,
}

impl Woken {
    /// An object first drawn: glowing already when `awake`.
    #[must_use]
    pub fn new(awake: bool) -> Self {
        Self {
            state: if awake {
                State::Glowing(0.0)
            } else {
                State::Dull
            },
            glow: f32::from(u8::from(awake)),
            instances: Vec::new(),
            poses: Vec::new(),
        }
    }

    /// Follows its object `dt` seconds on: one that is `awake` glows, waking first where it was
    /// `seen` to be woken; one that is not is dull.
    pub fn follow(&mut self, model: &Waking, awake: bool, seen: bool, dt: f32) {
        let state = match (self.state, awake) {
            (_, false) => State::Dull,
            (State::Dull, true) if seen => State::Waking(0.0),
            (State::Dull, true) => State::Glowing(0.0),
            (s, true) => model.step(s, dt),
        };
        self.set(model, state);
    }

    /// Puts it at `state`.
    pub fn set(&mut self, model: &Waking, state: State) {
        self.state = state;
        self.glow = model.glow(state);
    }

    /// How much it glows, 0 to 1.
    #[must_use]
    pub fn glow(&self) -> f32 {
        self.glow
    }

    /// Draws `meshes`' pieces with the object at `frame`, numbered `object`, with cell word
    /// `word` and `left_out` of it left out as it comes into view.
    pub fn draw(
        &mut self,
        engine: &mut Engine,
        meshes: &WakingMeshes,
        frame: Affine3A,
        (object, word, left_out): (u32, u32, f32),
    ) {
        let glow = self.glow;
        meshes.model.pose(self.state, &mut self.poses);
        self.instances.resize(meshes.pieces.len(), None);
        for (k, mesh) in meshes.pieces.iter().enumerate() {
            let shown = if meshes.model.pieces[k].glows {
                glow
            } else {
                1.0
            };
            let Some(mesh) = mesh.filter(|_| shown > 0.0) else {
                if let Some(i) = self.instances[k].take() {
                    engine.scene.remove_instance(i);
                }
                continue;
            };
            let at = frame * Affine3A::from_mat4(self.poses[k]);
            let i = match self.instances[k] {
                Some(i) => {
                    engine.scene.set_transform(i, at);
                    engine.scene.set_cell(i, word);
                    i
                }
                None => match engine
                    .scene
                    .add_dynamic(Instance::at(mesh, at, object, word))
                {
                    Ok(i) => i,
                    Err(_) => continue,
                },
            };
            self.instances[k] = Some(i);
            let out = 1.0 - (1.0 - left_out) * shown;
            engine.scene.set_sway(i, show_word(out, glow));
        }
    }

    /// Its pieces' instances.
    pub fn instances(&self) -> impl Iterator<Item = u32> + '_ {
        self.instances.iter().flatten().copied()
    }

    /// Takes its pieces out of the scene.
    pub fn remove(&mut self, engine: &mut Engine) {
        for i in self.instances.drain(..).flatten() {
            engine.scene.remove_instance(i);
        }
    }
}
