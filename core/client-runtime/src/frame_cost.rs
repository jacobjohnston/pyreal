//! What share of the frame each part of the picture takes, measured for `@report` in about a
//! second where the player stands.
//!
//! The frame is timed as it plays, then for some frames with each pass finished on the GPU before
//! the next begins ([`Apart`](crate::perf_capture::Timing::Apart)): a GPU overlaps passes, and
//! one's time in play holds its waits on the others. The passes' own times give each part's share
//! of the frame in play.

use crate::frame::{FrameStep, STEPS};
use crate::perf_capture::Timing;
use crate::report::PresentCosts;

/// The frames timed as they play, and with their passes apart.
const PLAYED: usize = 24;
const APART: usize = 16;
/// The frames left out where the way they are drawn changes: a pass's time comes back late.
const SETTLE: usize = 4;

/// The parts of the picture, by the start of their passes' names; the first that fits.
/// `tools/frame-cost/frame_cost.py` has the same table, with what shares a pass split.
const PARTS: &[(&str, &[&str])] = &[
    (
        "ground, trees, objects and grass",
        &["gbuffer", "prepass", "hiz", "cull", "cover"],
    ),
    ("sun shadows", &["shadow-cull", "shadows"]),
    ("lamps", &["clusters", "lamp-shadows", "lamp light"]),
    ("ambient occlusion", &["gtao", "ao "]),
    ("global illumination", &["probes"]),
    ("reflections", &["mirror"]),
    ("water and ice", &["ripples", "water", "ice"]),
    ("sky and clouds", &["atmosphere", "clouds"]),
    ("lighting", &["lighting"]),
    (
        "weather, wet ground and tracks",
        &[
            "shelter",
            "roofs",
            "trails",
            "wet ground",
            "puddles",
            "weather",
        ],
    ),
    (
        "spells, smoke, fire and see-through things",
        &["haze", "vapor", "translucent", "oit", "faded"],
    ),
    ("god rays", &["air"]),
    ("bloom", &["bloom"]),
    ("exposure and color", &["exposure", "tonemap"]),
    (UPSCALING, &["resolve"]),
    ("interface", &["world marks", "ui blur", "composite"]),
];
const UPSCALING: &str = "upscaling and anti-aliasing";

/// The part of the picture the pass `name` draws.
#[must_use]
pub fn part_of(name: &str) -> Option<&'static str> {
    PARTS
        .iter()
        .find(|(_, starts)| starts.iter().any(|s| name.starts_with(s)))
        .map(|(part, _)| *part)
}

/// What a frame's measuring asks next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// Another frame, drawn as the last was.
    Frame,
    /// The frames from now on drawn this way.
    Draw(Timing),
    /// Nothing: it is done.
    Done,
}

/// A measurement under way.
#[derive(Debug, Default)]
pub struct FrameCost {
    frames: usize,
    span: Vec<f32>,
    processor: Vec<f32>,
    scale: Option<u32>,
    /// Each frame with its passes apart: its parts' times.
    apart: Vec<Vec<(&'static str, f32)>>,
    /// Those frames' whole times: all alike when nothing new was timed.
    apart_spans: Vec<f32>,
}

/// What was measured: milliseconds, the parts largest first.
#[derive(Debug, Clone, PartialEq)]
pub struct Cost {
    pub graphics: f32,
    pub processor: f32,
    /// The share of the picture's width the world is drawn at, percent.
    pub scale: Option<u32>,
    pub parts: Vec<(&'static str, f32)>,
}

impl FrameCost {
    /// The frame just finished: its steps, seconds each, and the presentation's costs.
    pub fn frame(&mut self, steps: &[f32; STEPS], costs: &PresentCosts) -> Next {
        self.frames += 1;
        let played = SETTLE + PLAYED;
        if self.frames <= played {
            if self.frames > SETTLE {
                let step = |name: &str| {
                    let mut s = costs.steps.iter();
                    s.find(|(n, _)| *n == name).map_or(0.0, |(_, ms)| *ms)
                };
                let paced = steps[FrameStep::PaceFrame.index()];
                let busy = (steps.iter().sum::<f32>() - paced) * 1000.0;
                self.span.push(costs.gpu_span);
                self.processor
                    .push((busy - step("gpu_wait") - step("present")).max(0.0));
                self.scale = costs.render_scale;
            }
            return if self.frames == played {
                Next::Draw(Timing::Apart)
            } else {
                Next::Frame
            };
        }
        if self.frames > played + SETTLE {
            self.apart.push(parts(costs));
            self.apart_spans.push(costs.gpu_span);
        }
        if self.apart.len() == APART {
            Next::Done
        } else {
            Next::Frame
        }
    }

    /// What was found; `None` where the GPU isn't timed or no new frame was.
    #[must_use]
    pub fn found(&self) -> Option<Cost> {
        let graphics = middle(&self.span);
        let first = *self.apart_spans.first()?;
        #[allow(clippy::float_cmp)]
        if graphics <= 0.0 || self.apart_spans.iter().all(|s| *s == first) {
            return None;
        }
        let names = PARTS.iter().map(|(name, _)| *name);
        let mut parts: Vec<(&'static str, f32)> = names
            .map(|name| {
                let of = |f: &Vec<(&str, f32)>| {
                    f.iter()
                        .find(|(n, _)| *n == name)
                        .map_or(0.0, |(_, ms)| *ms)
                };
                (name, middle(&self.apart.iter().map(of).collect::<Vec<_>>()))
            })
            .filter(|(_, ms)| *ms > 0.0)
            .collect();
        let total: f32 = parts.iter().map(|(_, ms)| ms).sum();
        for (_, ms) in &mut parts {
            *ms *= graphics / total;
        }
        parts.sort_by(|a, b| b.1.total_cmp(&a.1));
        Some(Cost {
            graphics,
            processor: middle(&self.processor),
            scale: self.scale,
            parts,
        })
    }
}

impl Cost {
    /// The line put in the report, after its first.
    #[must_use]
    pub fn line(&self) -> String {
        let mut line = format!(
            "frame cost graphics card {:.1} ms, processor {:.1} ms",
            self.graphics, self.processor
        );
        if let Some(scale) = self.scale {
            line.push_str(&format!(", drawn at {scale}%"));
        }
        for (name, ms) in &self.parts {
            if self.share(*ms) >= 1 {
                line.push_str(&format!("; {name} {ms:.1} ms {}%", self.share(*ms)));
            }
        }
        line
    }

    /// `ms` of the graphics card's time, percent.
    #[must_use]
    pub fn share(&self, ms: f32) -> u32 {
        // LINT-OK: a share, 0 to 100.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let share = (100.0 * ms / self.graphics).round() as u32;
        share
    }
}

/// `costs`' parts and their times. An upscaler of the system's (MetalFX) runs after the resolve
/// with no timer: its time is what the gap there has over the gaps between the other passes.
fn parts(costs: &PresentCosts) -> Vec<(&'static str, f32)> {
    let mut out: Vec<(&'static str, f32)> = Vec::new();
    let mut add = |part: &'static str, ms: f32| match out.iter_mut().find(|(n, _)| *n == part) {
        Some((_, sum)) => *sum += ms,
        None => out.push((part, ms)),
    };
    let mut passes: Vec<(&str, f32, f32)> = costs
        .gpu
        .iter()
        .zip(&costs.gpu_starts)
        .map(|((name, ms), (_, start))| (*name, *start, *ms))
        .collect();
    passes.sort_by(|a, b| a.1.total_cmp(&b.1));
    let (mut resolved, mut gaps) = (0.0, Vec::new());
    for w in passes.windows(2) {
        let gap = w[1].1 - (w[0].1 + w[0].2);
        if w[0].0 == "resolve" {
            resolved = gap;
        } else {
            gaps.push(gap);
        }
    }
    add(UPSCALING, (resolved - middle(&gaps)).max(0.0));
    for (name, _, ms) in passes {
        if let Some(part) = part_of(name) {
            add(part, ms);
        }
    }
    out
}

/// The mean of the middle half: past a hiccup, and between two kinds of frame that take turns, as
/// some shadow maps are drawn every other one.
fn middle(values: &[f32]) -> f32 {
    let mut v = values.to_vec();
    v.sort_by(f32::total_cmp);
    let v = &v[v.len() / 4..v.len() - v.len() / 4];
    #[allow(clippy::cast_precision_loss)]
    let n = v.len().max(1) as f32;
    v.iter().sum::<f32>() / n
}

#[cfg(test)]
mod tests {
    use super::*;

    fn costs(apart: bool, frame: usize) -> PresentCosts {
        // LINT-OK: a small frame number.
        #[allow(clippy::cast_precision_loss)]
        let wobble = (frame % 3) as f32 * 0.01;
        let passes: &[(&'static str, f32, f32)] = if apart {
            &[
                ("gbuffer", 0.0, 6.0),
                ("shadows", 6.1, 8.0),
                ("resolve", 14.2, 1.0),
                ("composite", 20.3, 1.0),
            ]
        } else {
            &[("gbuffer", 0.0, 9.0), ("shadows", 0.5, 9.5)]
        };
        PresentCosts {
            gpu: passes.iter().map(|p| (p.0, p.2)).collect(),
            gpu_starts: passes.iter().map(|p| (p.0, p.1)).collect(),
            gpu_span: if apart { 21.3 } else { 10.5 } + wobble,
            render_scale: Some(50),
            steps: vec![("gpu_wait", 4.0), ("present", 1.0)],
            ..PresentCosts::default()
        }
    }

    fn measured(still: bool) -> Option<Cost> {
        let mut steps = [0.0; STEPS];
        steps[FrameStep::DrawWorld.index()] = 0.010;
        steps[FrameStep::PaceFrame.index()] = 0.006;
        let (mut m, mut apart) = (FrameCost::default(), false);
        for frame in 0..200 {
            match m.frame(&steps, &costs(apart, if still { 0 } else { frame })) {
                Next::Frame => {}
                Next::Draw(how) => apart = how == Timing::Apart,
                Next::Done => return m.found(),
            }
        }
        panic!("it never ended");
    }

    #[test]
    fn the_parts_share_the_played_frame_as_their_passes_own_times_do() {
        let cost = measured(false).expect("a cost");
        // 6 + 8 + (1 + 5 of the upscaler) + 1 apart, of a frame that takes 10.5 in play.
        let shares: Vec<_> = cost
            .parts
            .iter()
            .map(|(n, ms)| (*n, cost.share(*ms)))
            .collect();
        assert_eq!(
            shares,
            [
                ("sun shadows", 38),
                ("ground, trees, objects and grass", 29),
                (UPSCALING, 29),
                ("interface", 5),
            ]
        );
        assert!((cost.processor - 5.0).abs() < 0.01, "{}", cost.processor);
        let line = cost.line();
        assert!(
            line.starts_with(
                "frame cost graphics card 10.5 ms, processor 5.0 ms, drawn at 50%; \
                 sun shadows 4.0 ms 38%; "
            ),
            "{line}"
        );
    }

    #[test]
    fn nothing_is_said_where_no_new_frame_was_timed() {
        assert_eq!(measured(true), None);
    }
}
