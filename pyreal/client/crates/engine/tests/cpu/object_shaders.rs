//! The object shaders' sorting: every surface goes to a shader that holds all it needs, and the
//! plain ones reach nothing they should not.

use std::collections::{BTreeSet, HashMap};

use naga::{Expression, Function, Handle, Literal, Module, Statement};
use pyreal_engine::asset::material::{flags, MaterialRecord, SurfaceKind};
use pyreal_engine::object_shaders::{marks, needs, Effect, Effects, ObjectShader, FLAGS, VIEWS};
use pyreal_engine::renderer::source;

fn shader(m: &MaterialRecord) -> ObjectShader {
    ObjectShader::for_needs(needs(m))
}

/// What [`Effects`] a shader leaves out, it must never be given; the last takes anything, and
/// none stands behind one that already holds all it does.
#[test]
fn each_shader_has_surfaces_of_its_own() {
    let all = ObjectShader::ALL;
    assert_eq!(all[all.len() - 1], ObjectShader::Whole);
    assert_eq!(ObjectShader::Whole.holds(), Effects::ALL);
    assert!(ObjectShader::Whole.constants().is_empty());
    for (i, s) in all.iter().enumerate() {
        assert_eq!(*s as usize, i, "its pipelines' place");
        assert_eq!(ObjectShader::for_needs(s.holds()), *s);
        for e in Effect::ALL {
            let needs = Effects::of(&[e]);
            assert!(ObjectShader::for_needs(needs).holds().has(e), "{e:?}");
        }
    }
    let gates: BTreeSet<_> = Effect::ALL.iter().map(|e| e.gate()).collect();
    assert_eq!(gates.len(), Effect::ALL.len());
}

/// A flag, a kind and a views bit each take their surface to a shader that holds their effect.
#[test]
fn a_surface_goes_where_its_effects_are() {
    let plain = MaterialRecord::default();
    assert_eq!(shader(&plain), ObjectShader::Plain);
    let leaf = flags::CUTOUT | flags::FOLIAGE | flags::HAS_BASE | flags::HAS_NORMAL;
    let of = |flags, kind: SurfaceKind, pad| MaterialRecord {
        flags,
        kind: kind.index(),
        pad,
        ..plain
    };
    assert_eq!(
        shader(&of(leaf, SurfaceKind::Foliage, 0)),
        ObjectShader::Plain
    );
    for (flag, asked) in FLAGS {
        let m = of(flag, SurfaceKind::Plain, 0);
        assert!(shader(&m).holds().holds(asked), "flag {flag:#x}");
    }
    for (bit, asked) in VIEWS {
        let m = of(leaf, SurfaceKind::Plain, bit);
        assert!(shader(&m).holds().holds(asked), "views {bit:#x}");
    }
    assert!(needs(&of(0, SurfaceKind::Ooze, 0)).has(Effect::Ooze));
    let packed = flags::PACKED_SURFACE | flags::HAS_OCCLUSION;
    assert!(!needs(&of(packed, SurfaceKind::Plain, 0)).has(Effect::OcclusionMap));
    // A face's views word is two texture slots, an impostor's its views.
    let face = needs(&of(flags::FACE, SurfaceKind::Plain, 0xFFFF_FFFF));
    assert_eq!(face, Effects::of(&[Effect::Face]));
    let far = of(flags::IMPOSTOR | leaf, SurfaceKind::Foliage, 16 | (4 << 8));
    assert_eq!(shader(&far), ObjectShader::FarPicture);
}

/// What the tables do not know is drawn whole.
#[test]
fn an_unknown_mark_is_drawn_whole() {
    let plain = MaterialRecord::default();
    for bit in 0..32 {
        if VIEWS.iter().all(|v| v.0 != 1 << bit) {
            let m = MaterialRecord {
                pad: 1 << bit,
                ..plain
            };
            assert_eq!(shader(&m), ObjectShader::Whole, "views bit {bit}");
        }
    }
    let m = MaterialRecord { kind: 99, ..plain };
    assert_eq!(shader(&m), ObjectShader::Whole);
    assert_eq!(marks(1 << 31), Effects::ALL);
    assert_eq!(marks(0xFFFF), Effects::NONE);
}

/// Each `VIEWS_` bit of `material.rs` is in the table.
#[test]
fn every_views_bit_is_sorted() {
    let text = include_str!("../../src/asset/material.rs");
    let named: Vec<u32> = text
        .lines()
        .filter_map(|l| l.strip_prefix("pub const VIEWS_"))
        .filter_map(|l| l.split_once("1 << ")?.1.trim_end_matches(';').parse().ok())
        .collect();
    assert!(named.len() >= VIEWS.len(), "{named:?}");
    for bit in named {
        assert!(
            VIEWS.iter().any(|v| v.0 == 1 << bit),
            "views bit {bit} is not in object_shaders::VIEWS: say what it needs there",
        );
    }
}

/// What a fragment shader reaches with a pipeline's gates shut: its functions by name, and how
/// many pictures they read.
#[derive(Default)]
struct Reach {
    functions: BTreeSet<String>,
    pictures: usize,
}

/// What the function's flags hold where they are known, by local variable.
type Known = HashMap<Handle<naga::LocalVariable>, bool>;

impl Reach {
    fn of(wgsl: &str, entry: &str, constants: Vec<(&'static str, f64)>) -> Self {
        let module = naga::front::wgsl::parse_str(wgsl).expect("the shader parses");
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("the shader is valid");
        let shut = constants
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect();
        let (module, _) = naga::back::pipeline_constants::process_overrides(
            &module,
            &info,
            Some((naga::ShaderStage::Fragment, entry)),
            &shut,
        )
        .expect("its gates are the shader's");
        let mut out = Self::default();
        out.function(&module, &module.entry_points[0].function);
        out
    }

    fn function(&mut self, m: &Module, f: &Function) {
        self.block(m, f, &f.body, &mut Known::new());
    }

    /// Walks `b`; whether it runs on past its end.
    fn block(&mut self, m: &Module, f: &Function, b: &naga::Block, known: &mut Known) -> bool {
        for s in b {
            match s {
                Statement::Emit(range) => {
                    self.pictures += range
                        .clone()
                        .filter(|&e| matches!(f.expressions[e], Expression::ImageSample { .. }))
                        .count();
                }
                Statement::Block(b) => {
                    if !self.block(m, f, b, known) {
                        return false;
                    }
                }
                Statement::If {
                    condition,
                    accept,
                    reject,
                } => {
                    let taken = value(m, f, *condition, known);
                    let mut other = known.clone();
                    let on = taken != Some(false) && self.block(m, f, accept, known);
                    let off = taken != Some(true) && self.block(m, f, reject, &mut other);
                    match (on, off) {
                        (true, true) => known.retain(|k, v| other.get(k) == Some(v)),
                        (false, true) => *known = other,
                        (true, false) => {}
                        (false, false) => return false,
                    }
                }
                Statement::Switch { cases, .. } => {
                    for c in cases {
                        self.block(m, f, &c.body, &mut Known::new());
                    }
                    known.clear();
                }
                Statement::Loop {
                    body, continuing, ..
                } => {
                    self.block(m, f, body, &mut Known::new());
                    self.block(m, f, continuing, &mut Known::new());
                    known.clear();
                }
                Statement::Store { pointer, value: v } => {
                    if let Expression::LocalVariable(l) = f.expressions[*pointer] {
                        match value(m, f, *v, known) {
                            Some(v) => known.insert(l, v),
                            None => known.remove(&l),
                        };
                    }
                }
                Statement::Call { function, .. } => {
                    let called = &m.functions[*function];
                    if self
                        .functions
                        .insert(called.name.clone().unwrap_or_default())
                    {
                        self.function(m, called);
                    }
                }
                Statement::Return { .. } | Statement::Break | Statement::Continue => return false,
                _ => {}
            }
        }
        true
    }
}

/// The truth of `e` where the gates settle it.
fn value(m: &Module, f: &Function, e: Handle<Expression>, known: &Known) -> Option<bool> {
    let literal = |e: &Expression| match e {
        Expression::Literal(Literal::Bool(b)) => Some(*b),
        _ => None,
    };
    match &f.expressions[e] {
        Expression::Constant(c) => literal(&m.global_expressions[m.constants[*c].init]),
        Expression::Load { pointer } => match f.expressions[*pointer] {
            Expression::LocalVariable(l) => known.get(&l).copied(),
            _ => None,
        },
        Expression::Unary {
            op: naga::UnaryOperator::LogicalNot,
            expr,
        } => value(m, f, *expr, known).map(|v| !v),
        e => literal(e),
    }
}

/// The functions the plain shader may reach. A new one here slows every leaf and plant: put an
/// effect's own functions behind its gate (`object_shaders.rs`) rather than on this list.
const PLAIN: &[&str] = &[
    "appear_hash",
    "appear_noise",
    "bend",
    "dissolved",
    "door",
    "inside_shade",
    "mip_scale",
    "motion",
    "motion_of",
    "object_surface",
    "oct_encode",
    "off_card",
    "pack",
    "pic_grad",
    "pixel_rough",
    "screened",
    "unpack_normal",
];

#[test]
fn the_plain_shader_stays_plain() {
    let plain = Reach::of(
        &source::gbuffer(),
        "fs_object",
        ObjectShader::Plain.constants(),
    );
    let whole = Reach::of(
        &source::gbuffer(),
        "fs_object",
        ObjectShader::Whole.constants(),
    );
    let reached: Vec<&str> = plain.functions.iter().map(String::as_str).collect();
    assert_eq!(reached, PLAIN, "{} pictures", plain.pictures);
    assert!(whole.functions.len() > 2 * plain.functions.len());
}

/// Every gate shuts something, and each shader is lighter than the whole one, in the cover too.
#[test]
fn every_gate_shuts_something() {
    let wgsl = source::gbuffer();
    for e in Effect::ALL {
        assert!(wgsl.matches(e.gate()).count() > 1, "{} is unused", e.gate());
    }
    let objects = ObjectShader::ALL.map(|s| Reach::of(&wgsl, "fs_object", s.constants()));
    let cover = source::cover_draw();
    let cover = ObjectShader::ALL.map(|s| Reach::of(&cover, "fs_cover", s.cover_constants()));
    fn whole(reach: &[Reach]) -> &Reach {
        &reach[ObjectShader::Whole as usize]
    }
    for (entry, reach) in [("fs_object", &objects), ("fs_cover", &cover)] {
        for (s, r) in ObjectShader::ALL.iter().zip(reach) {
            println!(
                "{entry} {s:?}: {} functions, {} pictures",
                r.functions.len(),
                r.pictures
            );
        }
        for (_, r) in ObjectShader::ALL
            .iter()
            .zip(reach)
            .filter(|(s, _)| **s != ObjectShader::Whole)
        {
            assert!(r.functions.len() < whole(reach).functions.len());
            assert!(r.pictures < whole(reach).pictures);
        }
    }
    // A plant's picture is read at one place, stone's at another (`cover_constants`).
    let stone = "tri_weights";
    assert!(whole(&objects).functions.contains(stone));
    assert!(cover.iter().all(|r| !r.functions.contains(stone)));
}
