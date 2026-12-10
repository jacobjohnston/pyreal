//! Which adapters can run the engine: every required feature, and room for the material table's
//! textures in one binding array; which backends are tried first, and an integrated GPU's pools.

use pyreal_engine::evict::Budget;
use pyreal_engine::gpu::{backend_order, unfit, REQUIRED};
use pyreal_engine::materials::MAX_TEXTURES;
use pyreal_engine::PoolSizes;

fn limits(textures: u32) -> wgpu::Limits {
    wgpu::Limits {
        max_binding_array_elements_per_shader_stage: textures,
        ..wgpu::Limits::default()
    }
}

#[test]
fn an_adapter_with_the_features_and_the_texture_room_is_fit() {
    assert_eq!(unfit(REQUIRED, &limits(MAX_TEXTURES)), None);
    assert_eq!(
        unfit(REQUIRED | wgpu::Features::TIMESTAMP_QUERY, &limits(1 << 20)),
        None
    );
}

#[test]
fn a_missing_feature_is_named() {
    let why = unfit(
        REQUIRED - wgpu::Features::TEXTURE_COMPRESSION_BC,
        &limits(MAX_TEXTURES),
    )
    .expect("unfit");
    assert!(why.contains("TEXTURE_COMPRESSION_BC"), "{why}");
}

#[test]
fn too_few_textures_in_a_binding_array_is_unfit() {
    let why = unfit(REQUIRED, &limits(MAX_TEXTURES - 1)).expect("unfit");
    assert!(why.contains(&MAX_TEXTURES.to_string()), "{why}");
}

#[test]
fn direct3d_12_is_tried_first_on_windows_unless_wgpu_backend_names_the_backends() {
    let order = backend_order();
    if cfg!(windows) && wgpu::Backends::from_env().is_none() {
        assert_eq!(order, vec![Some(wgpu::Backends::DX12), None]);
    } else {
        assert_eq!(order, vec![None]);
    }
}

/// The most a settled load used in eight busy towns (Holtburg, Arwic, Cragstone, Hebian-to,
/// Nanto, Qalaba'r, Sawato, Yaraq; base pack, radius 4): vertices, indices, one visible list.
const BUSIEST: (u64, u64, u64) = (1_820_348, 6_495_507, 310_248);

#[test]
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn every_gpu_has_smaller_pools_freed_at_the_same_use() {
    use wgpu::DeviceType::{DiscreteGpu, IntegratedGpu};
    let (full, small) = (PoolSizes::default(), PoolSizes::for_device(IntegratedGpu));
    assert_eq!(PoolSizes::for_device(DiscreteGpu), small);
    let default = Budget::default();
    let held = |share: f32, cap: u64| (share * cap as f32).round() as u64;
    let vertices = held(default.vertices, full.vertices);
    let indices = held(default.indices, full.indices);
    for kind in [IntegratedGpu, DiscreteGpu] {
        let budget = Budget::for_device(kind);
        assert_eq!(held(budget.vertices, small.vertices), vertices, "{kind:?}");
        assert_eq!(held(budget.indices, small.indices), indices, "{kind:?}");
    }
    assert!(Budget::for_device(IntegratedGpu).texture_bytes < default.texture_bytes);
    assert_eq!(
        Budget::for_device(DiscreteGpu).texture_bytes,
        default.texture_bytes
    );
    // A jump loads the new place before freeing the old: both fit.
    assert!(vertices + BUSIEST.0 < small.vertices, "{small:?}");
    assert!(indices + BUSIEST.1 < small.indices, "{small:?}");
    assert!(BUSIEST.2 * 3 < small.visible, "{small:?}");
    assert!(small.vertices < full.vertices && small.indices < full.indices);
}
