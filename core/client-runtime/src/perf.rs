//! The performance panel: the frame rate, the frame time and where the frame's time goes, drawn
//! over the game in the top left corner by the runtime itself, whatever the interface.
//!
//! It is shown while [`PERFORMANCE_PANEL`] is on, which the option and the
//! [`TOGGLE_PERFORMANCE_PANEL`] action set, and shows every line while [`DETAILED`] is on too. [`FramePerf`] keeps the last second of frames; the
//! panel is drawn through the presentation's overlay with a small font of its own, so it needs
//! no interface's files and draws the same on every interface, headless or on the web.
//!
//! [`PERFORMANCE_PANEL`]: pyreal_client_contract::options::performance::PERFORMANCE_PANEL
//! [`TOGGLE_PERFORMANCE_PANEL`]: pyreal_client_contract::actions::pyreal::TOGGLE_PERFORMANCE_PANEL
//! [`DETAILED`]: pyreal_client_contract::options::performance::DETAILED

use pyreal_client_contract::overlay::{
    OverlayDepth, OverlayItem, OverlayMaterial, OverlaySampler, OverlaySpace, OverlayTexture,
    OverlayVertex,
};
use pyreal_primitives::{TextureData, TextureFormat};

use crate::frame::{FrameStep, STEPS};

/// How many frames the averages are over at most.
pub const WINDOW: usize = 240;

/// The parts of a frame the panel names, each a run of [`FrameStep`]s.
pub const PHASES: [(&str, &[FrameStep]); 5] = [
    (
        "INPUT/NET",
        &[
            FrameStep::UiQueueStep,
            FrameStep::ClockSample,
            FrameStep::ProcessWindowEvents,
            FrameStep::NetworkStep,
            FrameStep::LoginEvents,
            FrameStep::PacketStep,
            FrameStep::AssetCacheStep,
        ],
    ),
    ("UI", &[FrameStep::UiStep]),
    ("WORLD", &[FrameStep::WorldViewStep]),
    (
        "DRAW",
        &[
            FrameStep::PrepareDevice,
            FrameStep::BeginFrame,
            FrameStep::DrawWorld,
            FrameStep::PresentFrame,
        ],
    ),
    ("PACE", &[FrameStep::PaceFrame]),
];

/// One frame as the panel counts it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Sample {
    /// Seconds from the start of the frame before to the start of this one.
    interval: f32,
    /// Seconds in each step of the frame before.
    steps: [f32; STEPS],
}

/// The last frames' times.
#[derive(Debug, Default)]
pub struct FramePerf {
    samples: std::collections::VecDeque<Sample>,
    last_start: Option<std::time::Instant>,
}

/// What the panel shows, worked out from [`FramePerf`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PerfSummary {
    /// Frames a second, over the frames kept.
    pub fps: f32,
    /// The mean frame time, in milliseconds.
    pub mean_ms: f32,
    /// The longest frame time kept, in milliseconds.
    pub max_ms: f32,
    /// The mean milliseconds of each of [`PHASES`].
    pub phases_ms: [f32; PHASES.len()],
    /// How many frames the figures are over.
    pub frames: usize,
}

impl FramePerf {
    /// A frame is starting at `now`, and the one before it spent `steps` in its steps. The
    /// seconds since the frame before began, once there was one.
    pub fn frame_started(&mut self, now: std::time::Instant, steps: [f32; STEPS]) -> Option<f32> {
        let last = self.last_start.replace(now)?;
        let interval = now.duration_since(last).as_secs_f32();
        self.push(interval, steps);
        Some(interval)
    }

    /// Record one frame of `interval` seconds.
    pub fn push(&mut self, interval: f32, steps: [f32; STEPS]) {
        if self.samples.len() == WINDOW {
            self.samples.pop_front();
        }
        self.samples.push_back(Sample { interval, steps });
    }

    /// The figures over the frames kept.
    #[must_use]
    pub fn summary(&self) -> PerfSummary {
        let n = self.samples.len();
        if n == 0 {
            return PerfSummary::default();
        }
        let total: f32 = self.samples.iter().map(|s| s.interval).sum();
        let max = self.samples.iter().map(|s| s.interval).fold(0.0, f32::max);
        let mut phases_ms = [0.0; PHASES.len()];
        for (slot, (_, steps)) in phases_ms.iter_mut().zip(PHASES) {
            let sum: f32 = self
                .samples
                .iter()
                .map(|s| steps.iter().map(|st| s.steps[st.index()]).sum::<f32>())
                .sum();
            #[allow(clippy::cast_precision_loss)]
            {
                *slot = sum / n as f32 * 1000.0;
            }
        }
        #[allow(clippy::cast_precision_loss)]
        let mean = total / n as f32;
        PerfSummary {
            fps: if total > 0.0 { 1.0 / mean } else { 0.0 },
            mean_ms: mean * 1000.0,
            max_ms: max * 1000.0,
            phases_ms,
            frames: n,
        }
    }
}

impl PerfSummary {
    /// The panel's lines of text: the frame rate and times, and with `detailed` each of
    /// [`PHASES`].
    #[must_use]
    pub fn lines(&self, detailed: bool) -> Vec<String> {
        let mut out = vec![
            format!("FPS {:6.1}", self.fps),
            format!("FRAME {:6.2} MS", self.mean_ms),
            format!("MAX   {:6.2} MS", self.max_ms),
        ];
        if detailed {
            for ((name, _), ms) in PHASES.iter().zip(self.phases_ms) {
                out.push(format!("{name:<9} {ms:6.2}"));
            }
        }
        out
    }
}

/// Seconds between asks for the video memory.
pub const MEMORY_EVERY: f64 = 1.0;

/// What the device itself reports the game holds in video memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceFigure {
    /// The graphics API that said so, as the panel names it.
    pub api: &'static str,
    /// Bytes in use.
    pub used: u64,
    /// Bytes the device suggests staying under, where it says.
    pub budget: Option<u64>,
}

/// The video memory the game holds, as the panel shows it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct VideoMemory {
    /// The device's own figure, where the platform gives one.
    pub device: Option<DeviceFigure>,
    /// The engine's count of its big owners, by name, bytes.
    pub parts: Vec<(&'static str, u64)>,
}

/// `bytes` in whole megabytes, rounded.
fn megabytes(bytes: u64) -> u64 {
    (bytes + (1 << 19)) >> 20
}

/// One memory line: `name` padded, then `bytes` in whole megabytes.
#[must_use]
pub fn memory_line(name: &str, bytes: u64) -> String {
    format!("{name:<16}{:6} MB", megabytes(bytes))
}

/// The plain panel's total, its figure lined up with FRAME and MAX.
#[must_use]
pub fn plain_memory_line(bytes: u64) -> String {
    format!("VRAM  {:6} MB", megabytes(bytes))
}

impl VideoMemory {
    /// The engine's parts together.
    #[must_use]
    pub fn counted(&self) -> u64 {
        self.parts.iter().map(|(_, b)| b).sum()
    }

    /// The total: the device's figure, or the engine's count without one.
    #[must_use]
    pub fn total(&self) -> u64 {
        self.device.map_or_else(|| self.counted(), |d| d.used)
    }

    /// The panel's memory lines: the total, and with `detailed` the total lined up with the budget
    /// where there is one, who measured the total, then each part and, beside a device's figure,
    /// what it holds beyond them.
    #[must_use]
    pub fn lines(&self, detailed: bool) -> Vec<String> {
        let counted = self.counted();
        if !detailed {
            return vec![plain_memory_line(self.total())];
        }
        let mut out = vec![memory_line("VRAM", self.total())];
        match self.device {
            Some(d) => {
                if let Some(budget) = d.budget {
                    out.push(memory_line("BUDGET", budget));
                }
                out.push(format!("{} REPORTS THE TOTAL", d.api));
            }
            None => out.push("PYREAL COUNTED THE TOTAL".to_owned()),
        }
        for (name, bytes) in &self.parts {
            out.push(memory_line(&format!("  {name}"), *bytes));
        }
        if let Some(d) = self.device {
            out.push(memory_line("  OTHER", d.used.saturating_sub(counted)));
        }
        out
    }
}

/// Every line the panel draws: the summary's, the render scale drawn now (which a Dynamic render
/// scale moves) when `detailed`, the video memory, and last the build's hash, as `build.py` names
/// its folder, when it has one.
#[must_use]
pub fn panel_lines(
    summary: &PerfSummary,
    scale: Option<u32>,
    memory: Option<&VideoMemory>,
    detailed: bool,
    hash: &str,
) -> Vec<String> {
    let mut lines = summary.lines(detailed);
    if let Some(scale) = scale.filter(|_| detailed) {
        lines.push(format!("{:<9} {scale:5}%", "SCALE"));
    }
    if let Some(memory) = memory {
        lines.extend(memory.lines(detailed));
    }
    if !hash.is_empty() {
        lines.push(format!("BUILD ID {hash}"));
    }
    lines
}

// ---------------------------------------------------------------------------------------------
// Drawing
// ---------------------------------------------------------------------------------------------

/// The panel's font sheet: every glyph of [`GLYPHS`] in one row, [`CELL_W`] by [`CELL_H`] each.
pub const FONT_TEXTURE: OverlayTexture = OverlayTexture {
    space: OverlaySpace::Local,
    key: 0x5045_5246_464F_4E54,
};

/// One glyph's cell in the font sheet, including its blank column and row.
pub const CELL_W: u32 = 6;
pub const CELL_H: u32 = 8;

/// How many screen pixels a font pixel covers.
pub const SCALE: f32 = 2.0;

/// A 5 by 7 font: each glyph is seven rows, the top one first, each row's five pixels in the low
/// five bits, the leftmost in the highest of them. Unknown characters draw as a blank.
pub const GLYPHS: &[(char, [u8; 7])] = &[
    (' ', [0, 0, 0, 0, 0, 0, 0]),
    ('0', [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E]),
    ('1', [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E]),
    ('2', [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F]),
    ('3', [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E]),
    ('4', [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02]),
    ('5', [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E]),
    ('6', [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E]),
    ('7', [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08]),
    ('8', [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E]),
    ('9', [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C]),
    ('.', [0, 0, 0, 0, 0, 0x0C, 0x0C]),
    ('/', [0x01, 0x01, 0x02, 0x04, 0x08, 0x10, 0x10]),
    ('%', [0x18, 0x19, 0x02, 0x04, 0x08, 0x13, 0x03]),
    ('-', [0, 0, 0, 0x1F, 0, 0, 0]),
    ('A', [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11]),
    ('B', [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E]),
    ('C', [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E]),
    ('D', [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E]),
    ('E', [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F]),
    ('F', [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10]),
    ('G', [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F]),
    ('H', [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11]),
    ('I', [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E]),
    ('J', [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C]),
    ('K', [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11]),
    ('L', [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F]),
    ('M', [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11]),
    ('N', [0x11, 0x11, 0x19, 0x15, 0x13, 0x11, 0x11]),
    ('O', [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E]),
    ('P', [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10]),
    ('Q', [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D]),
    ('R', [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11]),
    ('S', [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E]),
    ('T', [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04]),
    ('U', [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E]),
    ('V', [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04]),
    ('W', [0x11, 0x11, 0x11, 0x15, 0x15, 0x15, 0x0A]),
    ('X', [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11]),
    ('Y', [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04]),
    ('Z', [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F]),
    // Lower-case hex, for the build hash as its folder is named.
    ('a', [0, 0, 0x0E, 0x01, 0x0F, 0x11, 0x0F]),
    ('b', [0x10, 0x10, 0x16, 0x19, 0x11, 0x11, 0x1E]),
    ('c', [0, 0, 0x0E, 0x10, 0x10, 0x11, 0x0E]),
    ('d', [0x01, 0x01, 0x0D, 0x13, 0x11, 0x11, 0x0F]),
    ('e', [0, 0, 0x0E, 0x11, 0x1F, 0x10, 0x0E]),
    ('f', [0x06, 0x09, 0x08, 0x1C, 0x08, 0x08, 0x08]),
];

/// The font sheet's pixels: white where a glyph is drawn, clear elsewhere.
#[must_use]
pub fn font_sheet() -> TextureData {
    #[allow(clippy::cast_possible_truncation)]
    let width = CELL_W * GLYPHS.len() as u32;
    let mut px = vec![0u8; (width * CELL_H * 4) as usize];
    for (i, (_, rows)) in GLYPHS.iter().enumerate() {
        for (y, row) in rows.iter().enumerate() {
            for x in 0..5u32 {
                if row & (0x10 >> x) != 0 {
                    #[allow(clippy::cast_possible_truncation)]
                    let at = ((y as u32 * width + i as u32 * CELL_W + x) * 4) as usize;
                    px[at..at + 4].copy_from_slice(&[0xFF; 4]);
                }
            }
        }
    }
    TextureData {
        width,
        height: CELL_H,
        format: TextureFormat::Bgra8,
        levels: vec![px],
    }
}

/// The panel's backdrop colour and its text colour, `0xAARRGGBB`.
pub const BACKDROP: u32 = 0xB000_0000;
pub const TEXT: u32 = 0xFF7F_FF7F;

/// The panel as overlay triangles for a back buffer of `size` pixels: a dark backdrop, then the
/// lines. The backdrop is drawn from the font sheet's blank, so the panel needs one texture.
#[must_use]
pub fn panel_items(lines: &[String], size: (u32, u32)) -> Vec<OverlayItem> {
    #[allow(clippy::cast_precision_loss)]
    let (sw, sh) = (size.0.max(1) as f32, size.1.max(1) as f32);
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    let sheet_w = (CELL_W * GLYPHS.len() as u32) as f32;
    #[allow(clippy::cast_precision_loss)]
    let (cw, ch) = (CELL_W as f32 * SCALE, CELL_H as f32 * SCALE);
    let pad = 4.0;
    let cols = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
    #[allow(clippy::cast_precision_loss)]
    let (w, h) = (
        cols as f32 * cw + pad * 2.0,
        lines.len() as f32 * ch + pad * 2.0,
    );
    // Below the top edge, where the interfaces keep bars of their own.
    let (x0, y0) = (4.0, 40.0);
    let mut v = Vec::new();
    // Pixels to clip space, y up.
    let to_clip = |x: f32, y: f32| [x / sw * 2.0 - 1.0, 1.0 - y / sh * 2.0, 0.5];
    let mut quad = |x: f32, y: f32, w: f32, h: f32, uv: [f32; 4], color: u32| {
        let corners = [
            (x, y, uv[0], uv[1]),
            (x, y + h, uv[0], uv[3]),
            (x + w, y + h, uv[2], uv[3]),
            (x + w, y + h, uv[2], uv[3]),
            (x + w, y, uv[2], uv[1]),
            (x, y, uv[0], uv[1]),
        ];
        for (px, py, u, t) in corners {
            v.push(OverlayVertex {
                position: to_clip(px, py),
                color,
                uv: [u, t],
                grey: 0.0,
            });
        }
    };
    // The blank cell's middle, stretched: an opaque white texel times the backdrop colour would
    // need a second texture; the space glyph's cell is clear, so the backdrop takes the colour from
    // a lit pixel of the '.' glyph instead.
    let dot = GLYPHS.iter().position(|(c, _)| *c == '.').unwrap_or(0);
    #[allow(clippy::cast_precision_loss)]
    let solid_u = (dot as f32 * CELL_W as f32 + 2.5) / sheet_w;
    let solid_v = 5.5 / CELL_H as f32;
    quad(x0, y0, w, h, [solid_u, solid_v, solid_u, solid_v], BACKDROP);
    for (row, line) in lines.iter().enumerate() {
        for (col, c) in line.chars().enumerate() {
            let Some(i) = GLYPHS.iter().position(|(g, _)| *g == c) else {
                continue;
            };
            if c == ' ' {
                continue;
            }
            #[allow(clippy::cast_precision_loss)]
            let u0 = i as f32 * CELL_W as f32 / sheet_w;
            #[allow(clippy::cast_precision_loss)]
            let u1 = (i as f32 * CELL_W as f32 + CELL_W as f32) / sheet_w;
            #[allow(clippy::cast_precision_loss)]
            quad(
                x0 + pad + col as f32 * cw,
                y0 + pad + row as f32 * ch,
                cw,
                ch,
                [u0, 0.0, u1, 1.0],
                TEXT,
            );
        }
    }
    vec![OverlayItem::Triangles {
        material: OverlayMaterial::Image,
        texture: FONT_TEXTURE,
        sampler: OverlaySampler::POINT_CLAMP,
        depth: OverlayDepth::Over,
        vertices: v,
        clip: None,
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_averages_the_frames_and_names_the_longest() {
        let mut p = FramePerf::default();
        let mut steps = [0.0; STEPS];
        steps[FrameStep::DrawWorld.index()] = 0.004;
        steps[FrameStep::PresentFrame.index()] = 0.002;
        steps[FrameStep::UiStep.index()] = 0.001;
        p.push(0.010, steps);
        p.push(0.030, steps);
        let s = p.summary();
        assert_eq!(s.frames, 2);
        assert!((s.fps - 50.0).abs() < 0.01, "{s:?}");
        assert!((s.mean_ms - 20.0).abs() < 0.01);
        assert!((s.max_ms - 30.0).abs() < 0.01);
        assert!((s.phases_ms[3] - 6.0).abs() < 0.01, "DRAW");
        assert!((s.phases_ms[1] - 1.0).abs() < 0.01, "UI");
        for _ in 0..WINDOW {
            p.push(0.016, steps);
        }
        assert_eq!(p.summary().frames, WINDOW);
    }

    #[test]
    fn every_character_the_panel_writes_has_a_glyph() {
        let s = PerfSummary {
            fps: 59.9,
            mean_ms: 16.7,
            max_ms: 33.3,
            phases_ms: [0.5, 1.0, 2.0, 3.0, 10.0],
            frames: 60,
        };
        for line in s.lines(true) {
            for c in line.chars() {
                assert!(GLYPHS.iter().any(|(g, _)| *g == c), "{c:?} in {line:?}");
            }
        }
        let sheet = font_sheet();
        assert_eq!(
            sheet.levels[0].len(),
            (sheet.width * sheet.height * 4) as usize
        );
        let items = panel_items(&s.lines(true), (800, 600));
        let OverlayItem::Triangles { vertices, .. } = &items[0] else {
            panic!("triangles");
        };
        assert_eq!(vertices.len() % 6, 0);
        assert!(vertices
            .iter()
            .all(|v| v.position[0] >= -1.0 && v.position[1] <= 1.0));
    }

    #[test]
    fn the_build_hash_is_the_panels_last_line_in_glyphs_it_has() {
        let s = PerfSummary::default();
        let lines = panel_lines(&s, Some(75), None, true, "8ca518e9");
        assert_eq!(lines.last().map(String::as_str), Some("BUILD ID 8ca518e9"));
        assert!(lines.iter().any(|l| l.starts_with("SCALE")), "{lines:?}");
        assert_eq!(
            panel_lines(&s, None, None, true, ""),
            s.lines(true),
            "no hash, no line"
        );
        for line in panel_lines(&s, None, None, true, "0123456789abcdef") {
            for c in line.chars() {
                assert!(GLYPHS.iter().any(|(g, _)| *g == c), "{c:?} in {line:?}");
            }
        }
    }

    fn parts() -> Vec<(&'static str, u64)> {
        vec![
            ("FRAME PICTURES", 412 << 20),
            ("VAPOUR", 132 << 20),
            ("GAME TEXTURES", 300 << 20),
            ("PACK TEXTURES", 180 << 20),
            ("GEOMETRY", 520 << 20),
            ("PARTICLES", 8 << 20),
        ]
    }

    #[test]
    fn a_memory_line_rounds_to_whole_megabytes() {
        assert_eq!(
            memory_line("VAPOUR", 132 << 20),
            "VAPOUR             132 MB"
        );
        assert_eq!(
            memory_line("  OTHER", (1 << 20) - 1),
            "  OTHER              1 MB"
        );
        assert_eq!(memory_line("BUDGET", 0), "BUDGET               0 MB");
        assert_eq!(
            memory_line("VRAM", 10922 << 20).len(),
            memory_line("  FRAME PICTURES", 1).len(),
            "the figures line up"
        );
    }

    #[test]
    fn the_counted_total_is_the_sum_of_the_parts() {
        let m = VideoMemory {
            device: None,
            parts: parts(),
        };
        assert_eq!(m.counted(), (412 + 132 + 300 + 180 + 520 + 8) << 20);
        let lines = m.lines(true);
        assert_eq!(lines[0], memory_line("VRAM", 1552 << 20));
        assert_eq!(lines[1], "PYREAL COUNTED THE TOTAL");
        assert_eq!(lines.len(), 2 + 6, "no budget and no other line");
    }

    #[test]
    fn a_device_figure_is_the_total_and_says_whose_it_is() {
        let m = VideoMemory {
            device: Some(DeviceFigure {
                api: "METAL",
                used: 2000 << 20,
                budget: Some(10922 << 20),
            }),
            parts: parts(),
        };
        let lines = m.lines(true);
        assert_eq!(lines[0], memory_line("VRAM", 2000 << 20));
        assert_eq!(lines[1], memory_line("BUDGET", 10922 << 20));
        assert_eq!(lines[2], "METAL REPORTS THE TOTAL");
        assert_eq!(lines[3], memory_line("  FRAME PICTURES", 412 << 20));
        assert_eq!(
            lines.last().map(String::as_str),
            Some(memory_line("  OTHER", 448 << 20).as_str())
        );
        let short = VideoMemory {
            device: Some(DeviceFigure {
                api: "VULKAN",
                used: 1 << 20,
                budget: None,
            }),
            parts: parts(),
        };
        assert_eq!(short.lines(true)[1], "VULKAN REPORTS THE TOTAL");
        assert_eq!(
            short.lines(true).last().map(String::as_str),
            Some(memory_line("  OTHER", 0).as_str()),
            "less than counted shows none"
        );
        let s = PerfSummary::default();
        let all = panel_lines(&s, Some(100), Some(&m), true, "8ca518e9");
        assert_eq!(all.last().map(String::as_str), Some("BUILD ID 8ca518e9"));
        for api in ["METAL", "DIRECT3D", "VULKAN"] {
            let m = VideoMemory {
                device: Some(DeviceFigure {
                    api,
                    used: 1,
                    budget: Some(1),
                }),
                parts: parts(),
            };
            for line in m
                .lines(true)
                .iter()
                .chain(&VideoMemory::default().lines(true))
            {
                for c in line.chars() {
                    assert!(GLYPHS.iter().any(|(g, _)| *g == c), "{c:?} in {line:?}");
                }
            }
        }
    }
    #[test]
    fn the_plain_panel_is_the_frame_rate_times_memory_total_and_build() {
        let s = PerfSummary {
            fps: 59.9,
            mean_ms: 16.7,
            max_ms: 33.3,
            phases_ms: [0.5, 1.0, 2.0, 3.0, 10.0],
            frames: 60,
        };
        let metal = VideoMemory {
            device: Some(DeviceFigure {
                api: "METAL",
                used: 2000 << 20,
                budget: Some(10922 << 20),
            }),
            parts: parts(),
        };
        let plain = panel_lines(&s, Some(75), Some(&metal), false, "8ca518e9");
        assert_eq!(
            plain,
            [
                "FPS   59.9",
                "FRAME  16.70 MS",
                "MAX    33.30 MS",
                "VRAM    2000 MB",
                "BUILD ID 8ca518e9",
            ],
        );
        let counted = VideoMemory {
            device: None,
            parts: parts(),
        };
        assert_eq!(
            counted.lines(false),
            ["VRAM    1552 MB"],
            "the engine's count stands in for the device's"
        );
        let detailed = panel_lines(&s, Some(75), Some(&metal), true, "8ca518e9");
        assert_eq!(detailed.len(), 3 + PHASES.len() + 1 + 3 + 6 + 1 + 1);
        assert!(detailed.starts_with(&plain[..3]), "{detailed:?}");
        let end = |l: &str| l.find(" M").unwrap();
        assert_eq!(
            end(&plain[3]),
            end(&plain[1]),
            "VRAM's figure ends under FRAME's"
        );
        assert_eq!(end(&plain[3]), end(&plain[2]), "and under MAX's");
    }
}
