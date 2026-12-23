//! The art pack a world's server serves, drawn over the base pack while that world is the one
//! started ([`pyreal_client_runtime::served_pack`] fetches and checks it): opened on a thread of its
//! own as a pack other than the built-in one, so it gives creatures no bodies, matters, kept
//! weenies or models, and dropped the moment another world starts. A pack `PYREAL_ART_PACK`
//! forces, or one the player chose, is drawn in its place.

use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};

use pyreal_client_runtime::served_pack::{PackState, WorldPack};
use pyreal_scene::art_pack::packed::added_pack_problem;
use pyreal_scene::gpu::EnginePack;

/// The served pack at `path` opened over `base`, as a pack other than the built-in one.
///
/// # Errors
/// It will not open.
pub fn open_served(
    path: &Path,
    base: Option<&pyreal_scene::art_pack::ArtPack>,
) -> Result<EnginePack, String> {
    if let Some(e) = added_pack_problem(path) {
        return Err(e);
    }
    EnginePack::open_over(path, base, true)
}

/// What [`Served::step`] asks of the frame.
#[derive(Debug, PartialEq)]
enum Step<T> {
    /// Open the pack at this path.
    Open(PathBuf),
    /// Draw this pack.
    Draw(T),
    /// Draw the base pack alone.
    Drop,
}

/// A world, its pack's hash, and the pack opening.
type Opening<T> = (String, String, mpsc::Receiver<Result<T, String>>);

/// Which world's pack is drawn, and the one opening.
struct Served<T> {
    /// The world and the hash of the pack drawn.
    drawn: Option<(String, String)>,
    /// The world and hash of the pack opening.
    opening: Option<Opening<T>>,
    /// A pack that would not open, not opened again.
    failed: Option<(String, String)>,
}

impl<T> Default for Served<T> {
    fn default() -> Self {
        Self {
            drawn: None,
            opening: None,
            failed: None,
        }
    }
}

impl<T> Served<T> {
    /// What to do now the world's pack stands at `now`.
    fn step(&mut self, now: &WorldPack) -> Option<Step<T>> {
        let ready = match &now.state {
            PackState::Ready { path, sha256 } => Some((path, sha256)),
            _ => None,
        };
        let is_now = |w: &str, sha: &str| now.world == w && ready.is_some_and(|(_, s)| s == sha);
        if let Some((w, sha, done)) = &self.opening {
            if !is_now(w, sha) {
                // Opened for a world no longer started: it lands nowhere.
                self.opening = None;
            } else {
                match done.try_recv() {
                    Err(mpsc::TryRecvError::Empty) => return None,
                    Ok(Ok(pack)) => {
                        self.drawn = Some((w.clone(), sha.clone()));
                        self.opening = None;
                        return Some(Step::Draw(pack));
                    }
                    Ok(Err(e)) => {
                        tracing::warn!("the art pack the world serves would not open: {e}");
                        self.failed = Some((w.clone(), sha.clone()));
                        self.opening = None;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        tracing::warn!("the art pack the world serves could not be read");
                        self.failed = Some((w.clone(), sha.clone()));
                        self.opening = None;
                    }
                }
            }
        }
        if let Some((w, sha)) = &self.drawn {
            // The same world started again keeps its pack while its status is read.
            let keep = now.world == *w
                && match &now.state {
                    PackState::Asking => true,
                    PackState::Ready { sha256, .. } => sha256 == sha,
                    PackState::None
                    | PackState::Offered(_)
                    | PackState::Fetching
                    | PackState::Refused(_) => false,
                };
            if !keep {
                self.drawn = None;
                return Some(Step::Drop);
            }
        }
        let (path, sha) = ready?;
        let wanted = Some((now.world.clone(), sha.clone()));
        if self.drawn == wanted || self.failed == wanted || self.opening.is_some() {
            return None;
        }
        Some(Step::Open(path.clone()))
    }

    fn started(&mut self, now: &WorldPack, done: mpsc::Receiver<Result<T, String>>) {
        if let PackState::Ready { sha256, .. } = &now.state {
            self.opening = Some((now.world.clone(), sha256.clone(), done));
        }
    }

    /// Whether a served pack is drawn.
    fn drawing(&self) -> bool {
        self.drawn.is_some()
    }

    /// Whether the world's pack, standing at `now`, is still to be drawn: asked for, or ready and
    /// not yet drawn. One that would not open is not waited for.
    fn waiting(&self, now: &WorldPack) -> bool {
        match &now.state {
            PackState::Asking => true,
            PackState::Ready { sha256, .. } => {
                let this = Some((now.world.clone(), sha256.clone()));
                self.drawn != this && self.failed != this
            }
            // One the player is asked about, or accepted, is drawn when it comes.
            PackState::None
            | PackState::Offered(_)
            | PackState::Fetching
            | PackState::Refused(_) => false,
        }
    }
}

/// How long character select waits for a world's status and pack before it is shown without
/// them: the pack is drawn when it comes.
const ASK_MOST: std::time::Duration = std::time::Duration::from_secs(10);

/// The desktop's side of served packs.
#[derive(Default)]
pub struct ServedPacks {
    served: Served<EnginePack>,
    /// The world whose status and pack are being asked for, and since when.
    asking: Option<(String, std::time::Instant)>,
}

impl std::fmt::Debug for ServedPacks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServedPacks")
            .field("drawn", &self.served.drawn)
            .finish_non_exhaustive()
    }
}

impl ServedPacks {
    /// One frame's part. `other` is a pack forced or chosen, drawn in a served pack's place.
    /// The world's pack opens once the base pack has, off the frame, and character select waits
    /// ([`pyreal_client_runtime::app::HostState::loading`]) while the packs are made ready.
    pub fn step(&mut self, app: &mut crate::app::App, other: bool) {
        let base_opening = app.renderer_mut().packs_opening();
        let now = if other {
            WorldPack::default()
        } else {
            app.served_pack
                .lock()
                .map(|s| s.clone())
                .unwrap_or_default()
        };
        match self.served.step(&now) {
            None => {}
            Some(Step::Drop) => {
                tracing::info!("the world's art pack is no longer drawn: the base pack alone");
                if !other {
                    app.renderer_mut().use_art_pack(None);
                }
            }
            Some(Step::Draw(pack)) => {
                tracing::info!(
                    "the art pack {} ({}) the world serves is drawn over the base pack",
                    pack.pack.name,
                    pack.pack.hash
                );
                app.renderer_mut().use_art_pack(Some(Arc::new(pack)));
            }
            // Opened over the base pack once it has opened, so the frame never waits for it.
            Some(Step::Open(_)) if base_opening => {}
            Some(Step::Open(path)) => {
                let base = app.renderer_mut().base_pack();
                let (tx, rx) = mpsc::channel();
                let spawned = std::thread::Builder::new()
                    .name("served-pack-open".into())
                    .spawn(move || {
                        let _ = tx.send(open_served(&path, base.as_deref()));
                    });
                match spawned {
                    Ok(_) => self.served.started(&now, rx),
                    Err(e) => tracing::warn!("the art pack the world serves is not opened: {e}"),
                }
            }
        }
        let loading = app.in_session() && self.loading(&now, base_opening, other);
        app.set_loading(loading);
    }

    /// Whether the packs the session's world is drawn with are still being made ready: the base
    /// pack opening, or the world's own pack asked for (for at most [`ASK_MOST`]), checked or
    /// opening.
    fn loading(&mut self, now: &WorldPack, base_opening: bool, other: bool) -> bool {
        let asked_long = match (&now.state, &self.asking) {
            (PackState::Asking, Some((w, since))) if *w == now.world => since.elapsed() > ASK_MOST,
            (PackState::Asking, _) => {
                self.asking = Some((now.world.clone(), std::time::Instant::now()));
                false
            }
            _ => {
                self.asking = None;
                false
            }
        };
        base_opening || (!other && !asked_long && self.served.waiting(now))
    }

    /// Whether a served pack is drawn.
    #[must_use]
    pub fn drawing(&self) -> bool {
        self.served.drawing()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world(name: &str, state: PackState) -> WorldPack {
        WorldPack {
            world: name.to_owned(),
            state,
        }
    }

    fn ready(sha: &str) -> PackState {
        PackState::Ready {
            path: PathBuf::from(format!("/cache/{sha}.dat")),
            sha256: sha.to_owned(),
        }
    }

    fn open_and_draw(s: &mut Served<u32>, now: &WorldPack, pack: u32) {
        assert!(matches!(s.step(now), Some(Step::Open(_))));
        let (tx, rx) = mpsc::channel();
        s.started(now, rx);
        assert_eq!(s.step(now), None, "still opening");
        tx.send(Ok(pack)).unwrap();
        assert_eq!(s.step(now), Some(Step::Draw(pack)));
    }

    /// A world's pack is drawn for that world, kept while the same world starts again, and
    /// dropped the moment another world starts, before that world's pack is even asked for.
    #[test]
    fn a_second_world_never_gets_the_first_worlds_pack() {
        let mut s = Served::<u32>::default();
        let a = world("127.0.0.1:9000", ready("aaaa"));
        open_and_draw(&mut s, &a, 1);
        assert_eq!(s.step(&a), None);
        assert_eq!(s.step(&world("127.0.0.1:9000", PackState::Asking)), None);
        assert_eq!(s.step(&a), None, "the same pack again is not opened again");

        let b = world("127.0.0.1:9010", PackState::Asking);
        assert_eq!(s.step(&b), Some(Step::Drop));
        assert!(!s.drawing());
        assert_eq!(s.step(&b), None);
        assert_eq!(s.step(&world("127.0.0.1:9010", PackState::None)), None);
        let b = world("127.0.0.1:9010", ready("bbbb"));
        open_and_draw(&mut s, &b, 2);
    }

    /// A pack still opening when another world starts lands nowhere.
    #[test]
    fn a_pack_opening_for_a_world_left_lands_nowhere() {
        let mut s = Served::<u32>::default();
        let a = world("a:1", ready("aaaa"));
        assert!(matches!(s.step(&a), Some(Step::Open(_))));
        let (tx, rx) = mpsc::channel();
        s.started(&a, rx);
        let b = world("b:2", PackState::Asking);
        assert_eq!(s.step(&b), None);
        assert!(tx.send(Ok(1)).is_err(), "the opening was let go");
        assert_eq!(s.step(&b), None);
        assert!(!s.drawing());
    }

    /// A pack refused, or changed for one that will not open, leaves the base pack alone.
    #[test]
    fn a_refused_or_broken_pack_leaves_the_base_pack() {
        let mut s = Served::<u32>::default();
        let a = world("a:1", ready("aaaa"));
        open_and_draw(&mut s, &a, 1);
        let refused = world("a:1", PackState::Refused("too large".into()));
        assert_eq!(s.step(&refused), Some(Step::Drop));
        let b = world("a:1", ready("bbbb"));
        assert!(matches!(s.step(&b), Some(Step::Open(_))));
        let (tx, rx) = mpsc::channel();
        s.started(&b, rx);
        tx.send(Err("broken".into())).unwrap();
        assert_eq!(s.step(&b), None);
        assert_eq!(s.step(&b), None, "not opened again");
        assert!(!s.drawing());
    }

    /// Character select waits while the world's pack is asked for, checked and opening, and no
    /// longer once it is drawn, would not open, or the world serves none.
    #[test]
    fn character_select_waits_for_the_worlds_pack_until_it_is_drawn_or_fails() {
        let mut s = Served::<u32>::default();
        assert!(s.waiting(&world("a:1", PackState::Asking)));
        assert!(!s.waiting(&world("a:1", PackState::None)));
        assert!(!s.waiting(&world("a:1", PackState::Fetching)));
        assert!(!s.waiting(&world("a:1", PackState::Refused("too large".into()))));
        let a = world("a:1", ready("aaaa"));
        assert!(s.waiting(&a));
        open_and_draw(&mut s, &a, 1);
        assert!(!s.waiting(&a), "drawn");
        let b = world("a:1", ready("bbbb"));
        assert!(s.waiting(&b), "a new pack for the same world");
        assert_eq!(s.step(&b), Some(Step::Drop));
        assert!(matches!(s.step(&b), Some(Step::Open(_))));
        let (tx, rx) = mpsc::channel();
        s.started(&b, rx);
        tx.send(Err("broken".into())).unwrap();
        assert_eq!(s.step(&b), None);
        assert!(!s.waiting(&b), "would not open");
    }

    /// The base pack opening holds character select whatever the world serves; a pack forced or
    /// chosen leaves the world's own out of it.
    #[test]
    fn character_select_waits_for_the_base_pack_and_not_for_a_pack_drawn_in_the_worlds_place() {
        let mut p = ServedPacks::default();
        let none = world("a:1", PackState::None);
        assert!(p.loading(&none, true, false));
        assert!(!p.loading(&none, false, false));
        let asking = world("a:1", PackState::Asking);
        assert!(p.loading(&asking, false, false));
        assert!(
            !p.loading(&asking, false, true),
            "a pack drawn in its place"
        );
        assert!(
            p.loading(&asking, true, true),
            "the base pack still opening"
        );
    }

    fn folder(name: &str, manifest: &str, files: &[(&str, &[u8])]) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("pyreal-served-packs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("b")).unwrap();
        std::fs::write(dir.join(pyreal_scene::art_pack::MANIFEST_FILE), manifest).unwrap();
        for (p, bytes) in files {
            std::fs::write(dir.join(p), bytes).unwrap();
        }
        dir
    }

    /// A served pack's creature art is never drawn: its bodies, matters and kept weenies are
    /// passed over for the base pack's, and its models are marked as no creature's.
    #[test]
    fn a_served_packs_creature_art_is_ignored() {
        use pyreal_art_pack::skin;
        let (json, bin) = skin::write_gltf(&skin::sample_body(0.5, [1.0; 4]), "body.bin");
        let matter = |clear: f32| {
            format!(
                "[[variant.matter]]\nsetup = \"0x02000925\"\nclear = {clear}\n\
                 author = \"a\"\ntool = \"t\"\nlicense = \"CC0-1.0\"\n"
            )
        };
        let served = folder(
            "served",
            &format!(
                "[pack]\nname = \"Served\"\nformat = 1\n[keep]\nweenies = [7]\n\
                 [[skin]]\nsetup = \"0x02000001\"\nfile = \"b/body.gltf\"\n\
                 clips = {{ walk = \"Sway\" }}\nauthor = \"a\"\ntool = \"t\"\nlicense = \"CC0-1.0\"\n{}",
                matter(0.6)
            ),
            &[("b/body.gltf", json.as_bytes()), ("b/body.bin", &bin)],
        );
        let base_dir = folder(
            "base",
            &format!("[pack]\nname = \"Base\"\nformat = 1\n{}", matter(0.2)),
            &[],
        );
        let alone = pyreal_engine::pack::ArtPack::open_path(&served).expect("the pack opens");
        assert_eq!(alone.skins.len(), 1, "it holds a body");
        assert!(!alone.matters.is_empty() && !alone.keep.is_empty());
        let base = pyreal_engine::pack::ArtPack::open_path(&base_dir).expect("the base opens");
        let drawn = open_served(&served, Some(&base)).expect("opens over the base");
        assert!(drawn.pack.skins.is_empty(), "no body from the served pack");
        assert!(drawn.pack.keep.is_empty(), "no kept weenie from it");
        let clear: Vec<Option<f32>> = drawn.pack.matters.iter().map(|m| m.matter.clear).collect();
        assert_eq!(clear, [Some(0.2)], "the base's matter alone");
        assert_eq!(
            drawn.pack.added,
            drawn.pack.models.len() - base.models.len()
        );
        let without_base = open_served(&served, None).expect("opens alone");
        assert!(without_base.pack.skins.is_empty() && without_base.pack.matters.is_empty());
        for d in [served, base_dir] {
            let _ = std::fs::remove_dir_all(d);
        }
    }
}
