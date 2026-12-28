//! Soft vapour as cards: steam's look on every Effects Method that draws it as vapour
//! ([`crate::effects`]), in place of the sum's ([`crate::vapour`]) and the march's.
//!
//! `shaders/puff_cards.wgsl` draws a card a ball into the sum's small picture, each lit by its
//! column of the balls' table and blended over the others, so a pixel pays for the balls that
//! cover it and never loops. A group's cards are drawn over its summed bodies ([`order`]), each
//! body's far to near ([`sort`]), and the picture is laid over the frame as the sum's is. Under
//! order-independent translucency, and where `diagnose.txt` says `marched`, there is no small
//! picture and steam is marched as before.

use glam::Vec3;

use crate::puffs;

/// Whether a kind is drawn as cards: steam.
#[must_use]
pub fn carded(kind: u8) -> bool {
    kind == puffs::STEAM
}

/// The order the table holds the soft bodies in (each its group, farthest first, and whether it
/// is drawn as cards): a group's summed bodies first and its cards after, so each is one run of
/// columns.
#[must_use]
pub fn order(groups: &[usize], carded: &[bool]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..groups.len()).collect();
    order.sort_by_key(|&k| (groups[k], carded[k]));
    order
}

/// Writes body's balls (their centres and reaches) into the map's `bytes` from `column` on, the
/// farthest from `eye` first: the cards are blended in the map's order, the nearest last.
pub fn sort(bytes: &mut [u8], column: usize, balls: &[(Vec3, f32)], eye: Vec3) {
    let mut order: Vec<usize> = (0..balls.len()).collect();
    order.sort_by(|&a, &b| {
        let far = |k: usize| balls[k].0.distance_squared(eye);
        far(b).total_cmp(&far(a)).then(a.cmp(&b))
    });
    for (j, k) in order.into_iter().enumerate() {
        let at = (column + j) * 8 + 4;
        #[allow(clippy::cast_precision_loss)] // under 2048, whole in a half float
        if let Some(texel) = bytes.get_mut(at..at + 2) {
            texel.copy_from_slice(&crate::vapour::half(k as f32).to_le_bytes());
        }
    }
}

/// The cards' pipeline: blended into the small picture, light added and what shows multiplied.
#[must_use]
pub fn pipeline(
    gpu: &crate::gpu::Gpu,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    gpu.render_pipeline(wgpu::RenderPipelineDescriptor {
        label: Some("vapor cards"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vs_puff_card"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some("fs_puff_card"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState {
                    color: wgpu::BlendComponent {
                        src_factor: wgpu::BlendFactor::One,
                        dst_factor: wgpu::BlendFactor::SrcAlpha,
                        operation: wgpu::BlendOperation::Add,
                    },
                    alpha: wgpu::BlendComponent {
                        src_factor: wgpu::BlendFactor::Zero,
                        dst_factor: wgpu::BlendFactor::SrcAlpha,
                        operation: wgpu::BlendOperation::Add,
                    },
                }),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steam_alone_is_drawn_as_cards_and_is_still_held_in_the_table() {
        let cards: Vec<u8> = puffs::kinds().filter(|&k| carded(k)).collect();
        assert_eq!(cards, [puffs::STEAM]);
        assert!(
            crate::vapour::soft(puffs::STEAM),
            "its balls' light comes from the table"
        );
    }

    #[test]
    fn a_bodys_cards_are_mapped_far_to_near() {
        let run = [(64, 3)];
        let mut bytes = crate::vapour::map(&run);
        let balls = [
            (Vec3::new(0.0, 2.0, 0.0), 1.0),
            (Vec3::new(0.0, 9.0, 0.0), 1.0),
            (Vec3::new(0.0, 5.0, 0.0), 1.0),
        ];
        sort(&mut bytes, 0, &balls, Vec3::ZERO);
        let own = |c: usize| u16::from_le_bytes([bytes[c * 8 + 4], bytes[c * 8 + 5]]);
        let half = crate::vapour::half;
        assert_eq!([own(0), own(1), own(2)], [half(1.0), half(2.0), half(0.0)]);
        let count = u16::from_le_bytes([bytes[6], bytes[7]]);
        assert_eq!(count, half(3.0), "the rest of a ball's texel stands");
    }

    #[test]
    fn a_groups_cards_come_after_its_summed_bodies() {
        let groups = [0, 0, 0, 1, 1];
        let carded = [true, false, true, true, false];
        assert_eq!(order(&groups, &carded), vec![1, 0, 2, 4, 3]);
        assert_eq!(
            order(&groups, &[false; 5]),
            vec![0, 1, 2, 3, 4],
            "none: as they came"
        );
    }
}
