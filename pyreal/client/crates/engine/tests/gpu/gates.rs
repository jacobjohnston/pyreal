//! The portal shader's own functions (`gates.wgsl`), run on the GPU.

use pyreal_engine::Gpu;

/// The portal shader's functions the tests ask and the constants they read, as `gates.wgsl` has
/// them, with the noise they stand in for.
fn functions() -> String {
    let source = concat!(
        include_str!("../../src/shaders/gates.wgsl"),
        include_str!("../../src/shaders/particles.wgsl"),
        include_str!("../../src/shaders/smoke.wgsl")
    );
    let line = |name: &str| {
        let from = source.find(&format!("const {name}:")).expect(name);
        let to = source[from..].find('\n').expect("its end") + from;
        source[from..to].to_string()
    };
    let function = |name: &str| {
        let from = source.find(&format!("fn {name}(")).expect(name);
        let to = source[from..].find("\n}").expect("its end") + from + 2;
        source[from..to].to_string()
    };
    [
        line("GATE_LOOSE"),
        line("GATE_BODY"),
        line("GATE_DEEP"),
        function("gate_hides"),
        function("gate_meets"),
        function("gate_arm"),
        function("gate_bell"),
        function("smoke_hash"),
        function("smoke_value"),
        function("smokes_fbm3"),
        function("gate_value"),
        function("gate_fbm3"),
    ]
    .join("\n")
}

/// What `call` (an expression of `a`, the vec4 asked) gives for each of `asked`.
fn run(call: &str, asked: &[[f32; 3]]) -> Vec<f32> {
    let gpu = Gpu::headless().expect("a GPU with the engine's features");
    let module = gpu.shader(
        "gates test",
        &format!(
            "@group(0) @binding(0) var<storage, read> asked: array<vec4<f32>>;
            @group(0) @binding(1) var<storage, read_write> hidden: array<f32>;
            {}
            @compute @workgroup_size(1)
            fn main(@builtin(global_invocation_id) id: vec3<u32>) {{
                let a = asked[id.x];
                hidden[id.x] = {call};
            }}",
            functions()
        ),
    );
    let pipeline = gpu.compute_pipeline(wgpu::ComputePipelineDescriptor {
        label: Some("gates test"),
        layout: None,
        module: &module,
        entry_point: Some("main"),
        compilation_options: Default::default(),
        cache: None,
    });
    let buffer = |words: &[f32]| {
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        let b = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("gates test"),
            size: bytes.len() as u64,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        gpu.queue.write_buffer(&b, 0, &bytes);
        b
    };
    let given: Vec<f32> = asked.iter().flat_map(|a| [a[0], a[1], a[2], 0.0]).collect();
    let buffers = [buffer(&given), buffer(&vec![-1.0; asked.len()])];
    let entries: Vec<wgpu::BindGroupEntry<'_>> = (0..)
        .zip(&buffers)
        .map(|(binding, b)| wgpu::BindGroupEntry {
            binding,
            resource: b.as_entire_binding(),
        })
        .collect();
    let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    });
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    {
        let mut pass = enc.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(u32::try_from(asked.len()).unwrap(), 1, 1);
    }
    gpu.queue.submit([enc.finish()]);
    gpu.read_buffer(&buffers[1], 0, 4 * asked.len() as u64)
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| f32::from_le_bytes(*c))
        .collect()
}

/// The world shows a little through a portal's dark walls and hardly through what glows on them;
/// where its walls have thinned away its filaments let most of it show, and where they don't glow,
/// all of it.
#[test]
fn a_portals_dark_walls_and_loose_filaments_let_the_world_show() {
    let h = run(
        "gate_hides(a.x, a.y)",
        &[
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0],
            [0.0, 0.5, 0.0],
            [0.0, 4.0, 0.0],
        ],
    );
    assert!((h[0] - 0.7).abs() < 1e-6, "dark walls: {h:?}");
    assert!(h[1] > 0.85, "what glows on them: {h:?}");
    assert!(h[2] <= 0.4, "filaments hide less than half: {h:?}");
    assert!(h[3].abs() < 1e-6, "no glow hides nothing: {h:?}");
    assert!(h[3] < h[4] && h[4] < h[2], "in step with its glow: {h:?}");
    assert!((h[5] - h[2]).abs() < 1e-6, "never more than that: {h:?}");
}

/// Every ray through a portal's opening meets its tunnel's wall between its mouth and where it
/// closes, on the wall itself.
#[test]
fn a_ray_through_a_portals_opening_meets_its_wall() {
    let asked: Vec<[f32; 3]> = (0..4096_u16)
        .map(|i| {
            [
                f32::from(i % 16) / 15.0 * 1.998 - 0.999,
                f32::from(i / 16 % 16) / 15.0 * 4.0 - 2.0,
                f32::from(i / 256) / 15.0 * 4.0 - 2.0,
            ]
        })
        .collect();
    let deep = run("gate_meets(vec2<f32>(a.x, 0.0), a.yz, 1.0)", &asked);
    let off = run(
        "length(vec2<f32>(a.x, 0.0) + a.yz * gate_meets(vec2<f32>(a.x, 0.0), a.yz, 1.0))
            - (1.0 - gate_meets(vec2<f32>(a.x, 0.0), a.yz, 1.0) / GATE_DEEP)",
        &asked,
    );
    for ((d, off), a) in deep.iter().zip(&off).zip(&asked) {
        assert!((0.0..=3.001).contains(d), "{a:?}: {d}");
        assert!(off.abs() < 2e-3, "{a:?}: {off} off its wall");
    }
}

/// An arm's profile is never NaN, nor its bell: a fast cosine dips a hair under -1 in an arm's
/// trough, and a power of a base below 0 there drew black specks over the portal's face.
#[test]
fn a_portals_arms_never_give_nan_in_their_troughs() {
    let asked: Vec<[f32; 3]> = (0..4096_u16)
        .map(|i| {
            let k = f32::from(i % 512);
            let off = (f32::from(i / 512) - 4.0) * 1e-6;
            [
                (2.0 * k + 1.0) * std::f32::consts::PI + off,
                0.5 + k / 97.0,
                -k / 50.0,
            ]
        })
        .collect();
    for (call, low, high) in [
        ("gate_arm(a.x, a.y)", 0.0, 1.0),
        ("gate_bell(a.z)", 0.0, 1.0),
    ] {
        let got = run(call, &asked);
        let bad: Vec<_> = got
            .iter()
            .zip(&asked)
            .filter(|(v, _)| !(low..=high).contains(*v))
            .take(5)
            .collect();
        assert!(bad.is_empty(), "{call}: {bad:?}");
    }
}

/// A portal's noise is the smoke's: its cheaper form gives the same clouds.
#[test]
fn a_portals_noise_is_the_smokes() {
    let asked: Vec<[f32; 3]> = (0..4096_u16)
        .map(|i| {
            let k = f32::from(i);
            [k * 0.037 - 40.0, k * 0.023 - 12.0, 97.0 - k * 0.061]
        })
        .collect();
    for (own, smokes) in [
        ("gate_value(a.xyz)", "smoke_value(a.xyz)"),
        ("gate_fbm3(a.xyz)", "smokes_fbm3(a.xyz)"),
    ] {
        let (own, smokes) = (run(own, &asked), run(smokes, &asked));
        let most = own
            .iter()
            .zip(&smokes)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        assert!(most < 0.02, "{most}");
        assert!(smokes.iter().any(|v| *v > 0.6) && smokes.iter().any(|v| *v < 0.4));
    }
}
