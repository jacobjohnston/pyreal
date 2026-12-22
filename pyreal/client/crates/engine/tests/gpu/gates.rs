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
        line("GATE_SEEN"),
        function("gate_hides"),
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

/// A portal never darkens the world with its shaded parts: its arms past its body and the parts
/// its own light leaves dark let most of what is behind them show, and only its lit body hides it
/// in full.
#[test]
fn a_portals_shaded_and_loose_parts_let_the_world_show() {
    let h = run(
        "gate_hides(a.x, a.y, a.z)",
        &[
            [0.8, 1.0, 1.0],
            [0.8, 0.0, 1.0],
            [0.8, 1.0, 0.1],
            [0.8, 1.0, 0.0],
            [0.8, 1.0, 0.5],
            [0.8, 1.0, 2.0],
        ],
    );
    assert!(
        (h[0] - 0.8).abs() < 1e-6,
        "a lit body hides all it stands before: {h:?}"
    );
    assert!(h[1] <= 0.4, "arms past the body hide at most half: {h:?}");
    assert!(
        h[2] <= 0.3 && h[3] <= h[2],
        "its darkest parts hide little: {h:?}"
    );
    assert!(
        h[3] < h[4] && h[4] < h[0],
        "the brighter, the more it hides: {h:?}"
    );
    assert!(
        (h[5] - h[0]).abs() < 1e-6,
        "never more than it stands before: {h:?}"
    );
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
