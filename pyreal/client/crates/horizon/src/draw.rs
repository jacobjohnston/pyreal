//! The interface's draw list, and the overlay it becomes over the finished world: the kit's
//! ([`pyreal_ui_kit::draw`]), uploading through the presentation under this interface's own key
//! range. A name standing over a body is hidden behind the world where it stands in front, every
//! quad is drawn on whole pixels, and a picture drawn at another size than its own is drawn from
//! a copy made at that size.

use pyreal_client_contract::overlay::{OverlayItem, OverlayTexture, PreviewSpace};
use pyreal_client_runtime::present::{PresentError, Presentation};
use pyreal_primitives::TextureData;

pub use pyreal_ui_kit::draw::{
    current_clip, on_pixels, quad_vertices, whole, with_alpha, Anchor, Anchored, Argb, DrawList,
    Lifted, Quad, Rect, Spot, TextureSink, MADE_KEPT, MADE_PER_FRAME, WHITE,
};

use crate::art::Art;

/// The keys this interface's pictures are uploaded under: their art ids in a range of their own,
/// so they never meet another interface's.
const KEY_BASE: u64 = 0x5849_5600_0000_0000;

/// A presentation as the kit's texture sink.
struct Sink<'a, P: ?Sized>(&'a mut P);

impl<P: Presentation + ?Sized> TextureSink for Sink<'_, P> {
    fn size(&self) -> (u32, u32) {
        self.0.size()
    }
    fn upload(&mut self, key: OverlayTexture, data: &TextureData) -> bool {
        self.0.overlay_upload(key, data).is_ok()
    }
    fn release(&mut self, key: OverlayTexture) {
        let _ = self.0.overlay_release(key);
    }
}

/// [`Sink`] for a picture of another size than the presentation's own.
struct SizedSink<'a, P: ?Sized>(&'a mut P, (u32, u32));

impl<P: Presentation + ?Sized> TextureSink for SizedSink<'_, P> {
    fn size(&self) -> (u32, u32) {
        self.1
    }
    fn upload(&mut self, key: OverlayTexture, data: &TextureData) -> bool {
        self.0.overlay_upload(key, data).is_ok()
    }
    fn release(&mut self, key: OverlayTexture) {
        let _ = self.0.overlay_release(key);
    }
}

/// The overlay: every picture uploaded so far, and this frame's batches.
#[derive(Debug)]
pub struct Overlay(pyreal_ui_kit::draw::Overlay);

impl Default for Overlay {
    fn default() -> Self {
        Self(pyreal_ui_kit::draw::Overlay::new(KEY_BASE))
    }
}

impl std::ops::Deref for Overlay {
    type Target = pyreal_ui_kit::draw::Overlay;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Overlay {
    /// Turn `list` into this frame's batches, uploading every picture it names that is not
    /// uploaded yet. `portal` puts the portal space under everything, over the whole screen;
    /// `spaces` are other preview spaces, each drawn into its rectangle over the first `n` quads
    /// of the list and under the rest (`0` puts it under the whole interface). Outside the frame
    /// bracket.
    pub fn compose<P: Presentation + ?Sized>(
        &mut self,
        present: &mut P,
        art: &Art,
        list: &DrawList,
        portal: bool,
        spaces: &[(PreviewSpace, Rect, usize)],
    ) {
        let under = portal.then_some(PreviewSpace::Portal);
        self.0.compose(&mut Sink(present), art, list, under, spaces);
    }

    /// This frame's picture for a popped-out window `size` big, drawn in `list` with the preview
    /// `spaces` in it, composed after [`Self::compose`]: its batches, with every picture they
    /// name uploaded.
    pub fn compose_popout<P: Presentation + ?Sized>(
        &mut self,
        present: &mut P,
        art: &Art,
        list: &DrawList,
        size: (u32, u32),
        spaces: &[(PreviewSpace, Rect, usize)],
    ) -> Vec<OverlayItem> {
        self.0
            .compose_aside(&mut SizedSink(present, size), art, list, spaces)
    }

    /// Let go of every picture uploaded, as a new set of art (the files read again) replaces
    /// them.
    pub fn release<P: Presentation + ?Sized>(&mut self, present: &mut P) {
        self.0.release(&mut Sink(present));
    }

    /// Draw this frame's batches over the frame, in order. Inside the frame bracket.
    ///
    /// # Errors
    /// Whatever the device answers.
    pub fn draw<P: Presentation + ?Sized>(&self, present: &mut P) -> Result<(), PresentError> {
        if self.0.items().is_empty() {
            return Ok(());
        }
        present.draw_overlay(self.0.items())
    }

    /// This frame's batches, as [`Self::compose`] built them.
    #[must_use]
    pub fn items(&self) -> &[OverlayItem] {
        self.0.items()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::TexId;
    use pyreal_client_contract::overlay::OverlaySampler;
    use pyreal_client_runtime::present::NullPresentation;

    fn textures(items: &[OverlayItem]) -> Vec<OverlayTexture> {
        items
            .iter()
            .filter_map(|i| match i {
                OverlayItem::Triangles { texture, .. } => Some(*texture),
                OverlayItem::Preview { .. } | OverlayItem::Backdrop { .. } => None,
            })
            .collect()
    }

    #[test]
    fn a_picture_drawn_after_the_art_is_replaced_is_uploaded_under_a_key_of_its_own() {
        let mut present = NullPresentation::new(64, 64);
        let art = Art::empty();
        let id = art.add_image(crate::art::Image::solid(4, 4, [1, 2, 3, 255]));
        let mut list = DrawList::default();
        list.image(
            id,
            Rect::new(0.0, 0.0, 4.0, 4.0),
            Rect::new(0.0, 0.0, 8.0, 8.0),
            WHITE,
        );
        list.fill(Rect::new(8.0, 8.0, 4.0, 4.0), WHITE);
        let mut overlay = Overlay::default();
        overlay.compose(&mut present, &art, &list, false, &[]);
        let before = textures(overlay.items());
        overlay.release(&mut present);
        let art = Art::empty();
        let again = art.add_image(crate::art::Image::solid(4, 4, [9, 9, 9, 255]));
        assert_eq!(again, id, "the new art hands out the same picture id");
        overlay.compose(&mut present, &art, &list, false, &[]);
        let after = textures(overlay.items());
        assert_eq!(before.len(), 2);
        assert_eq!(
            after.len(),
            2,
            "both the picture and the flat fill are drawn again"
        );
        assert!(before.iter().all(|k| !after.contains(k)));
    }

    /// A preview placed at a mark in the list is drawn over what was drawn before the mark and
    /// under what was drawn after it; one placed at the start is under everything.
    #[test]
    fn a_preview_is_drawn_between_the_quads_either_side_of_its_mark() {
        let mut present = NullPresentation::new(64, 64);
        let art = Art::empty();
        let mut list = DrawList::default();
        list.fill(Rect::new(0.0, 0.0, 8.0, 8.0), WHITE);
        let mark = list.mark();
        list.fill(Rect::new(8.0, 8.0, 8.0, 8.0), WHITE);
        let mut overlay = Overlay::default();
        let doll = Rect::new(0.0, 0.0, 16.0, 16.0);
        overlay.compose(
            &mut present,
            &art,
            &list,
            false,
            &[
                (PreviewSpace::PaperDoll, doll, mark),
                (PreviewSpace::CharGen, doll, 0),
            ],
        );
        let kinds: Vec<&str> = overlay
            .items()
            .iter()
            .map(|i| match i {
                OverlayItem::Triangles { .. } => "quads",
                OverlayItem::Preview {
                    space: PreviewSpace::PaperDoll,
                    ..
                } => "doll",
                OverlayItem::Preview { .. } | OverlayItem::Backdrop { .. } => "other",
            })
            .collect();
        assert_eq!(kinds, ["other", "quads", "doll", "quads"]);
    }

    /// Each corner of every quad of `items`, in pixels on a back buffer `fb` pixels across and
    /// down, with the sampler it is drawn with.
    fn corners(items: &[OverlayItem], fb: (f32, f32)) -> Vec<((f32, f32), OverlaySampler)> {
        items
            .iter()
            .flat_map(|i| match i {
                OverlayItem::Triangles {
                    vertices, sampler, ..
                } => vertices
                    .iter()
                    .map(|v| {
                        (
                            (
                                (v.position[0] + 1.0) / 2.0 * fb.0,
                                (1.0 - v.position[1]) / 2.0 * fb.1,
                            ),
                            *sampler,
                        )
                    })
                    .collect(),
                OverlayItem::Preview { .. } | OverlayItem::Backdrop { .. } => Vec::new(),
            })
            .collect()
    }

    /// A list of one picture, eight texels square, drawn `size` pixels square at `(x, y)`.
    fn one_picture(art: &Art, x: f32, y: f32, size: f32) -> (DrawList, TexId) {
        let id = art.add_image(crate::art::Image::solid(8, 8, [10, 20, 30, 255]));
        let mut list = DrawList::default();
        list.image(
            id,
            Rect::new(0.0, 0.0, 8.0, 8.0),
            Rect::new(x, y, size, size),
            WHITE,
        );
        (list, id)
    }

    /// Fills and pictures alike land on whole pixels, wherever they were asked to stand; one
    /// thinner than a pixel is a pixel wide.
    #[test]
    fn every_quad_is_drawn_on_whole_pixels_and_none_thinner_than_one() {
        let mut present = NullPresentation::new(200, 100);
        let art = Art::empty();
        let (mut list, _) = one_picture(&art, 10.4, 20.6, 8.0);
        list.fill(Rect::new(30.3, 40.7, 12.2, 0.4), WHITE);
        let mut overlay = Overlay::default();
        overlay.compose(&mut present, &art, &list, false, &[]);
        let corners = corners(overlay.items(), (200.0, 100.0));
        assert_eq!(corners.len(), 12, "two quads drawn");
        for ((x, y), _) in &corners {
            assert!(
                (x - x.round()).abs() < 1e-3 && (y - y.round()).abs() < 1e-3,
                "a corner at ({x}, {y})"
            );
        }
        let ys: Vec<f32> = corners[6..].iter().map(|((_, y), _)| *y).collect();
        let tall = ys.iter().copied().fold(f32::MIN, f32::max)
            - ys.iter().copied().fold(f32::MAX, f32::min);
        assert!(
            (tall - 1.0).abs() < 1e-3,
            "the thin fill is {tall} pixels tall"
        );
        assert!(
            corners[..6].iter().all(|(_, s)| s.point),
            "the picture texel for texel"
        );
    }

    /// A picture drawn at another size than its own is stretched on the frame it first stands at
    /// that size, and from the next is drawn texel for texel from a copy made at that size, made
    /// once.
    #[test]
    fn a_picture_drawn_at_another_size_is_drawn_from_a_copy_made_at_that_size() {
        let mut present = NullPresentation::new(200, 100);
        let art = Art::empty();
        let (list, _) = one_picture(&art, 10.0, 10.0, 13.0);
        let mut overlay = Overlay::default();
        overlay.compose(&mut present, &art, &list, false, &[]);
        assert!(
            corners(overlay.items(), (200.0, 100.0))
                .iter()
                .all(|(_, s)| !s.point),
            "the first frame stretches it"
        );
        overlay.compose(&mut present, &art, &list, false, &[]);
        assert_eq!(overlay.stats.pictures_made, 1);
        assert!(
            corners(overlay.items(), (200.0, 100.0))
                .iter()
                .all(|(_, s)| s.point),
            "then it is drawn texel for texel"
        );
        let OverlayItem::Triangles {
            texture, vertices, ..
        } = &overlay.items()[0]
        else {
            panic!("the picture's triangles");
        };
        assert!(vertices.iter().all(|v| v.uv[0] == 0.0 || v.uv[0] == 1.0));
        let made = *texture;
        for _ in 0..3 {
            overlay.compose(&mut present, &art, &list, false, &[]);
        }
        assert_eq!(overlay.stats.pictures_made, 1, "made once");
        assert_eq!(textures(overlay.items()), [made]);
    }

    /// A picture whose size changes from frame to frame (a window growing as it opens) is
    /// stretched, not made at every size it passes through.
    #[test]
    fn a_picture_whose_size_changes_every_frame_is_not_made() {
        let mut present = NullPresentation::new(200, 100);
        let art = Art::empty();
        let mut overlay = Overlay::default();
        for n in 0..8 {
            #[allow(clippy::cast_precision_loss)]
            let (list, _) = one_picture(&art, 10.0, 10.0, 12.0 + n as f32);
            overlay.compose(&mut present, &art, &list, false, &[]);
        }
        assert_eq!(overlay.stats.pictures_made, 0);
    }

    /// A copy no frame has drawn for a while is let go of, and the overlay keeps no more.
    #[test]
    fn a_copy_left_undrawn_for_a_while_is_let_go_of() {
        let mut present = NullPresentation::new(200, 100);
        let art = Art::empty();
        let (list, _) = one_picture(&art, 10.0, 10.0, 13.0);
        let mut overlay = Overlay::default();
        overlay.compose(&mut present, &art, &list, false, &[]);
        overlay.compose(&mut present, &art, &list, false, &[]);
        assert_eq!(overlay.made_kept(), 1);
        let released = present.counts().overlay_releases;
        let empty = DrawList::default();
        for _ in 0..MADE_KEPT {
            overlay.compose(&mut present, &art, &empty, false, &[]);
        }
        assert_eq!(overlay.made_kept(), 1, "kept for a while");
        overlay.compose(&mut present, &art, &empty, false, &[]);
        assert_eq!(overlay.made_kept(), 0);
        assert_eq!(present.counts().overlay_releases, released + 1);
    }

    /// A picture as the device keeps it: its size, format and levels.
    type Picture = (u32, u32, pyreal_primitives::TextureFormat, Vec<Vec<u8>>);

    /// A device that keeps each overlay picture as the GPU does (a one-byte white one widened),
    /// and the formats it was handed.
    #[derive(Default)]
    struct Kept(
        std::collections::BTreeMap<OverlayTexture, Picture>,
        Vec<pyreal_primitives::TextureFormat>,
    );

    impl TextureSink for Kept {
        fn size(&self) -> (u32, u32) {
            (480, 200)
        }
        fn upload(&mut self, key: OverlayTexture, data: &TextureData) -> bool {
            self.1.push(data.format);
            let d = data.widened().unwrap_or_else(|| data.clone());
            self.0.insert(key, (d.width, d.height, d.format, d.levels));
            true
        }
        fn release(&mut self, key: OverlayTexture) {
            self.0.remove(&key);
        }
    }

    /// `items` drawn with the pictures `kept`, point sampled, over black: `[b, g, r]` a pixel.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    fn rasterised(items: &[OverlayItem], kept: &Kept, (w, h): (u32, u32)) -> Vec<[u8; 3]> {
        let mut px = vec![[0.0f32; 3]; (w * h) as usize];
        for item in items {
            let OverlayItem::Triangles {
                texture, vertices, ..
            } = item
            else {
                continue;
            };
            let Some((tw, th, _, levels)) = kept.0.get(texture) else {
                continue;
            };
            for tri in vertices.as_chunks::<3>().0 {
                let at = |i: usize| {
                    (
                        (tri[i].position[0] + 1.0) / 2.0 * w as f32,
                        (1.0 - tri[i].position[1]) / 2.0 * h as f32,
                    )
                };
                let (a, b, c) = (at(0), at(1), at(2));
                let edge = |p: (f32, f32), q: (f32, f32), x: f32, y: f32| {
                    (q.0 - p.0) * (y - p.1) - (q.1 - p.1) * (x - p.0)
                };
                let area = edge(a, b, c.0, c.1);
                if area == 0.0 {
                    continue;
                }
                let (x0, x1) = (a.0.min(b.0).min(c.0), a.0.max(b.0).max(c.0));
                let (y0, y1) = (a.1.min(b.1).min(c.1), a.1.max(b.1).max(c.1));
                for y in (y0.max(0.0) as u32)..(y1.min(h as f32).ceil() as u32) {
                    for x in (x0.max(0.0) as u32)..(x1.min(w as f32).ceil() as u32) {
                        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                        let k = [
                            edge(b, c, fx, fy) / area,
                            edge(c, a, fx, fy) / area,
                            edge(a, b, fx, fy) / area,
                        ];
                        if k.iter().any(|k| *k < 0.0) {
                            continue;
                        }
                        let uv = |n: usize| {
                            k[0] * tri[0].uv[n] + k[1] * tri[1].uv[n] + k[2] * tri[2].uv[n]
                        };
                        let tx = ((uv(0) * *tw as f32) as u32).min(tw - 1);
                        let ty = ((uv(1) * *th as f32) as u32).min(th - 1);
                        let i = ((ty * tw + tx) * 4) as usize;
                        let texel = &levels[0][i..i + 4];
                        let colour = tri[0].color;
                        let alpha = f32::from(texel[3]) / 255.0 * (colour >> 24) as f32 / 255.0;
                        let tint = [colour & 0xFF, (colour >> 8) & 0xFF, (colour >> 16) & 0xFF];
                        let p = &mut px[(y * w + x) as usize];
                        for n in 0..3 {
                            let c = f32::from(texel[n]) * tint[n] as f32 / 255.0;
                            p[n] = p[n] * (1.0 - alpha) + c * alpha;
                        }
                    }
                }
            }
        }
        px.iter()
            .map(|p| p.map(|c| c.round().clamp(0.0, 255.0) as u8))
            .collect()
    }

    /// Horizon's text on a screen 480 by 200 with `one`'s fonts: every family at three
    /// interface scales, edged and not, and glyphs drawn larger, smaller and turned.
    fn text_list(one: &Art) -> DrawList {
        use crate::art::Family;
        use pyreal_ui_kit::paint::{Painter, TextStyle};
        let mut list = DrawList::default();
        for (scale, y) in [(1.0, 4.0), (1.37, 50.0), (2.3, 110.0)] {
            let mut p = Painter {
                list: &mut list,
                art: one,
                scale,
                screen: (480.0, 200.0),
                fade: 1.0,
            };
            for (n, family) in Family::ALL.into_iter().enumerate() {
                #[allow(clippy::cast_precision_loss)]
                let x = 4.0 + 90.0 * n as f32;
                let mut style = TextStyle::new(family, 12.0, 0xFFE0_C070);
                p.text(&style, x, y, "Quests 8:02");
                style.edge = Some(0xFF10_2030);
                p.text(&style, x, y + 20.0 * scale, "Wgjy?");
            }
        }
        // Horizon draws text at its glyphs' own size where the font has one near; glyphs larger,
        // smaller (made at that size) and turned.
        let face = one.font(Family::Body, 14.0).expect("the body face");
        for (y, k, turn) in [(170.0, 1.5, 0.0), (186.0, 0.7, 0.0), (186.0, 1.0, 0.2)] {
            let mut pen = if turn == 0.0 { 8.0 } else { 240.0 };
            for ch in "Quests 8:02 PM Wgjy".chars() {
                let g = *face.font.glyph(ch).expect("the face has the character");
                if g.w > 0 && g.h > 0 {
                    let tex = one.font_page(&face, g.page).expect("its page");
                    let src = Rect::new(
                        f32::from(g.x),
                        f32::from(g.y),
                        f32::from(g.w),
                        f32::from(g.h),
                    );
                    let dst = Rect::new(
                        (pen + f32::from(g.x_offset) * k).round(),
                        (y + f32::from(g.y_offset) * k).round(),
                        (f32::from(g.w) * k).round(),
                        (f32::from(g.h) * k).round(),
                    );
                    if turn == 0.0 {
                        list.image(tex, src, dst, 0xFFE0_C070);
                    } else {
                        list.image_turned(tex, src, dst, 0xFFE0_C070, turn);
                    }
                }
                #[allow(clippy::cast_precision_loss)]
                let advance = g.advance() as f32;
                pen += advance * k;
            }
        }
        list
    }

    /// Horizon's text drawn from glyph pages kept a byte a pixel is the text drawn from the same
    /// pages kept four bytes a pixel, white: the device is handed the same pictures and draws the
    /// same pixels, at the glyphs' own size and made at others.
    #[test]
    fn text_from_one_byte_glyph_pages_draws_as_from_four_byte_pages() {
        use crate::art::{Image, Pixels};
        let one = Art::new(std::sync::Arc::new(crate::pieces::Pieces::built_in()));
        let screen = (480, 200);
        let list = text_list(&one);
        // The twin: every picture of `one` under the same id, a mask as the white page it was.
        let four = Art::empty();
        let last = list.quads.iter().filter_map(|q| q.tex).max().expect("text");
        let mut masks = 0;
        for id in 0..=last {
            let image = match one.pixels(id) {
                Some(Pixels::White(m)) => {
                    masks += 1;
                    m.to_image()
                }
                Some(Pixels::Colour(im)) => (*im).clone(),
                None => Image::solid(1, 1, [0; 4]),
            };
            assert_eq!(four.add_image(image), id);
        }
        assert!(masks > 0, "the glyph pages are kept a byte a pixel");

        let drawn = |art: &Art| {
            let mut kept = Kept::default();
            let mut overlay = pyreal_ui_kit::draw::Overlay::new(KEY_BASE);
            // A glyph drawn at another size is made once asked for two frames running, a few a
            // frame.
            for _ in 0..16 {
                overlay.compose(&mut kept, art, &list, None, &[]);
            }
            let made = overlay.stats.pictures_made;
            (rasterised(overlay.items(), &kept, screen), kept, made)
        };
        let (from_one, one_kept, one_made) = drawn(&one);
        let (from_four, four_kept, four_made) = drawn(&four);
        assert!(
            one_kept
                .1
                .contains(&pyreal_primitives::TextureFormat::WhiteAlpha8),
            "a page is handed over a byte a texel"
        );
        assert!(one_made > 10, "glyphs made at other sizes: {one_made}");
        assert_eq!(one_made, four_made);
        assert!(
            one_kept.0 == four_kept.0,
            "the device keeps the same pictures"
        );
        let inked = from_four.iter().filter(|p| **p != [0, 0, 0]).count();
        assert!(inked > 2000, "the text is drawn ({inked} pixels)");
        let differing = from_one
            .iter()
            .zip(&from_four)
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(differing, 0, "pixels that differ");
    }

    /// A device that keeps each overlay picture as it is handed, for a screen `.1` big.
    struct Handed(
        std::collections::BTreeMap<OverlayTexture, TextureData>,
        (u32, u32),
    );

    impl TextureSink for Handed {
        fn size(&self) -> (u32, u32) {
            self.1
        }
        fn upload(&mut self, key: OverlayTexture, data: &TextureData) -> bool {
            self.0.insert(key, data.clone());
            true
        }
        fn release(&mut self, key: OverlayTexture) {
            self.0.remove(&key);
        }
    }

    /// `picture` uploaded under `key` as the scene uploads it; with `widened`, a one-byte white
    /// one four bytes a texel, white. The device bytes it takes.
    fn upload_on_the_gpu(
        gpu: &pyreal_engine::Gpu,
        overlay: &mut pyreal_engine::overlay::Overlay,
        key: u64,
        picture: &TextureData,
        widened: bool,
    ) -> u64 {
        if picture.format == pyreal_primitives::TextureFormat::WhiteAlpha8 && !widened {
            overlay.upload_white_alpha(gpu, key, picture.width, picture.height, &picture.levels);
        } else {
            let wide = picture.widened().unwrap_or_else(|| picture.clone());
            let rgba: Vec<Vec<u8>> = wide
                .levels
                .iter()
                .map(|l| {
                    let mut l = l.clone();
                    for p in l.as_chunks_mut::<4>().0 {
                        p.swap(0, 2);
                    }
                    l
                })
                .collect();
            overlay.upload(gpu, key, wide.width, wide.height, &rgba);
        }
        overlay.picture_bytes(key).expect("uploaded")
    }

    /// `items` drawn through the engine's overlay into a clear picture `size` big, from the
    /// pictures `handed` ([`upload_on_the_gpu`]): the picture's RGBA bytes, and the device bytes
    /// the one-byte white pictures take.
    fn drawn_on_the_gpu(
        gpu: &pyreal_engine::Gpu,
        items: &[OverlayItem],
        handed: &Handed,
        size: (u32, u32),
        widened: bool,
    ) -> (Vec<u8>, u64) {
        use pyreal_client_contract::overlay::OverlayMaterial;
        use pyreal_engine::overlay::{Blend, Sampling, Vertex};
        let mut overlay = pyreal_engine::overlay::Overlay::new(gpu);
        let mut keys = std::collections::BTreeMap::new();
        let mut page_bytes = 0;
        for (key, (texture, picture)) in (1u64..).zip(&handed.0) {
            keys.insert(*texture, key);
            let bytes = upload_on_the_gpu(gpu, &mut overlay, key, picture, widened);
            if picture.format == pyreal_primitives::TextureFormat::WhiteAlpha8 {
                page_bytes += bytes;
            }
        }
        // As the scene's `draw_overlay` pushes them.
        overlay.begin();
        for item in items {
            let OverlayItem::Triangles {
                material,
                texture,
                sampler,
                vertices,
                ..
            } = item
            else {
                continue;
            };
            let Some(&key) = keys.get(texture) else {
                continue;
            };
            let blend = match material {
                OverlayMaterial::Image => Blend::Image,
                OverlayMaterial::Text => Blend::Text,
                OverlayMaterial::Invert => Blend::Invert,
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
            overlay.push(key, blend, sampling, &vertices, None);
        }
        let _ = overlay.finish(gpu, size);
        let picture = overlay.texture().expect("drawn");
        (pyreal_engine::read_texture(gpu, picture, 4), page_bytes)
    }

    /// The pixels of two pictures that differ.
    fn differing(a: &[u8], b: &[u8]) -> usize {
        assert_eq!(a.len(), b.len());
        a.as_chunks::<4>()
            .0
            .iter()
            .zip(b.as_chunks::<4>().0)
            .filter(|(a, b)| a != b)
            .count()
    }

    /// Horizon's text drawn on the device from glyph pages uploaded a byte a texel is the text
    /// drawn from the same pages uploaded four bytes a texel, white, pixel for pixel, at the
    /// glyphs' own size and made at others; the pages take a quarter of the device memory.
    #[test]
    #[cfg_attr(not(feature = "retail-dats"), ignore = "draws on the hardware GPU")]
    fn text_from_one_byte_glyph_pages_draws_on_the_gpu_as_from_four_byte_pages() {
        let one = Art::new(std::sync::Arc::new(crate::pieces::Pieces::built_in()));
        let screen = (480, 200);
        let list = text_list(&one);
        let mut handed = Handed(std::collections::BTreeMap::new(), screen);
        let mut overlay = pyreal_ui_kit::draw::Overlay::new(KEY_BASE);
        // A glyph drawn at another size is made once asked for two frames running, a few a frame.
        for _ in 0..16 {
            overlay.compose(&mut handed, &one, &list, None, &[]);
        }
        assert!(
            overlay.stats.pictures_made > 10,
            "glyphs made at other sizes"
        );
        let gpu = pyreal_engine::Gpu::headless().expect("a GPU with the engine's features");
        let (from_one, one_bytes) = drawn_on_the_gpu(&gpu, overlay.items(), &handed, screen, false);
        let (from_four, four_bytes) =
            drawn_on_the_gpu(&gpu, overlay.items(), &handed, screen, true);
        assert!(
            one_bytes > 0,
            "the glyph pages are handed over a byte a texel"
        );
        assert_eq!(
            four_bytes,
            4 * one_bytes,
            "the device keeps them a byte a texel"
        );
        let inked = from_four
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] != 0)
            .count();
        assert!(inked > 2000, "the text is drawn ({inked} pixels)");
        assert_eq!(differing(&from_one, &from_four), 0, "pixels that differ");
    }

    /// Not a claim: an instrument that draws the options window's Graphics page through the
    /// engine's overlay from glyph pages uploaded a byte a texel and four, into
    /// `<PYREAL_GLYPH_SHOTS>/options-one.png` and `options-four.png` over a dark ground, and prints
    /// the device bytes Horizon's glyph pages take each way and the pixels that differ.
    #[test]
    #[ignore = "an instrument: set PYREAL_GLYPH_SHOTS to a folder"]
    fn draw_the_options_window_on_the_gpu_from_each_kind_of_glyph_page() {
        use crate::art::Family;
        use crate::ui::game::GameState;
        use crate::ui::input::InputFrame;
        use crate::ui::panels::WindowId;
        let Some(dir) = std::env::var_os("PYREAL_GLYPH_SHOTS") else {
            return;
        };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).expect("the pictures' folder");
        pyreal_client_contract::options::store::init();
        let art = std::sync::Arc::new(Art::new(std::sync::Arc::new(
            crate::pieces::Pieces::built_in(),
        )));
        let screen = (1920u32, 1080u32);
        #[allow(clippy::cast_precision_loss)]
        let size = (screen.0 as f32, screen.1 as f32);
        let mut ui = crate::ui::HorizonUi::new(std::sync::Arc::clone(&art), Default::default());
        let (mut list, mut input) = (DrawList::default(), InputFrame::default());
        let state = GameState {
            in_world: true,
            name: "Tester".into(),
            ..GameState::default()
        };
        ui.frame(&mut list, size, 1.0 / 60.0, &state, &mut input);
        ui.windows.open(WindowId::Options, 0.0);
        // The Graphics page: a list of rows, a caption and a value each.
        ui.windows.options_page.tab = 3;
        for _ in 0..30 {
            ui.frame(&mut list, size, 1.0 / 60.0, &state, &mut input);
            input.next_frame();
        }
        let mut handed = Handed(std::collections::BTreeMap::new(), screen);
        let mut overlay = pyreal_ui_kit::draw::Overlay::new(KEY_BASE);
        for _ in 0..16 {
            overlay.compose(&mut handed, &art, &list, None, &[]);
        }
        let gpu = pyreal_engine::Gpu::headless().expect("a GPU with the engine's features");
        let mut drawn = Vec::new();
        for (name, widened) in [("one", false), ("four", true)] {
            let (rgba, _) = drawn_on_the_gpu(&gpu, overlay.items(), &handed, screen, widened);
            // Over the dark ground the CPU pictures use, premultiplied.
            let rgb: Vec<u8> = rgba
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| {
                    let a = 255 - u16::from(p[3]);
                    [24u16, 26, 30]
                        .iter()
                        .zip(p)
                        .map(|(g, c)| {
                            u8::try_from((u16::from(*c) + (g * a + 127) / 255).min(255))
                                .unwrap_or(255)
                        })
                        .collect::<Vec<_>>()
                })
                .collect();
            let file = std::fs::File::create(dir.join(format!("options-{name}.png")))
                .expect("the picture's file");
            let mut enc = png::Encoder::new(std::io::BufWriter::new(file), screen.0, screen.1);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header()
                .and_then(|mut w| w.write_image_data(&rgb))
                .expect("the picture written");
            drawn.push(rgba);
        }
        println!("pixels that differ: {}", differing(&drawn[0], &drawn[1]));
        // Every glyph page the fonts have, on the device each way.
        let face = art.font(Family::Body, 13.0).expect("the body face");
        let pages: Vec<TextureData> = (0..64)
            .map_while(|page| art.font_page(&face, page))
            .filter_map(|tex| art.pixels(tex))
            .map(|p| p.texture())
            .collect();
        for widened in [false, true] {
            let mut overlay = pyreal_engine::overlay::Overlay::new(&gpu);
            let bytes: u64 = (1u64..)
                .zip(&pages)
                .map(|(key, page)| upload_on_the_gpu(&gpu, &mut overlay, key, page, widened))
                .sum();
            println!(
                "{} glyph pages ({}x{}) {}: {bytes} bytes on the device",
                pages.len(),
                pages[0].width,
                pages[0].height,
                if widened {
                    "four bytes a texel"
                } else {
                    "a byte a texel"
                },
            );
        }
    }
}
