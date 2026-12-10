//! The vapour shaders' own count of a run's balls (`puff_count` in `bolts.wgsl`), run on the GPU.

use pyreal_engine::Gpu;

/// `puff_count` as `bolts.wgsl` has it.
fn puff_count() -> &'static str {
    let source = include_str!("../../src/shaders/bolts.wgsl");
    let from = source.find("fn puff_count(").expect("puff_count");
    let to = source[from..].find("\n}").expect("its end") + from + 2;
    &source[from..to]
}

#[test]
fn the_shader_counts_a_runs_balls_before_its_strike_lines() {
    // Each run's balls and the strike lines kept after them, a full run and a run of none with them.
    let runs: [(u32, u32); 7] = [(1, 0), (2, 0), (2, 1), (2, 3), (254, 1), (255, 0), (0, 0)];
    let mut flags = Vec::new();
    let mut asked = Vec::new();
    for (balls, lines) in runs {
        asked.extend([u32::try_from(flags.len()).unwrap(), balls + lines]);
        // A ball's flags are its age and seed, never bit 0; a line's are bit 0 and its number.
        flags.extend((0..balls).map(|_| 0xFFFF_FFFEu32));
        flags.extend((1..=lines).map(|nth| 1 | nth << 1));
    }
    flags.push(0);

    let gpu = Gpu::headless().expect("a GPU with the engine's features");
    let module = gpu.shader(
        "puff count test",
        &format!(
            "struct Particle {{ flags: u32 }}
            @group(0) @binding(0) var<storage, read> particles: array<Particle>;
            @group(0) @binding(1) var<storage, read> asked: array<vec2<u32>>;
            @group(0) @binding(2) var<storage, read_write> counts: array<u32>;
            {}
            @compute @workgroup_size(1)
            fn main(@builtin(global_invocation_id) id: vec3<u32>) {{
                counts[id.x] = puff_count(asked[id.x].x, asked[id.x].y);
            }}",
            puff_count()
        ),
    );
    let pipeline = gpu.compute_pipeline(wgpu::ComputePipelineDescriptor {
        label: Some("puff count test"),
        layout: None,
        module: &module,
        entry_point: Some("main"),
        compilation_options: Default::default(),
        cache: None,
    });
    let buffer = |words: &[u32]| {
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        let b = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("puff count test"),
            size: bytes.len() as u64,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        gpu.queue.write_buffer(&b, 0, &bytes);
        b
    };
    let buffers = [buffer(&flags), buffer(&asked), buffer(&[u32::MAX; 7])];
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
        pass.dispatch_workgroups(u32::try_from(runs.len()).unwrap(), 1, 1);
    }
    gpu.queue.submit([enc.finish()]);
    let counts: Vec<u32> = gpu
        .read_buffer(&buffers[2], 0, 4 * runs.len() as u64)
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| u32::from_le_bytes(*c))
        .collect();
    assert_eq!(counts, runs.map(|r| r.0));
}
