//! The graph's own timing of a frame, where a pass leaves an earlier frame's timestamps behind.

use pyreal_engine::graph::{FrameGraph, GraphDecl, PassDecl, PassKind};
use pyreal_engine::Gpu;
use std::time::Duration;

/// What the pass "idle" does in a frame.
#[derive(Clone, Copy)]
enum Idle {
    Draws,
    Empty,
    Skipped,
}

/// Metal keeps a compute pass's old timestamps when it does nothing, which once made a frame as
/// long as the time since the pass last ran, and held the dynamic resolution at its least.
#[test]
fn a_frame_s_time_leaves_out_an_idle_pass_s_old_timestamps() {
    let gpu = Gpu::headless().expect("a GPU with the engine's features");
    if !gpu.has(wgpu::Features::TIMESTAMP_QUERY) {
        return;
    }
    let shader = gpu
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl("@compute @workgroup_size(64) fn main() {}".into()),
        });
    let pipeline = gpu
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: None,
            layout: None,
            module: &shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
    let mut graph = FrameGraph::new(
        &gpu,
        GraphDecl {
            passes: ["idle", "work"]
                .map(|n| PassDecl::new(n, PassKind::Compute))
                .into(),
            imported: Vec::new(),
            exported: Vec::new(),
        },
    )
    .expect("a graph");
    let mut frame = |idle: Idle| {
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        let mut rec = graph.begin(&mut encoder, None);
        match idle {
            Idle::Draws => {
                let mut pass = rec.compute("idle");
                pass.set_pipeline(&pipeline);
                pass.dispatch_workgroups(1, 1, 1);
            }
            Idle::Empty => drop(rec.compute("idle")),
            Idle::Skipped => rec.skip("idle", PassKind::Compute),
        }
        {
            let mut pass = rec.compute("work");
            pass.set_pipeline(&pipeline);
            pass.dispatch_workgroups(1, 1, 1);
        }
        rec.finish();
        gpu.queue.submit([encoder.finish()]);
        graph.submitted(&gpu);
        graph.collect(&gpu, true);
        std::thread::sleep(Duration::from_millis(400));
        graph.span_ms()
    };
    let spans = [
        Idle::Draws,
        Idle::Empty,
        Idle::Empty,
        Idle::Skipped,
        Idle::Empty,
    ]
    .map(&mut frame);
    assert!(spans.iter().all(|ms| *ms < 200.0), "{spans:?}");
}
