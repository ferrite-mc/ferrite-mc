//! Vanilla-compatible Perlin (`ImprovedNoise`) and `NormalNoise` (`DoublePerlinNoise`).

use crate::random::{NoiseFactory, NoiseRandom, XoroshiroRandom};

/// Vanilla's `ImprovedNoise` (3D Perlin noise with permutation table and random origin offset).
#[derive(Debug, Clone)]
pub struct ImprovedNoise {
    pub xo: f64,
    pub yo: f64,
    pub zo: f64,
    yo_i: i32,
    yo_dy: f64,
    yo_v: f64,
    p: [u8; 256],
}

#[derive(Clone, Copy, Default)]
struct OctaveXz {
    a: i32,
    b: i32,
    zi: i32,
    dx: f64,
    dz: f64,
    u: f64,
    w: f64,
}

#[inline]
fn smoothstep(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// `v.floor()` for coordinate values that fit in `i32` (every wrapped noise coordinate does).
/// A truncating cast plus a fixup avoids the out-of-line `floor` call the baseline x86-64
/// target emits; out-of-range values keep the precise path.
#[inline(always)]
fn floor_i(v: f64) -> i32 {
    #[cfg(any(
        all(target_arch = "x86_64", target_feature = "sse4.1"),
        target_arch = "aarch64"
    ))]
    {
        // Hardware `vroundsd` / `frintm`: single branchless instruction.
        return v.floor() as i32;
    }
    #[allow(unreachable_code)]
    if v.abs() < 2_147_483_648.0 {
        let i = v as i32;
        if v - f64::from(i) < 0.0 { i - 1 } else { i }
    } else {
        v.floor() as i32
    }
}

/// [`floor_i`] for the fractional part: returns `(floor, v - floor)`.
#[inline(always)]
fn floor_split(v: f64) -> (i32, f64) {
    #[cfg(any(
        all(target_arch = "x86_64", target_feature = "sse4.1"),
        target_arch = "aarch64"
    ))]
    {
        let f = v.floor();
        return (f as i32, v - f);
    }
    #[allow(unreachable_code)]
    if v.abs() < 2_147_483_648.0 {
        let mut i = v as i32;
        let mut f = v - f64::from(i);
        if f < 0.0 {
            i -= 1;
            f += 1.0;
        }
        (i, f)
    } else {
        let f = v.floor();
        (f as i32, v - f)
    }
}

#[inline(always)]
fn floor_f(v: f64) -> f64 {
    #[cfg(any(
        all(target_arch = "x86_64", target_feature = "sse4.1"),
        target_arch = "aarch64"
    ))]
    {
        return v.floor();
    }
    #[allow(unreachable_code)]
    if v.abs() < 2_147_483_648.0 {
        let i = v as i32;
        if v - f64::from(i) < 0.0 {
            f64::from(i - 1)
        } else {
            f64::from(i)
        }
    } else {
        v.floor()
    }
}

/// Bit-exact IEEE-754 trilinear interpolation: evaluates all 4 X-lerps in a single AVX2 `__m256d`
/// vector op (without FMA) so results remain identical to scalar `a + t * (b - a)` to the last ULP.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn trilerp(
    u: f64,
    v: f64,
    w: f64,
    x00: f64,
    x10: f64,
    x01: f64,
    x11: f64,
    y00: f64,
    y10: f64,
    y01: f64,
    y11: f64,
) -> f64 {
    #[cfg(all(target_arch = "x86_64", target_feature = "avx2"))]
    {
        use core::arch::x86_64::*;
        // SAFETY: `target_feature = "avx2"` is enabled at compile time.
        unsafe {
            let a = _mm256_setr_pd(x00, x01, y00, y01);
            let b = _mm256_setr_pd(x10, x11, y10, y11);
            let uv = _mm256_set1_pd(u);
            // Exact IEEE-754 `a + u * (b - a)` across all 4 lanes in parallel.
            let l = _mm256_add_pd(a, _mm256_mul_pd(uv, _mm256_sub_pd(b, a)));
            let mut lanes = [0.0f64; 4];
            _mm256_storeu_pd(lanes.as_mut_ptr(), l);
            let m0 = lerp(v, lanes[0], lanes[1]);
            let m1 = lerp(v, lanes[2], lanes[3]);
            return lerp(w, m0, m1);
        }
    }
    #[allow(unreachable_code)]
    {
        let l0 = lerp(u, x00, x10);
        let l1 = lerp(u, x01, x11);
        let l2 = lerp(u, y00, y10);
        let l3 = lerp(u, y01, y11);
        let m0 = lerp(v, l0, l1);
        let m1 = lerp(v, l2, l3);
        lerp(w, m0, m1)
    }
}

#[inline]
fn lerp(t: f64, a: f64, b: f64) -> f64 {
    a + t * (b - a)
}

/// Multiply-free Perlin 12-direction gradient dot product (identical to vanilla `SimplexNoise.GRADIENT`).
/// Eliminates the 384-byte `GRADS` LUT load and 3 `f64` multiplications per corner (24 muls/sample).
#[inline(always)]
fn grad_dot(hash: u8, x: f64, y: f64, z: f64) -> f64 {
    match hash & 15 {
        0 | 12 => x + y,
        1 | 14 => -x + y,
        2 => x - y,
        3 => -x - y,
        4 => x + z,
        5 => -x + z,
        6 => x - z,
        7 => -x - z,
        8 => y + z,
        9 | 13 => -y + z,
        10 => y - z,
        _ => -y - z, // 11 | 15
    }
}

impl ImprovedNoise {
    pub fn new<R: NoiseRandom>(rng: &mut R) -> Self {
        let xo = rng.next_double() * 256.0;
        let yo = rng.next_double() * 256.0;
        let zo = rng.next_double() * 256.0;
        let mut p = [0u8; 256];
        for (i, slot) in p.iter_mut().enumerate() {
            *slot = i as u8;
        }
        for i in 0..256 {
            let j = rng.next_int_bound((256 - i) as i32) as usize + i;
            p.swap(i, j);
        }
        let yo_f = floor_f(yo);
        let yo_i = yo_f as i32;
        let yo_dy = yo - yo_f;
        let yo_v = smoothstep(yo_dy);
        Self {
            xo,
            yo,
            zo,
            yo_i,
            yo_dy,
            yo_v,
            p,
        }
    }

    #[inline]
    fn p(&self, i: i32) -> u8 {
        self.p[(i & 255) as usize]
    }

    #[inline]
    pub fn sample(&self, x: f64, y: f64, z: f64) -> f64 {
        if y == 0.0 {
            self.sample_2d_xz(x, z)
        } else {
            self.sample_inner(x, y, z, 0.0, 0.0, false)
        }
    }

    /// Bit-exact 4-wide X-lane 2D noise evaluation at a shared `z`.
    /// Uses runtime-detected AVX2 (`__m256d`, IEEE-754 mul/add without FMA) on x86-64
    /// so it is safe on all CPUs (zero SIGILL risk) and bit-identical to 4 scalar calls.
    #[inline]
    pub fn sample_2d_xz_4x(&self, xs: [f64; 4], z: f64) -> [f64; 4] {
        #[cfg(target_arch = "x86_64")]
        if std::arch::is_x86_feature_detected!("avx2") {
            // SAFETY: AVX2 support verified at runtime above.
            return unsafe { self.sample_2d_xz_4x_avx2(xs, z) };
        }
        [
            self.sample_2d_xz(xs[0], z),
            self.sample_2d_xz(xs[1], z),
            self.sample_2d_xz(xs[2], z),
            self.sample_2d_xz(xs[3], z),
        ]
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    unsafe fn sample_2d_xz_4x_avx2(&self, xs: [f64; 4], z: f64) -> [f64; 4] {
        use core::arch::x86_64::*;
        let zr = z + self.zo;
        let (zi, dz) = floor_split(zr);
        let dy_grad = self.yo_dy;
        let yi = self.yo_i;
        let v_s = _mm256_set1_pd(self.yo_v);
        let w_s = _mm256_set1_pd(smoothstep(dz));

        let xv = unsafe { _mm256_loadu_pd(xs.as_ptr()) };
        let xr = _mm256_add_pd(xv, _mm256_set1_pd(self.xo));
        let xf = _mm256_floor_pd(xr);
        let dx_v = _mm256_sub_pd(xr, xf);

        // Bit-exact quintic smoothstep: t*t*t*(t*(t*6 - 15) + 10) without FMA
        let c6 = _mm256_set1_pd(6.0);
        let c15 = _mm256_set1_pd(15.0);
        let c10 = _mm256_set1_pd(10.0);
        let u_v = _mm256_mul_pd(
            _mm256_mul_pd(_mm256_mul_pd(dx_v, dx_v), dx_v),
            _mm256_add_pd(
                _mm256_mul_pd(dx_v, _mm256_sub_pd(_mm256_mul_pd(dx_v, c6), c15)),
                c10,
            ),
        );

        let mut xf_arr = [0.0f64; 4];
        let mut dx_arr = [0.0f64; 4];
        unsafe {
            _mm256_storeu_pd(xf_arr.as_mut_ptr(), xf);
            _mm256_storeu_pd(dx_arr.as_mut_ptr(), dx_v);
        }

        let mut x00 = [0.0f64; 4];
        let mut x10 = [0.0f64; 4];
        let mut x01 = [0.0f64; 4];
        let mut x11 = [0.0f64; 4];
        let mut y00 = [0.0f64; 4];
        let mut y10 = [0.0f64; 4];
        let mut y01 = [0.0f64; 4];
        let mut y11 = [0.0f64; 4];

        for lane in 0..4 {
            let xi = xf_arr[lane] as i32;
            let dx = dx_arr[lane];
            let a = self.p(xi) as i32;
            let aa = self.p(a + yi) as i32;
            let ab = self.p(a + yi + 1) as i32;
            let b = self.p(xi + 1) as i32;
            let ba = self.p(b + yi) as i32;
            let bb = self.p(b + yi + 1) as i32;

            x00[lane] = grad_dot(self.p(aa + zi), dx, dy_grad, dz);
            x10[lane] = grad_dot(self.p(ba + zi), dx - 1.0, dy_grad, dz);
            x01[lane] = grad_dot(self.p(ab + zi), dx, dy_grad - 1.0, dz);
            x11[lane] = grad_dot(self.p(bb + zi), dx - 1.0, dy_grad - 1.0, dz);

            y00[lane] = grad_dot(self.p(aa + zi + 1), dx, dy_grad, dz - 1.0);
            y10[lane] = grad_dot(self.p(ba + zi + 1), dx - 1.0, dy_grad, dz - 1.0);
            y01[lane] = grad_dot(self.p(ab + zi + 1), dx, dy_grad - 1.0, dz - 1.0);
            y11[lane] = grad_dot(self.p(bb + zi + 1), dx - 1.0, dy_grad - 1.0, dz - 1.0);
        }

        let lerp4 = |t: __m256d, a: __m256d, b: __m256d| {
            _mm256_add_pd(a, _mm256_mul_pd(t, _mm256_sub_pd(b, a)))
        };
        let l0 = lerp4(u_v, unsafe { _mm256_loadu_pd(x00.as_ptr()) }, unsafe {
            _mm256_loadu_pd(x10.as_ptr())
        });
        let l1 = lerp4(u_v, unsafe { _mm256_loadu_pd(x01.as_ptr()) }, unsafe {
            _mm256_loadu_pd(x11.as_ptr())
        });
        let l2 = lerp4(u_v, unsafe { _mm256_loadu_pd(y00.as_ptr()) }, unsafe {
            _mm256_loadu_pd(y10.as_ptr())
        });
        let l3 = lerp4(u_v, unsafe { _mm256_loadu_pd(y01.as_ptr()) }, unsafe {
            _mm256_loadu_pd(y11.as_ptr())
        });

        let m0 = lerp4(v_s, l0, l1);
        let m1 = lerp4(v_s, l2, l3);
        let res = lerp4(w_s, m0, m1);

        let mut out = [0.0f64; 4];
        unsafe { _mm256_storeu_pd(out.as_mut_ptr(), res) };
        out
    }

    #[inline(always)]
    pub fn sample_2d_xz(&self, x: f64, z: f64) -> f64 {
        let xr = x + self.xo;
        let zr = z + self.zo;
        let (xi, dx) = floor_split(xr);
        let (zi, dz) = floor_split(zr);
        let dy_grad = self.yo_dy;
        let yi = self.yo_i;

        let u = smoothstep(dx);
        let v = self.yo_v;
        let w = smoothstep(dz);

        let a = self.p(xi) as i32;
        let aa = self.p(a + yi) as i32;
        let ab = self.p(a + yi + 1) as i32;
        let b = self.p(xi + 1) as i32;
        let ba = self.p(b + yi) as i32;
        let bb = self.p(b + yi + 1) as i32;

        let x00 = grad_dot(self.p(aa + zi), dx, dy_grad, dz);
        let x10 = grad_dot(self.p(ba + zi), dx - 1.0, dy_grad, dz);
        let x01 = grad_dot(self.p(ab + zi), dx, dy_grad - 1.0, dz);
        let x11 = grad_dot(self.p(bb + zi), dx - 1.0, dy_grad - 1.0, dz);

        let y00 = grad_dot(self.p(aa + zi + 1), dx, dy_grad, dz - 1.0);
        let y10 = grad_dot(self.p(ba + zi + 1), dx - 1.0, dy_grad, dz - 1.0);
        let y01 = grad_dot(self.p(ab + zi + 1), dx, dy_grad - 1.0, dz - 1.0);
        let y11 = grad_dot(self.p(bb + zi + 1), dx - 1.0, dy_grad - 1.0, dz - 1.0);

        trilerp(u, v, w, x00, x10, x01, x11, y00, y10, y01, y11)
    }

    #[inline(always)]
    fn prep_xz(&self, x: f64, z: f64) -> OctaveXz {
        let xr = x + self.xo;
        let zr = z + self.zo;
        let (xi, dx) = floor_split(xr);
        let (zi, dz) = floor_split(zr);
        OctaveXz {
            a: self.p(xi) as i32,
            b: self.p(xi + 1) as i32,
            zi,
            dx,
            dz,
            u: smoothstep(dx),
            w: smoothstep(dz),
        }
    }

    #[inline(always)]
    fn sample_prepared_y(
        &self,
        xz: &OctaveXz,
        y: f64,
        y_scale: f64,
        inv_y_scale: f64,
        y_max: f64,
    ) -> f64 {
        let yr = y + self.yo;
        let (yi, dy) = floor_split(yr);
        let dy_grad = if y_scale != 0.0 {
            let f = if y_max >= 0.0 && y_max < dy {
                y_max
            } else {
                dy
            };
            dy - floor_f(f * inv_y_scale + 1.0e-7) * y_scale
        } else {
            dy
        };
        let v = smoothstep(dy);
        let aa = self.p(xz.a + yi) as i32;
        let ab = self.p(xz.a + yi + 1) as i32;
        let ba = self.p(xz.b + yi) as i32;
        let bb = self.p(xz.b + yi + 1) as i32;
        let zi = xz.zi;
        let dx = xz.dx;
        let dz = xz.dz;

        let x00 = grad_dot(self.p(aa + zi), dx, dy_grad, dz);
        let x10 = grad_dot(self.p(ba + zi), dx - 1.0, dy_grad, dz);
        let x01 = grad_dot(self.p(ab + zi), dx, dy_grad - 1.0, dz);
        let x11 = grad_dot(self.p(bb + zi), dx - 1.0, dy_grad - 1.0, dz);

        let y00 = grad_dot(self.p(aa + zi + 1), dx, dy_grad, dz - 1.0);
        let y10 = grad_dot(self.p(ba + zi + 1), dx - 1.0, dy_grad, dz - 1.0);
        let y01 = grad_dot(self.p(ab + zi + 1), dx, dy_grad - 1.0, dz - 1.0);
        let y11 = grad_dot(self.p(bb + zi + 1), dx - 1.0, dy_grad - 1.0, dz - 1.0);

        trilerp(xz.u, v, xz.w, x00, x10, x01, x11, y00, y10, y01, y11)
    }

    /// Vanilla's `ImprovedNoise.noise(x, y, z, yScale, yMax)` supporting Y-smearing for `BlendedNoise`.
    #[inline]
    pub fn sample_with_y(&self, x: f64, y: f64, z: f64, y_scale: f64, y_max: f64) -> f64 {
        self.sample_inner(x, y, z, y_scale, y_max, y_scale != 0.0)
    }

    #[inline(always)]
    fn sample_inner(
        &self,
        x: f64,
        y: f64,
        z: f64,
        y_scale: f64,
        y_max: f64,
        use_smear: bool,
    ) -> f64 {
        let xr = x + self.xo;
        let yr = y + self.yo;
        let zr = z + self.zo;

        let (xi, dx) = floor_split(xr);
        let (yi, dy) = floor_split(yr);
        let (zi, dz) = floor_split(zr);

        let dy_grad = if use_smear {
            let f = if y_max >= 0.0 && y_max < dy {
                y_max
            } else {
                dy
            };
            dy - floor_f(f / y_scale + 1.0e-7) * y_scale
        } else {
            dy
        };

        let u = smoothstep(dx);
        let v = smoothstep(dy);
        let w = smoothstep(dz);

        let a = self.p(xi) as i32;
        let aa = self.p(a + yi) as i32;
        let ab = self.p(a + yi + 1) as i32;
        let b = self.p(xi + 1) as i32;
        let ba = self.p(b + yi) as i32;
        let bb = self.p(b + yi + 1) as i32;

        let x00 = grad_dot(self.p(aa + zi), dx, dy_grad, dz);
        let x10 = grad_dot(self.p(ba + zi), dx - 1.0, dy_grad, dz);
        let x01 = grad_dot(self.p(ab + zi), dx, dy_grad - 1.0, dz);
        let x11 = grad_dot(self.p(bb + zi), dx - 1.0, dy_grad - 1.0, dz);

        let y00 = grad_dot(self.p(aa + zi + 1), dx, dy_grad, dz - 1.0);
        let y10 = grad_dot(self.p(ba + zi + 1), dx - 1.0, dy_grad, dz - 1.0);
        let y01 = grad_dot(self.p(ab + zi + 1), dx, dy_grad - 1.0, dz - 1.0);
        let y11 = grad_dot(self.p(bb + zi + 1), dx - 1.0, dy_grad - 1.0, dz - 1.0);

        trilerp(u, v, w, x00, x10, x01, x11, y00, y10, y01, y11)
    }
}

/// Vanilla's `PerlinNoise` (multi-octave `ImprovedNoise`).
#[derive(Debug, Clone)]
pub struct PerlinNoise {
    octaves: Vec<Option<ImprovedNoise>>,
    amplitudes: Vec<f64>,
    active: Vec<(ImprovedNoise, f64, f64)>,
    lowest_freq_input_factor: f64,
    lowest_freq_value_factor: f64,
}

impl PerlinNoise {
    fn build_active(
        octaves: &[Option<ImprovedNoise>],
        amplitudes: &[f64],
        lowest_freq_input_factor: f64,
        lowest_freq_value_factor: f64,
    ) -> Vec<(ImprovedNoise, f64, f64)> {
        let mut active = Vec::new();
        let mut input_factor = lowest_freq_input_factor;
        let mut value_factor = lowest_freq_value_factor;
        for (octave, &amp) in octaves.iter().zip(amplitudes.iter()) {
            if let Some(noise) = octave {
                active.push((noise.clone(), input_factor, amp * value_factor));
            }
            input_factor *= 2.0;
            value_factor *= 0.5;
        }
        active
    }

    fn rebuild_active(&mut self) {
        self.active = Self::build_active(
            &self.octaves,
            &self.amplitudes,
            self.lowest_freq_input_factor,
            self.lowest_freq_value_factor,
        );
    }

    pub fn new<R: NoiseRandom>(rng: &mut R, first_octave: i32, amplitudes: &[f64]) -> Self {
        let factory = rng.fork_positional_rng();
        let mut octaves = Vec::with_capacity(amplitudes.len());
        for (i, &amp) in amplitudes.iter().enumerate() {
            if amp != 0.0 {
                let octave_idx = first_octave + i as i32;
                let mut oct_rng = factory.hash_of(&format!("octave_{octave_idx}"));
                octaves.push(Some(ImprovedNoise::new(&mut oct_rng)));
            } else {
                octaves.push(None);
            }
        }
        let lowest_freq_input_factor = 2.0_f64.powi(first_octave);
        let lowest_freq_value_factor = 2.0_f64.powi(amplitudes.len() as i32 - 1)
            / (2.0_f64.powi(amplitudes.len() as i32) - 1.0);
        let active = Self::build_active(
            &octaves,
            amplitudes,
            lowest_freq_input_factor,
            lowest_freq_value_factor,
        );
        Self {
            octaves,
            amplitudes: amplitudes.to_vec(),
            active,
            lowest_freq_input_factor,
            lowest_freq_value_factor,
        }
    }

    /// Vanilla's legacy `PerlinNoise` initialization used by `BlendedNoise` (`old_blended_noise`),
    /// which samples `ImprovedNoise` octaves sequentially from highest frequency (`0`) down to `first_octave`.
    pub fn new_legacy_for_blended<R: NoiseRandom>(
        rng: &mut R,
        first_octave: i32,
        count: usize,
    ) -> Self {
        let mut octaves = vec![None; count];
        if count > 0 {
            octaves[count - 1] = Some(ImprovedNoise::new(rng));
            for i in (0..count - 1).rev() {
                octaves[i] = Some(ImprovedNoise::new(rng));
            }
        }
        let lowest_freq_input_factor = 2.0_f64.powi(first_octave);
        let lowest_freq_value_factor =
            2.0_f64.powi(count as i32 - 1) / (2.0_f64.powi(count as i32) - 1.0);
        let amplitudes = vec![1.0; count];
        let active = Self::build_active(
            &octaves,
            &amplitudes,
            lowest_freq_input_factor,
            lowest_freq_value_factor,
        );
        Self {
            octaves,
            amplitudes,
            active,
            lowest_freq_input_factor,
            lowest_freq_value_factor,
        }
    }

    pub fn get_value(&self, x: f64, y: f64, z: f64) -> f64 {
        let mut value = 0.0;
        if y == 0.0 {
            for (noise, input_factor, scale) in &self.active {
                let nx = wrap(x * input_factor);
                let nz = wrap(z * input_factor);
                value += noise.sample_2d_xz(nx, nz) * scale;
            }
        } else {
            for (noise, input_factor, scale) in &self.active {
                let nx = wrap(x * input_factor);
                let ny = wrap(y * input_factor);
                let nz = wrap(z * input_factor);
                value += noise.sample_inner(nx, ny, nz, 0.0, 0.0, false) * scale;
            }
        }
        value
    }

    /// Evaluates 4 X-coordinates at `y = 0.0` and shared `z` simultaneously using AVX2 when available.
    pub fn get_value_2d_4x(&self, xs: [f64; 4], z: f64) -> [f64; 4] {
        let mut acc = [0.0f64; 4];
        for (noise, input_factor, scale) in &self.active {
            let nxs = [
                wrap(xs[0] * input_factor),
                wrap(xs[1] * input_factor),
                wrap(xs[2] * input_factor),
                wrap(xs[3] * input_factor),
            ];
            let nz = wrap(z * input_factor);
            let samples = noise.sample_2d_xz_4x(nxs, nz);
            for i in 0..4 {
                acc[i] += samples[i] * scale;
            }
        }
        acc
    }
}

/// `DoublePerlinNoiseSampler`'s second octave stack is sampled at `coordinate * 1.0181268882175227`.
const DOUBLE_PERLIN_OFFSET: f64 = 1.018_126_888_217_522_7;

/// Vanilla's `PerlinNoise.wrap(double)` to keep coordinates within `[-16777216, 16777216]`.
#[inline(always)]
fn wrap(v: f64) -> f64 {
    if v.abs() < 16_777_216.0 {
        v
    } else {
        v - floor_f(v / 33_554_432.0 + 0.5) * 33_554_432.0
    }
}

/// Vanilla's `NormalNoise` (`DoublePerlinNoiseSampler`).
#[derive(Debug, Clone)]
pub struct NormalNoise {
    value_factor: f64,
    first: PerlinNoise,
    second: PerlinNoise,
    /// `NormalNoise.createForLegacyNetherBiome`: the pre-1.18 float stack used by the nether
    /// `temperature` / `vegetation` climate noises.
    legacy: Option<std::sync::Arc<LegacyNetherNoise>>,
}

impl NormalNoise {
    pub fn new<R: NoiseRandom>(rng: &mut R, first_octave: i32, amplitudes: &[f64]) -> Self {
        let first = PerlinNoise::new(rng, first_octave, amplitudes);
        let second = PerlinNoise::new(rng, first_octave, amplitudes);

        let mut min_nonzero = usize::MAX;
        let mut max_nonzero = 0usize;
        for (i, &amp) in amplitudes.iter().enumerate() {
            if amp != 0.0 {
                min_nonzero = min_nonzero.min(i);
                max_nonzero = max_nonzero.max(i);
            }
        }
        let span = if min_nonzero <= max_nonzero {
            (max_nonzero - min_nonzero) as f64
        } else {
            0.0
        };
        let expected_deviation = 0.1 * (1.0 + 1.0 / (span + 1.0));
        let value_factor = (1.0 / 6.0) / expected_deviation;

        Self {
            value_factor,
            first,
            second,
            legacy: None,
        }
    }

    /// The legacy nether-biome noise of `NormalNoise.createForLegacyNetherBiome` for the noise
    /// parameters `(first_octave, octave_count, base_amplitude, amplitude modifiers)`, seeded from
    /// a `LegacyRandomSource(seed)`.
    pub fn legacy_nether_biome(
        seed: u64,
        first_octave: i32,
        octave_count: usize,
        base_amplitude: f64,
        modifiers: &[f64],
    ) -> Self {
        let stack =
            LegacyNetherNoise::new(seed, first_octave, octave_count, base_amplitude, modifiers);
        let mut base = Self::new(
            &mut XoroshiroRandom::from_seed(0),
            first_octave,
            &vec![1.0; octave_count.max(1)],
        );
        base.legacy = Some(std::sync::Arc::new(stack));
        base
    }

    /// Creates a `NormalNoise` matching Minecraft 26.3's `NormalNoise(Parameters)` formula:
    /// octaves have `amp_i = base_amplitude * (2^(n-1)/(2^n-1)) * 0.5^i * mod_i`, and
    /// `normalizationFactor = (sum_amps / 3) / (sqrt(sum((0.2702247831245211 * |amp_i|)^2)) * sqrt(2))`.
    pub fn with_base_amplitude<R: NoiseRandom + Clone>(
        rng: &mut R,
        first_octave: i32,
        amplitudes: &[f64],
        base_amplitude: f64,
    ) -> Self {
        let mut float_rng = rng.clone();
        let mut n = Self::new(rng, first_octave, amplitudes);
        let count = amplitudes.len();
        if count == 0 {
            return n;
        }
        let lfvf = 2.0_f64.powi(count as i32 - 1) / (2.0_f64.powi(count as i32) - 1.0);
        let mut amp_step = base_amplitude * lfvf;
        let mut sum_amps = 0.0_f64;
        let mut sum_sq = 0.0_f64;
        for &m in amplitudes {
            if m != 0.0 {
                let oct_amp = amp_step * m;
                sum_amps += oct_amp;
                let dev = 0.270_224_783_124_521_1 * oct_amp.abs();
                sum_sq += dev * dev;
            }
            amp_step *= 0.5;
        }
        let est_dev = sum_sq.sqrt();
        if est_dev > 0.0 {
            n.first.lowest_freq_value_factor = base_amplitude * lfvf;
            n.second.lowest_freq_value_factor = base_amplitude * lfvf;
            n.first.rebuild_active();
            n.second.rebuild_active();
            n.value_factor = (sum_amps / 3.0) / (est_dev * std::f64::consts::SQRT_2);
            // 26.3 samples `NormalNoise` as an interleaved float `NoiseStack`.
            let first_factory = float_rng.fork_positional_rng();
            let second_factory = float_rng.fork_positional_rng();
            let mut layers = Vec::new();
            let mut frequency = 2.0_f64.powi(first_octave);
            let mut amplitude = base_amplitude * lfvf;
            for (i, &m) in amplitudes.iter().enumerate() {
                if m != 0.0 {
                    let seed = format!("octave_{}", first_octave + i as i32);
                    let factor = (n.value_factor * (amplitude * m)) as f32;
                    let mut a = first_factory.hash_of(&seed);
                    layers.push((FloatPerlinBox(FloatPerlin::new(&mut a)), frequency, factor));
                    let mut b = second_factory.hash_of(&seed);
                    layers.push((
                        FloatPerlinBox(FloatPerlin::new(&mut b)),
                        frequency * 1.018_126_888_217_522_7,
                        factor,
                    ));
                }
                frequency *= 2.0;
                amplitude *= 0.5;
            }
            n.legacy = Some(std::sync::Arc::new(LegacyNetherNoise { layers }));
        }
        n
    }

    pub fn get_value(&self, x: f64, y: f64, z: f64) -> f64 {
        if let Some(legacy) = &self.legacy {
            return f64::from(legacy.get(x, y, z));
        }
        let x2 = x * 1.018_126_888_217_522_7;
        let y2 = y * 1.018_126_888_217_522_7;
        let z2 = z * 1.018_126_888_217_522_7;
        (self.first.get_value(x, y, z) + self.second.get_value(x2, y2, z2)) * self.value_factor
    }

    /// Evaluates a slice of `(xs[i], y, zs[i])` positions sharing a single `y` coordinate,
    /// matching [`Self::get_value`] bit-for-bit via batched 8-wide AVX2 `FloatPerlin` evaluation.
    pub fn get_batch_xz(&self, xs: &[f64], y: f64, zs: &[f64], out: &mut [f64]) {
        debug_assert_eq!(xs.len(), zs.len());
        debug_assert_eq!(xs.len(), out.len());
        if let Some(legacy) = &self.legacy {
            let mut acc = [0.0f32; 32];
            for ((x_ch, z_ch), o_ch) in xs.chunks(32).zip(zs.chunks(32)).zip(out.chunks_mut(32)) {
                let len = x_ch.len();
                legacy.get_batch_xz(x_ch, y, z_ch, &mut acc[..len]);
                for i in 0..len {
                    o_ch[i] = f64::from(acc[i]);
                }
            }
            return;
        }
        // Standard double-perlin noise. The 2D case (`y == 0`): every Overworld/End climate
        // channel and the chunk `5x5` corner prewarm sample a row of columns that share a `z`,
        // so those rows run four columns at a time through the AVX2-capable 4-wide kernels.
        // The result is bit-identical to [`Self::get_value`] (see the batch tests below).
        if y == 0.0 {
            let mut start = 0usize;
            while start < xs.len() {
                let z = zs[start];
                let mut end = start + 1;
                while end < xs.len() && zs[end].to_bits() == z.to_bits() {
                    end += 1;
                }
                let mut i = start;
                while i + 4 <= end {
                    let x4 = [xs[i], xs[i + 1], xs[i + 2], xs[i + 3]];
                    let first = self.first.get_value_2d_4x(x4, z);
                    let scaled = [
                        x4[0] * DOUBLE_PERLIN_OFFSET,
                        x4[1] * DOUBLE_PERLIN_OFFSET,
                        x4[2] * DOUBLE_PERLIN_OFFSET,
                        x4[3] * DOUBLE_PERLIN_OFFSET,
                    ];
                    let second = self
                        .second
                        .get_value_2d_4x(scaled, z * DOUBLE_PERLIN_OFFSET);
                    for lane in 0..4 {
                        out[i + lane] = (first[lane] + second[lane]) * self.value_factor;
                    }
                    i += 4;
                }
                for k in i..end {
                    out[k] = self.get_value(xs[k], 0.0, zs[k]);
                }
                start = end;
            }
            return;
        }
        for i in 0..xs.len() {
            out[i] = self.get_value(xs[i], y, zs[i]);
        }
    }
}

/// Vanilla's `BlendedNoise` (`minecraft:old_blended_noise`).
#[derive(Debug, Clone)]
pub struct BlendedNoise {
    float: std::sync::Arc<FloatBlended>,
    min_octs: Box<[ImprovedNoise; 16]>,
    max_octs: Box<[ImprovedNoise; 16]>,
    main_octs: Box<[ImprovedNoise; 8]>,
    xz_multiplier: f64,
    y_multiplier: f64,
    inv_xz_factor: f64,
    inv_y_factor: f64,
    d6: f64,
    d7: f64,
    inv_d6: f64,
    inv_d7: f64,
}

impl BlendedNoise {
    pub fn new<R: NoiseRandom + Clone>(
        rng: &mut R,
        xz_scale: f64,
        y_scale: f64,
        xz_factor: f64,
        y_factor: f64,
        smear_scale_multiplier: f64,
    ) -> Self {
        let float = std::sync::Arc::new(FloatBlended::new(
            &mut rng.clone(),
            684.412 * xz_scale,
            684.412 * y_scale,
            xz_factor,
            y_factor,
            smear_scale_multiplier,
        ));
        let min_limit_noise = PerlinNoise::new_legacy_for_blended(rng, -15, 16);
        let max_limit_noise = PerlinNoise::new_legacy_for_blended(rng, -15, 16);
        let main_noise = PerlinNoise::new_legacy_for_blended(rng, -7, 8);
        let min_octs: Box<[ImprovedNoise; 16]> = Box::new(std::array::from_fn(|j| {
            min_limit_noise.octaves[15 - j]
                .clone()
                .expect("blended min octave present")
        }));
        let max_octs: Box<[ImprovedNoise; 16]> = Box::new(std::array::from_fn(|j| {
            max_limit_noise.octaves[15 - j]
                .clone()
                .expect("blended max octave present")
        }));
        let main_octs: Box<[ImprovedNoise; 8]> = Box::new(std::array::from_fn(|j| {
            main_noise.octaves[7 - j]
                .clone()
                .expect("blended main octave present")
        }));
        let xz_multiplier = 684.412 * xz_scale;
        let y_multiplier = 684.412 * y_scale;
        let inv_xz_factor = 1.0 / xz_factor;
        let inv_y_factor = 1.0 / y_factor;
        let d6 = y_multiplier * smear_scale_multiplier;
        let d7 = d6 * inv_y_factor;
        let inv_d6 = if d6 != 0.0 { 1.0 / d6 } else { 0.0 };
        let inv_d7 = if d7 != 0.0 { 1.0 / d7 } else { 0.0 };
        Self {
            float,
            min_octs,
            max_octs,
            main_octs,
            xz_multiplier,
            y_multiplier,
            inv_xz_factor,
            inv_y_factor,
            d6,
            d7,
            inv_d6,
            inv_d7,
        }
    }

    pub fn sample(&self, x: i32, y: i32, z: i32) -> f64 {
        static OLD_BLENDED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if !*OLD_BLENDED.get_or_init(|| std::env::var_os("FERRITE_OLD_BLENDED").is_some()) {
            return f64::from(self.float.sample(x, y, z));
        }
        struct BlendedColCache {
            ptr: usize,
            x: i32,
            z: i32,
            main: [OctaveXz; 8],
            min_max: [(OctaveXz, OctaveXz); 16],
        }
        thread_local! {
            static COL_CACHE: std::cell::RefCell<BlendedColCache> = const {
                std::cell::RefCell::new(BlendedColCache {
                    ptr: 0,
                    x: i32::MIN,
                    z: i32::MIN,
                    main: [OctaveXz { a: 0, b: 0, zi: 0, dx: 0.0, dz: 0.0, u: 0.0, w: 0.0 }; 8],
                    min_max: [(
                        OctaveXz { a: 0, b: 0, zi: 0, dx: 0.0, dz: 0.0, u: 0.0, w: 0.0 },
                        OctaveXz { a: 0, b: 0, zi: 0, dx: 0.0, dz: 0.0, u: 0.0, w: 0.0 },
                    ); 16],
                })
            };
        }

        let d1 = y as f64 * self.y_multiplier;
        let d4 = d1 * self.inv_y_factor;
        let d6 = self.d6;
        let d7 = self.d7;
        let inv_d6 = self.inv_d6;
        let inv_d7 = self.inv_d7;
        let self_ptr = self as *const Self as usize;

        COL_CACHE.with(|cell| {
            let mut cache = cell.borrow_mut();
            if cache.ptr != self_ptr || cache.x != x || cache.z != z {
                cache.ptr = self_ptr;
                cache.x = x;
                cache.z = z;
                let d0 = x as f64 * self.xz_multiplier;
                let d2 = z as f64 * self.xz_multiplier;
                let d3 = d0 * self.inv_xz_factor;
                let d5 = d2 * self.inv_xz_factor;
                let mut d11 = 1.0;
                for j in 0..8 {
                    cache.main[j] = self.main_octs[j].prep_xz(wrap(d3 * d11), wrap(d5 * d11));
                    d11 *= 0.5;
                }
                let mut d12 = 1.0;
                for j in 0..16 {
                    let d13 = wrap(d0 * d12);
                    let d15 = wrap(d2 * d12);
                    cache.min_max[j] = (
                        self.min_octs[j].prep_xz(d13, d15),
                        self.max_octs[j].prep_xz(d13, d15),
                    );
                    d12 *= 0.5;
                }
            }

            let mut d8 = 0.0;
            let mut d9 = 0.0;
            let mut d10 = 0.0;
            let mut d11 = 1.0;
            let mut inv_d11 = 1.0;

            for j in 0..8 {
                let sample = self.main_octs[j].sample_prepared_y(
                    &cache.main[j],
                    wrap(d4 * d11),
                    d7 * d11,
                    inv_d7 * inv_d11,
                    d4 * d11,
                );
                d10 += sample * inv_d11;
                d11 *= 0.5;
                inv_d11 *= 2.0;
            }

            let d21 = (d10 / 10.0 + 1.0) * 0.5;
            let flag1 = d21 >= 1.0;
            let flag2 = d21 <= 0.0;
            let mut d12 = 1.0;
            let mut inv_d12 = 1.0;

            if flag1 {
                for j in 0..16 {
                    let d14 = wrap(d1 * d12);
                    d9 += self.max_octs[j].sample_prepared_y(
                        &cache.min_max[j].1,
                        d14,
                        d6 * d12,
                        inv_d6 * inv_d12,
                        d14,
                    ) * inv_d12;
                    d12 *= 0.5;
                    inv_d12 *= 2.0;
                }
            } else if flag2 {
                for j in 0..16 {
                    let d14 = wrap(d1 * d12);
                    d8 += self.min_octs[j].sample_prepared_y(
                        &cache.min_max[j].0,
                        d14,
                        d6 * d12,
                        inv_d6 * inv_d12,
                        d14,
                    ) * inv_d12;
                    d12 *= 0.5;
                    inv_d12 *= 2.0;
                }
            } else {
                for j in 0..16 {
                    let d14 = wrap(d1 * d12);
                    let ys = d6 * d12;
                    let inv_ys = inv_d6 * inv_d12;
                    let (ref min_xz, ref max_xz) = cache.min_max[j];
                    d8 +=
                        self.min_octs[j].sample_prepared_y(min_xz, d14, ys, inv_ys, d14) * inv_d12;
                    d9 +=
                        self.max_octs[j].sample_prepared_y(max_xz, d14, ys, inv_ys, d14) * inv_d12;
                    d12 *= 0.5;
                    inv_d12 *= 2.0;
                }
            }

            let clamped = lerp(d21.clamp(0.0, 1.0), d8 / 512.0, d9 / 512.0);
            clamped / 128.0
        })
    }
}

/// 26.3's float `BlendedNoise` (`old_blended_noise`): three smeared fBm stacks.
struct FloatBlended {
    min: Vec<FloatPerlin>,
    max: Vec<FloatPerlin>,
    main: Vec<FloatPerlin>,
    limit_smear: f64,
    main_smear: f64,
    xz_mult: f64,
    y_mult: f64,
    xz_main: f64,
    y_main: f64,
}

impl std::fmt::Debug for FloatBlended {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FloatBlended")
    }
}

impl FloatBlended {
    fn new<R: NoiseRandom>(
        rng: &mut R,
        xz_mult: f64,
        y_mult: f64,
        xz_factor: f64,
        y_factor: f64,
        smear: f64,
    ) -> Self {
        let limit_smear = y_mult * smear;
        let main_smear = limit_smear / y_factor;
        let mut build = |octaves: usize| -> Vec<FloatPerlin> {
            (0..octaves).map(|_| FloatPerlin::new(rng)).collect()
        };
        let min = build(16);
        let max = build(16);
        let main = build(8);
        Self {
            min,
            max,
            main,
            limit_smear,
            main_smear,
            xz_mult,
            y_mult,
            xz_main: xz_mult / xz_factor,
            y_main: y_mult / y_factor,
        }
    }

    fn stack(layers: &[FloatPerlin], smear: f64, value_factor: f64, x: f64, y: f64, z: f64) -> f32 {
        let octaves = layers.len();
        let mut factor = 1.0f64;
        let mut vf = value_factor / (2.0f64.powi(octaves as i32) - 1.0);
        let mut value = 0.0f32;
        for layer in layers {
            value +=
                (vf as f32) * layer.get_smeared(x * factor, y * factor, z * factor, smear * factor);
            factor /= 2.0;
            vf *= 2.0;
        }
        value
    }

    fn sample(&self, bx: i32, by: i32, bz: i32) -> f32 {
        let (x, y, z) = (f64::from(bx), f64::from(by), f64::from(bz));
        let main = Self::stack(
            &self.main,
            self.main_smear,
            12.75,
            x * self.xz_main,
            y * self.y_main,
            z * self.xz_main,
        );
        let alpha = (main + 0.5f32).clamp(0.0, 1.0);
        let limit = |layers: &[FloatPerlin]| {
            Self::stack(
                layers,
                self.limit_smear,
                f64::from(0.999_984_74_f32),
                x * self.xz_mult,
                y * self.y_mult,
                z * self.xz_mult,
            )
        };
        if alpha == 0.0 {
            limit(&self.min)
        } else if alpha == 1.0 {
            limit(&self.max)
        } else {
            let a = limit(&self.min);
            let b = limit(&self.max);
            a + alpha * (b - a)
        }
    }
}

/// Vanilla 2D `SimplexNoise` used by End outer island generation (`EndIslandDensityFunction`).
#[derive(Debug, Clone)]
pub struct SimplexNoise {
    p: [u8; 256],
}

impl SimplexNoise {
    pub fn new<R: NoiseRandom>(rng: &mut R) -> Self {
        let _xo = rng.next_double();
        let _yo = rng.next_double();
        let _zo = rng.next_double();
        let mut p = [0u8; 256];
        for (i, slot) in p.iter_mut().enumerate() {
            *slot = i as u8;
        }
        for i in 0..256 {
            let j = rng.next_int_bound((256 - i) as i32) as usize + i;
            p.swap(i, j);
        }
        Self { p }
    }

    #[inline]
    fn p(&self, i: i32) -> i32 {
        self.p[(i & 255) as usize] as i32
    }

    fn corner_noise(&self, g: i32, x: f64, y: f64) -> f64 {
        let t = 0.5 - x * x - y * y;
        if t < 0.0 {
            0.0
        } else {
            let t2 = t * t;
            t2 * t2 * grad_dot(g as u8, x, y, 0.0)
        }
    }

    pub fn sample_2d(&self, xin: f64, yin: f64) -> f64 {
        const F2: f64 = 0.366_025_403_784_438_6;
        const G2: f64 = 0.211_324_865_405_187_13;

        let s = (xin + yin) * F2;
        let i = floor_i(xin + s);
        let j = floor_i(yin + s);
        let t = (i + j) as f64 * G2;
        let x0 = xin - (i as f64 - t);
        let y0 = yin - (j as f64 - t);

        let (i1, j1) = if x0 > y0 { (1, 0) } else { (0, 1) };
        let x1 = x0 - i1 as f64 + G2;
        let y1 = y0 - j1 as f64 + G2;
        let x2 = x0 - 1.0 + 2.0 * G2;
        let y2 = y0 - 1.0 + 2.0 * G2;

        let gi0 = self.p(i + self.p(j)) % 12;
        let gi1 = self.p(i + i1 + self.p(j + j1)) % 12;
        let gi2 = self.p(i + 1 + self.p(j + 1)) % 12;

        let n0 = self.corner_noise(gi0, x0, y0);
        let n1 = self.corner_noise(gi1, x1, y1);
        let n2 = self.corner_noise(gi2, x2, y2);
        70.0 * (n0 + n1 + n2)
    }

    /// 26.3 `EndIslandFunction`: the outer islands' density in `[-0.84375, 0.5625]`, evaluated in
    /// `f32` over 8-block sections (`blockX / 8` truncates toward zero, as Java's does).
    pub fn end_island_density(&self, block_x: i32, block_z: i32) -> f64 {
        thread_local! {
            static ISLAND_CACHE: std::cell::RefCell<Vec<(usize, i64, i64, bool)>> =
                std::cell::RefCell::new(vec![(0, i64::MIN, i64::MIN, false); 4096]);
        }
        let section_x = block_x / 8;
        let section_z = block_z / 8;
        let chunk_x = i64::from(section_x / 2);
        let chunk_z = i64::from(section_z / 2);
        let sub_x = section_x % 2;
        let sub_z = section_z % 2;
        let mut doffs = -100.0_f32;
        let self_ptr = self as *const Self as usize;
        ISLAND_CACHE.with(|cell| {
            let mut cache = cell.borrow_mut();
            for xo in -12_i64..=12 {
                for zo in -12_i64..=12 {
                    let tx = chunk_x + xo;
                    let tz = chunk_z + zo;
                    if tx * tx + tz * tz <= 4096 {
                        continue;
                    }
                    let slot = (((tx as usize) & 63) << 6) | ((tz as usize) & 63);
                    let is_island = {
                        let (p, sx, sz, val) = cache[slot];
                        if p == self_ptr && sx == tx && sz == tz {
                            val
                        } else {
                            // `< -0.9F`: the float constant widened to double.
                            let v = self.sample_2d(tx as f64, tz as f64) < f64::from(-0.9_f32);
                            cache[slot] = (self_ptr, tx, tz, v);
                            v
                        }
                    };
                    if is_island {
                        let size =
                            (tx.abs() as f32 * 3439.0 + tz.abs() as f32 * 147.0) % 13.0 + 9.0;
                        let xd = (sub_x - (xo as i32) * 2) as f32;
                        let zd = (sub_z - (zo as i32) * 2) as f32;
                        let new =
                            (100.0_f32 - (xd * xd + zd * zd).sqrt() * size).clamp(-100.0, 80.0);
                        doffs = doffs.max(new);
                    }
                }
            }
        });
        f64::from((doffs - 8.0_f32) / 128.0_f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_noise_is_bounded_and_deterministic() {
        let mut rng1 = XoroshiroRandom::from_seed(42);
        let mut rng2 = XoroshiroRandom::from_seed(42);
        let n1 = NormalNoise::new(&mut rng1, -7, &[1.0, 1.0, 0.5]);
        let n2 = NormalNoise::new(&mut rng2, -7, &[1.0, 1.0, 0.5]);
        for i in 0..10 {
            let v1 = n1.get_value(i as f64 * 13.5, 64.0, i as f64 * -7.25);
            let v2 = n2.get_value(i as f64 * 13.5, 64.0, i as f64 * -7.25);
            assert_eq!(v1, v2);
            assert!(v1.abs() < 2.5, "unexpectedly large noise value: {v1}");
        }
    }
}

#[cfg(test)]
mod grad_dot_tests {
    use super::*;

    const TABLE: [[f64; 3]; 16] = [
        [1.0, 1.0, 0.0],
        [-1.0, 1.0, 0.0],
        [1.0, -1.0, 0.0],
        [-1.0, -1.0, 0.0],
        [1.0, 0.0, 1.0],
        [-1.0, 0.0, 1.0],
        [1.0, 0.0, -1.0],
        [-1.0, 0.0, -1.0],
        [0.0, 1.0, 1.0],
        [0.0, -1.0, 1.0],
        [0.0, 1.0, -1.0],
        [0.0, -1.0, -1.0],
        [1.0, 1.0, 0.0],
        [0.0, -1.0, 1.0],
        [-1.0, 1.0, 0.0],
        [0.0, -1.0, -1.0],
    ];

    #[test]
    fn multiply_free_gradient_matches_the_lookup_table() {
        for hash in 0..=255u8 {
            let g = TABLE[(hash & 15) as usize];
            let (x, y, z) = (0.37, -1.25, 0.8125);
            assert_eq!(
                grad_dot(hash, x, y, z),
                g[0] * x + g[1] * y + g[2] * z,
                "hash {hash}"
            );
        }
    }
}

#[cfg(test)]
mod wide_sample_tests {
    use super::*;

    #[test]
    fn four_wide_2d_sampling_is_bit_identical_to_scalar_calls() {
        let noise = ImprovedNoise::new(&mut crate::random::XoroshiroRandom::from_seed(0xFE55));
        for step in 0..200 {
            let base = f64::from(step) * 7.31 - 700.0;
            let xs = [base, base + 0.37, base - 12.9, base + 1.0e4];
            let z = f64::from(step) * 3.17 - 100.0;
            let wide = noise.sample_2d_xz_4x(xs, z);
            for lane in 0..4 {
                assert_eq!(
                    wide[lane].to_bits(),
                    noise.sample_2d_xz(xs[lane], z).to_bits(),
                    "step {step} lane {lane}"
                );
            }
        }
    }
}

/// Perlin's 16 gradient vectors. Stored as floats: every value is exactly -1, 0 or 1, so
/// `FloatPerlin::grad_dot` skips an integer-to-float conversion per axis on the hottest path in
/// worldgen.
const GRADIENTS: [[f32; 3]; 16] = [
    [1.0, 1.0, 0.0],
    [-1.0, 1.0, 0.0],
    [1.0, -1.0, 0.0],
    [-1.0, -1.0, 0.0],
    [1.0, 0.0, 1.0],
    [-1.0, 0.0, 1.0],
    [1.0, 0.0, -1.0],
    [-1.0, 0.0, -1.0],
    [0.0, 1.0, 1.0],
    [0.0, -1.0, 1.0],
    [0.0, 1.0, -1.0],
    [0.0, -1.0, -1.0],
    [1.0, 1.0, 0.0],
    [0.0, -1.0, 1.0],
    [-1.0, 1.0, 0.0],
    [0.0, -1.0, -1.0],
];

/// 26.3's `PerlinNoise`: float arithmetic around a double random origin.
struct FloatPerlin {
    perms: [u8; 256],
    offset: [f64; 3],
}

impl FloatPerlin {
    fn new<R: NoiseRandom>(random: &mut R) -> Self {
        let offset = [
            random.next_double() * 256.0,
            random.next_double() * 256.0,
            random.next_double() * 256.0,
        ];
        let mut perms = [0u8; 256];
        for (i, slot) in perms.iter_mut().enumerate() {
            *slot = i as u8;
        }
        for i in 0..256usize {
            let at = random.next_int_bound((256 - i) as i32) as usize;
            perms.swap(i, at + i);
        }
        Self { perms, offset }
    }

    fn permute(&self, x: i32) -> i32 {
        i32::from(self.perms[(x & 0xFF) as usize])
    }

    fn wrap(x: f64) -> f64 {
        let half = f64::from_bits(16_777_216.0f64.to_bits() - 1);
        if x >= -half && x < half {
            x
        } else {
            x - floor_f(x / 33_554_432.0 + 0.5) * 33_554_432.0
        }
    }

    fn grad_dot(hash: i32, x: f32, y: f32, z: f32) -> f32 {
        let g = GRADIENTS[(hash & 15) as usize];
        g[0] * x + g[1] * y + g[2] * z
    }

    fn get(&self, xi: f64, yi: f64, zi: f64) -> f32 {
        let x = Self::wrap(xi) + self.offset[0];
        let y = Self::wrap(yi) + self.offset[1];
        let z = Self::wrap(zi) + self.offset[2];
        let (fx, rx64) = floor_split(x);
        let (fy, ry64) = floor_split(y);
        let (fz, rz64) = floor_split(z);
        let (rx, ry, rz) = (rx64 as f32, ry64 as f32, rz64 as f32);
        self.sample_and_lerp(fx, fy, fz, rx, ry, rz, ry)
    }

    /// `SmearedPerlinNoise.get`: the y fraction is snapped down to multiples of `fudge_y_scale`.
    fn get_smeared(&self, xi: f64, yi: f64, zi: f64, fudge_y_scale: f64) -> f32 {
        let x = Self::wrap(xi) + self.offset[0];
        let y = Self::wrap(yi) + self.offset[1];
        let z = Self::wrap(zi) + self.offset[2];
        let (fx, rx64) = floor_split(x);
        let (fy, ry) = floor_split(y);
        let (fz, rz64) = floor_split(z);
        let rx = rx64 as f32;
        let rz = rz64 as f32;
        let limit = if yi >= 0.0 && yi < ry { yi } else { ry };
        let fudge = floor_f(limit / fudge_y_scale + f64::from(1.0e-7f32)) * fudge_y_scale;
        self.sample_and_lerp(fx, fy, fz, rx, (ry - fudge) as f32, rz, ry as f32)
    }

    #[allow(clippy::too_many_arguments)]
    fn sample_and_lerp(
        &self,
        fx: i32,
        fy: i32,
        fz: i32,
        rx: f32,
        ry: f32,
        rz: f32,
        orig_ry: f32,
    ) -> f32 {
        let x0 = self.permute(fx);
        let x1 = self.permute(fx + 1);
        let xy00 = self.permute(x0 + fy);
        let xy01 = self.permute(x0 + fy + 1);
        let xy10 = self.permute(x1 + fy);
        let xy11 = self.permute(x1 + fy + 1);
        let d000 = Self::grad_dot(self.permute(xy00 + fz), rx, ry, rz);
        let d100 = Self::grad_dot(self.permute(xy10 + fz), rx - 1.0, ry, rz);
        let d010 = Self::grad_dot(self.permute(xy01 + fz), rx, ry - 1.0, rz);
        let d110 = Self::grad_dot(self.permute(xy11 + fz), rx - 1.0, ry - 1.0, rz);
        let d001 = Self::grad_dot(self.permute(xy00 + fz + 1), rx, ry, rz - 1.0);
        let d101 = Self::grad_dot(self.permute(xy10 + fz + 1), rx - 1.0, ry, rz - 1.0);
        let d011 = Self::grad_dot(self.permute(xy01 + fz + 1), rx, ry - 1.0, rz - 1.0);
        let d111 = Self::grad_dot(self.permute(xy11 + fz + 1), rx - 1.0, ry - 1.0, rz - 1.0);
        let smooth = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
        let lerp = |a: f32, p0: f32, p1: f32| p0 + a * (p1 - p0);
        let (ax, ay, az) = (smooth(rx), smooth(orig_ry), smooth(rz));
        #[cfg(target_arch = "x86_64")]
        {
            use core::arch::x86_64::*;
            // 4 parallel X-lerps in one SSE2 __m128 (bit-exact IEEE-754 without FMA).
            let mut out = [0.0f32; 4];
            // SAFETY: SSE2 is baseline on x86_64 and `out` is a valid 4-element f32 array.
            unsafe {
                let p0 = _mm_set_ps(d011, d001, d010, d000);
                let p1 = _mm_set_ps(d111, d101, d110, d100);
                let ax_v = _mm_set1_ps(ax);
                let lx = _mm_add_ps(p0, _mm_mul_ps(ax_v, _mm_sub_ps(p1, p0)));
                _mm_storeu_ps(out.as_mut_ptr(), lx);
            }
            let y0 = lerp(ay, out[0], out[1]);
            let y1 = lerp(ay, out[2], out[3]);
            lerp(az, y0, y1)
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            let lerp2 = |p00: f32, p10: f32, p01: f32, p11: f32| {
                lerp(ay, lerp(ax, p00, p10), lerp(ax, p01, p11))
            };
            lerp(
                az,
                lerp2(d000, d100, d010, d110),
                lerp2(d001, d101, d011, d111),
            )
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    unsafe fn get_8x_xz_avx2(&self, xs: &[f64; 8], yi: f64, zs: &[f64; 8]) -> [f32; 8] {
        use core::arch::x86_64::*;

        let y = Self::wrap(yi) + self.offset[1];
        let fy = y.floor() as i32;
        let ry = (y - f64::from(fy)) as f32;
        let smooth_scalar = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
        let ay_v = _mm256_set1_ps(smooth_scalar(ry));

        let mut fx_arr = [0i32; 8];
        let mut fz_arr = [0i32; 8];
        let mut rx_arr = [0.0f32; 8];
        let mut rz_arr = [0.0f32; 8];
        for lane in 0..8 {
            let x = Self::wrap(xs[lane]) + self.offset[0];
            let z = Self::wrap(zs[lane]) + self.offset[2];
            let fx = x.floor() as i32;
            let fz = z.floor() as i32;
            fx_arr[lane] = fx;
            fz_arr[lane] = fz;
            rx_arr[lane] = (x - f64::from(fx)) as f32;
            rz_arr[lane] = (z - f64::from(fz)) as f32;
        }

        let mut d000 = [0.0f32; 8];
        let mut d100 = [0.0f32; 8];
        let mut d010 = [0.0f32; 8];
        let mut d110 = [0.0f32; 8];
        let mut d001 = [0.0f32; 8];
        let mut d101 = [0.0f32; 8];
        let mut d011 = [0.0f32; 8];
        let mut d111 = [0.0f32; 8];
        for lane in 0..8 {
            let fx = fx_arr[lane];
            let fz = fz_arr[lane];
            let rx = rx_arr[lane];
            let rz = rz_arr[lane];
            let x0 = self.permute(fx);
            let x1 = self.permute(fx + 1);
            let xy00 = self.permute(x0 + fy);
            let xy01 = self.permute(x0 + fy + 1);
            let xy10 = self.permute(x1 + fy);
            let xy11 = self.permute(x1 + fy + 1);
            d000[lane] = Self::grad_dot(self.permute(xy00 + fz), rx, ry, rz);
            d100[lane] = Self::grad_dot(self.permute(xy10 + fz), rx - 1.0, ry, rz);
            d010[lane] = Self::grad_dot(self.permute(xy01 + fz), rx, ry - 1.0, rz);
            d110[lane] = Self::grad_dot(self.permute(xy11 + fz), rx - 1.0, ry - 1.0, rz);
            d001[lane] = Self::grad_dot(self.permute(xy00 + fz + 1), rx, ry, rz - 1.0);
            d101[lane] = Self::grad_dot(self.permute(xy10 + fz + 1), rx - 1.0, ry, rz - 1.0);
            d011[lane] = Self::grad_dot(self.permute(xy01 + fz + 1), rx, ry - 1.0, rz - 1.0);
            d111[lane] = Self::grad_dot(self.permute(xy11 + fz + 1), rx - 1.0, ry - 1.0, rz - 1.0);
        }

        // SAFETY: AVX2 is verified by the caller; only basic add/sub/mul (no FMA) is used so
        // rounding is bit-identical to scalar `f32`.
        let rx_v = unsafe { _mm256_loadu_ps(rx_arr.as_ptr()) };
        let rz_v = unsafe { _mm256_loadu_ps(rz_arr.as_ptr()) };
        let c6 = _mm256_set1_ps(6.0);
        let c15 = _mm256_set1_ps(15.0);
        let c10 = _mm256_set1_ps(10.0);
        let smooth8 = |t: __m256| {
            _mm256_mul_ps(
                _mm256_mul_ps(_mm256_mul_ps(t, t), t),
                _mm256_add_ps(
                    _mm256_mul_ps(t, _mm256_sub_ps(_mm256_mul_ps(t, c6), c15)),
                    c10,
                ),
            )
        };
        let lerp8 = |a: __m256, p0: __m256, p1: __m256| {
            _mm256_add_ps(p0, _mm256_mul_ps(a, _mm256_sub_ps(p1, p0)))
        };
        let ax_v = smooth8(rx_v);
        let az_v = smooth8(rz_v);

        let v000 = unsafe { _mm256_loadu_ps(d000.as_ptr()) };
        let v100 = unsafe { _mm256_loadu_ps(d100.as_ptr()) };
        let v010 = unsafe { _mm256_loadu_ps(d010.as_ptr()) };
        let v110 = unsafe { _mm256_loadu_ps(d110.as_ptr()) };
        let v001 = unsafe { _mm256_loadu_ps(d001.as_ptr()) };
        let v101 = unsafe { _mm256_loadu_ps(d101.as_ptr()) };
        let v011 = unsafe { _mm256_loadu_ps(d011.as_ptr()) };
        let v111 = unsafe { _mm256_loadu_ps(d111.as_ptr()) };

        let x0 = lerp8(ay_v, lerp8(ax_v, v000, v100), lerp8(ax_v, v010, v110));
        let x1 = lerp8(ay_v, lerp8(ax_v, v001, v101), lerp8(ax_v, v011, v111));
        let res = lerp8(az_v, x0, x1);
        let mut out = [0.0f32; 8];
        unsafe { _mm256_storeu_ps(out.as_mut_ptr(), res) };
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn accumulate_scaled_xz(
        &self,
        xs: &[f64],
        y_scaled: f64,
        zs: &[f64],
        freq: f64,
        amplitude: f32,
        acc: &mut [f32],
        use_avx2: bool,
    ) {
        let len = xs.len();
        let mut offset = 0usize;
        #[cfg(target_arch = "x86_64")]
        if use_avx2 {
            while offset + 8 <= len {
                let bx = [
                    xs[offset] * freq,
                    xs[offset + 1] * freq,
                    xs[offset + 2] * freq,
                    xs[offset + 3] * freq,
                    xs[offset + 4] * freq,
                    xs[offset + 5] * freq,
                    xs[offset + 6] * freq,
                    xs[offset + 7] * freq,
                ];
                let bz = [
                    zs[offset] * freq,
                    zs[offset + 1] * freq,
                    zs[offset + 2] * freq,
                    zs[offset + 3] * freq,
                    zs[offset + 4] * freq,
                    zs[offset + 5] * freq,
                    zs[offset + 6] * freq,
                    zs[offset + 7] * freq,
                ];
                // SAFETY: `use_avx2` confirmed runtime AVX2 support.
                let vals = unsafe { self.get_8x_xz_avx2(&bx, y_scaled, &bz) };
                for lane in 0..8 {
                    acc[offset + lane] += amplitude * vals[lane];
                }
                offset += 8;
            }
        }
        #[cfg(not(target_arch = "x86_64"))]
        let _ = use_avx2;
        for i in offset..len {
            acc[i] += amplitude * self.get(xs[i] * freq, y_scaled, zs[i] * freq);
        }
    }
}

/// The two interleaved float stacks of `NormalNoise.createForLegacyNetherBiome`.
#[derive(Debug)]
pub struct LegacyNetherNoise {
    layers: Vec<(FloatPerlinBox, f64, f32)>,
}

struct FloatPerlinBox(FloatPerlin);

impl std::fmt::Debug for FloatPerlinBox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FloatPerlin")
    }
}

impl LegacyNetherNoise {
    fn new(
        seed: u64,
        first_octave: i32,
        octave_count: usize,
        base_amplitude: f64,
        modifiers: &[f64],
    ) -> Self {
        // `NormalNoise(Parameters)` with the default (enabled) normalisation.
        let mods: Vec<f64> = if modifiers.is_empty() {
            vec![1.0; octave_count]
        } else {
            modifiers.to_vec()
        };
        let mut amplitude = base_amplitude
            * (0.5f64.powi(-(octave_count as i32 - 1))
                / (0.5f64.powi(-(octave_count as i32)) - 1.0));
        let mut target = 0.0;
        let mut variance = 0.0;
        for &m in &mods {
            if m != 0.0 {
                let a = (amplitude * m).abs();
                target += a;
                let dev = 0.270_224_783_124_521_1 * a;
                variance += dev * dev;
            }
            amplitude *= 0.5;
        }
        let input_deviation = variance.sqrt();
        let normalization = if input_deviation == 0.0 {
            0.0
        } else {
            (target * (1.0 / 3.0)) / (input_deviation * std::f64::consts::SQRT_2)
        };
        let value_factor = (normalization * base_amplitude) as f32;

        let mut random = crate::random::LegacyRandom::new(seed);
        let build = |random: &mut crate::random::LegacyRandom| -> Vec<(FloatPerlinBox, f64, f32)> {
            let octaves = mods.len();
            let zero = -first_octave;
            let mut levels: Vec<Option<FloatPerlin>> = (0..octaves).map(|_| None).collect();
            let zero_octave = FloatPerlin::new(random);
            if zero >= 0 && (zero as usize) < octaves && mods[zero as usize] != 0.0 {
                levels[zero as usize] = Some(zero_octave);
            }
            let mut i = zero - 1;
            while i >= 0 {
                if (i as usize) < octaves && mods[i as usize] != 0.0 {
                    levels[i as usize] = Some(FloatPerlin::new(random));
                } else {
                    for _ in 0..262 {
                        random.next(32);
                    }
                }
                i -= 1;
            }
            let mut factor = 2.0f64.powi(-zero);
            let mut vf = 2.0f64.powi(octaves as i32 - 1) / (2.0f64.powi(octaves as i32) - 1.0);
            let mut out = Vec::new();
            for (ix, level) in levels.into_iter().enumerate() {
                if let Some(noise) = level {
                    out.push((FloatPerlinBox(noise), factor, (vf * mods[ix]) as f32));
                }
                factor *= 2.0;
                vf /= 2.0;
            }
            out
        };
        let first = build(&mut random);
        let second = build(&mut random);
        let mut layers = Vec::new();
        for (noise, frequency, amp) in first {
            layers.push((noise, frequency, amp * value_factor));
        }
        for (noise, frequency, amp) in second {
            layers.push((
                noise,
                frequency * 1.018_126_888_217_522_7,
                amp * value_factor,
            ));
        }
        Self { layers }
    }

    /// `NoiseStack.get`: float accumulation over the layers.
    pub fn get(&self, x: f64, y: f64, z: f64) -> f32 {
        let mut value = 0.0f32;
        for (noise, frequency, amplitude) in &self.layers {
            value += amplitude * noise.0.get(x * frequency, y * frequency, z * frequency);
        }
        value
    }

    /// Evaluates `(xs[i], y, zs[i])` across every octave layer with AVX2 8-wide SIMD,
    /// preserving the exact layer-by-layer IEEE-754 float accumulation order of [`Self::get`].
    pub fn get_batch_xz(&self, xs: &[f64], y: f64, zs: &[f64], out: &mut [f32]) {
        debug_assert_eq!(xs.len(), zs.len());
        debug_assert_eq!(xs.len(), out.len());
        out.fill(0.0);
        #[cfg(target_arch = "x86_64")]
        let use_avx2 = xs.len() >= 8 && std::arch::is_x86_feature_detected!("avx2");
        #[cfg(not(target_arch = "x86_64"))]
        let use_avx2 = false;
        for (noise, frequency, amplitude) in &self.layers {
            noise.0.accumulate_scaled_xz(
                xs,
                y * frequency,
                zs,
                *frequency,
                *amplitude,
                out,
                use_avx2,
            );
        }
    }
}

#[cfg(test)]
mod float_perlin_batch_tests {
    use super::*;

    #[test]
    fn float_perlin_and_legacy_nether_batch_xz_are_bit_identical_to_scalar() {
        let mut rng = crate::random::XoroshiroRandom::from_seed(0x9E37_79B9_7F4A_7C15);
        let noise = NormalNoise::with_base_amplitude(&mut rng, -7, &[1.0, 1.0, 1.0, 1.0], 1.0);
        let legacy =
            LegacyNetherNoise::new(0x9E37_79B9_7F4A_7C15, -7, 4, 1.0, &[1.0, 1.0, 1.0, 1.0]);
        let mut xs = [0.0f64; 25];
        let mut zs = [0.0f64; 25];
        for i in 0..25 {
            xs[i] = (i as f64 - 12.0) * 4.0 + if i == 24 { 16_777_300.0 } else { 0.0 };
            zs[i] = ((i % 5) as f64 - 2.0) * 7.25;
        }
        let mut out = [0.0f64; 25];
        noise.get_batch_xz(&xs, 68.0, &zs, &mut out);
        let mut legacy_out = [0.0f32; 25];
        legacy.get_batch_xz(&xs, 68.0, &zs, &mut legacy_out);
        for i in 0..25 {
            assert_eq!(
                out[i].to_bits(),
                noise.get_value(xs[i], 68.0, zs[i]).to_bits(),
                "NormalNoise mismatch at index {i}"
            );
            assert_eq!(
                legacy_out[i].to_bits(),
                legacy.get(xs[i], 68.0, zs[i]).to_bits(),
                "LegacyNetherNoise mismatch at index {i}"
            );
        }
    }
}

/// Reports the CPU SIMD path the worldgen noise uses (runtime-dispatched, scalar fallback).
pub fn simd_capability_summary() -> &'static str {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        if std::arch::is_x86_feature_detected!("avx2") {
            "x86_64 AVX2 (runtime-dispatched SIMD active)"
        } else {
            "x86_64 scalar fallback (AVX2 not detected)"
        }
    }
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    {
        "portable scalar"
    }
}

#[cfg(test)]
mod simd_summary_tests {
    #[test]
    fn simd_summary_names_a_path() {
        assert!(!super::simd_capability_summary().is_empty());
    }
}
