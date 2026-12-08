//! `NormalNoise::get_batch_xz` must stay bit-identical to `get_value`.
//!
//! The 2D batch path (rows of columns sharing a `z`, the layout of a chunk's `5x5` corner grid)
//! evaluates four columns at a time through the 4-wide kernels; trailing columns and any
//! `y != 0` batch keep the scalar path. Both must produce the same bits as `get_value`.

use ferrite_worldgen::noise::NormalNoise;
use ferrite_worldgen::random::XoroshiroRandom;

fn test_noise() -> NormalNoise {
    let mut rng = XoroshiroRandom::from_seed(0x5EED_1234);
    NormalNoise::new(&mut rng, -7, &[1.0, 1.0, 1.0, 0.5, 0.25])
}

#[test]
fn batch_2d_matches_scalar_for_shared_z_rows() {
    let noise = test_noise();
    let mut xs = Vec::new();
    let mut zs = Vec::new();
    // Rows of 4..=8 columns that share a `z`: the 4-wide kernel plus a scalar tail.
    for row in 0..5_i32 {
        let z = f64::from(row) * 37.5 - 100.0;
        for col in 0..(4 + row as usize) {
            xs.push(f64::from(col as u32) * 4.25 + 0.5);
            zs.push(z);
        }
    }
    // Alternating `z`: no run reaches the 4-wide kernel, so these stay scalar.
    for i in 0..9 {
        xs.push(f64::from(i) * 3.75 - 12.25);
        zs.push(f64::from(i % 3) * 11.5);
    }

    let mut batch = vec![0.0; xs.len()];
    noise.get_batch_xz(&xs, 0.0, &zs, &mut batch);
    for i in 0..xs.len() {
        assert_eq!(
            batch[i].to_bits(),
            noise.get_value(xs[i], 0.0, zs[i]).to_bits(),
            "column {i} (x={}, z={})",
            xs[i],
            zs[i]
        );
    }
}

#[test]
fn batch_3d_matches_scalar() {
    let noise = test_noise();
    let xs: Vec<f64> = (0..16).map(|i| f64::from(i) * 5.5 - 40.0).collect();
    let zs: Vec<f64> = (0..16).map(|i| f64::from(i) * -3.25 + 12.0).collect();
    let mut batch = vec![0.0; xs.len()];
    noise.get_batch_xz(&xs, 64.0, &zs, &mut batch);
    for i in 0..xs.len() {
        assert_eq!(
            batch[i].to_bits(),
            noise.get_value(xs[i], 64.0, zs[i]).to_bits(),
            "column {i}"
        );
    }
}
