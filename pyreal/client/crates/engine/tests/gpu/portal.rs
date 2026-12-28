//! Portal space's cost: the enhanced tunnel drawn at 4K, timed over batches of frames with the
//! device kept busy, the best batch within a few milliseconds a frame. A timing, so it runs on
//! request on an idle device (`--ignored`).

use pyreal_engine::portal::{Leg, Palette, PortalFrame, PortalSpace};
use pyreal_engine::Gpu;

#[test]
#[ignore = "a timing: run alone on an idle GPU"]
fn the_tunnel_at_4k_costs_a_few_milliseconds() {
    let gpu = Gpu::headless().expect("a GPU with the engine's features");
    let size = (3840, 2160);
    let format = wgpu::TextureFormat::Bgra8UnormSrgb;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("4k"),
        size: wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = target.create_view(&Default::default());
    let mut space = PortalSpace::new(&gpu);
    let frame = |i: u32| {
        #[allow(clippy::cast_precision_loss)]
        let t = 2.0 + i as f32 / 60.0;
        PortalFrame {
            leg: Leg::Tunnel,
            phase: t,
            travelled: t,
            seed: 7,
            trip: 0,
            palette: Palette::PORTAL,
            from_world: false,
        }
    };
    for i in 0..20 {
        space.render(&gpu, &frame(i), None, None, &view, format, size);
    }
    gpu.wait();
    let n = 80;
    let ms = (1..=3)
        .map(|b| {
            let started = std::time::Instant::now();
            for i in 0..n {
                space.render(&gpu, &frame(b * n + i), None, None, &view, format, size);
            }
            gpu.wait();
            started.elapsed().as_secs_f64() * 1e3 / f64::from(n)
        })
        .fold(f64::INFINITY, f64::min);
    eprintln!("portal space at 4K: {ms:.2} ms a frame");
    assert!(ms < 4.0, "portal space at 4K: {ms:.2} ms a frame");
}

use pyreal_engine::portal_light::Style;

fn target(gpu: &Gpu, size: (u32, u32), format: wgpu::TextureFormat) -> wgpu::Texture {
    gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("tunnel"),
        size: wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

fn moment(i: u32) -> PortalFrame {
    #[allow(clippy::cast_precision_loss)]
    let t = 2.0 + i as f32 / 60.0;
    PortalFrame {
        leg: Leg::Tunnel,
        phase: t,
        travelled: t,
        seed: 7,
        trip: 0,
        palette: Palette::PORTAL,
        from_world: false,
    }
}

/// The tunnel `style` draws after a second of flight, RGBA, and its mean brightness (0 to 255).
fn drawn(gpu: &Gpu, style: Style, size: (u32, u32)) -> (Vec<u8>, f64) {
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let t = target(gpu, size, format);
    let view = t.create_view(&Default::default());
    let mut space = PortalSpace::new(gpu);
    space.style = style;
    for i in 0..60 {
        space.render(gpu, &moment(i), None, None, &view, format, size);
    }
    let pixels = pyreal_engine::read_texture(gpu, &t, 4);
    #[allow(clippy::cast_precision_loss)]
    let mean = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| f64::from(p[0]) + f64::from(p[1]) + f64::from(p[2]))
        .sum::<f64>()
        / (pixels.len() / 4 * 3) as f64;
    (pixels, mean)
}

/// The mesh stands where the march finds the wall, so the same patterns land on the same pixels.
#[test]
fn the_meshed_tunnel_is_the_marched_one() {
    let gpu = Gpu::headless().expect("a GPU with the engine's features");
    let size = (480, 270);
    let (marched, bright) = drawn(&gpu, Style::Marched, size);
    let (meshed, _) = drawn(&gpu, Style::Mesh, size);
    #[allow(clippy::cast_precision_loss)]
    let apart = marched
        .iter()
        .zip(&meshed)
        .map(|(a, b)| f64::from(a.abs_diff(*b)))
        .sum::<f64>()
        / marched.len() as f64;
    eprintln!("marched mean {bright:.1}, the mesh {apart:.2} apart a channel");
    assert!(bright > 8.0, "the tunnel shows: {bright}");
    assert!(apart < 3.0, "the mesh is {apart:.2} of 255 apart a channel");
}

/// The baked patterns are other patterns of the same kind: as bright overall.
#[test]
fn the_light_tunnel_is_as_bright_as_the_marched_one() {
    let gpu = Gpu::headless().expect("a GPU with the engine's features");
    let size = (480, 270);
    let (_, marched) = drawn(&gpu, Style::Marched, size);
    let (_, light) = drawn(&gpu, Style::Light, size);
    eprintln!("marched mean {marched:.1}, light {light:.1}");
    assert!(
        (light / marched - 1.0).abs() < 0.25,
        "marched {marched:.1}, light {light:.1}"
    );
}

/// Each style's cost a frame at three sizes, and the march's at smaller caps: the best of three
/// rounds taking turns, the tunnel with its bloom and last step.
#[test]
#[ignore = "a timing: run alone on an idle GPU"]
fn the_tunnels_styles_cost() {
    let gpu = Gpu::headless().expect("a GPU with the engine's features");
    let format = wgpu::TextureFormat::Bgra8UnormSrgb;
    for size in [(1280, 720), (1920, 1080), (3840, 2160)] {
        let t = target(&gpu, size, format);
        let view = t.create_view(&Default::default());
        let runs: [(&str, Style, u32); 6] = [
            ("marched", Style::Marched, 1080),
            ("mesh", Style::Mesh, 1080),
            ("light", Style::Light, 1080),
            ("marched 720", Style::Marched, 720),
            ("marched 540", Style::Marched, 540),
            ("last step alone", Style::Light, 2),
        ];
        let mut spaces: Vec<PortalSpace> = runs
            .iter()
            .map(|&(_, style, lines)| {
                let mut s = PortalSpace::new(&gpu);
                s.style = style;
                s.lines = lines;
                s
            })
            .collect();
        let mut best = [f64::INFINITY; 6];
        let n = 60;
        for round in 0..4 {
            for (k, space) in spaces.iter_mut().enumerate() {
                gpu.wait();
                let started = std::time::Instant::now();
                for i in 0..n {
                    space.render(
                        &gpu,
                        &moment(round * n + i),
                        None,
                        None,
                        &view,
                        format,
                        size,
                    );
                }
                gpu.wait();
                let ms = started.elapsed().as_secs_f64() * 1e3 / f64::from(n);
                // The first round builds pipelines and pictures.
                if round > 0 {
                    best[k] = best[k].min(ms);
                }
            }
        }
        for (k, (name, _, _)) in runs.iter().enumerate() {
            eprintln!(
                "tunnel {}x{} {name}: {:.3} ms a frame",
                size.0, size.1, best[k]
            );
        }
    }
}

/// A moment of a seven-second trip from the world: swallowed, cruising, loaded, then the exit.
fn trip_moment(i: u32) -> (PortalFrame, f32) {
    #[allow(clippy::cast_precision_loss)]
    let t = i as f32 / 60.0;
    let (leg, phase) = if t < 4.0 {
        (Leg::Tunnel, t)
    } else if t < 6.0 {
        (Leg::Continue, t - 4.0)
    } else {
        (Leg::TunnelOut, t - 6.0)
    };
    // The exit widens the view to nearly a half turn, as the teleport's collapse does.
    let widen = if leg == Leg::TunnelOut {
        let p = phase.clamp(0.0, 1.0);
        p * p * (3.0 - 2.0 * p)
    } else {
        0.0
    };
    let frame = PortalFrame {
        leg,
        phase,
        travelled: t,
        seed: 7,
        trip: 1,
        palette: Palette::PORTAL,
        from_world: true,
    };
    (
        frame,
        pyreal_engine::portal::FOV_Y + (179.0 - pyreal_engine::portal::FOV_Y) * widen,
    )
}

/// The whole trip at 4K, the march against each mesh, every sixth frame: how far apart a channel
/// on average, the share of channels more than 8 of 255 apart, and the worst frame's pictures
/// (raw RGBA in `PYREAL_TUNNEL_SHOTS`, when set; `PYREAL_TUNNEL_SPLIT` takes a split video's frames).
#[test]
#[ignore = "4K pictures of a whole trip: run on request"]
fn the_meshed_tunnel_follows_the_march_through_a_trip() {
    let gpu = Gpu::headless().expect("a GPU with the engine's features");
    let size = (3840, 2160);
    // Encoded as a screen shows it, so the differences are the ones seen.
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    // The world's last picture: stripes and a gradient, so its winding shows.
    let world = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("world"),
        size: wgpu::Extent3d {
            width: 256,
            height: 256,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let texels: Vec<u8> = (0..256u32 * 256)
        .flat_map(|k| {
            let (x, y) = (k % 256, k / 256);
            let stripe = if (x / 16 + y / 16) % 2 == 0 { 200 } else { 60 };
            [
                stripe,
                u8::try_from(y).unwrap_or(255),
                u8::try_from(x).unwrap_or(255),
                255,
            ]
        })
        .collect();
    gpu.queue.write_texture(
        world.as_image_copy(),
        &texels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(1024),
            rows_per_image: Some(256),
        },
        world.size(),
    );
    let world = world.create_view(&Default::default());
    let styles = [Style::Marched, Style::Mesh, Style::Light];
    let targets: Vec<_> = styles.iter().map(|_| target(&gpu, size, format)).collect();
    let views: Vec<_> = targets
        .iter()
        .map(|t| t.create_view(&Default::default()))
        .collect();
    let mut spaces: Vec<PortalSpace> = styles
        .iter()
        .map(|&style| {
            let mut s = PortalSpace::new(&gpu);
            s.style = style;
            s
        })
        .collect();
    let shots = std::env::var("PYREAL_TUNNEL_SHOTS").ok();
    // Every other frame, the march's left half beside the mesh's right half, for a split video.
    let split = std::env::var("PYREAL_TUNNEL_SPLIT").ok();
    let mut worst = (0.0, 0);
    let mut sums = [0.0f64; 2];
    let mut frames = 0u32;
    for i in 0..420 {
        let (f, fov) = trip_moment(i);
        let swallowed = pyreal_engine::portal::Flight::swallowing(&f);
        for (k, space) in spaces.iter_mut().enumerate() {
            space.fov_y = fov;
            space.render(
                &gpu,
                &f,
                swallowed.then_some(&world),
                None,
                &views[k],
                format,
                size,
            );
        }
        if let Some(dir) = split.as_ref().filter(|_| i % 2 == 0) {
            let left = pyreal_engine::read_texture(&gpu, &targets[0], 4);
            let mut both = pyreal_engine::read_texture(&gpu, &targets[1], 4);
            let row = size.0 as usize * 4;
            for y in 0..size.1 as usize {
                both[y * row..y * row + row / 2].copy_from_slice(&left[y * row..y * row + row / 2]);
            }
            let _ = std::fs::write(format!("{dir}/split-{:03}.rgba", i / 2), &both);
        }
        if i % 6 != 3 {
            continue;
        }
        let pictures: Vec<Vec<u8>> = targets
            .iter()
            .map(|t| pyreal_engine::read_texture(&gpu, t, 4))
            .collect();
        #[allow(clippy::cast_precision_loss)]
        let apart = |other: &[u8]| {
            let (mut sum, mut far) = (0u64, 0u64);
            for (a, b) in pictures[0].iter().zip(other) {
                let d = u64::from(a.abs_diff(*b));
                sum += d;
                far += u64::from(d > 8);
            }
            let n = other.len() as f64;
            (sum as f64 / n, far as f64 / n * 100.0)
        };
        let (mesh, mesh_far) = apart(&pictures[1]);
        let (light, light_far) = apart(&pictures[2]);
        #[allow(clippy::cast_precision_loss)]
        let bright = |p: &[u8]| p.iter().map(|&v| f64::from(v)).sum::<f64>() / p.len() as f64;
        eprintln!(
            "trip {:.2}s {:?} fov {fov:.0}: mesh {mesh:.2} apart ({mesh_far:.2}% over 8), light {light:.2} apart ({light_far:.2}%); mean {:.1} {:.1} {:.1}",
            f.travelled,
            f.leg,
            bright(&pictures[0]),
            bright(&pictures[1]),
            bright(&pictures[2]),
        );
        sums[0] += mesh;
        sums[1] += light;
        frames += 1;
        if mesh > worst.0 {
            worst = (mesh, i);
        }
        if let Some(dir) = shots.as_ref() {
            if [27, 39, 45, 150, 303, 381, 399].contains(&i) {
                for (k, name) in ["marched", "mesh", "light"].iter().enumerate() {
                    let _ = std::fs::write(format!("{dir}/trip-{i:03}-{name}.rgba"), &pictures[k]);
                }
            }
        }
    }
    eprintln!(
        "trip mean: mesh {:.2}, light {:.2} of 255 a channel; the mesh's worst frame {} at {:.2}",
        sums[0] / f64::from(frames),
        sums[1] / f64::from(frames),
        worst.1,
        worst.0
    );
    assert!(sums[0] / f64::from(frames) < 2.0);
}
