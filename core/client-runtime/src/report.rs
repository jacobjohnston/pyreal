//! The visual report (`@report`, CD-report-commands): one line saying where the player stands,
//! where the camera is and how the frame is drawn, so a picture seen on one machine can be drawn
//! again on another, exactly.
//!
//! The line is a list of fields, `; ` between them, each a name and its value:
//!
//! ```text
//! dereth report 1; loc 0xA8B3003A [186.312866 32.373905 89.739655] -0.710460 0.000000 -0.000000 -0.703737;
//! camera 0xA8B3 [182.21875 35.5 91.25] yaw -1.5707964 pitch -0.2617994 cell 0xA8B3003A;
//! eye 0xA8B3 [182.21875 35.5 91.4]; fov 90 vertical 61.92751 aspect 1; mode chase;
//! time 0.412 Midsong, server's clock; clock 1234567.25; weather auto; renderer wgpu;
//! better lighting on; effects Lighting=4,Shadows=4; render scale 100;
//! art pack 1a2b3c4d5e6f7a8b Remastered; knobs 0f1e2d3c4b5a6978 walk_cap=0.3,cliffs=0;
//! draw distance 8; window 1920x1080; viewport 0 0 1920 1080; build pyreal-client 0.4.4 1f1943a4
//! ```
//!
//! (one line, broken here to be read). `loc` is `@loc`'s own text. The camera's place is in meters
//! from the south-west corner of the landblock it names, which is the block the world is drawn
//! around and need not be the one it stands in, and its numbers are written so they read back as
//! the very same numbers: a camera read back from the line is the camera the frame was drawn
//! from. `eye` is where the frame was drawn from when Better Lighting draws the camera moved with
//! the ground it draws. Fields this client does not know are left out; a reader skips fields it
//! does not know. `@minreport` writes the same line up to `mode`, then `draw distance`, `window`
//! and `viewport`.

use pyreal_primitives::{CellId, Frame, Position, Quat, Vec3};

use crate::camera::FreeCamera;

/// The first field of every report line, with the line's version.
pub const HEADER: &str = "dereth report 1";

/// Between two fields.
pub const SEPARATOR: &str = "; ";

/// A landblock's side, meters.
const BLOCK: f32 = 192.0;

/// How a presentation draws the frame, as it answers [`crate::present::Presentation::render_context`].
/// A presentation with no device answers the default: nothing known.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RenderContext {
    /// The renderer drawing, `wgpu`; empty without one.
    pub renderer: String,
    /// The graphics adapter's name.
    pub adapter: String,
    /// Its driver, where the renderer can say.
    pub driver: String,
    /// How frames are presented: the swap chain's mode, or how often the device waits for the
    /// screen.
    pub present_mode: String,
    /// Whether Better Lighting draws the frame.
    pub better_lighting: bool,
    /// Better Lighting's effects as the options page has them, `Name=value` a comma between.
    pub effects: String,
    /// The art pack drawn: its name, and the hash of its manifest and every file it read.
    pub art_pack: Option<(String, String)>,
    /// The share of the frame's pixels Better Lighting draws the world at, each way, percent.
    pub render_scale: u32,
    /// The hash of the drawn ground's tuning file as it was last read, once it has been.
    pub knobs_hash: Option<String>,
    /// The drawn ground's knobs that differ from their defaults, `name` and value.
    pub changed_knobs: Vec<(String, String)>,
    /// Where the frame is drawn from, in render space, when the presentation draws the camera
    /// moved from where the camera stands.
    pub drawn_eye: Option<Vec3>,
}

/// What the presentation's own parts of the last frame took, for a performance capture
/// ([`crate::present::Presentation::frame_costs`]). Milliseconds.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PresentCosts {
    /// The walk of the world that records the frame's draws.
    pub walk: f32,
    /// The copy of the frame handed to Better Lighting.
    pub snapshot: f32,
    /// The drawn ground's upkeep.
    pub drawn_ground: f32,
    /// Better Lighting's whole time on the processor.
    pub better_lighting: f32,
    /// The presentation's parts of the frame on the processor, by name; `render` holds `upload`,
    /// `rays` and `pipelines`, and `gpu_wait` is time spent waiting on the device.
    pub steps: Vec<(&'static str, f32)>,
    /// Each pass's time preparing the frame.
    pub prepare: Vec<(&'static str, f32)>,
    /// Each pass's time recording its work.
    pub encode: Vec<(&'static str, f32)>,
    /// Each pass's time on the GPU, where the device has timestamps; a few frames late.
    pub gpu: Vec<(&'static str, f32)>,
    /// When each of those passes began, after the frame's first pass did.
    pub gpu_starts: Vec<(&'static str, f32)>,
    /// From the first pass's start to the last one's end: the GPU overlaps passes, so their
    /// times can add up to more, and work with no timer of its own (MetalFX) is only in here.
    pub gpu_span: f32,
    /// The share of the picture's width the world is drawn at, percent.
    pub render_scale: Option<u32>,
    /// What the presentation did besides its passes, for the hitch reports.
    pub work: Option<PresentWork>,
}

/// What the presentation did in a frame besides drawing its passes: its parts on the processor,
/// what it made, and what the land's streaming was doing, for the hitch reports
/// ([`crate::hitch`]). Milliseconds, counts this frame, and the streaming's totals so far.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PresentWork {
    /// The land's streaming as a whole, and its parts: choosing a new square, loading one at once
    /// (and the part of that spent waiting on the planners), placing, the switch and freeing.
    pub stream_ms: f32,
    pub retarget_ms: f32,
    pub load_ms: f32,
    pub load_wait_ms: f32,
    pub place_ms: f32,
    pub switch_ms: f32,
    pub evict_ms: f32,
    /// The objects made to say what the world says.
    pub sync_ms: f32,
    /// Writing the changed instances, materials and pictures to the device.
    pub upload_ms: f32,
    /// The ray-tracing structures' upkeep, and making pipelines and shader modules.
    pub rays_ms: f32,
    pub pipeline_ms: f32,
    /// Recording and submitting the frame's passes, uploads and rays included.
    pub render_ms: f32,
    /// Waiting on the device: for the frame to finish (no window) or for a picture to draw into.
    pub gpu_wait_ms: f32,
    /// Handing the picture to the window.
    pub present_ms: f32,
    /// Made this frame: pictures and their kilobytes, meshes, pipelines and shader modules,
    /// bottom and top ray-tracing levels, bindless groups; and the streaming's placing steps.
    pub textures: u32,
    pub texture_kb: u32,
    pub meshes: u32,
    pub pipelines: u32,
    pub blas: u32,
    pub tlas: u32,
    pub bind_groups: u32,
    pub steps: u32,
    /// The square drawn round its centre block, and the one being placed.
    pub centre: Option<(i32, i32)>,
    pub target: Option<(i32, i32)>,
    /// The block the drawn far terrain was made round, and the one a far field is being made
    /// round.
    pub far_centre: Option<(i32, i32)>,
    pub far_asked: Option<(i32, i32)>,
    /// Blocks placed, still to place, asked of the planners and not back, planned and not placed;
    /// jobs in the planners' queues; far blocks whose trees are asked for.
    pub blocks: u32,
    pub pending: u32,
    pub asked: u32,
    pub planned: u32,
    pub queued: u32,
    pub trees_asked: u32,
    /// The streaming's totals since the world was made.
    pub full_loads: u64,
    pub switches: u64,
    pub rebases: u64,
    pub evictions: u64,
    pub blocks_placed: u64,
    pub blocks_removed: u64,
    /// The streaming's last step, and its longest so far.
    pub last_step: &'static str,
    pub worst_step_ms: f32,
}

/// A short hash of some content: the first eight bytes of its BLAKE3 hash, in hex.
#[derive(Debug, Clone, Default)]
pub struct ContentHash(blake3::Hasher);

impl ContentHash {
    /// A hash of nothing yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Add `bytes`.
    pub fn update(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }

    /// Add a named part: its name, its length and its bytes, so two parts never run together.
    pub fn part(&mut self, name: &str, bytes: &[u8]) {
        let len = |n: usize| u64::try_from(n).unwrap_or(u64::MAX).to_le_bytes();
        self.0.update(&len(name.len()));
        self.0.update(name.as_bytes());
        self.0.update(&len(bytes.len()));
        self.0.update(bytes);
    }

    /// The hash, sixteen hex digits.
    #[must_use]
    pub fn finish(&self) -> String {
        self.0.finalize().as_bytes()[..8]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    /// The hash of `bytes` alone.
    #[must_use]
    pub fn of(bytes: &[u8]) -> String {
        let mut h = Self::new();
        h.update(bytes);
        h.finish()
    }
}

/// Where the camera stands and how it is turned, in meters from the south-west corner of a
/// landblock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReportCamera {
    /// The landblock the place is measured from, `0xXXYY`.
    pub block: u16,
    /// Meters east, north and up from its south-west corner: outside 0 to 192 when the camera
    /// stands in another block.
    pub origin: Vec3,
    /// Radians counter-clockwise from north.
    pub yaw: f32,
    /// Radians, up positive.
    pub pitch: f32,
    /// The cell the camera stands in, where it is known.
    pub cell: Option<u32>,
}

impl ReportCamera {
    /// `camera`, which stands in the render space whose origin is the south-west corner of
    /// `viewer_block`, measured from that block's corner, in `cell` where it is known.
    #[must_use]
    pub fn from_render(camera: &FreeCamera, viewer_block: (i32, i32), cell: Option<u32>) -> Self {
        Self {
            block: block_id(viewer_block),
            origin: camera.position,
            yaw: camera.yaw,
            pitch: camera.pitch,
            cell,
        }
    }

    /// The camera in the render space whose origin is the south-west corner of `viewer_block`:
    /// exactly the camera it was made from when that is the block it was measured from.
    #[must_use]
    pub fn to_render(&self, viewer_block: (i32, i32)) -> FreeCamera {
        let (bx, by) = block_xy(self.block);
        // LINT-OK: a block index difference, at most 255, far inside f32's exact range.
        #[allow(clippy::cast_precision_loss)]
        let (dx, dy) = (
            (bx - viewer_block.0) as f32 * BLOCK,
            (by - viewer_block.1) as f32 * BLOCK,
        );
        FreeCamera {
            position: Vec3::new(self.origin.x + dx, self.origin.y + dy, self.origin.z),
            yaw: self.yaw,
            pitch: self.pitch,
        }
    }
}

/// Holds `world` where `report` says: the body at the reported place (`place` once, on the first
/// frame there is one), the camera where it stood and the cell it stood in, the weather. For a
/// run started with `--report`.
pub fn hold(
    report: &VisualReport,
    world: Option<&mut crate::world_state::WorldState>,
    place: bool,
) {
    let Some(ws) = world else {
        return;
    };
    if place {
        if let (Some(loc), Some(c)) = (report.loc, ws.character.as_mut()) {
            c.teleport(loc);
        }
        ws.weather = match report.weather.as_str() {
            "clear" => crate::weather::Weather::Clear,
            "rain" => crate::weather::Weather::Rain,
            "storm" => crate::weather::Weather::Storm,
            "snow" => crate::weather::Weather::Snow,
            _ => crate::weather::Weather::Auto,
        };
    }
    let (Some(c), Some(block)) = (report.camera, ws.viewer_block()) else {
        return;
    };
    ws.camera = c.to_render(block);
    if let (Some(cell), Some(body)) = (c.cell, ws.character.as_mut()) {
        body.camera.viewer_cell = Some(pyreal_primitives::CellId(cell));
    }
}

/// The landblock id `0xXXYY` of block `(x, y)`.
#[must_use]
pub fn block_id((x, y): (i32, i32)) -> u16 {
    // LINT-OK: block coordinates are 0 to 255.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let id = ((x.clamp(0, 255) as u16) << 8) | (y.clamp(0, 255) as u16);
    id
}

/// Block `(x, y)` of the landblock id `0xXXYY`.
#[must_use]
pub fn block_xy(block: u16) -> (i32, i32) {
    (i32::from(block >> 8), i32::from(block & 0xFF))
}

/// The outdoor cell of `block` holding the block-local point `(x, y)`.
#[must_use]
pub fn outdoor_cell(block: u16, x: f32, y: f32) -> u32 {
    // LINT-OK: a block-local position to its cell's column and row, 0 to 7.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (cx, cy) = (
        (x / 24.0).floor().clamp(0.0, 7.0) as u32,
        (y / 24.0).floor().clamp(0.0, 7.0) as u32,
    );
    (u32::from(block) << 16) | (cx * 8 + cy + 1)
}

/// The sky clock, as the report has it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ReportTime {
    /// The fraction of the day, 0 midnight and 0.5 noon.
    pub fraction: f32,
    /// The region's name for that part of the day.
    pub name: String,
    /// Whether this client has moved its clock off the server's (`@tod`).
    pub set_here: bool,
    /// The absolute Dereth second the sky is drawn at: the calendar's day and its hour.
    pub clock: f64,
}

/// Everything a report line says. See the module header.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct VisualReport {
    /// Where the player stands, as `@loc` says it.
    pub loc: Option<Position>,
    pub camera: Option<ReportCamera>,
    /// Where the frame is drawn from, measured from the camera's block, when that is not where
    /// the camera stands.
    pub eye: Option<Vec3>,
    /// The field of view the player chose, degrees, and the one the frame is drawn with
    /// upright, degrees.
    pub fov: f32,
    pub vertical_fov: f32,
    /// The aspect ratio the player chose, as the option stores it.
    pub aspect: u32,
    /// Which camera: `chase`, `first person`, `map`, `orbit` or `free`.
    pub mode: String,
    pub time: Option<ReportTime>,
    /// The weather asked for (`@weather`'s word), and whether the player's options leave the
    /// falling weather out.
    pub weather: String,
    pub weather_off: bool,
    pub render: RenderContext,
    /// The landscape's draw distance, blocks each way.
    pub draw_distance: u32,
    /// The window's size, pixels.
    pub window: (u32, u32),
    /// The 3D view's rectangle in it: x, y, width, height.
    pub viewport: Option<(u32, u32, u32, u32)>,
    /// The client's name and version, and the commit it was built from.
    pub build: String,
}

/// `@loc`'s text for `p`: the cell, the place and the turn, six places each.
#[must_use]
pub fn loc_text(p: &Position) -> String {
    crate::interaction::position_to_string(p)
}

fn on_off(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

/// A name or a word a field holds, kept to one field: no field separator in it.
fn clean(text: &str) -> String {
    text.replace(';', ",").replace(['\r', '\n'], " ")
}

impl VisualReport {
    /// The report as one line. See the module header.
    #[must_use]
    pub fn line(&self) -> String {
        let mut f = self.place_fields();
        self.push_frame_fields(&mut f);
        f.join(SEPARATOR)
    }

    /// `@minreport`'s line: the header, `loc`, `camera`, `eye`, `fov`, `mode`, `draw distance`,
    /// `window` and `viewport` alone, written as [`Self::line`] writes them.
    #[must_use]
    pub fn min_line(&self) -> String {
        let mut f = self.place_fields();
        self.push_view_fields(&mut f);
        f.join(SEPARATOR)
    }

    /// The draw distance, the window's size and the 3D view's rectangle in it.
    fn push_view_fields(&self, f: &mut Vec<String>) {
        f.push(format!("draw distance {}", self.draw_distance));
        f.push(format!("window {}x{}", self.window.0, self.window.1));
        if let Some((x, y, w, h)) = self.viewport {
            f.push(format!("viewport {x} {y} {w} {h}"));
        }
    }

    /// The header and the fields saying where the player and the camera are.
    fn place_fields(&self) -> Vec<String> {
        let mut f: Vec<String> = vec![HEADER.to_owned()];
        f.push(match &self.loc {
            Some(p) => format!("loc {}", loc_text(p)),
            None => "loc none".to_owned(),
        });
        if let Some(c) = &self.camera {
            let mut field = format!(
                "camera {:#06X} [{} {} {}] yaw {} pitch {}",
                c.block, c.origin.x, c.origin.y, c.origin.z, c.yaw, c.pitch
            );
            if let Some(cell) = c.cell {
                field.push_str(&format!(" cell {cell:#010X}"));
            }
            f.push(field);
            if let Some(eye) = self.eye {
                f.push(format!(
                    "eye {:#06X} [{} {} {}]",
                    c.block, eye.x, eye.y, eye.z
                ));
            }
        }
        f.push(format!(
            "fov {} vertical {} aspect {}",
            self.fov, self.vertical_fov, self.aspect
        ));
        f.push(format!("mode {}", clean(&self.mode)));
        f
    }

    /// The fields after [`Self::place_fields`]: the sky, the renderer, the window and the build.
    fn push_frame_fields(&self, f: &mut Vec<String>) {
        if let Some(t) = &self.time {
            let name = if t.name.is_empty() {
                String::new()
            } else {
                format!(" {}", clean(&t.name))
            };
            let whose = if t.set_here {
                "set here"
            } else {
                "server's clock"
            };
            f.push(format!("time {:.3}{name}, {whose}", t.fraction.max(0.0)));
            f.push(format!("clock {}", t.clock));
        }
        f.push(if self.weather_off {
            format!("weather {}, falling weather off", clean(&self.weather))
        } else {
            format!("weather {}", clean(&self.weather))
        });
        let r = &self.render;
        f.push(format!(
            "renderer {}",
            if r.renderer.is_empty() {
                "none".to_owned()
            } else {
                clean(&r.renderer)
            }
        ));
        f.push(format!("better lighting {}", on_off(r.better_lighting)));
        if r.better_lighting {
            if !r.effects.is_empty() {
                f.push(format!("effects {}", clean(&r.effects)));
            }
            f.push(format!("render scale {}", r.render_scale));
        }
        f.push(match &r.art_pack {
            Some((name, hash)) => format!("art pack {hash} {}", clean(name)),
            None => "art pack none".to_owned(),
        });
        if r.knobs_hash.is_some() || !r.changed_knobs.is_empty() {
            let hash = r.knobs_hash.as_deref().unwrap_or("none");
            let changed = r
                .changed_knobs
                .iter()
                .map(|(n, v)| format!("{n}={v}"))
                .collect::<Vec<_>>()
                .join(",");
            if changed.is_empty() {
                f.push(format!("knobs {hash}"));
            } else {
                f.push(format!("knobs {hash} {}", clean(&changed)));
            }
        }
        self.push_view_fields(f);
        f.push(format!("build {}", clean(&self.build)));
    }

    /// Read a report line back. Fields it does not know are skipped, and so is anything before
    /// the report's first field, so a line pasted with a chat stamp in front of it reads, and
    /// every line after it, so a paste with `@report`'s objects reads as its line.
    ///
    /// # Errors
    /// The line is not a report, or a field it knows does not read, as a sentence.
    pub fn parse(line: &str) -> Result<Self, String> {
        let start = line
            .find(HEADER)
            .ok_or_else(|| format!("not a report line: it does not start {HEADER:?}"))?;
        let line = line[start..].lines().next().unwrap_or_default();
        let mut r = Self::default();
        for field in line.trim().split(';').map(str::trim).skip(1) {
            let bad = |what: &str| format!("the report's {what} does not read: {field:?}");
            if let Some(v) = field.strip_prefix("loc ") {
                if v != "none" {
                    r.loc = Some(parse_loc(v).ok_or_else(|| bad("loc"))?);
                }
            } else if let Some(v) = field.strip_prefix("camera ") {
                r.camera = Some(parse_camera(v).ok_or_else(|| bad("camera"))?);
            } else if let Some(v) = field.strip_prefix("eye ") {
                let (_, p, _) = parse_block_point(v).ok_or_else(|| bad("eye"))?;
                r.eye = Some(p);
            } else if let Some(v) = field.strip_prefix("fov ") {
                let w: Vec<&str> = v.split_whitespace().collect();
                let num = |i: usize| w.get(i).and_then(|s| s.parse::<f32>().ok());
                r.fov = num(0).ok_or_else(|| bad("fov"))?;
                for pair in w[1..].chunks(2) {
                    match pair {
                        ["vertical", v] => {
                            r.vertical_fov = v.parse().map_err(|_| bad("fov"))?;
                        }
                        ["aspect", v] => r.aspect = v.parse().map_err(|_| bad("fov"))?,
                        _ => {}
                    }
                }
            } else if let Some(v) = field.strip_prefix("mode ") {
                r.mode = v.to_owned();
            } else if let Some(v) = field.strip_prefix("time ") {
                let (head, whose) = v.rsplit_once(", ").unwrap_or((v, ""));
                let (fraction, name) = head.split_once(' ').unwrap_or((head, ""));
                let t = r.time.get_or_insert_with(ReportTime::default);
                t.fraction = fraction.parse().map_err(|_| bad("time"))?;
                t.name = name.to_owned();
                t.set_here = whose == "set here";
            } else if let Some(v) = field.strip_prefix("clock ") {
                r.time.get_or_insert_with(ReportTime::default).clock =
                    v.parse().map_err(|_| bad("clock"))?;
            } else if let Some(v) = field.strip_prefix("weather ") {
                let (word, rest) = v.split_once(", ").unwrap_or((v, ""));
                r.weather = word.to_owned();
                r.weather_off = rest == "falling weather off";
            } else if let Some(v) = field.strip_prefix("renderer ") {
                r.render.renderer = if v == "none" {
                    String::new()
                } else {
                    v.to_owned()
                };
            } else if let Some(v) = field.strip_prefix("better lighting ") {
                r.render.better_lighting = v == "on";
            } else if field.starts_with("retail look ") {
                // An older report's: the retail look is gone.
            } else if let Some(v) = field.strip_prefix("effects ") {
                r.render.effects = v.to_owned();
            } else if let Some(v) = field.strip_prefix("render scale ") {
                r.render.render_scale = v.parse().map_err(|_| bad("render scale"))?;
            } else if let Some(v) = field.strip_prefix("art pack ") {
                if v != "none" {
                    let (hash, name) = v.split_once(' ').unwrap_or((v, ""));
                    r.render.art_pack = Some((name.to_owned(), hash.to_owned()));
                }
            } else if let Some(v) = field.strip_prefix("knobs ") {
                let (hash, changed) = v.split_once(' ').unwrap_or((v, ""));
                r.render.knobs_hash = (hash != "none").then(|| hash.to_owned());
                r.render.changed_knobs = changed
                    .split(',')
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| {
                        let (n, v) = s.split_once('=').ok_or_else(|| bad("knobs"))?;
                        Ok((n.trim().to_owned(), v.trim().to_owned()))
                    })
                    .collect::<Result<_, String>>()?;
            } else if let Some(v) = field.strip_prefix("draw distance ") {
                r.draw_distance = v.parse().map_err(|_| bad("draw distance"))?;
            } else if let Some(v) = field.strip_prefix("window ") {
                let (w, h) = v.split_once('x').ok_or_else(|| bad("window"))?;
                r.window = (
                    w.parse().map_err(|_| bad("window"))?,
                    h.parse().map_err(|_| bad("window"))?,
                );
            } else if let Some(v) = field.strip_prefix("viewport ") {
                let n: Vec<&str> = v.split_whitespace().collect();
                let [x, y, w, h] = n.as_slice() else {
                    return Err(bad("viewport"));
                };
                r.viewport = Some((
                    x.parse().map_err(|_| bad("viewport"))?,
                    y.parse().map_err(|_| bad("viewport"))?,
                    w.parse().map_err(|_| bad("viewport"))?,
                    h.parse().map_err(|_| bad("viewport"))?,
                ));
            } else if let Some(v) = field.strip_prefix("build ") {
                r.build = v.to_owned();
            }
        }
        Ok(r)
    }

    /// The drawn ground's changed knobs in the tuning file's form, a line each.
    #[must_use]
    pub fn knobs_text(&self) -> String {
        self.render
            .changed_knobs
            .iter()
            .map(|(n, v)| format!("{n} = {v}\n"))
            .collect()
    }
}

/// `0xCCCCCCCC [x y z] w x y z`, `@loc`'s text.
fn parse_loc(v: &str) -> Option<Position> {
    let (cell, rest) = v.split_once(' ')?;
    let cell = u32::from_str_radix(
        cell.trim()
            .trim_start_matches("0x")
            .trim_start_matches("0X"),
        16,
    )
    .ok()?;
    let (point, turn) = rest.trim().strip_prefix('[')?.split_once(']')?;
    let p: Vec<f32> = point
        .split_whitespace()
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    let q: Vec<f32> = turn
        .split_whitespace()
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    let ([x, y, z], [w, qx, qy, qz]) = (p.as_slice(), q.as_slice()) else {
        return None;
    };
    Some(Position::new(
        CellId(cell),
        Frame::new(Vec3::new(*x, *y, *z), Quat::new(*w, *qx, *qy, *qz)),
    ))
}

/// `0xXXYY [x y z]` and what follows it.
fn parse_block_point(v: &str) -> Option<(u16, Vec3, &str)> {
    let (block, rest) = v.split_once(' ')?;
    let block =
        u16::from_str_radix(block.trim_start_matches("0x").trim_start_matches("0X"), 16).ok()?;
    let (point, tail) = rest.trim().strip_prefix('[')?.split_once(']')?;
    let p: Vec<f32> = point
        .split_whitespace()
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    let [x, y, z] = p.as_slice() else {
        return None;
    };
    Some((block, Vec3::new(*x, *y, *z), tail.trim()))
}

/// `0xXXYY [x y z] yaw Y pitch P[ cell 0xCCCCCCCC]`.
fn parse_camera(v: &str) -> Option<ReportCamera> {
    let (block, origin, tail) = parse_block_point(v)?;
    let w: Vec<&str> = tail.split_whitespace().collect();
    let mut c = ReportCamera {
        block,
        origin,
        yaw: 0.0,
        pitch: 0.0,
        cell: None,
    };
    let (mut yaw, mut pitch) = (None, None);
    for pair in w.chunks(2) {
        match pair {
            ["yaw", v] => yaw = v.parse().ok(),
            ["pitch", v] => pitch = v.parse().ok(),
            ["cell", v] => {
                c.cell =
                    u32::from_str_radix(v.trim_start_matches("0x").trim_start_matches("0X"), 16)
                        .ok();
            }
            _ => {}
        }
    }
    c.yaw = yaw?;
    c.pitch = pitch?;
    Some(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> VisualReport {
        VisualReport {
            loc: Some(Position::new(
                CellId(0xA8B3_003A),
                Frame::new(
                    Vec3::new(186.312_87, 32.373_905, 89.739_655),
                    Quat::new(-0.710_46, 0.0, -0.0, -0.703_737),
                ),
            )),
            camera: Some(ReportCamera {
                block: 0xA8B3,
                origin: Vec3::new(182.218_75, -0.100_000_38, 91.250_01),
                yaw: -1.570_796_4,
                pitch: -0.261_799_4,
                cell: Some(0xA8B3_003A),
            }),
            eye: Some(Vec3::new(182.218_75, -0.100_000_38, 91.400_01)),
            fov: 90.0,
            vertical_fov: 61.927_51,
            aspect: 1,
            mode: "chase".into(),
            time: Some(ReportTime {
                fraction: 0.412_345,
                name: "Midsong".into(),
                set_here: true,
                clock: 1_234_567.123_456_789,
            }),
            weather: "rain".into(),
            weather_off: true,
            render: RenderContext {
                renderer: "wgpu".into(),
                better_lighting: true,
                effects: "Lighting=4,Shadows=4".into(),
                art_pack: Some(("Remastered; v2".into(), "1a2b3c4d5e6f7a8b".into())),
                render_scale: 75,
                knobs_hash: Some("0f1e2d3c4b5a6978".into()),
                changed_knobs: vec![
                    ("walk_cap".into(), "0.3".into()),
                    ("cliffs".into(), "0".into()),
                ],
                ..RenderContext::default()
            },
            draw_distance: 8,
            window: (1920, 1080),
            viewport: Some((0, 0, 1920, 1080)),
            build: "pyreal-client 0.4.4 1f1943a4".into(),
        }
    }

    #[test]
    fn a_report_line_reads_back_as_the_report_it_was_written_from() {
        let report = sample();
        let line = report.line();
        assert!(!line.contains('\n'), "{line}");
        let back = VisualReport::parse(&line).unwrap();
        // The pack's name loses its field separator; everything else reads back exactly, the
        // camera's numbers to the bit.
        let mut want = report.clone();
        want.render.art_pack = Some(("Remastered, v2".into(), "1a2b3c4d5e6f7a8b".into()));
        // `@loc` writes six places.
        let (have_loc, want_loc) = (back.loc.unwrap(), want.loc.unwrap());
        assert_eq!(have_loc.cell, want_loc.cell);
        assert!((have_loc.frame.origin.x - want_loc.frame.origin.x).abs() < 1e-5);
        want.loc = back.loc;
        // The time's fraction is written to three places.
        want.time.as_mut().unwrap().fraction = 0.412;
        assert_eq!(back, want);
        let c = back.camera.unwrap();
        let w = report.camera.unwrap();
        for (a, b) in [
            (c.origin.x, w.origin.x),
            (c.origin.y, w.origin.y),
            (c.origin.z, w.origin.z),
            (c.yaw, w.yaw),
            (c.pitch, w.pitch),
        ] {
            assert_eq!(a.to_bits(), b.to_bits());
        }
        assert_eq!(
            back.time.as_ref().unwrap().clock.to_bits(),
            report.time.unwrap().clock.to_bits()
        );
        assert_eq!(back.knobs_text(), "walk_cap = 0.3\ncliffs = 0\n");
    }

    #[test]
    fn a_line_pasted_after_a_chat_stamp_reads_and_unknown_fields_are_skipped() {
        let line = format!("[12:01] {}; a field from later 7", sample().line());
        let back = VisualReport::parse(&line).unwrap();
        assert_eq!(back.window, (1920, 1080));
        assert!(VisualReport::parse("Your location is: 0xA8B3003A [1 2 3] 1 0 0 0").is_err());
        let broken = sample().line().replace("yaw -1.5707964", "yaw west");
        assert!(VisualReport::parse(&broken).is_err());
    }

    #[test]
    fn a_minreport_line_reads_as_the_same_camera_and_place_as_the_full_report() {
        let report = sample();
        let (full, min) = (report.line(), report.min_line());
        let (place, view) = min.split_once("; draw distance ").unwrap();
        assert!(
            full.starts_with(&format!("{place}{SEPARATOR}time ")),
            "{full}\n{min}"
        );
        assert!(place.ends_with("; mode chase"), "{min}");
        assert_eq!(view, "8; window 1920x1080; viewport 0 0 1920 1080");
        assert!(
            full.ends_with(&format!(
                "; draw distance {view}{SEPARATOR}build {}",
                report.build
            )),
            "{full}"
        );
        let (full, min) = (
            VisualReport::parse(&full).unwrap(),
            VisualReport::parse(&min).unwrap(),
        );
        assert_eq!(min.loc, full.loc);
        assert_eq!(min.camera, full.camera);
        assert_eq!(min.eye, full.eye);
        assert_eq!(
            (min.draw_distance, min.window, min.viewport),
            (full.draw_distance, full.window, full.viewport)
        );
        assert_eq!(
            (min.fov, min.vertical_fov, min.aspect, &min.mode),
            (full.fov, full.vertical_fov, full.aspect, &full.mode)
        );
        assert_eq!((min.time, min.build), (None, String::new()));
    }

    #[test]
    fn a_camera_measured_from_the_block_the_world_is_drawn_around_comes_back_exactly() {
        let camera = FreeCamera {
            position: Vec3::new(-0.100_000_38, 191.999_98, 61.25),
            yaw: 3.1,
            pitch: -0.4,
        };
        let r = ReportCamera::from_render(&camera, (0xA8, 0xB3), None);
        assert_eq!(r.block, 0xA8B3);
        assert_eq!(r.to_render((0xA8, 0xB3)), camera);
        // Drawn around the next block east, the same place is a block further west.
        let moved = r.to_render((0xA9, 0xB3));
        assert_eq!(moved.position.x, camera.position.x - 192.0);
        assert_eq!(outdoor_cell(0xA8B3, 186.3, 32.4), 0xA8B3_003A);
    }

    #[test]
    fn a_hash_names_its_content_and_parts_never_run_together() {
        assert_eq!(ContentHash::of(b"abc").len(), 16);
        assert_eq!(ContentHash::of(b"abc"), ContentHash::of(b"abc"));
        assert_ne!(ContentHash::of(b"abc"), ContentHash::of(b"abd"));
        let mut a = ContentHash::new();
        a.part("ab", b"c");
        let mut b = ContentHash::new();
        b.part("a", b"bc");
        assert_ne!(a.finish(), b.finish());
    }
}
