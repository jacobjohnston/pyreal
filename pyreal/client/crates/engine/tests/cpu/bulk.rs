//! Bulk drawing's runs: every draw goes out once and in order, and where it is on.

use pyreal_engine::bulk::{wanted, Run};

/// The runs `draws` go out in, a change of pipeline before each of `breaks`.
fn runs(draws: &[u64], breaks: &[u64]) -> Vec<Run> {
    let mut run = Run::default();
    let mut out = Vec::new();
    for &k in draws {
        if breaks.contains(&k) {
            out.extend(run.end());
        }
        out.extend(run.add(k));
    }
    out.extend(run.end());
    out
}

#[test]
fn draws_side_by_side_go_out_as_one_and_each_once() {
    assert_eq!(runs(&[], &[]), []);
    assert_eq!(runs(&[7], &[7]), [Run { first: 7, count: 1 }]);
    let draws = [0, 1, 2, 3, 6, 7, 9, 10, 11];
    let sent = runs(&draws, &[0, 2, 10]);
    let expected = [(0, 2), (2, 2), (6, 2), (9, 1), (10, 2)];
    assert_eq!(sent, expected.map(|(first, count)| Run { first, count }));
    let each: Vec<u64> = sent
        .iter()
        .flat_map(|r| r.first..r.first + u64::from(r.count))
        .collect();
    assert_eq!(each, draws);
}

#[test]
fn only_direct3d_and_vulkan_draw_in_bulk_until_turned_off_or_reset() {
    use wgpu::Backend::{Dx12, Metal, Vulkan};
    assert!(wanted(Dx12, false, false) && wanted(Vulkan, false, false));
    assert!(!wanted(Metal, false, false));
    for b in [Dx12, Vulkan] {
        assert!(!wanted(b, true, false) && !wanted(b, false, true));
    }
}
