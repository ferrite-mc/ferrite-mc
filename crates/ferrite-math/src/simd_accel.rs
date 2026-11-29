//! [PATCH NOTE: AVX2-MATH-SIMD]
//! Runtime-dispatched **x86-64 AVX2** (`is_x86_feature_detected!("avx2")`) SIMD acceleration
//! kernels for Ferrite-MC's hottest 3D math loops:
//! - 4-way AABB overlap filtering (`collide_axis_mask_4x`)
//! - 4-way entity squared-distance culling (`within_dist_sq_4x`)
//! - 4-way explosion ray coordinate stepping (`step_rays_4x`)
//!
//! All kernels fall back automatically to portable scalar math on non-AVX2 CPUs.

use crate::aabb::AABB;
use crate::direction::Axis;

/// Evaluates `overlaps_on_other_axes(entity_box, shapes[i], axis)` for 4 AABBs simultaneously,
/// returning a 4-bit mask where bit `i` is `1` if `shapes[i]` overlaps on both perpendicular axes.
#[inline]
pub fn collide_axis_mask_4x(entity_box: AABB, axis: Axis, shapes: &[AABB; 4]) -> u8 {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        if std::arch::is_x86_feature_detected!("avx2") {
            // SAFETY: Runtime check guarantees AVX2 support on this CPU.
            return unsafe { collide_axis_mask_4x_avx2(entity_box, axis, shapes) };
        }
    }
    collide_axis_mask_4x_scalar(entity_box, axis, shapes)
}

#[inline]
fn collide_axis_mask_4x_scalar(entity_box: AABB, axis: Axis, shapes: &[AABB; 4]) -> u8 {
    let (a1, a2) = other_axes(axis);
    let e_min1 = entity_box.min.component(a1);
    let e_max1 = entity_box.max.component(a1);
    let e_min2 = entity_box.min.component(a2);
    let e_max2 = entity_box.max.component(a2);
    let mut mask = 0u8;
    for (i, s) in shapes.iter().enumerate() {
        let ov1 = e_max1 > s.min.component(a1) + 1e-7 && e_min1 < s.max.component(a1) - 1e-7;
        let ov2 = e_max2 > s.min.component(a2) + 1e-7 && e_min2 < s.max.component(a2) - 1e-7;
        if ov1 && ov2 {
            mask |= 1u8 << i;
        }
    }
    mask
}

#[inline]
const fn other_axes(axis: Axis) -> (Axis, Axis) {
    match axis {
        Axis::X => (Axis::Y, Axis::Z),
        Axis::Y => (Axis::X, Axis::Z),
        Axis::Z => (Axis::X, Axis::Y),
    }
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[target_feature(enable = "avx2")]
unsafe fn collide_axis_mask_4x_avx2(entity_box: AABB, axis: Axis, shapes: &[AABB; 4]) -> u8 {
    #[cfg(target_arch = "x86")]
    use std::arch::x86::*;
    #[cfg(target_arch = "x86_64")]
    use std::arch::x86_64::*;

    let (a1, a2) = other_axes(axis);
    let eps = _mm256_set1_pd(1e-7);

    let e_max1 = _mm256_set1_pd(entity_box.max.component(a1));
    let e_min1 = _mm256_set1_pd(entity_box.min.component(a1));
    let e_max2 = _mm256_set1_pd(entity_box.max.component(a2));
    let e_min2 = _mm256_set1_pd(entity_box.min.component(a2));

    let s_min1 = _mm256_set_pd(
        shapes[3].min.component(a1),
        shapes[2].min.component(a1),
        shapes[1].min.component(a1),
        shapes[0].min.component(a1),
    );
    let s_max1 = _mm256_set_pd(
        shapes[3].max.component(a1),
        shapes[2].max.component(a1),
        shapes[1].max.component(a1),
        shapes[0].max.component(a1),
    );
    let s_min2 = _mm256_set_pd(
        shapes[3].min.component(a2),
        shapes[2].min.component(a2),
        shapes[1].min.component(a2),
        shapes[0].min.component(a2),
    );
    let s_max2 = _mm256_set_pd(
        shapes[3].max.component(a2),
        shapes[2].max.component(a2),
        shapes[1].max.component(a2),
        shapes[0].max.component(a2),
    );

    let c1 = _mm256_cmp_pd::<_CMP_GT_OQ>(e_max1, _mm256_add_pd(s_min1, eps));
    let c2 = _mm256_cmp_pd::<_CMP_LT_OQ>(e_min1, _mm256_sub_pd(s_max1, eps));
    let c3 = _mm256_cmp_pd::<_CMP_GT_OQ>(e_max2, _mm256_add_pd(s_min2, eps));
    let c4 = _mm256_cmp_pd::<_CMP_LT_OQ>(e_min2, _mm256_sub_pd(s_max2, eps));
    let both = _mm256_and_pd(_mm256_and_pd(c1, c2), _mm256_and_pd(c3, c4));
    _mm256_movemask_pd(both) as u8
}

/// Computes `dx^2 + dy^2 + dz^2 <= max_dist_sq` for 4 target positions simultaneously,
/// returning a 4-bit mask of targets inside range.
#[inline]
pub fn within_dist_sq_4x(
    origin: [f64; 3],
    xs: [f64; 4],
    ys: [f64; 4],
    zs: [f64; 4],
    max_dist_sq: f64,
) -> u8 {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        if std::arch::is_x86_feature_detected!("avx2") {
            return unsafe { within_dist_sq_4x_avx2(origin, xs, ys, zs, max_dist_sq) };
        }
    }
    let mut mask = 0u8;
    for i in 0..4 {
        let dx = origin[0] - xs[i];
        let dy = origin[1] - ys[i];
        let dz = origin[2] - zs[i];
        if dx * dx + dy * dy + dz * dz <= max_dist_sq {
            mask |= 1u8 << i;
        }
    }
    mask
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[target_feature(enable = "avx2")]
unsafe fn within_dist_sq_4x_avx2(
    origin: [f64; 3],
    xs: [f64; 4],
    ys: [f64; 4],
    zs: [f64; 4],
    max_dist_sq: f64,
) -> u8 {
    #[cfg(target_arch = "x86")]
    use std::arch::x86::*;
    #[cfg(target_arch = "x86_64")]
    use std::arch::x86_64::*;

    let ox = _mm256_set1_pd(origin[0]);
    let oy = _mm256_set1_pd(origin[1]);
    let oz = _mm256_set1_pd(origin[2]);
    let vx = unsafe { _mm256_loadu_pd(xs.as_ptr()) };
    let vy = unsafe { _mm256_loadu_pd(ys.as_ptr()) };
    let vz = unsafe { _mm256_loadu_pd(zs.as_ptr()) };
    let dx = _mm256_sub_pd(ox, vx);
    let dy = _mm256_sub_pd(oy, vy);
    let dz = _mm256_sub_pd(oz, vz);
    let d2 = _mm256_add_pd(
        _mm256_add_pd(_mm256_mul_pd(dx, dx), _mm256_mul_pd(dy, dy)),
        _mm256_mul_pd(dz, dz),
    );
    let limit = _mm256_set1_pd(max_dist_sq);
    _mm256_movemask_pd(_mm256_cmp_pd::<_CMP_LE_OQ>(d2, limit)) as u8
}

/// Advances 4 explosion ray positions by `dir * step` simultaneously using AVX2 `__m256d`.
#[inline]
pub fn step_rays_4x(
    px: &mut [f64; 4],
    py: &mut [f64; 4],
    pz: &mut [f64; 4],
    dx: [f64; 4],
    dy: [f64; 4],
    dz: [f64; 4],
    step: f64,
) {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        if std::arch::is_x86_feature_detected!("avx2") {
            unsafe { step_rays_4x_avx2(px, py, pz, dx, dy, dz, step) };
            return;
        }
    }
    for i in 0..4 {
        px[i] += dx[i] * step;
        py[i] += dy[i] * step;
        pz[i] += dz[i] * step;
    }
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[target_feature(enable = "avx2")]
unsafe fn step_rays_4x_avx2(
    px: &mut [f64; 4],
    py: &mut [f64; 4],
    pz: &mut [f64; 4],
    dx: [f64; 4],
    dy: [f64; 4],
    dz: [f64; 4],
    step: f64,
) {
    #[cfg(target_arch = "x86")]
    use std::arch::x86::*;
    #[cfg(target_arch = "x86_64")]
    use std::arch::x86_64::*;

    let vs = _mm256_set1_pd(step);
    let nx = _mm256_add_pd(
        unsafe { _mm256_loadu_pd(px.as_ptr()) },
        _mm256_mul_pd(unsafe { _mm256_loadu_pd(dx.as_ptr()) }, vs),
    );
    let ny = _mm256_add_pd(
        unsafe { _mm256_loadu_pd(py.as_ptr()) },
        _mm256_mul_pd(unsafe { _mm256_loadu_pd(dy.as_ptr()) }, vs),
    );
    let nz = _mm256_add_pd(
        unsafe { _mm256_loadu_pd(pz.as_ptr()) },
        _mm256_mul_pd(unsafe { _mm256_loadu_pd(dz.as_ptr()) }, vs),
    );
    unsafe {
        _mm256_storeu_pd(px.as_mut_ptr(), nx);
        _mm256_storeu_pd(py.as_mut_ptr(), ny);
        _mm256_storeu_pd(pz.as_mut_ptr(), nz);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aabb(min: [f64; 3], max: [f64; 3]) -> AABB {
        AABB::new(min[0], min[1], min[2], max[0], max[1], max[2])
    }

    #[test]
    fn overlap_mask_matches_the_scalar_kernel() {
        let entity = aabb([0.0, 0.0, 0.0], [1.0, 2.0, 1.0]);
        let shapes = [
            aabb([0.5, 0.0, 0.5], [1.5, 1.0, 1.5]),
            aabb([2.0, 0.0, 0.0], [3.0, 1.0, 1.0]),
            aabb([0.0, 0.0, 0.9], [1.0, 1.0, 2.0]),
            aabb([0.0, 0.0, 1.0], [1.0, 1.0, 2.0]),
        ];
        for axis in [Axis::X, Axis::Y, Axis::Z] {
            assert_eq!(
                collide_axis_mask_4x(entity, axis, &shapes),
                collide_axis_mask_4x_scalar(entity, axis, &shapes)
            );
        }
    }

    #[test]
    fn distance_mask_and_ray_step_match_scalar_math() {
        let mask = within_dist_sq_4x(
            [0.0; 3],
            [1.0, 5.0, 0.0, 3.0],
            [0.0, 0.0, 2.0, 4.0],
            [0.0, 0.0, 0.0, 0.0],
            9.0,
        );
        assert_eq!(mask, 0b0101);
        let (mut x, mut y, mut z) = ([0.0; 4], [1.0; 4], [2.0; 4]);
        step_rays_4x(&mut x, &mut y, &mut z, [1.0; 4], [2.0; 4], [3.0; 4], 0.5);
        assert_eq!((x[3], y[3], z[3]), (0.5, 2.0, 3.5));
    }
}
