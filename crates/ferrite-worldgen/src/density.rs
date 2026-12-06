//! Vanilla-compatible `DensityFunction` AST and evaluator (Minecraft 26.3).

use std::collections::HashMap;
use std::sync::Arc;

use crate::noise::{BlendedNoise, NormalNoise, SimplexNoise};

/// Block position passed to `DensityFunction::compute`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FunctionContext {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl FunctionContext {
    #[inline]
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }
}

/// Named noise instances keyed by resource location (e.g. `"minecraft:temperature"`).
pub type NoiseMap = HashMap<String, Arc<NormalNoise>>;

/// Coordinate axis for `gradient` and `slice`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
    Z,
}

/// A cubic spline node used by `DensityFunction::Spline`.
#[derive(Debug, Clone)]
pub struct SplinePoint {
    pub location: f64,
    pub value: SplineValue,
    pub derivative: f64,
}

#[derive(Debug, Clone)]
pub enum SplineValue {
    Constant(f64),
    Spline(Box<CubicSpline>),
}

#[derive(Debug, Clone)]
pub struct CubicSpline {
    pub coordinate: Box<DensityFunction>,
    pub points: Vec<SplinePoint>,
}

impl CubicSpline {
    pub fn evaluate(&self, ctx: FunctionContext, noises: &NoiseMap) -> f64 {
        let coord = self.coordinate.compute(ctx, noises);
        self.sample_f32(coord, &mut |value| value.eval(ctx, noises))
    }

    /// `CubicSpline.Multipoint.sample`: vanilla evaluates splines in `float`.
    #[allow(clippy::neg_cmp_op_on_partial_ord)] // NaN must compare like Java's `!(a < b)`.
    fn sample_f32(&self, coord: f64, value_of: &mut dyn FnMut(&SplineValue) -> f64) -> f64 {
        let n = self.points.len();
        if n == 0 {
            return 0.0;
        }
        let input = coord as f32;
        let loc = |i: usize| self.points[i].location as f32;
        let der = |i: usize| self.points[i].derivative as f32;
        // `findIntervalStart`: the last point whose location is not above the input.
        let start = if n <= 8 {
            let mut count = 0usize;
            while count < n && !(input < loc(count)) {
                count += 1;
            }
            count as isize - 1
        } else {
            self.points
                .partition_point(|p| !(input < p.location as f32)) as isize
                - 1
        };
        let last = n - 1;
        let extend = |value: f32, index: usize| {
            let derivative = der(index);
            if derivative == 0.0 {
                value
            } else {
                value + derivative * (input - loc(index))
            }
        };
        if start < 0 {
            let v = value_of(&self.points[0].value) as f32;
            return f64::from(extend(v, 0));
        }
        let start = start as usize;
        if start == last {
            let v = value_of(&self.points[last].value) as f32;
            return f64::from(extend(v, last));
        }
        let x1 = loc(start);
        let x2 = loc(start + 1);
        let t = (input - x1) / (x2 - x1);
        let d1 = der(start);
        let d2 = der(start + 1);
        let y1 = value_of(&self.points[start].value) as f32;
        let y2 = value_of(&self.points[start + 1].value) as f32;
        let a = d1 * (x2 - x1) - (y2 - y1);
        let b = -d2 * (x2 - x1) + (y2 - y1);
        let lerp = |t: f32, a: f32, b: f32| a + t * (b - a);
        f64::from(lerp(t, y1, y2) + t * (1.0 - t) * lerp(t, a, b))
    }
}

impl SplineValue {
    fn eval(&self, ctx: FunctionContext, noises: &NoiseMap) -> f64 {
        match self {
            SplineValue::Constant(v) => *v,
            SplineValue::Spline(s) => s.evaluate(ctx, noises),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MappedOp {
    Abs,
    Square,
    Cube,
    HalfNegative,
    QuarterNegative,
    Squeeze,
    Negate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Min,
    Max,
}

/// Per-chunk local evaluation cache for [`DensityFunction::Cached`] nodes.
///
/// 2D nodes use an 8x8 direct-indexed column table (`64` slots per node) so all `5x5` cell corners
/// and `4x4` biome columns in a chunk stay cached without collisions across the entire chunk
/// generation pass. 3D nodes use a single direct-indexed slot per node, and `generation` makes
/// [`EvalCache::reset`] O(1) without clearing memory between chunks.
const EVAL_CACHE_2D_COLS: usize = 64;

/// Allocated per `generate_chunk` call so [`NoiseChunkGenerator`] remains completely
/// lock-free and `Send + Sync` across parallel region threads.
#[derive(Debug, Clone)]
pub struct EvalCache {
    generation: u32,
    count: usize,
    slots_2d: Vec<(u32, i32, i32, f64)>,
    slots_3d: Vec<(u32, i32, i32, i32, f64)>,
}

impl EvalCache {
    pub fn new(count: usize) -> Self {
        Self {
            generation: 1,
            count,
            slots_2d: vec![(0, i32::MIN, i32::MIN, 0.0); count * EVAL_CACHE_2D_COLS],
            slots_3d: vec![(0, i32::MIN, i32::MIN, i32::MIN, 0.0); count],
        }
    }

    /// Reuses the underlying backing vectors for a new chunk evaluation in O(1).
    pub fn reset(&mut self, count: usize) {
        if self.count != count {
            self.count = count;
            self.slots_2d
                .resize(count * EVAL_CACHE_2D_COLS, (0, i32::MIN, i32::MIN, 0.0));
            self.slots_3d
                .resize(count, (0, i32::MIN, i32::MIN, i32::MIN, 0.0));
        }
        self.generation = self.generation.wrapping_add(1);
        if self.generation == 0 {
            self.generation = 1;
            self.slots_2d.fill((0, i32::MIN, i32::MIN, 0.0));
            self.slots_3d.fill((0, i32::MIN, i32::MIN, i32::MIN, 0.0));
        }
    }
}

/// Core `DensityFunction` AST covering all 33 vanilla 26.3 density function types.
#[derive(Debug, Clone)]
pub enum DensityFunction {
    Constant(f64),
    Noise {
        noise_id: String,
        noise: Option<Arc<NormalNoise>>,
        xz_scale: f64,
        y_scale: f64,
        shift_x: Option<Box<DensityFunction>>,
        shift_z: Option<Box<DensityFunction>>,
    },
    ShiftedNoise {
        noise_id: String,
        noise: Option<Arc<NormalNoise>>,
        xz_scale: f64,
        y_scale: f64,
        shift_x: Box<DensityFunction>,
        shift_y: Box<DensityFunction>,
        shift_z: Box<DensityFunction>,
    },
    ShiftA {
        noise_id: String,
        noise: Option<Arc<NormalNoise>>,
    },
    ShiftB {
        noise_id: String,
        noise: Option<Arc<NormalNoise>>,
    },
    OldBlendedNoise {
        blended: Option<Arc<BlendedNoise>>,
    },
    Mapped {
        op: MappedOp,
        input: Box<DensityFunction>,
    },
    Binary {
        op: BinaryOp,
        arg1: Box<DensityFunction>,
        arg2: Box<DensityFunction>,
    },
    Lerp {
        alpha: Box<DensityFunction>,
        first: Box<DensityFunction>,
        second: Box<DensityFunction>,
    },
    Clamp {
        input: Box<DensityFunction>,
        min: f64,
        max: f64,
    },
    Gradient {
        axis: Axis,
        from_coordinate: i32,
        to_coordinate: i32,
        from_value: f64,
        to_value: f64,
    },
    Slice {
        axis: Axis,
        coordinate: i32,
        input: Box<DensityFunction>,
    },
    RangeChoice {
        input: Box<DensityFunction>,
        min_inclusive: f64,
        max_exclusive: f64,
        when_in_range: Box<DensityFunction>,
        when_out_of_range: Box<DensityFunction>,
    },
    IntervalSelect {
        input: Box<DensityFunction>,
        thresholds: Vec<f64>,
        functions: Vec<DensityFunction>,
    },
    DistanceToPoint {
        point: [f64; 3],
    },
    FindTopSurface {
        density: Box<DensityFunction>,
        upper_bound: Box<DensityFunction>,
        lower_bound: i32,
        cell_height: i32,
    },
    Spline(Box<CubicSpline>),
    EndOuterIslands(Arc<SimplexNoise>),
    Cached {
        id: usize,
        is_2d: bool,
        input: Box<DensityFunction>,
    },
    Wrapper(Box<DensityFunction>),
    /// `minecraft:interpolated`: its input is sampled at cell corners and interpolated; any
    /// enclosing operations run per block on the interpolated value.
    Interpolated(Box<DensityFunction>),
}

impl CubicSpline {
    pub fn bind_noises(&mut self, noises: &NoiseMap) {
        self.coordinate.bind_noises(noises);
        for p in &mut self.points {
            if let SplineValue::Spline(s) = &mut p.value {
                s.bind_noises(noises);
            }
        }
    }

    fn depends_on_y(&self) -> bool {
        self.coordinate.depends_on_y()
            || self.points.iter().any(|p| match &p.value {
                SplineValue::Constant(_) => false,
                SplineValue::Spline(s) => s.depends_on_y(),
            })
    }

    pub fn evaluate_cached(
        &self,
        ctx: FunctionContext,
        noises: &NoiseMap,
        cache: &mut EvalCache,
    ) -> f64 {
        let coord = self.coordinate.compute_cached(ctx, noises, cache);
        self.sample_f32(coord, &mut |value| value.eval_cached(ctx, noises, cache))
    }
}

impl SplineValue {
    fn eval_cached(&self, ctx: FunctionContext, noises: &NoiseMap, cache: &mut EvalCache) -> f64 {
        match self {
            SplineValue::Constant(v) => *v,
            SplineValue::Spline(s) => s.evaluate_cached(ctx, noises, cache),
        }
    }
}

impl DensityFunction {
    /// Pre-binds `Arc<NormalNoise>` pointers on all noise nodes so evaluation avoids string
    /// `HashMap` lookups in the inner worldgen loop.
    pub fn bind_noises(&mut self, noises: &NoiseMap) {
        match self {
            DensityFunction::Constant(_)
            | DensityFunction::OldBlendedNoise { .. }
            | DensityFunction::Gradient { .. }
            | DensityFunction::DistanceToPoint { .. }
            | DensityFunction::EndOuterIslands(_) => {}
            DensityFunction::Noise {
                noise_id,
                noise,
                shift_x,
                shift_z,
                ..
            } => {
                if noise.is_none() {
                    *noise = noises.get(noise_id).cloned();
                }
                if let Some(sx) = shift_x {
                    sx.bind_noises(noises);
                }
                if let Some(sz) = shift_z {
                    sz.bind_noises(noises);
                }
            }
            DensityFunction::ShiftedNoise {
                noise_id,
                noise,
                shift_x,
                shift_y,
                shift_z,
                ..
            } => {
                if noise.is_none() {
                    *noise = noises.get(noise_id).cloned();
                }
                shift_x.bind_noises(noises);
                shift_y.bind_noises(noises);
                shift_z.bind_noises(noises);
            }
            DensityFunction::ShiftA { noise_id, noise }
            | DensityFunction::ShiftB { noise_id, noise } => {
                if noise.is_none() {
                    *noise = noises.get(noise_id).cloned();
                }
            }
            DensityFunction::Mapped { input, .. }
            | DensityFunction::Clamp { input, .. }
            | DensityFunction::Slice { input, .. }
            | DensityFunction::Cached { input, .. }
            | DensityFunction::Wrapper(input)
            | DensityFunction::Interpolated(input) => input.bind_noises(noises),
            DensityFunction::Binary { arg1, arg2, .. } => {
                arg1.bind_noises(noises);
                arg2.bind_noises(noises);
            }
            DensityFunction::Lerp {
                alpha,
                first,
                second,
            } => {
                alpha.bind_noises(noises);
                first.bind_noises(noises);
                second.bind_noises(noises);
            }
            DensityFunction::RangeChoice {
                input,
                when_in_range,
                when_out_of_range,
                ..
            } => {
                input.bind_noises(noises);
                when_in_range.bind_noises(noises);
                when_out_of_range.bind_noises(noises);
            }
            DensityFunction::IntervalSelect {
                input, functions, ..
            } => {
                input.bind_noises(noises);
                for f in functions {
                    f.bind_noises(noises);
                }
            }
            DensityFunction::FindTopSurface {
                density,
                upper_bound,
                ..
            } => {
                density.bind_noises(noises);
                upper_bound.bind_noises(noises);
            }
            DensityFunction::Spline(s) => s.bind_noises(noises),
        }
    }

    /// Returns `true` if the value of this density function can vary with `ctx.y`.
    pub fn depends_on_y(&self) -> bool {
        match self {
            DensityFunction::Constant(_)
            | DensityFunction::ShiftA { .. }
            | DensityFunction::ShiftB { .. }
            | DensityFunction::EndOuterIslands(_) => false,
            DensityFunction::Noise { y_scale, .. } => *y_scale != 0.0,
            DensityFunction::ShiftedNoise {
                y_scale, shift_y, ..
            } => *y_scale != 0.0 || shift_y.depends_on_y(),
            DensityFunction::OldBlendedNoise { .. } | DensityFunction::DistanceToPoint { .. } => {
                true
            }
            DensityFunction::Mapped { input, .. }
            | DensityFunction::Clamp { input, .. }
            | DensityFunction::Cached { input, .. }
            | DensityFunction::Wrapper(input)
            | DensityFunction::Interpolated(input) => input.depends_on_y(),
            DensityFunction::Binary { arg1, arg2, .. } => {
                arg1.depends_on_y() || arg2.depends_on_y()
            }
            DensityFunction::Lerp {
                alpha,
                first,
                second,
            } => alpha.depends_on_y() || first.depends_on_y() || second.depends_on_y(),
            DensityFunction::Gradient { axis, .. } => *axis == Axis::Y,
            DensityFunction::Slice { axis, input, .. } => *axis != Axis::Y && input.depends_on_y(),
            DensityFunction::RangeChoice {
                input,
                when_in_range,
                when_out_of_range,
                ..
            } => {
                input.depends_on_y()
                    || when_in_range.depends_on_y()
                    || when_out_of_range.depends_on_y()
            }
            DensityFunction::IntervalSelect {
                input, functions, ..
            } => input.depends_on_y() || functions.iter().any(|f| f.depends_on_y()),
            DensityFunction::FindTopSurface { .. } => false,
            DensityFunction::Spline(s) => s.depends_on_y(),
        }
    }

    /// Returns `true` if this subtree contains any [`DensityFunction::Cached`] node.
    pub fn has_cached_nodes(&self) -> bool {
        match self {
            DensityFunction::Cached { .. } => true,
            DensityFunction::Constant(_)
            | DensityFunction::ShiftA { .. }
            | DensityFunction::ShiftB { .. }
            | DensityFunction::OldBlendedNoise { .. }
            | DensityFunction::Gradient { .. }
            | DensityFunction::DistanceToPoint { .. }
            | DensityFunction::EndOuterIslands(_) => false,
            DensityFunction::Noise {
                shift_x, shift_z, ..
            } => {
                shift_x.as_ref().is_some_and(|f| f.has_cached_nodes())
                    || shift_z.as_ref().is_some_and(|f| f.has_cached_nodes())
            }
            DensityFunction::ShiftedNoise {
                shift_x,
                shift_y,
                shift_z,
                ..
            } => {
                shift_x.has_cached_nodes()
                    || shift_y.has_cached_nodes()
                    || shift_z.has_cached_nodes()
            }
            DensityFunction::Mapped { input, .. }
            | DensityFunction::Clamp { input, .. }
            | DensityFunction::Slice { input, .. }
            | DensityFunction::Wrapper(input)
            | DensityFunction::Interpolated(input) => input.has_cached_nodes(),
            DensityFunction::Binary { arg1, arg2, .. } => {
                arg1.has_cached_nodes() || arg2.has_cached_nodes()
            }
            DensityFunction::Lerp {
                alpha,
                first,
                second,
            } => alpha.has_cached_nodes() || first.has_cached_nodes() || second.has_cached_nodes(),
            DensityFunction::RangeChoice {
                input,
                when_in_range,
                when_out_of_range,
                ..
            } => {
                input.has_cached_nodes()
                    || when_in_range.has_cached_nodes()
                    || when_out_of_range.has_cached_nodes()
            }
            DensityFunction::IntervalSelect {
                input, functions, ..
            } => input.has_cached_nodes() || functions.iter().any(|f| f.has_cached_nodes()),
            DensityFunction::FindTopSurface {
                density,
                upper_bound,
                ..
            } => density.has_cached_nodes() || upper_bound.has_cached_nodes(),
            DensityFunction::Spline(_) => true,
        }
    }

    /// If this density function is `Min(a, b)` (optionally wrapped in `Add(..., Constant(0.0))`
    /// or `Wrapper`), returns `Some((a, b))` so cell-corner evaluation can evaluate `a` first and
    /// skip `b` at corners that are non-positive across their 3x3x3 cell neighborhood.
    pub fn as_top_level_min(&self) -> Option<(&DensityFunction, &DensityFunction)> {
        match self {
            DensityFunction::Binary {
                op: BinaryOp::Min,
                arg1,
                arg2,
            } => Some((arg1, arg2)),
            DensityFunction::Binary {
                op: BinaryOp::Add,
                arg1,
                arg2,
            } => match (arg1.as_ref(), arg2.as_ref()) {
                (_, DensityFunction::Constant(c)) if *c == 0.0 => arg1.as_top_level_min(),
                (DensityFunction::Constant(c), _) if *c == 0.0 => arg2.as_top_level_min(),
                _ => None,
            },
            DensityFunction::Wrapper(inner) => inner.as_top_level_min(),
            _ => None,
        }
    }

    /// When `self` is a cheap expression (constants, unary maps, `add`/`mul`/`min`/`max`) around
    /// exactly one `interpolated` node, returns that node's input. Vanilla interpolates that input
    /// between cell corners and evaluates the surrounding expression per block in `f32`.
    pub fn sole_interpolated(&self) -> Option<&DensityFunction> {
        match self {
            DensityFunction::Interpolated(inner) => Some(inner),
            DensityFunction::Wrapper(inner) => inner.sole_interpolated(),
            DensityFunction::Mapped { input, .. } => input.sole_interpolated(),
            DensityFunction::Binary { op, arg1, arg2 } => {
                if !matches!(
                    op,
                    BinaryOp::Add | BinaryOp::Mul | BinaryOp::Min | BinaryOp::Max
                ) {
                    return None;
                }
                match (arg1.as_ref(), arg2.as_ref()) {
                    (a, DensityFunction::Constant(_)) => a.sole_interpolated(),
                    (DensityFunction::Constant(_), b) => b.sole_interpolated(),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Collects the inputs of every `interpolated` node in pre-order when the rest of `self` is a
    /// pure expression (constants, unary maps, binary ops, `range_choice`); `None` otherwise.
    pub fn pure_outer_interpolated<'a>(&'a self, out: &mut Vec<&'a DensityFunction>) -> bool {
        match self {
            DensityFunction::Interpolated(inner) => {
                out.push(inner);
                true
            }
            DensityFunction::Constant(_) => true,
            DensityFunction::Wrapper(inner) => inner.pure_outer_interpolated(out),
            DensityFunction::Mapped { input, .. } => input.pure_outer_interpolated(out),
            DensityFunction::Binary { arg1, arg2, .. } => {
                arg1.pure_outer_interpolated(out) && arg2.pure_outer_interpolated(out)
            }
            DensityFunction::RangeChoice {
                input,
                when_in_range,
                when_out_of_range,
                ..
            } => {
                input.pure_outer_interpolated(out)
                    && when_in_range.pure_outer_interpolated(out)
                    && when_out_of_range.pure_outer_interpolated(out)
            }
            _ => false,
        }
    }

    /// The number of `interpolated` nodes under `self` (allocation-free recursive count).
    fn interpolated_count(&self) -> usize {
        match self {
            DensityFunction::Interpolated(_) => 1,
            DensityFunction::Wrapper(inner)
            | DensityFunction::Mapped { input: inner, .. }
            | DensityFunction::Clamp { input: inner, .. }
            | DensityFunction::Cached { input: inner, .. } => inner.interpolated_count(),
            DensityFunction::Binary { arg1, arg2, .. } => {
                arg1.interpolated_count() + arg2.interpolated_count()
            }
            _ => 0,
        }
    }

    /// Evaluates a pure expression in vanilla's `f32` arithmetic with the pre-order `k`-th
    /// `interpolated` node replaced by `vals[k]`; `base` is the index of this subtree's first node.
    pub fn eval_outer_multi_f32(&self, vals: &[f32], base: usize) -> f32 {
        match self {
            DensityFunction::Interpolated(_) => vals[base],
            DensityFunction::Constant(c) => *c as f32,
            DensityFunction::Wrapper(inner) => inner.eval_outer_multi_f32(vals, base),
            DensityFunction::Mapped { op, input } => {
                let x = input.eval_outer_multi_f32(vals, base);
                match op {
                    MappedOp::Abs => x.abs(),
                    MappedOp::Square => x * x,
                    MappedOp::Cube => x * x * x,
                    MappedOp::HalfNegative => {
                        if x > 0.0 {
                            x
                        } else {
                            x * 0.5
                        }
                    }
                    MappedOp::QuarterNegative => {
                        if x > 0.0 {
                            x
                        } else {
                            x * 0.25
                        }
                    }
                    MappedOp::Squeeze => {
                        let c = x.clamp(-1.0, 1.0);
                        c / 2.0 - c * c * c / 24.0
                    }
                    MappedOp::Negate => -x,
                }
            }
            DensityFunction::Binary { op, arg1, arg2 } => {
                let a = arg1.eval_outer_multi_f32(vals, base);
                let b = arg2.eval_outer_multi_f32(vals, base + arg1.interpolated_count());
                match op {
                    BinaryOp::Add => a + b,
                    BinaryOp::Mul => a * b,
                    BinaryOp::Min => a.min(b),
                    BinaryOp::Max => a.max(b),
                    BinaryOp::Sub => a - b,
                    BinaryOp::Div => a / b,
                }
            }
            DensityFunction::RangeChoice {
                input,
                min_inclusive,
                max_exclusive,
                when_in_range,
                when_out_of_range,
            } => {
                let v = f64::from(input.eval_outer_multi_f32(vals, base));
                let inner = base + input.interpolated_count();
                if v >= *min_inclusive && v < *max_exclusive {
                    when_in_range.eval_outer_multi_f32(vals, inner)
                } else {
                    when_out_of_range
                        .eval_outer_multi_f32(vals, inner + when_in_range.interpolated_count())
                }
            }
            _ => 0.0,
        }
    }

    /// Evaluates a batch of `(xs[i], y, zs[i])` coordinates sharing `y`, writing results to `out`.
    /// Uses stack-only scratch (`<= 32` columns) and batches `Noise`/`ShiftedNoise` calls onto
    /// [`NormalNoise::get_batch_xz`] for AVX2 speed while staying bit-identical to [`Self::compute_cached`].
    pub fn compute_batch_xz(
        &self,
        xs: &[i32],
        y: i32,
        zs: &[i32],
        noises: &NoiseMap,
        cache: &mut EvalCache,
        out: &mut [f64],
    ) {
        let len = xs.len();
        debug_assert_eq!(len, zs.len());
        debug_assert_eq!(len, out.len());
        if len == 0 {
            return;
        }
        if len > 32 {
            for ((x_ch, z_ch), o_ch) in xs.chunks(32).zip(zs.chunks(32)).zip(out.chunks_mut(32)) {
                self.compute_batch_xz(x_ch, y, z_ch, noises, cache, o_ch);
            }
            return;
        }
        match self {
            DensityFunction::Constant(v) => {
                out.fill(*v);
            }
            DensityFunction::Gradient {
                axis,
                from_coordinate,
                to_coordinate,
                from_value,
                to_value,
            } => {
                for i in 0..len {
                    let coord = match axis {
                        Axis::X => xs[i],
                        Axis::Y => y,
                        Axis::Z => zs[i],
                    };
                    out[i] = if coord <= *from_coordinate {
                        *from_value
                    } else if coord >= *to_coordinate {
                        *to_value
                    } else {
                        let t = (coord - *from_coordinate) as f64
                            / (*to_coordinate - *from_coordinate) as f64;
                        from_value + t * (to_value - from_value)
                    };
                }
            }
            DensityFunction::Cached { id, is_2d, input } if *is_2d => {
                let cur_gen = cache.generation;
                let mut all_hit = true;
                for i in 0..len {
                    let col = (((xs[i] >> 2) as usize & 7) << 3) | ((zs[i] >> 2) as usize & 7);
                    let slot_idx = *id * EVAL_CACHE_2D_COLS + col;
                    if let Some(&(s_gen, cx, cz, val)) = cache.slots_2d.get(slot_idx)
                        && s_gen == cur_gen
                        && cx == xs[i]
                        && cz == zs[i]
                    {
                        out[i] = val;
                    } else {
                        all_hit = false;
                        break;
                    }
                }
                if all_hit {
                    return;
                }
                input.compute_batch_xz(xs, y, zs, noises, cache, out);
                for i in 0..len {
                    let col = (((xs[i] >> 2) as usize & 7) << 3) | ((zs[i] >> 2) as usize & 7);
                    let slot_idx = *id * EVAL_CACHE_2D_COLS + col;
                    if let Some(slot) = cache.slots_2d.get_mut(slot_idx) {
                        *slot = (cur_gen, xs[i], zs[i], out[i]);
                    }
                }
            }
            DensityFunction::Wrapper(inner) | DensityFunction::Interpolated(inner) => {
                inner.compute_batch_xz(xs, y, zs, noises, cache, out);
            }
            DensityFunction::Mapped { op, input } => {
                input.compute_batch_xz(xs, y, zs, noises, cache, out);
                for v in out.iter_mut() {
                    let x = *v;
                    *v = match op {
                        MappedOp::Abs => x.abs(),
                        MappedOp::Square => x * x,
                        MappedOp::Cube => x * x * x,
                        MappedOp::HalfNegative => {
                            if x > 0.0 {
                                x
                            } else {
                                x * 0.5
                            }
                        }
                        MappedOp::QuarterNegative => {
                            if x > 0.0 {
                                x
                            } else {
                                x * 0.25
                            }
                        }
                        MappedOp::Squeeze => {
                            let c = x.clamp(-1.0, 1.0);
                            c / 2.0 - c * c * c / 24.0
                        }
                        MappedOp::Negate => -x,
                    };
                }
            }
            DensityFunction::Binary { op, arg1, arg2 } => {
                arg1.compute_batch_xz(xs, y, zs, noises, cache, out);
                let mut rhs = [0.0f64; 32];
                arg2.compute_batch_xz(xs, y, zs, noises, cache, &mut rhs[..len]);
                for i in 0..len {
                    let a = out[i];
                    let b = rhs[i];
                    out[i] = match op {
                        BinaryOp::Add => a + b,
                        BinaryOp::Sub => a - b,
                        BinaryOp::Mul => a * b,
                        BinaryOp::Div => {
                            if b == 0.0 {
                                0.0
                            } else {
                                a / b
                            }
                        }
                        BinaryOp::Min => a.min(b),
                        BinaryOp::Max => a.max(b),
                    };
                }
            }
            DensityFunction::Lerp {
                alpha,
                first,
                second,
            } => {
                let mut t = [0.0f64; 32];
                let mut b = [0.0f64; 32];
                alpha.compute_batch_xz(xs, y, zs, noises, cache, &mut t[..len]);
                first.compute_batch_xz(xs, y, zs, noises, cache, out);
                second.compute_batch_xz(xs, y, zs, noises, cache, &mut b[..len]);
                for i in 0..len {
                    out[i] += t[i] * (b[i] - out[i]);
                }
            }
            DensityFunction::Clamp { input, min, max } => {
                input.compute_batch_xz(xs, y, zs, noises, cache, out);
                for v in out.iter_mut() {
                    *v = v.clamp(*min, *max);
                }
            }
            DensityFunction::Noise {
                noise_id,
                noise,
                xz_scale,
                y_scale,
                shift_x,
                shift_z,
            } => {
                let Some(n) = noise
                    .as_deref()
                    .or_else(|| noises.get(noise_id).map(|n| &**n))
                else {
                    out.fill(0.0);
                    return;
                };
                let mut nx = [0.0f64; 32];
                let mut nz = [0.0f64; 32];
                if let Some(sx) = shift_x {
                    sx.compute_batch_xz(xs, y, zs, noises, cache, &mut nx[..len]);
                }
                if let Some(sz) = shift_z {
                    sz.compute_batch_xz(xs, y, zs, noises, cache, &mut nz[..len]);
                }
                for i in 0..len {
                    nx[i] += xs[i] as f64 * xz_scale;
                    nz[i] += zs[i] as f64 * xz_scale;
                }
                n.get_batch_xz(&nx[..len], y as f64 * y_scale, &nz[..len], out);
            }
            DensityFunction::ShiftedNoise {
                noise_id,
                noise,
                xz_scale,
                y_scale,
                shift_x,
                shift_y,
                shift_z,
            } => {
                let Some(n) = noise
                    .as_deref()
                    .or_else(|| noises.get(noise_id).map(|n| &**n))
                else {
                    out.fill(0.0);
                    return;
                };
                let mut nx = [0.0f64; 32];
                let mut nz = [0.0f64; 32];
                shift_x.compute_batch_xz(xs, y, zs, noises, cache, &mut nx[..len]);
                shift_z.compute_batch_xz(xs, y, zs, noises, cache, &mut nz[..len]);
                for i in 0..len {
                    nx[i] += xs[i] as f64 * xz_scale;
                    nz[i] += zs[i] as f64 * xz_scale;
                }
                if let DensityFunction::Constant(sy) = shift_y.as_ref() {
                    n.get_batch_xz(&nx[..len], y as f64 * y_scale + sy, &nz[..len], out);
                } else {
                    let mut ny = [0.0f64; 32];
                    shift_y.compute_batch_xz(xs, y, zs, noises, cache, &mut ny[..len]);
                    let first_y = y as f64 * y_scale + ny[0];
                    if ny[..len].iter().all(|v| *v == ny[0]) {
                        n.get_batch_xz(&nx[..len], first_y, &nz[..len], out);
                    } else {
                        for i in 0..len {
                            out[i] = n.get_value(nx[i], y as f64 * y_scale + ny[i], nz[i]);
                        }
                    }
                }
            }
            DensityFunction::Slice {
                axis,
                coordinate,
                input,
            } => match axis {
                Axis::X => {
                    let fx = [*coordinate; 32];
                    input.compute_batch_xz(&fx[..len], y, zs, noises, cache, out);
                }
                Axis::Y => {
                    input.compute_batch_xz(xs, *coordinate, zs, noises, cache, out);
                }
                Axis::Z => {
                    let fz = [*coordinate; 32];
                    input.compute_batch_xz(xs, y, &fz[..len], noises, cache, out);
                }
            },
            DensityFunction::ShiftA { noise_id, noise } => {
                let Some(n) = noise
                    .as_deref()
                    .or_else(|| noises.get(noise_id).map(|n| &**n))
                else {
                    out.fill(0.0);
                    return;
                };
                let mut nx = [0.0f64; 32];
                let mut nz = [0.0f64; 32];
                for i in 0..len {
                    nx[i] = xs[i] as f64 * 0.25;
                    nz[i] = zs[i] as f64 * 0.25;
                }
                n.get_batch_xz(&nx[..len], 0.0, &nz[..len], out);
                for v in out.iter_mut() {
                    *v *= 4.0;
                }
            }
            DensityFunction::ShiftB { noise_id, noise } => {
                let Some(n) = noise
                    .as_deref()
                    .or_else(|| noises.get(noise_id).map(|n| &**n))
                else {
                    out.fill(0.0);
                    return;
                };
                for i in 0..len {
                    out[i] = n.get_value(zs[i] as f64 * 0.25, xs[i] as f64 * 0.25, 0.0) * 4.0;
                }
            }
            DensityFunction::Spline(spline) => {
                let mut coords = [0.0f64; 32];
                spline
                    .coordinate
                    .compute_batch_xz(xs, y, zs, noises, cache, &mut coords[..len]);
                for i in 0..len {
                    let ctx = FunctionContext::new(xs[i], y, zs[i]);
                    out[i] = spline.sample_f32(coords[i], &mut |value| {
                        value.eval_cached(ctx, noises, cache)
                    });
                }
            }
            _ => {
                for i in 0..len {
                    out[i] =
                        self.compute_cached(FunctionContext::new(xs[i], y, zs[i]), noises, cache);
                }
            }
        }
    }

    /// Pre-warms every 2D [`DensityFunction::Cached`] node in this tree in post-order across
    /// `(xs[i], zs[i])` using [`Self::compute_batch_xz`]. Must be called with `xs.len() <= 32`
    /// and unique `(x >> 2) & 7, (z >> 2) & 7` columns (e.g. a chunk's `5x5` cell corners).
    pub fn prewarm_2d_caches(
        &self,
        xs: &[i32],
        zs: &[i32],
        noises: &NoiseMap,
        cache: &mut EvalCache,
    ) {
        let len = xs.len();
        if len == 0 || len > 32 {
            return;
        }
        match self {
            DensityFunction::Cached { id, is_2d, input } => {
                if *is_2d {
                    let col0 = (((xs[0] >> 2) as usize & 7) << 3) | ((zs[0] >> 2) as usize & 7);
                    let slot0 = *id * EVAL_CACHE_2D_COLS + col0;
                    if let Some(&(s_gen, cx, cz, _)) = cache.slots_2d.get(slot0)
                        && s_gen == cache.generation
                        && cx == xs[0]
                        && cz == zs[0]
                    {
                        return;
                    }
                    input.prewarm_2d_caches(xs, zs, noises, cache);
                    let mut out = [0.0f64; 32];
                    self.compute_batch_xz(xs, 0, zs, noises, cache, &mut out[..len]);
                } else {
                    input.prewarm_2d_caches(xs, zs, noises, cache);
                }
            }
            DensityFunction::Wrapper(inner)
            | DensityFunction::Interpolated(inner)
            | DensityFunction::Mapped { input: inner, .. }
            | DensityFunction::Clamp { input: inner, .. }
            | DensityFunction::Slice { input: inner, .. } => {
                inner.prewarm_2d_caches(xs, zs, noises, cache);
            }
            DensityFunction::Binary { arg1, arg2, .. } => {
                arg1.prewarm_2d_caches(xs, zs, noises, cache);
                arg2.prewarm_2d_caches(xs, zs, noises, cache);
            }
            DensityFunction::Lerp {
                alpha,
                first,
                second,
            } => {
                alpha.prewarm_2d_caches(xs, zs, noises, cache);
                first.prewarm_2d_caches(xs, zs, noises, cache);
                second.prewarm_2d_caches(xs, zs, noises, cache);
            }
            DensityFunction::Noise {
                shift_x, shift_z, ..
            } => {
                if let Some(sx) = shift_x {
                    sx.prewarm_2d_caches(xs, zs, noises, cache);
                }
                if let Some(sz) = shift_z {
                    sz.prewarm_2d_caches(xs, zs, noises, cache);
                }
            }
            DensityFunction::ShiftedNoise {
                shift_x,
                shift_y,
                shift_z,
                ..
            } => {
                shift_x.prewarm_2d_caches(xs, zs, noises, cache);
                shift_y.prewarm_2d_caches(xs, zs, noises, cache);
                shift_z.prewarm_2d_caches(xs, zs, noises, cache);
            }
            DensityFunction::RangeChoice {
                input,
                when_in_range,
                when_out_of_range,
                ..
            } => {
                input.prewarm_2d_caches(xs, zs, noises, cache);
                when_in_range.prewarm_2d_caches(xs, zs, noises, cache);
                when_out_of_range.prewarm_2d_caches(xs, zs, noises, cache);
            }
            DensityFunction::IntervalSelect {
                input, functions, ..
            } => {
                input.prewarm_2d_caches(xs, zs, noises, cache);
                for f in functions {
                    f.prewarm_2d_caches(xs, zs, noises, cache);
                }
            }
            DensityFunction::Spline(spline) => {
                fn warm_spline(
                    spline: &CubicSpline,
                    xs: &[i32],
                    zs: &[i32],
                    noises: &NoiseMap,
                    cache: &mut EvalCache,
                ) {
                    spline.coordinate.prewarm_2d_caches(xs, zs, noises, cache);
                    for p in &spline.points {
                        if let SplineValue::Spline(child) = &p.value {
                            warm_spline(child, xs, zs, noises, cache);
                        }
                    }
                }
                warm_spline(spline, xs, zs, noises, cache);
            }
            DensityFunction::FindTopSurface {
                density,
                upper_bound,
                ..
            } => {
                density.prewarm_2d_caches(xs, zs, noises, cache);
                upper_bound.prewarm_2d_caches(xs, zs, noises, cache);
            }
            DensityFunction::Constant(_)
            | DensityFunction::ShiftA { .. }
            | DensityFunction::ShiftB { .. }
            | DensityFunction::OldBlendedNoise { .. }
            | DensityFunction::Gradient { .. }
            | DensityFunction::DistanceToPoint { .. }
            | DensityFunction::EndOuterIslands(_) => {}
        }
    }

    /// Evaluates the expression validated by [`Self::sole_interpolated`] with the interpolated
    /// node replaced by `v`, using vanilla's `f32` arithmetic.
    pub fn eval_outer_f32(&self, v: f32) -> f32 {
        match self {
            DensityFunction::Interpolated(_) => v,
            DensityFunction::Constant(c) => *c as f32,
            DensityFunction::Wrapper(inner) => inner.eval_outer_f32(v),
            DensityFunction::Mapped { op, input } => {
                let x = input.eval_outer_f32(v);
                match op {
                    MappedOp::Abs => x.abs(),
                    MappedOp::Square => x * x,
                    MappedOp::Cube => x * x * x,
                    MappedOp::HalfNegative => {
                        if x > 0.0 {
                            x
                        } else {
                            x * 0.5
                        }
                    }
                    MappedOp::QuarterNegative => {
                        if x > 0.0 {
                            x
                        } else {
                            x * 0.25
                        }
                    }
                    MappedOp::Squeeze => {
                        let c = x.clamp(-1.0, 1.0);
                        c / 2.0 - c * c * c / 24.0
                    }
                    MappedOp::Negate => -x,
                }
            }
            DensityFunction::Binary { op, arg1, arg2 } => {
                let a = arg1.eval_outer_f32(v);
                let b = arg2.eval_outer_f32(v);
                match op {
                    BinaryOp::Add => a + b,
                    BinaryOp::Mul => a * b,
                    BinaryOp::Min => a.min(b),
                    BinaryOp::Max => a.max(b),
                    BinaryOp::Sub => a - b,
                    BinaryOp::Div => a / b,
                }
            }
            _ => v,
        }
    }

    /// Evaluates `self` when the caller only needs the result clamped to `[lo, hi]`, allowing
    /// `Min`, `Max`, `Lerp`, `Squeeze`, and `Clamp` subtrees to short-circuit branches that
    /// cannot affect `result.clamp(lo, hi)`.
    pub fn compute_cached_clamped(
        &self,
        ctx: FunctionContext,
        noises: &NoiseMap,
        cache: &mut EvalCache,
        lo: f64,
        hi: f64,
    ) -> f64 {
        match self {
            DensityFunction::Wrapper(inner) | DensityFunction::Interpolated(inner) => {
                inner.compute_cached_clamped(ctx, noises, cache, lo, hi)
            }
            DensityFunction::Clamp { input, min, max } => input
                .compute_cached_clamped(ctx, noises, cache, lo.max(*min), hi.min(*max))
                .clamp(*min, *max),
            DensityFunction::Mapped {
                op: MappedOp::Squeeze,
                input,
            } => {
                let c = input
                    .compute_cached_clamped(ctx, noises, cache, -1.0, 1.0)
                    .clamp(-1.0, 1.0);
                c / 2.0 - c * c * c / 24.0
            }
            DensityFunction::Binary { op, arg1, arg2 } => match op {
                BinaryOp::Min => {
                    let a = arg1.compute_cached_clamped(ctx, noises, cache, lo, f64::INFINITY);
                    if a <= lo {
                        return a;
                    }
                    let b = arg2.compute_cached_clamped(ctx, noises, cache, lo, a.min(hi));
                    a.min(b)
                }
                BinaryOp::Max => {
                    if matches!(
                        arg2.as_ref(),
                        DensityFunction::Mapped {
                            op: MappedOp::Cube,
                            ..
                        }
                    ) && !matches!(
                        arg1.as_ref(),
                        DensityFunction::Mapped {
                            op: MappedOp::Cube,
                            ..
                        }
                    ) {
                        let b =
                            arg2.compute_cached_clamped(ctx, noises, cache, f64::NEG_INFINITY, hi);
                        if b >= hi {
                            return b;
                        }
                        let a = arg1.compute_cached_clamped(ctx, noises, cache, b.max(lo), hi);
                        return a.max(b);
                    }
                    let a = arg1.compute_cached_clamped(ctx, noises, cache, f64::NEG_INFINITY, hi);
                    if a >= hi {
                        return a;
                    }
                    let b = arg2.compute_cached_clamped(ctx, noises, cache, a.max(lo), hi);
                    a.max(b)
                }
                BinaryOp::Mul => {
                    if let DensityFunction::Constant(k) = arg2.as_ref()
                        && *k > 0.0
                    {
                        return arg1.compute_cached_clamped(ctx, noises, cache, lo / k, hi / k) * k;
                    }
                    if let DensityFunction::Constant(k) = arg1.as_ref()
                        && *k > 0.0
                    {
                        return k * arg2.compute_cached_clamped(ctx, noises, cache, lo / k, hi / k);
                    }
                    self.compute_cached(ctx, noises, cache)
                }
                BinaryOp::Add => {
                    if let DensityFunction::Constant(k) = arg2.as_ref() {
                        return arg1.compute_cached_clamped(ctx, noises, cache, lo - k, hi - k) + k;
                    }
                    if let DensityFunction::Constant(k) = arg1.as_ref() {
                        return k + arg2.compute_cached_clamped(ctx, noises, cache, lo - k, hi - k);
                    }
                    self.compute_cached(ctx, noises, cache)
                }
                _ => self.compute_cached(ctx, noises, cache),
            },
            DensityFunction::Lerp {
                alpha,
                first,
                second,
            } => {
                let t = alpha.compute_cached(ctx, noises, cache);
                if t == 0.0 {
                    return first.compute_cached_clamped(ctx, noises, cache, lo, hi);
                }
                if t == 1.0 {
                    return second.compute_cached_clamped(ctx, noises, cache, lo, hi);
                }
                let a = first.compute_cached(ctx, noises, cache);
                let b = if t > 0.0 {
                    second.compute_cached_clamped(
                        ctx,
                        noises,
                        cache,
                        a + (lo - a) / t,
                        a + (hi - a) / t,
                    )
                } else {
                    second.compute_cached(ctx, noises, cache)
                };
                a + t * (b - a)
            }
            DensityFunction::RangeChoice {
                input,
                min_inclusive,
                max_exclusive,
                when_in_range,
                when_out_of_range,
            } => {
                let v = input.compute_cached(ctx, noises, cache);
                if v >= *min_inclusive && v < *max_exclusive {
                    when_in_range.compute_cached_clamped(ctx, noises, cache, lo, hi)
                } else {
                    when_out_of_range.compute_cached_clamped(ctx, noises, cache, lo, hi)
                }
            }
            _ => self.compute_cached(ctx, noises, cache),
        }
    }

    pub fn compute_cached(
        &self,
        ctx: FunctionContext,
        noises: &NoiseMap,
        cache: &mut EvalCache,
    ) -> f64 {
        match self {
            DensityFunction::Constant(v) => *v,
            DensityFunction::Gradient {
                axis,
                from_coordinate,
                to_coordinate,
                from_value,
                to_value,
            } => {
                let coord = match axis {
                    Axis::X => ctx.x,
                    Axis::Y => ctx.y,
                    Axis::Z => ctx.z,
                };
                if coord <= *from_coordinate {
                    *from_value
                } else if coord >= *to_coordinate {
                    *to_value
                } else {
                    let t = (coord - *from_coordinate) as f64
                        / (*to_coordinate - *from_coordinate) as f64;
                    from_value + t * (to_value - from_value)
                }
            }
            DensityFunction::Cached { id, is_2d, input } => {
                let cur_gen = cache.generation;
                if *is_2d {
                    let col = (((ctx.x >> 2) as usize & 7) << 3) | ((ctx.z >> 2) as usize & 7);
                    let slot_idx = *id * EVAL_CACHE_2D_COLS + col;
                    if let Some(&(s_gen, cx, cz, val)) = cache.slots_2d.get(slot_idx)
                        && s_gen == cur_gen
                        && cx == ctx.x
                        && cz == ctx.z
                    {
                        return val;
                    }
                    let val = input.compute_cached(ctx, noises, cache);
                    if let Some(slot) = cache.slots_2d.get_mut(slot_idx) {
                        *slot = (cur_gen, ctx.x, ctx.z, val);
                    }
                    val
                } else {
                    if let Some(&(s_gen, cx, cy, cz, val)) = cache.slots_3d.get(*id)
                        && s_gen == cur_gen
                        && cx == ctx.x
                        && cy == ctx.y
                        && cz == ctx.z
                    {
                        return val;
                    }
                    let val = input.compute_cached(ctx, noises, cache);
                    if let Some(slot) = cache.slots_3d.get_mut(*id) {
                        *slot = (cur_gen, ctx.x, ctx.y, ctx.z, val);
                    }
                    val
                }
            }
            DensityFunction::Wrapper(inner) | DensityFunction::Interpolated(inner) => {
                inner.compute_cached(ctx, noises, cache)
            }
            DensityFunction::Spline(spline) => spline.evaluate_cached(ctx, noises, cache),
            DensityFunction::Mapped { op, input } => {
                let v = input.compute_cached(ctx, noises, cache);
                match op {
                    MappedOp::Abs => v.abs(),
                    MappedOp::Square => v * v,
                    MappedOp::Cube => v * v * v,
                    MappedOp::HalfNegative => {
                        if v > 0.0 {
                            v
                        } else {
                            v * 0.5
                        }
                    }
                    MappedOp::QuarterNegative => {
                        if v > 0.0 {
                            v
                        } else {
                            v * 0.25
                        }
                    }
                    MappedOp::Squeeze => {
                        let c = v.clamp(-1.0, 1.0);
                        c / 2.0 - c * c * c / 24.0
                    }
                    MappedOp::Negate => -v,
                }
            }
            DensityFunction::Binary { op, arg1, arg2 } => {
                let a = arg1.compute_cached(ctx, noises, cache);
                let b = arg2.compute_cached(ctx, noises, cache);
                match op {
                    BinaryOp::Add => a + b,
                    BinaryOp::Sub => a - b,
                    BinaryOp::Mul => a * b,
                    BinaryOp::Div => {
                        if b == 0.0 {
                            0.0
                        } else {
                            a / b
                        }
                    }
                    BinaryOp::Min => a.min(b),
                    BinaryOp::Max => a.max(b),
                }
            }
            DensityFunction::Lerp {
                alpha,
                first,
                second,
            } => {
                let t = alpha.compute_cached(ctx, noises, cache);
                let a = first.compute_cached(ctx, noises, cache);
                let b = second.compute_cached(ctx, noises, cache);
                a + t * (b - a)
            }
            DensityFunction::Clamp { input, min, max } => {
                input.compute_cached(ctx, noises, cache).clamp(*min, *max)
            }
            DensityFunction::Noise {
                noise_id,
                noise,
                xz_scale,
                y_scale,
                shift_x,
                shift_z,
            } => {
                let sx = shift_x
                    .as_ref()
                    .map(|f| f.compute_cached(ctx, noises, cache))
                    .unwrap_or(0.0);
                let sz = shift_z
                    .as_ref()
                    .map(|f| f.compute_cached(ctx, noises, cache))
                    .unwrap_or(0.0);
                let resolved = noise
                    .as_deref()
                    .or_else(|| noises.get(noise_id).map(|n| &**n));
                resolved
                    .map(|n| {
                        n.get_value(
                            ctx.x as f64 * xz_scale + sx,
                            ctx.y as f64 * y_scale,
                            ctx.z as f64 * xz_scale + sz,
                        )
                    })
                    .unwrap_or(0.0)
            }
            DensityFunction::ShiftedNoise {
                noise_id,
                noise,
                xz_scale,
                y_scale,
                shift_x,
                shift_y,
                shift_z,
            } => {
                let x = ctx.x as f64 * xz_scale + shift_x.compute_cached(ctx, noises, cache);
                let y = ctx.y as f64 * y_scale + shift_y.compute_cached(ctx, noises, cache);
                let z = ctx.z as f64 * xz_scale + shift_z.compute_cached(ctx, noises, cache);
                let resolved = noise
                    .as_deref()
                    .or_else(|| noises.get(noise_id).map(|n| &**n));
                resolved.map(|n| n.get_value(x, y, z)).unwrap_or(0.0)
            }
            DensityFunction::Slice {
                axis,
                coordinate,
                input,
            } => {
                let sliced = match axis {
                    Axis::X => FunctionContext::new(*coordinate, ctx.y, ctx.z),
                    Axis::Y => FunctionContext::new(ctx.x, *coordinate, ctx.z),
                    Axis::Z => FunctionContext::new(ctx.x, ctx.y, *coordinate),
                };
                input.compute_cached(sliced, noises, cache)
            }
            DensityFunction::RangeChoice {
                input,
                min_inclusive,
                max_exclusive,
                when_in_range,
                when_out_of_range,
            } => {
                let v = input.compute_cached(ctx, noises, cache);
                if v >= *min_inclusive && v < *max_exclusive {
                    when_in_range.compute_cached(ctx, noises, cache)
                } else {
                    when_out_of_range.compute_cached(ctx, noises, cache)
                }
            }
            DensityFunction::IntervalSelect {
                input,
                thresholds,
                functions,
            } => {
                if functions.is_empty() {
                    return 0.0;
                }
                let v = input.compute_cached(ctx, noises, cache);
                let idx = thresholds.partition_point(|&th| th <= v);
                let f = &functions[idx.min(functions.len() - 1)];
                f.compute_cached(ctx, noises, cache)
            }
            _ => self.compute(ctx, noises),
        }
    }

    pub fn compute(&self, ctx: FunctionContext, noises: &NoiseMap) -> f64 {
        match self {
            DensityFunction::Constant(v) => *v,
            DensityFunction::Noise {
                noise_id,
                noise,
                xz_scale,
                y_scale,
                shift_x,
                shift_z,
            } => {
                let sx = shift_x
                    .as_ref()
                    .map(|f| f.compute(ctx, noises))
                    .unwrap_or(0.0);
                let sz = shift_z
                    .as_ref()
                    .map(|f| f.compute(ctx, noises))
                    .unwrap_or(0.0);
                let resolved = noise
                    .as_deref()
                    .or_else(|| noises.get(noise_id).map(|n| &**n));
                resolved
                    .map(|n| {
                        n.get_value(
                            ctx.x as f64 * xz_scale + sx,
                            ctx.y as f64 * y_scale,
                            ctx.z as f64 * xz_scale + sz,
                        )
                    })
                    .unwrap_or(0.0)
            }
            DensityFunction::ShiftedNoise {
                noise_id,
                noise,
                xz_scale,
                y_scale,
                shift_x,
                shift_y,
                shift_z,
            } => {
                let x = ctx.x as f64 * xz_scale + shift_x.compute(ctx, noises);
                let y = ctx.y as f64 * y_scale + shift_y.compute(ctx, noises);
                let z = ctx.z as f64 * xz_scale + shift_z.compute(ctx, noises);
                let resolved = noise
                    .as_deref()
                    .or_else(|| noises.get(noise_id).map(|n| &**n));
                resolved.map(|n| n.get_value(x, y, z)).unwrap_or(0.0)
            }
            DensityFunction::ShiftA { noise_id, noise } => {
                let resolved = noise
                    .as_deref()
                    .or_else(|| noises.get(noise_id).map(|n| &**n));
                resolved
                    .map(|n| n.get_value(ctx.x as f64 * 0.25, 0.0, ctx.z as f64 * 0.25) * 4.0)
                    .unwrap_or(0.0)
            }
            DensityFunction::ShiftB { noise_id, noise } => {
                let resolved = noise
                    .as_deref()
                    .or_else(|| noises.get(noise_id).map(|n| &**n));
                resolved
                    .map(|n| n.get_value(ctx.z as f64 * 0.25, ctx.x as f64 * 0.25, 0.0) * 4.0)
                    .unwrap_or(0.0)
            }
            DensityFunction::OldBlendedNoise { blended } => blended
                .as_ref()
                .map(|b| b.sample(ctx.x, ctx.y, ctx.z))
                .unwrap_or(0.0),
            DensityFunction::Mapped { op, input } => {
                let v = input.compute(ctx, noises);
                match op {
                    MappedOp::Abs => v.abs(),
                    MappedOp::Square => v * v,
                    MappedOp::Cube => v * v * v,
                    MappedOp::HalfNegative => {
                        if v > 0.0 {
                            v
                        } else {
                            v * 0.5
                        }
                    }
                    MappedOp::QuarterNegative => {
                        if v > 0.0 {
                            v
                        } else {
                            v * 0.25
                        }
                    }
                    MappedOp::Squeeze => {
                        let c = v.clamp(-1.0, 1.0);
                        c / 2.0 - c * c * c / 24.0
                    }
                    MappedOp::Negate => -v,
                }
            }
            DensityFunction::Binary { op, arg1, arg2 } => {
                let a = arg1.compute(ctx, noises);
                let b = arg2.compute(ctx, noises);
                match op {
                    BinaryOp::Add => a + b,
                    BinaryOp::Sub => a - b,
                    BinaryOp::Mul => a * b,
                    BinaryOp::Div => {
                        if b == 0.0 {
                            0.0
                        } else {
                            a / b
                        }
                    }
                    BinaryOp::Min => a.min(b),
                    BinaryOp::Max => a.max(b),
                }
            }
            DensityFunction::Lerp {
                alpha,
                first,
                second,
            } => {
                let t = alpha.compute(ctx, noises);
                let a = first.compute(ctx, noises);
                let b = second.compute(ctx, noises);
                a + t * (b - a)
            }
            DensityFunction::Clamp { input, min, max } => {
                input.compute(ctx, noises).clamp(*min, *max)
            }
            DensityFunction::Gradient {
                axis,
                from_coordinate,
                to_coordinate,
                from_value,
                to_value,
            } => {
                let coord = match axis {
                    Axis::X => ctx.x,
                    Axis::Y => ctx.y,
                    Axis::Z => ctx.z,
                };
                if coord <= *from_coordinate {
                    *from_value
                } else if coord >= *to_coordinate {
                    *to_value
                } else {
                    let t = (coord - *from_coordinate) as f64
                        / (*to_coordinate - *from_coordinate) as f64;
                    from_value + t * (to_value - from_value)
                }
            }
            DensityFunction::Slice {
                axis,
                coordinate,
                input,
            } => {
                let sliced = match axis {
                    Axis::X => FunctionContext::new(*coordinate, ctx.y, ctx.z),
                    Axis::Y => FunctionContext::new(ctx.x, *coordinate, ctx.z),
                    Axis::Z => FunctionContext::new(ctx.x, ctx.y, *coordinate),
                };
                input.compute(sliced, noises)
            }
            DensityFunction::RangeChoice {
                input,
                min_inclusive,
                max_exclusive,
                when_in_range,
                when_out_of_range,
            } => {
                let v = input.compute(ctx, noises);
                if v >= *min_inclusive && v < *max_exclusive {
                    when_in_range.compute(ctx, noises)
                } else {
                    when_out_of_range.compute(ctx, noises)
                }
            }
            DensityFunction::IntervalSelect {
                input,
                thresholds,
                functions,
            } => {
                if functions.is_empty() {
                    return 0.0;
                }
                let v = input.compute(ctx, noises);
                let idx = thresholds.partition_point(|&th| th <= v);
                let f = &functions[idx.min(functions.len() - 1)];
                f.compute(ctx, noises)
            }
            DensityFunction::DistanceToPoint { point } => {
                let dx = ctx.x as f64 - point[0];
                let dy = ctx.y as f64 - point[1];
                let dz = ctx.z as f64 - point[2];
                (dx * dx + dy * dy + dz * dz).sqrt()
            }
            DensityFunction::FindTopSurface {
                density,
                upper_bound,
                lower_bound,
                cell_height,
            } => {
                let step = (*cell_height).max(1);
                let top = upper_bound.compute(ctx, noises).floor() as i32;
                let top_aligned = top - top.rem_euclid(step);
                let mut y = top_aligned;
                while y >= *lower_bound {
                    let v = density.compute(FunctionContext::new(ctx.x, y, ctx.z), noises);
                    if v > 0.0 {
                        return y as f64;
                    }
                    y -= step;
                }
                *lower_bound as f64
            }
            DensityFunction::Spline(spline) => spline.evaluate(ctx, noises),
            DensityFunction::EndOuterIslands(simplex) => simplex.end_island_density(ctx.x, ctx.z),
            DensityFunction::Cached { input, .. }
            | DensityFunction::Wrapper(input)
            | DensityFunction::Interpolated(input) => input.compute(ctx, noises),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::random::XoroshiroRandom;

    #[test]
    fn gradient_interpolates_and_clamps() {
        let df = DensityFunction::Gradient {
            axis: Axis::Y,
            from_coordinate: 0,
            to_coordinate: 100,
            from_value: 1.0,
            to_value: -1.0,
        };
        let noises = NoiseMap::new();
        assert_eq!(df.compute(FunctionContext::new(0, -10, 0), &noises), 1.0);
        assert_eq!(df.compute(FunctionContext::new(0, 50, 0), &noises), 0.0);
        assert_eq!(df.compute(FunctionContext::new(0, 150, 0), &noises), -1.0);
    }

    #[test]
    fn noise_and_spline_evaluate_cleanly() {
        let mut noises = NoiseMap::new();
        let mut rng = XoroshiroRandom::from_seed(99);
        noises.insert(
            "minecraft:continents".to_string(),
            Arc::new(NormalNoise::new(&mut rng, -9, &[1.0, 1.0])),
        );
        let spline = DensityFunction::Spline(Box::new(CubicSpline {
            coordinate: Box::new(DensityFunction::Noise {
                noise_id: "minecraft:continents".to_string(),
                noise: None,
                xz_scale: 0.25,
                y_scale: 0.0,
                shift_x: None,
                shift_z: None,
            }),
            points: vec![
                SplinePoint {
                    location: -1.0,
                    value: SplineValue::Constant(-0.5),
                    derivative: 0.0,
                },
                SplinePoint {
                    location: 1.0,
                    value: SplineValue::Constant(0.5),
                    derivative: 0.0,
                },
            ],
        }));
        let val = spline.compute(FunctionContext::new(16, 64, -32), &noises);
        assert!(val.is_finite());
    }

    /// Regression: the noodle expression has four `interpolated` nodes; each must be replaced by
    /// its own interpolated value in pre-order (an untaken `range_choice` branch still counts).
    #[test]
    fn pure_outer_expression_substitutes_interpolated_nodes_in_pre_order() {
        let node = |n: f64| DensityFunction::Interpolated(Box::new(DensityFunction::Constant(n)));
        let tree = DensityFunction::RangeChoice {
            input: Box::new(node(0.0)),
            min_inclusive: -1.0e6,
            max_exclusive: 0.0,
            when_in_range: Box::new(DensityFunction::Constant(64.0)),
            when_out_of_range: Box::new(DensityFunction::Binary {
                op: BinaryOp::Add,
                arg1: Box::new(node(0.0)),
                arg2: Box::new(DensityFunction::Binary {
                    op: BinaryOp::Mul,
                    arg1: Box::new(DensityFunction::Binary {
                        op: BinaryOp::Max,
                        arg1: Box::new(DensityFunction::Mapped {
                            op: MappedOp::Abs,
                            input: Box::new(node(0.0)),
                        }),
                        arg2: Box::new(DensityFunction::Mapped {
                            op: MappedOp::Abs,
                            input: Box::new(node(0.0)),
                        }),
                    }),
                    arg2: Box::new(DensityFunction::Constant(1.5)),
                }),
            }),
        };
        let mut nodes = Vec::new();
        assert!(tree.pure_outer_interpolated(&mut nodes));
        assert_eq!(nodes.len(), 4);
        // toggle < 0 selects the constant branch.
        assert_eq!(tree.eval_outer_multi_f32(&[-0.5, 1.0, 2.0, 3.0], 0), 64.0);
        // toggle >= 0: thickness + max(|ridge a|, |ridge b|) * 1.5.
        assert_eq!(tree.eval_outer_multi_f32(&[0.5, -0.25, -2.0, 1.0], 0), 2.75);

        let prog = OuterProgram::compile(&tree).expect("outer tree must compile to RPN bytecode");
        assert_eq!(prog.eval(&[-0.5, 1.0, 2.0, 3.0]), 64.0);
        assert_eq!(prog.eval(&[0.5, -0.25, -2.0, 1.0]), 2.75);
    }

    #[test]
    fn compute_batch_xz_matches_scalar_compute_cached() {
        let mut rng = crate::random::XoroshiroRandom::from_seed(0xA55A_5AA5_1234_5678);
        let noise = std::sync::Arc::new(crate::noise::NormalNoise::with_base_amplitude(
            &mut rng,
            -7,
            &[1.0, 1.0, 1.0],
            1.0,
        ));
        let mut noises = NoiseMap::new();
        noises.insert("minecraft:test".to_owned(), noise.clone());
        let df = DensityFunction::Cached {
            id: 0,
            is_2d: true,
            input: Box::new(DensityFunction::Mapped {
                op: MappedOp::Squeeze,
                input: Box::new(DensityFunction::ShiftedNoise {
                    noise_id: "minecraft:test".to_owned(),
                    noise: Some(noise),
                    xz_scale: 0.25,
                    y_scale: 0.0,
                    shift_x: Box::new(DensityFunction::Constant(1.5)),
                    shift_y: Box::new(DensityFunction::Constant(0.0)),
                    shift_z: Box::new(DensityFunction::Constant(-2.25)),
                }),
            }),
        };
        let mut xs = [0i32; 16];
        let mut zs = [0i32; 16];
        for i in 0..16 {
            xs[i] = ((i % 4) as i32) * 4 + 32;
            zs[i] = ((i / 4) as i32) * 4 - 48;
        }
        let mut cache_batch = EvalCache::new(1);
        let mut batch_out = [0.0f64; 16];
        df.compute_batch_xz(&xs, 64, &zs, &noises, &mut cache_batch, &mut batch_out);
        let mut cache_scalar = EvalCache::new(1);
        for i in 0..16 {
            let scalar = df.compute_cached(
                FunctionContext::new(xs[i], 64, zs[i]),
                &noises,
                &mut cache_scalar,
            );
            assert_eq!(batch_out[i].to_bits(), scalar.to_bits(), "lane {i}");
        }
    }
}

/// Flat stack-machine instruction for pure outer expressions around `interpolated` inputs.
#[derive(Debug, Clone, Copy)]
enum OuterOp {
    Const(f32),
    Input(u8),
    Mapped(MappedOp),
    Binary(BinaryOp),
    JumpIfOutside {
        min_inclusive: f64,
        max_exclusive: f64,
        target: u16,
    },
    Jump(u16),
}

/// Compiled flat RPN bytecode for `eval_outer_multi_f32` expressions, replacing per-block AST
/// recursion with a branch-skipping stack VM.
#[derive(Debug, Clone)]
pub struct OuterProgram {
    ops: Vec<OuterOp>,
}

impl OuterProgram {
    pub fn compile(root: &DensityFunction) -> Option<Self> {
        let mut ops = Vec::new();
        let mut input_idx = 0usize;
        if !Self::emit(root, &mut ops, &mut input_idx) {
            return None;
        }
        Some(Self { ops })
    }

    fn emit(node: &DensityFunction, ops: &mut Vec<OuterOp>, input_idx: &mut usize) -> bool {
        match node {
            DensityFunction::Interpolated(_) => {
                let Ok(idx) = u8::try_from(*input_idx) else {
                    return false;
                };
                *input_idx += 1;
                ops.push(OuterOp::Input(idx));
                true
            }
            DensityFunction::Constant(c) => {
                ops.push(OuterOp::Const(*c as f32));
                true
            }
            DensityFunction::Wrapper(inner) => Self::emit(inner, ops, input_idx),
            DensityFunction::Mapped { op, input } => {
                if !Self::emit(input, ops, input_idx) {
                    return false;
                }
                ops.push(OuterOp::Mapped(*op));
                true
            }
            DensityFunction::Binary { op, arg1, arg2 } => {
                if !Self::emit(arg1, ops, input_idx) || !Self::emit(arg2, ops, input_idx) {
                    return false;
                }
                ops.push(OuterOp::Binary(*op));
                true
            }
            DensityFunction::RangeChoice {
                input,
                min_inclusive,
                max_exclusive,
                when_in_range,
                when_out_of_range,
            } => {
                if !Self::emit(input, ops, input_idx) {
                    return false;
                }
                let jcc_idx = ops.len();
                ops.push(OuterOp::JumpIfOutside {
                    min_inclusive: *min_inclusive,
                    max_exclusive: *max_exclusive,
                    target: 0,
                });
                if !Self::emit(when_in_range, ops, input_idx) {
                    return false;
                }
                let jmp_idx = ops.len();
                ops.push(OuterOp::Jump(0));
                let Ok(out_start) = u16::try_from(ops.len()) else {
                    return false;
                };
                if !Self::emit(when_out_of_range, ops, input_idx) {
                    return false;
                }
                let Ok(after_out) = u16::try_from(ops.len()) else {
                    return false;
                };
                if let OuterOp::JumpIfOutside { target, .. } = &mut ops[jcc_idx] {
                    *target = out_start;
                }
                if let OuterOp::Jump(target) = &mut ops[jmp_idx] {
                    *target = after_out;
                }
                true
            }
            _ => false,
        }
    }

    #[inline]
    pub fn eval(&self, vals: &[f32]) -> f32 {
        let mut stack = [0.0f32; 32];
        let mut sp = 0usize;
        let mut pc = 0usize;
        while pc < self.ops.len() {
            match self.ops[pc] {
                OuterOp::Const(v) => {
                    stack[sp] = v;
                    sp += 1;
                    pc += 1;
                }
                OuterOp::Input(idx) => {
                    stack[sp] = vals[usize::from(idx)];
                    sp += 1;
                    pc += 1;
                }
                OuterOp::Mapped(op) => {
                    let x = stack[sp - 1];
                    stack[sp - 1] = match op {
                        MappedOp::Abs => x.abs(),
                        MappedOp::Square => x * x,
                        MappedOp::Cube => x * x * x,
                        MappedOp::HalfNegative => {
                            if x > 0.0 {
                                x
                            } else {
                                x * 0.5
                            }
                        }
                        MappedOp::QuarterNegative => {
                            if x > 0.0 {
                                x
                            } else {
                                x * 0.25
                            }
                        }
                        MappedOp::Squeeze => {
                            let c = x.clamp(-1.0, 1.0);
                            c / 2.0 - c * c * c / 24.0
                        }
                        MappedOp::Negate => -x,
                    };
                    pc += 1;
                }
                OuterOp::Binary(op) => {
                    sp -= 1;
                    let a = stack[sp - 1];
                    let b = stack[sp];
                    stack[sp - 1] = match op {
                        BinaryOp::Add => a + b,
                        BinaryOp::Sub => a - b,
                        BinaryOp::Mul => a * b,
                        BinaryOp::Div => a / b,
                        BinaryOp::Min => a.min(b),
                        BinaryOp::Max => a.max(b),
                    };
                    pc += 1;
                }
                OuterOp::JumpIfOutside {
                    min_inclusive,
                    max_exclusive,
                    target,
                } => {
                    sp -= 1;
                    let v = f64::from(stack[sp]);
                    if v >= min_inclusive && v < max_exclusive {
                        pc += 1;
                    } else {
                        pc = usize::from(target);
                    }
                }
                OuterOp::Jump(target) => {
                    pc = usize::from(target);
                }
            }
        }
        if sp > 0 { stack[0] } else { 0.0 }
    }
}
