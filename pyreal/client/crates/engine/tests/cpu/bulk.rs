//! Bulk drawing's runs: every draw goes out once and in order, and where it is on.

use pyreal_engine::bulk::{wanted, Run, MOST};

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
fn a_long_run_goes_out_in_calls_metal_draws_plainly() {
    // From 512 wgpu-hal draws from a buffer Metal's card writes.
    const { assert!(MOST < 512) };
    let run = |first, count| Run { first, count };
    let calls = |count| -> Vec<Run> { run(3, count).calls().collect() };
    assert_eq!(calls(1), [run(3, 1)]);
    assert_eq!(calls(MOST), [run(3, MOST)]);
    assert_eq!(
        calls(2 * MOST + 4),
        [run(3, MOST), run(3 + 511, MOST), run(3 + 1022, 4)]
    );
}

#[test]
fn every_native_backend_draws_in_bulk_until_turned_off_or_reset() {
    use wgpu::Backend::{BrowserWebGpu, Dx12, Gl, Metal, Vulkan};
    assert!(!wanted(Gl, false, false) && !wanted(BrowserWebGpu, false, false));
    for b in [Dx12, Vulkan, Metal] {
        assert!(wanted(b, false, false));
        assert!(!wanted(b, true, false) && !wanted(b, false, true));
    }
}
