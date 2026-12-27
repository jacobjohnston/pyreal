//! Popped-out windows: each a surface of its own on the game's device, its picture drawn with the
//! overlay's uploads and pipelines once the game window's frame is done, over black, into a target
//! set aside from the game window's ([`pyreal_engine::overlay::Overlay::swap_target`]).
//!
//! A window is drawn when its picture changes, and now and then besides, never faster than
//! `LEAST` apart: it does not wait on its display, and a game running at hundreds of frames a
//! second does not present it as often. One showing a preview space is drawn more often
//! (`MOVING`): its list does not say when the figure in it changes.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use pyreal_client_contract::overlay::{
    OverlayItem, OverlayMaterial, OverlayTexture, PopoutPicture, PreviewSpace,
};
use pyreal_client_contract::window::PopoutWindow;
use pyreal_engine::overlay::{Blend, Overlay, Sampling, Target, Vertex};
use pyreal_engine::Gpu;

/// The least time between two draws of one window.
pub const LEAST: Duration = Duration::from_millis(15);

/// A window whose picture has not changed is drawn again after this long, for a picture replaced
/// under a key it already used and for a window the system let the old frame of go.
pub const REFRESH: Duration = Duration::from_secs(1);

/// A window showing a preview space is drawn again after this long.
pub const MOVING: Duration = Duration::from_millis(100);

/// Draws a preview space as big as asked, for a popped-out window that shows one.
pub(crate) type Previewer<'a> =
    dyn FnMut(PreviewSpace, (u32, u32)) -> Option<wgpu::TextureView> + 'a;

/// What a window was last drawn with.
#[derive(Debug)]
struct Drawn {
    items: Vec<OverlayItem>,
    shown: bool,
    at: Instant,
}

/// Whether a window showing `items`, on screen when `shown`, is drawn at `now`, having last been
/// drawn as `drawn`.
fn due(drawn: Option<&Drawn>, items: &[OverlayItem], shown: bool, now: Instant) -> bool {
    drawn.is_none_or(|d| {
        let since = now.saturating_duration_since(d.at);
        let rest = if items
            .iter()
            .any(|i| matches!(i, OverlayItem::Preview { .. }))
        {
            MOVING
        } else {
            REFRESH
        };
        since >= LEAST && (since >= rest || d.shown != shown || d.items != items)
    })
}

#[derive(Debug)]
struct Pane {
    surface: wgpu::Surface<'static>,
    window: PopoutWindow,
    format: wgpu::TextureFormat,
    /// The size the surface is configured at.
    configured: Option<(u32, u32)>,
    items: Vec<OverlayItem>,
    drawn: Option<Drawn>,
    target: Target,
}

/// The popped-out windows' surfaces.
#[derive(Debug, Default)]
pub(crate) struct Popouts {
    /// By window id, drawn in the ids' order.
    panes: BTreeMap<u32, Pane>,
    /// Windows no surface could be made for, not tried again until they are left out.
    failed: BTreeSet<u32>,
    /// Those not yet said ([`Popouts::take_failures`]).
    unsaid: Vec<u32>,
}

impl Popouts {
    /// What each window shows from now on. A window left out has its surface dropped here, before
    /// its host closes it.
    pub(crate) fn set(&mut self, gpu: &Gpu, pictures: Vec<PopoutPicture>) {
        let named: BTreeSet<u32> = pictures.iter().map(|p| p.window.id).collect();
        self.panes.retain(|id, _| named.contains(id));
        self.failed.retain(|id| named.contains(id));
        for PopoutPicture { window, items } in pictures {
            // Another window under the same name: its surface is made again.
            if self
                .panes
                .get(&window.id)
                .is_some_and(|p| p.window.handles.window != window.handles.window)
            {
                self.panes.remove(&window.id);
            }
            if let Some(pane) = self.panes.get_mut(&window.id) {
                pane.window = window;
                pane.items = items;
                continue;
            }
            if self.failed.contains(&window.id) {
                continue;
            }
            let made = gpu
                .surface_for(window.target.clone())
                .map_err(|e| e.to_string())
                .and_then(|surface| {
                    let caps = surface.get_capabilities(&gpu.adapter);
                    if caps.formats.is_empty() {
                        Err("the graphics card cannot present to it".to_owned())
                    } else {
                        Ok((surface, caps))
                    }
                });
            match made {
                Ok((surface, caps)) => {
                    let format = crate::gpu::output_format(&caps, false);
                    tracing::info!(
                        "popped-out window {}: a {format:?} surface {}x{}",
                        window.id,
                        window.size.0,
                        window.size.1
                    );
                    self.panes.insert(
                        window.id,
                        Pane {
                            surface,
                            window,
                            format,
                            configured: None,
                            items,
                            drawn: None,
                            target: Target::default(),
                        },
                    );
                }
                Err(e) => {
                    tracing::warn!("popped-out window {} cannot be drawn on: {e}", window.id);
                    self.failed.insert(window.id);
                    self.unsaid.push(window.id);
                }
            }
        }
    }

    /// The windows no surface could be made for since the last call.
    pub(crate) fn take_failures(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.unsaid)
    }

    /// Whether any window is there to be drawn on.
    pub(crate) fn drawing(&self) -> bool {
        self.panes
            .values()
            .any(|p| p.window.size.0 > 0 && p.window.size.1 > 0)
    }

    /// Whether window `id` has had a frame presented since its surface was made.
    pub(crate) fn presented(&self, id: u32) -> bool {
        self.panes.get(&id).is_some_and(|p| p.drawn.is_some())
    }

    /// Each window that is due drawn and presented. `overlay`'s frame list is used up, so this
    /// runs once the game window's frame is done with it; `presenting` is held over each
    /// surface's calls, as the game window's are.
    pub(crate) fn draw(
        &mut self,
        gpu: &Gpu,
        overlay: &mut Overlay,
        keys: &BTreeMap<OverlayTexture, u64>,
        presenting: &Mutex<()>,
        preview: &mut Previewer<'_>,
    ) {
        for pane in self.panes.values_mut() {
            let size = pane.window.size;
            let now = Instant::now();
            if size.0 == 0
                || size.1 == 0
                || !due(pane.drawn.as_ref(), &pane.items, pane.window.shown, now)
            {
                continue;
            }
            let _held = presenting
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if pane.configured != Some(size) {
                let caps = pane.surface.get_capabilities(&gpu.adapter);
                let mut config = crate::gpu::surface_configuration(&caps, pane.format, size, false);
                // The newest picture at each refresh, with no wait for it: a second window that
                // waited on its display would hold the game's frames to it.
                if caps.present_modes.contains(&wgpu::PresentMode::Mailbox) {
                    config.present_mode = wgpu::PresentMode::Mailbox;
                }
                pane.surface.configure(&gpu.device, &config);
                pane.configured = Some(size);
            }
            let frame = match pane.surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(f)
                | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
                wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                    pane.configured = None;
                    continue;
                }
                // Hidden or busy: the next frame tries again.
                _ => continue,
            };
            let view = frame.texture.create_view(&Default::default());
            draw_picture(
                gpu,
                overlay,
                keys,
                (&pane.items, size),
                &mut pane.target,
                (&view, pane.format),
                preview,
            );
            gpu.queue.present(frame);
            pane.drawn = Some(Drawn {
                items: pane.items.clone(),
                shown: pane.window.shown,
                at: now,
            });
        }
    }
}

/// `picture`, its batches and its size, drawn into `target` and laid over black on `to` (a view
/// and its format, as big).
pub(crate) fn draw_picture(
    gpu: &Gpu,
    overlay: &mut Overlay,
    keys: &BTreeMap<OverlayTexture, u64>,
    (items, size): (&[OverlayItem], (u32, u32)),
    target: &mut Target,
    to: (&wgpu::TextureView, wgpu::TextureFormat),
    preview: &mut Previewer<'_>,
) {
    overlay.begin();
    for item in items {
        let (material, texture, sampler, vertices) = match item {
            OverlayItem::Triangles {
                material,
                texture,
                sampler,
                vertices,
                ..
            } => (material, texture, sampler, vertices),
            OverlayItem::Preview { space, rect } => {
                if let Some(view) = preview(*space, (rect.width, rect.height)) {
                    crate::gpu::lay_preview(overlay, *space, view, *rect, size);
                }
                continue;
            }
            // Blurred grounds are the game window's alone.
            OverlayItem::Backdrop { .. } => continue,
        };
        let Some(&key) = keys.get(texture) else {
            continue;
        };
        let vertices: Vec<Vertex> = vertices
            .iter()
            .map(|v| Vertex {
                position: [v.position[0], v.position[1], 0.0],
                colour: v.color,
                uv: v.uv,
                grey: v.grey,
            })
            .collect();
        let sampling = Sampling {
            point: sampler.point,
            wrap_u: sampler.wrap_u,
            wrap_v: sampler.wrap_v,
        };
        overlay.push(key, blend_of(*material), sampling, &vertices, None);
    }
    overlay.swap_target(target);
    let ui = (!overlay.is_empty()).then(|| overlay.finish(gpu, size));
    overlay.lay_over(gpu, to.0, to.1, ui.as_ref());
    overlay.swap_target(target);
}

/// How the overlay lays a batch of `material` over what is drawn.
pub(crate) fn blend_of(material: OverlayMaterial) -> Blend {
    match material {
        OverlayMaterial::Image => Blend::Image,
        OverlayMaterial::Text => Blend::Text,
        OverlayMaterial::Invert => Blend::Invert,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_client_contract::overlay::PreviewSpace;
    use pyreal_primitives::Viewport;

    fn rect(width: u32) -> Viewport {
        Viewport {
            x: 0,
            y: 0,
            width,
            height: 1,
        }
    }

    fn items(width: u32) -> Vec<OverlayItem> {
        vec![OverlayItem::Backdrop {
            rect: rect(width),
            strength: 1.0,
            surface: 0,
        }]
    }

    #[test]
    fn a_window_is_drawn_when_its_picture_changes_and_now_and_then_but_never_in_a_rush() {
        let at = Instant::now();
        let drawn = Drawn {
            items: items(1),
            shown: true,
            at,
        };
        let after = |ms| at + Duration::from_millis(ms);
        assert!(due(None, &items(1), true, at), "never drawn");
        assert!(!due(Some(&drawn), &items(2), true, after(1)), "too soon");
        assert!(!due(Some(&drawn), &items(1), true, after(100)), "the same");
        assert!(due(Some(&drawn), &items(2), true, after(100)), "changed");
        assert!(due(Some(&drawn), &items(1), false, after(100)), "hidden");
        assert!(due(Some(&drawn), &items(1), true, after(1000)), "a while");
        // A figure in a preview space moves without its list saying so.
        let figure = vec![OverlayItem::Preview {
            space: PreviewSpace::PaperDoll,
            rect: rect(1),
        }];
        let drawn = Drawn {
            items: figure.clone(),
            shown: true,
            at,
        };
        assert!(!due(Some(&drawn), &figure, true, after(50)), "not yet");
        assert!(due(Some(&drawn), &figure, true, after(100)), "moving");
    }
}
