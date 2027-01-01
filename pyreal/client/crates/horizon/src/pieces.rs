//! The interface's own art: pieces packed into atlases at several scales, and one manifest that
//! names each piece, gives its size in layout units and says where it sits in each scale's atlas.
//! Where a piece is in the manifest the interface draws it; where it is not, the interface draws
//! plainly in its place.
//!
//! The art is a set of files ([`FILES`]): the manifest and the atlases, and the interface's fonts
//! as glyph pages with their table ([`FontTable`]). The host hands them to the interface as
//! [`Pieces`]; the client carries them built in ([`Pieces::built_in`]).

use std::borrow::Cow;
use std::collections::BTreeMap;

pub use pyreal_ui_kit::pieces::{
    atlas_path, decode_mask, decode_png, font_page_path, FontFamily, FontSize, FontTable, Manifest,
    Piece, FONTS, MANIFEST,
};

/// The art's files, as one list: [`FILES`], and in a build that carries them, their bytes.
macro_rules! files {
    ($($name:literal),* $(,)?) => {
        /// Every file of the art, by its name: the manifest, the atlases, the fonts' table and
        /// the glyph pages. A host hands over each of them, and nothing else.
        pub const FILES: &[&str] = &[$($name),*];

        /// The files built in, by name.
        const BUILT_IN: &[(&str, &[u8])] =
            &[$(($name, include_bytes!(concat!("../pieces/", $name)))),*];
    };
}

files!(
    "manifest.json",
    "atlas-1-0.png",
    "atlas-2-0.png",
    "atlas-3-0.png",
    "fonts.json",
    "font-0.png",
    "font-1.png",
    "font-2.png",
    "font-3.png",
    "font-4.png",
    "font-5.png",
    "font-6.png",
    "map-places-launch.tsv",
    "map-places-infiltration.tsv",
    "map-places-eor.tsv",
    "dungeons-infiltration.tsv",
    "dungeons-eor.tsv",
    "crafting-launch.tsv",
    "crafting-infiltration.tsv",
    "crafting-eor.tsv",
    "takers-launch.tsv",
    "takers-infiltration.tsv",
    "takers-eor.tsv",
    "turn-ins-launch.tsv",
    "turn-ins-infiltration.tsv",
    "turn-ins-eor.tsv",
);

/// The interface's art as a host hands it over: each of [`FILES`] by its name.
#[derive(Clone, Default)]
pub struct Pieces {
    files: BTreeMap<String, Cow<'static, [u8]>>,
}

impl std::fmt::Debug for Pieces {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_map()
            .entries(self.files.iter().map(|(name, bytes)| (name, bytes.len())))
            .finish()
    }
}

impl Pieces {
    /// No files yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The files the client carries built in.
    #[must_use]
    pub fn built_in() -> Self {
        let mut pieces = Self::new();
        for (name, bytes) in BUILT_IN {
            pieces.insert(name, *bytes);
        }
        pieces
    }

    /// File `name`'s bytes, in place of any it had.
    pub fn insert(&mut self, name: &str, bytes: impl Into<Cow<'static, [u8]>>) {
        self.files.insert(name.to_ascii_lowercase(), bytes.into());
    }

    /// File `name`, its case aside.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&[u8]> {
        self.files
            .get(&name.to_ascii_lowercase())
            .map(std::convert::AsRef::as_ref)
    }

    /// Whether every file of the art is here and looks like what it should be: each picture a
    /// PNG and each table JSON text, so a page a server sends in a missing file's place is not
    /// taken for it.
    ///
    /// # Errors
    /// Each file that is missing, not one of [`FILES`], or not what its name says, named.
    pub fn check(&self) -> Result<(), String> {
        const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        let mut findings = Vec::new();
        for name in FILES {
            match self.get(name) {
                None => findings.push(format!("{name} is missing")),
                Some(bytes) if name.ends_with(".png") && !bytes.starts_with(PNG) => {
                    findings.push(format!("{name} is not a PNG picture"));
                }
                Some(bytes)
                    if name.ends_with(".json")
                        && bytes.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') =>
                {
                    findings.push(format!("{name} is not a JSON table"));
                }
                Some(_) => {}
            }
        }
        for name in self.files.keys() {
            if !FILES.iter().any(|f| f.eq_ignore_ascii_case(name)) {
                findings.push(format!("{name} is not one of the art's files"));
            }
        }
        if findings.is_empty() {
            Ok(())
        } else {
            Err(findings.join("; "))
        }
    }
}

impl pyreal_ui_kit::art::ArtFiles for Pieces {
    fn get(&self, name: &str) -> Option<&[u8]> {
        Pieces::get(self, name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_pieces_hold_every_atlas_their_manifest_names_and_each_decodes() {
        let pieces = Pieces::built_in();
        let manifest = Manifest::parse(pieces.get(MANIFEST).unwrap()).unwrap();
        assert!(!manifest.pieces.is_empty());
        for (name, piece) in &manifest.pieces {
            for (scale, at) in &piece.at {
                let path = atlas_path(scale.parse().unwrap(), at[0]);
                assert!(pieces.get(&path).is_some(), "{name}: {path} is built in");
            }
        }
        for path in FILES.iter().filter(|p| p.starts_with("atlas-")) {
            let image =
                decode_png(pieces.get(path).unwrap()).unwrap_or_else(|e| panic!("{path}: {e}"));
            for piece in manifest.pieces.values() {
                for (scale, at) in &piece.at {
                    if atlas_path(scale.parse().unwrap(), at[0]) == *path {
                        assert!(at[1] + at[3] <= image.width && at[2] + at[4] <= image.height);
                    }
                }
            }
        }
    }

    /// The art's files are exactly the files of its folder, each built in and each passing the
    /// check a host's files pass: what a host is told to hand over is what there is.
    #[test]
    fn the_art_s_files_are_its_folder_s_files_and_the_built_in_ones_pass_the_check() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("pieces");
        let mut on_disk: Vec<String> = std::fs::read_dir(&folder)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        on_disk.sort();
        let mut listed: Vec<String> = FILES.iter().map(|f| (*f).to_owned()).collect();
        listed.sort();
        assert_eq!(listed, on_disk, "FILES lists {}", folder.display());
        let pieces = Pieces::built_in();
        assert_eq!(pieces.check(), Ok(()));
        for name in FILES {
            assert_eq!(
                pieces.get(name).map(<[u8]>::len),
                Some(std::fs::read(folder.join(name)).unwrap().len()),
                "{name}"
            );
        }
    }

    /// Files a host hands over are the art once all of them are there and each is what its name
    /// says; a missing one, or a page sent in a file's place, is named.
    #[test]
    fn handed_over_files_are_checked_for_each_one_missing_or_not_what_its_name_says() {
        let mut pieces = Pieces::new();
        let check = pieces.check().unwrap_err();
        for name in FILES {
            assert!(check.contains(&format!("{name} is missing")), "{check}");
        }
        let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0];
        for name in FILES {
            if name.ends_with(".png") {
                pieces.insert(name, png.to_vec());
            } else {
                pieces.insert(name, b" {}".to_vec());
            }
        }
        assert_eq!(pieces.check(), Ok(()));
        assert_eq!(
            pieces.get("ATLAS-1-0.PNG"),
            Some(&png[..]),
            "its case aside"
        );
        pieces.insert("atlas-2-0.png", b"<!doctype html>".to_vec());
        pieces.insert(FONTS, b"<html>".to_vec());
        pieces.insert("notes.txt", b"x".to_vec());
        let check = pieces.check().unwrap_err();
        assert!(check.contains("atlas-2-0.png is not a PNG"), "{check}");
        assert!(check.contains("fonts.json is not a JSON"), "{check}");
        assert!(check.contains("notes.txt is not one of"), "{check}");
        assert!(!check.contains("missing"), "{check}");
    }

    /// The art behind the interface is the files the host handed over: drawn from them when
    /// they are there, and plainly where they are not.
    #[test]
    fn the_art_draws_from_the_files_the_host_hands_over() {
        let built_in = Pieces::built_in();
        let art = crate::art::Art::new(std::sync::Arc::new(built_in.clone()));
        assert!(art.has_piece("window.tl"));
        let sprite = art.piece("window.tl", 1.0).expect("the piece");
        assert!(art.image(sprite.tex).is_some(), "its atlas decoded");
        assert!(art.font(crate::art::Family::Body, 13.0).is_some());
        // Only the manifest: the piece is named, and its atlas is not there to draw it from.
        let mut manifest_only = Pieces::new();
        manifest_only.insert(MANIFEST, built_in.get(MANIFEST).unwrap().to_vec());
        let art = crate::art::Art::new(std::sync::Arc::new(manifest_only));
        assert!(art.has_piece("window.tl"));
        assert_eq!(art.piece("window.tl", 1.0), None);
        assert!(art.font(crate::art::Family::Body, 13.0).is_none());
        let empty = crate::art::Art::new(std::sync::Arc::new(Pieces::new()));
        assert!(!empty.has_piece("window.tl"));
    }

    #[test]
    fn the_built_in_fonts_cover_every_family_the_interface_draws_and_their_glyphs_fit_their_pages()
    {
        let pieces = Pieces::built_in();
        let table = FontTable::parse(pieces.get(FONTS).unwrap()).unwrap();
        let mut pages = Vec::new();
        for page in 0..table.pages {
            let path = font_page_path(u16::try_from(page).unwrap());
            pages.push(decode_png(pieces.get(&path).unwrap()).unwrap());
        }
        for family in crate::art::Family::ALL {
            let fam = &table.families[family.file_stem()];
            assert!(!fam.sizes.is_empty(), "{family:?}");
            for size in &fam.sizes {
                let font = size.font(fam.factor);
                for ch in ['A', 'g', '0', '?'] {
                    assert!(font.glyph(ch).is_some(), "{family:?} {}: {ch}", size.size);
                }
                for g in font.glyphs.values() {
                    let page = &pages[usize::from(g.page)];
                    assert!(u32::from(g.x) + u32::from(g.w) <= page.width);
                    assert!(u32::from(g.y) + u32::from(g.h) <= page.height);
                }
            }
        }
        // Text asked for at 8.5 is drawn from the size nearest 8.5 times the factor, and that
        // size's table answers as 8.5 asks: drawn unscaled.
        let (size, factor) = table.nearest("Body", 8.53).unwrap();
        assert!((size.size - (8.53 * factor).round()).abs() < f32::EPSILON);
        let font = size.font(factor);
        assert!((font.point_size * factor - size.size).abs() < 1e-3);
    }

    /// Each glyph page is kept a byte a pixel, and is the page it was when it was kept four bytes
    /// a pixel: white, its alpha the PNG's grey, texel for texel.
    #[test]
    fn every_glyph_page_is_kept_a_byte_a_pixel_and_is_the_page_it_was_in_four() {
        let pieces = Pieces::built_in();
        let table = FontTable::parse(pieces.get(FONTS).unwrap()).unwrap();
        let art = crate::art::Art::new(std::sync::Arc::new(pieces.clone()));
        let face = art.font(crate::art::Family::Body, 13.0).unwrap();
        for page in 0..u16::try_from(table.pages).unwrap() {
            let bytes = pieces.get(&font_page_path(page)).unwrap();
            let four = decode_png(bytes).unwrap();
            let mask = decode_mask(bytes).unwrap();
            assert_eq!((mask.width, mask.height), (four.width, four.height));
            assert_eq!(mask.alpha.len(), (mask.width * mask.height) as usize);
            let was: Vec<u8> = four.bgra.as_chunks::<4>().0.iter().map(|p| p[0]).collect();
            assert!(mask.alpha == was, "page {page}");
            let tex = art.font_page(&face, page).unwrap();
            assert!(
                art.pixels(tex) == Some(crate::art::Pixels::White(std::sync::Arc::new(mask))),
                "page {page} as the art keeps it"
            );
        }
    }

    /// A glyph drawn at another size than its own is made from its page kept a byte a pixel
    /// exactly as from the same page four bytes a pixel, white: byte for byte, in every family
    /// at every size, drawn smaller and larger.
    #[test]
    fn a_glyph_resampled_from_its_page_in_one_byte_is_the_glyph_resampled_from_four() {
        use crate::resample::{resample, resample_pixels};
        let pieces = Pieces::built_in();
        let table = FontTable::parse(pieces.get(FONTS).unwrap()).unwrap();
        let pages: Vec<(crate::art::Pixels, crate::art::Image)> = (0..table.pages)
            .map(|page| {
                let path = font_page_path(u16::try_from(page).unwrap());
                let mask = decode_mask(pieces.get(&path).unwrap()).unwrap();
                let four = mask.to_image();
                (crate::art::Pixels::White(std::sync::Arc::new(mask)), four)
            })
            .collect();
        let mut compared = 0;
        for family in crate::art::Family::ALL {
            let fam = &table.families[family.file_stem()];
            for size in &fam.sizes {
                let font = size.font(fam.factor);
                for ch in ('0'..='9').chain('A'..='Z').chain('a'..='z') {
                    let Some(g) = font.glyph(ch) else { continue };
                    let (one, four) = &pages[usize::from(g.page)];
                    let src = crate::draw::Rect::new(
                        f32::from(g.x),
                        f32::from(g.y),
                        f32::from(g.w),
                        f32::from(g.h),
                    );
                    for k in [0.75_f32, 1.3, 2.0] {
                        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                        let out = (
                            (f32::from(g.w) * k).round().max(1.0) as u32,
                            (f32::from(g.h) * k).round().max(1.0) as u32,
                        );
                        let a = resample_pixels(one, src, out);
                        let b = resample(four, src, out);
                        assert!(a == b, "{family:?} {} {ch:?} at {k}", size.size);
                        compared += 1;
                    }
                }
            }
        }
        assert!(compared > 1000, "{compared} glyphs compared");
    }
}
