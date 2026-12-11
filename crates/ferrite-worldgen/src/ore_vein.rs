//! Ore veins (`OreVeinRule`): the copper and iron veins of the overworld, sampled from three
//! density functions exactly like vanilla's `DensitySampler` volumes (`float` arithmetic, with the
//! `interpolated` nodes sampled at 4x8x4 cell corners and filled by `InterpolatedFunction`).
//!
//! Callers: `vanilla_loader::load_dimension_generator` compiles [`OreVeinFunctions`] for every
//! `ore_vein` rule of the dimension's `material_rule`; `chunk_gen::GenSurfaceEnv` owns a
//! [`VeinGrids`] per chunk and answers `material::SurfaceEnv::vein_*` through [`sample_block`].
//! Data in: compiled density trees, the chunk origin and the dimension's min y; data out: one
//! `f32` per block and function.

use crate::density::{BinaryOp, DensityFunction, EvalCache, FunctionContext, MappedOp, NoiseMap};

/// The three functions of one `ore_vein` rule.
#[derive(Debug, Clone)]
pub struct OreVeinFunctions {
    /// The density function reference of the rule (its identity inside `material_rule`).
    pub name: String,
    pub density: DensityFunction,
    pub richness: DensityFunction,
    pub filler_gap: DensityFunction,
}

/// Cells are 4 blocks wide and 8 tall for every ore vein node.
const CELL_XZ: i32 = 4;
const CELL_Y: i32 = 8;
/// Veins live below this height, so the interpolation buffers stop here.
const VOLUME_TOP: i32 = 64;

/// The interpolation buffers of one chunk, keyed by the address of the `interpolated` node's input.
#[derive(Default)]
pub struct VeinGrids {
    /// A handful of entries (one per `interpolated` node of the vein trees): a linear scan beats
    /// hashing the key for every block.
    grids: Vec<(usize, Vec<f32>)>,
}

impl VeinGrids {
    fn grid_index(&self, key: usize) -> Option<usize> {
        self.grids.iter().position(|(k, _)| *k == key)
    }
}

fn lerp(a: f32, p0: f32, p1: f32) -> f32 {
    p0 + a * (p1 - p0)
}

/// Samples `input` at the cell corners of the chunk volume and interpolates it to every block
/// (`InterpolatedFunction.Sampler.sampleWithBlockStep` + `fillCell`).
fn build_grid(
    input: &DensityFunction,
    noises: &NoiseMap,
    cache: &mut EvalCache,
    base_x: i32,
    base_z: i32,
    min_y: i32,
) -> Vec<f32> {
    let cells_xz = (16 / CELL_XZ) as usize;
    let cells_y = ((VOLUME_TOP - min_y) / CELL_Y) as usize;
    let (nx, ny) = (cells_xz + 1, cells_y + 1);
    let mut corners = vec![0.0f32; nx * ny * nx];
    let at = |x: usize, y: usize, z: usize| (z * ny + y) * nx + x;
    for z in 0..nx {
        for x in 0..nx {
            for y in 0..ny {
                corners[at(x, y, z)] = input.compute_cached(
                    FunctionContext::new(
                        base_x + x as i32 * CELL_XZ,
                        min_y + y as i32 * CELL_Y,
                        base_z + z as i32 * CELL_XZ,
                    ),
                    noises,
                    cache,
                ) as f32;
            }
        }
    }
    let height = (VOLUME_TOP - min_y) as usize;
    let mut out = vec![0.0f32; height * 256];
    let (inv_xz, inv_y) = (1.0f32 / CELL_XZ as f32, 1.0f32 / CELL_Y as f32);
    for cz in 0..cells_xz {
        for cx in 0..cells_xz {
            for cy in 0..cells_y {
                let v000 = corners[at(cx, cy, cz)];
                let v100 = corners[at(cx + 1, cy, cz)];
                let v001 = corners[at(cx, cy, cz + 1)];
                let v101 = corners[at(cx + 1, cy, cz + 1)];
                let v010 = corners[at(cx, cy + 1, cz)];
                let v110 = corners[at(cx + 1, cy + 1, cz)];
                let v011 = corners[at(cx, cy + 1, cz + 1)];
                let v111 = corners[at(cx + 1, cy + 1, cz + 1)];
                for z in 0..CELL_XZ as usize {
                    let alpha_z = z as f32 * inv_xz;
                    let v00 = lerp(alpha_z, v000, v001);
                    let v01 = lerp(alpha_z, v010, v011);
                    let v10 = lerp(alpha_z, v100, v101);
                    let v11 = lerp(alpha_z, v110, v111);
                    for x in 0..CELL_XZ as usize {
                        let alpha_x = x as f32 * inv_xz;
                        let v_0 = lerp(alpha_x, v00, v10);
                        let v_1 = lerp(alpha_x, v01, v11);
                        let step = (v_1 - v_0) * inv_y;
                        let mut value = v_0;
                        for y in 0..CELL_Y as usize {
                            let (lx, ly, lz) = (
                                cx * CELL_XZ as usize + x,
                                cy * CELL_Y as usize + y,
                                cz * CELL_XZ as usize + z,
                            );
                            out[ly * 256 + lz * 16 + lx] = value;
                            value += step;
                        }
                    }
                }
            }
        }
    }
    out
}

/// Everything [`sample_block`] needs besides the tree: the chunk and the noise state.
pub struct VeinContext<'a> {
    pub noises: &'a NoiseMap,
    pub cache: &'a mut EvalCache,
    pub base_x: i32,
    pub base_z: i32,
    pub min_y: i32,
}

/// Evaluates a vein function at a block in vanilla's `float` arithmetic.
pub fn sample_block(
    grids: &mut VeinGrids,
    ctx: &mut VeinContext<'_>,
    df: &DensityFunction,
    x: i32,
    y: i32,
    z: i32,
) -> f32 {
    match df {
        DensityFunction::Interpolated(input) => {
            let key = input.as_ref() as *const DensityFunction as usize;
            if y >= VOLUME_TOP || y < ctx.min_y {
                return input.compute_cached(FunctionContext::new(x, y, z), ctx.noises, ctx.cache)
                    as f32;
            }
            let at = match grids.grid_index(key) {
                Some(at) => at,
                None => {
                    let grid = build_grid(
                        input, ctx.noises, ctx.cache, ctx.base_x, ctx.base_z, ctx.min_y,
                    );
                    grids.grids.push((key, grid));
                    grids.grids.len() - 1
                }
            };
            let grid = &grids.grids[at].1;
            grid[(y - ctx.min_y) as usize * 256
                + (z - ctx.base_z) as usize * 16
                + (x - ctx.base_x) as usize]
        }
        DensityFunction::Constant(c) => *c as f32,
        DensityFunction::Wrapper(inner) | DensityFunction::Cached { input: inner, .. } => {
            sample_block(grids, ctx, inner, x, y, z)
        }
        DensityFunction::Mapped { op, input } => {
            let v = sample_block(grids, ctx, input, x, y, z);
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
            let a = sample_block(grids, ctx, arg1, x, y, z);
            let b = sample_block(grids, ctx, arg2, x, y, z);
            match op {
                BinaryOp::Add => a + b,
                BinaryOp::Sub => a - b,
                BinaryOp::Mul => a * b,
                BinaryOp::Div => a / b,
                BinaryOp::Min => a.min(b),
                BinaryOp::Max => a.max(b),
            }
        }
        DensityFunction::Clamp { input, min, max } => {
            sample_block(grids, ctx, input, x, y, z).clamp(*min as f32, *max as f32)
        }
        DensityFunction::RangeChoice {
            input,
            min_inclusive,
            max_exclusive,
            when_in_range,
            when_out_of_range,
        } => {
            let v = sample_block(grids, ctx, input, x, y, z);
            if v >= *min_inclusive as f32 && v < *max_exclusive as f32 {
                sample_block(grids, ctx, when_in_range, x, y, z)
            } else {
                sample_block(grids, ctx, when_out_of_range, x, y, z)
            }
        }
        leaf => leaf.compute_cached(FunctionContext::new(x, y, z), ctx.noises, ctx.cache) as f32,
    }
}

/// `true` when the value of `df` depends on the block height only (no x/z noise anywhere).
fn is_pure_y(df: &DensityFunction) -> bool {
    match df {
        DensityFunction::Constant(_) => true,
        DensityFunction::Gradient { axis, .. } => *axis == crate::density::Axis::Y,
        DensityFunction::Mapped { input, .. }
        | DensityFunction::Clamp { input, .. }
        | DensityFunction::Wrapper(input)
        | DensityFunction::Cached { input, .. } => is_pure_y(input),
        DensityFunction::Binary { arg1, arg2, .. } => is_pure_y(arg1) && is_pure_y(arg2),
        _ => false,
    }
}

/// The heights at which a vein tree can leave its fallback value. Ore vein densities start with a
/// `range_choice` on `y`; outside that range the whole tree is the constant `fallback`, so the
/// per-block tree walk is replaced by one table lookup. Heights are tested with the same `f32`
/// comparison [`sample_block`] makes, so the lookup is exact.
pub struct YGate {
    min_y: i32,
    pass: Vec<bool>,
    fallback: f32,
}

impl YGate {
    /// Builds the gate of `df` for the heights `min_y..=max_y`; `None` when the tree has no
    /// `y`-only top level range choice.
    pub fn build(
        df: &DensityFunction,
        ctx: &mut VeinContext<'_>,
        min_y: i32,
        max_y: i32,
    ) -> Option<Self> {
        let DensityFunction::RangeChoice {
            input,
            min_inclusive,
            max_exclusive,
            when_out_of_range,
            ..
        } = df
        else {
            return None;
        };
        let DensityFunction::Constant(fallback) = when_out_of_range.as_ref() else {
            return None;
        };
        if !is_pure_y(input) {
            return None;
        }
        let mut grids = VeinGrids::default();
        let (x, z) = (ctx.base_x, ctx.base_z);
        let pass = (min_y..=max_y)
            .map(|y| {
                let v = sample_block(&mut grids, ctx, input, x, y, z);
                v >= *min_inclusive as f32 && v < *max_exclusive as f32
            })
            .collect();
        Some(Self {
            min_y,
            pass,
            fallback: *fallback as f32,
        })
    }

    /// `Some(value)` when the tree evaluates to `value` at height `y` without any noise.
    #[inline]
    pub fn constant_at(&self, y: i32) -> Option<f32> {
        let at = usize::try_from(y.wrapping_sub(self.min_y)).ok()?;
        match self.pass.get(at) {
            Some(false) => Some(self.fallback),
            _ => None,
        }
    }

    /// `true` when `y` is inside the table and the top level range choice picks its inner tree.
    #[inline]
    fn passes(&self, y: i32) -> bool {
        usize::try_from(y.wrapping_sub(self.min_y))
            .ok()
            .and_then(|at| self.pass.get(at))
            .copied()
            .unwrap_or(false)
    }
}

/// Peels the transparent wrappers [`sample_block`] looks through.
fn peel(mut df: &DensityFunction) -> &DensityFunction {
    while let DensityFunction::Wrapper(inner) | DensityFunction::Cached { input: inner, .. } = df {
        df = inner;
    }
    df
}

/// The vanilla vein shape `range_choice(y) { range_choice(mask) { .. } else c }` with
/// `mask = range_choice(toggle in [lo, hi)) { m } else ..`: whenever the interpolated `toggle`
/// lies in `[lo, hi)` the mask is the constant `m`, which the outer range rejects, so the density
/// is `value`. Checking the toggle replaces a walk over about ten tree nodes per block.
pub struct ToggleReject<'a> {
    node: &'a DensityFunction,
    lo: f32,
    hi: f32,
    value: f32,
}

impl<'a> ToggleReject<'a> {
    fn find(df: &'a DensityFunction) -> Option<Self> {
        let DensityFunction::RangeChoice { when_in_range, .. } = df else {
            return None;
        };
        let DensityFunction::RangeChoice {
            input: mask,
            min_inclusive: mask_min,
            max_exclusive: mask_max,
            when_out_of_range: rejected,
            ..
        } = when_in_range.as_ref()
        else {
            return None;
        };
        let DensityFunction::Constant(value) = rejected.as_ref() else {
            return None;
        };
        let DensityFunction::RangeChoice {
            input: toggle,
            min_inclusive: lo,
            max_exclusive: hi,
            when_in_range: mask_inside,
            ..
        } = peel(mask)
        else {
            return None;
        };
        let DensityFunction::Constant(inside) = mask_inside.as_ref() else {
            return None;
        };
        let inside = *inside as f32;
        if inside >= *mask_min as f32 && inside < *mask_max as f32 {
            return None;
        }
        let node = peel(toggle);
        if !matches!(node, DensityFunction::Interpolated(_)) {
            return None;
        }
        Some(Self {
            node,
            lo: *lo as f32,
            hi: *hi as f32,
            value: *value as f32,
        })
    }
}

/// Everything that lets a vein density skip its tree walk.
pub struct VeinFast<'a> {
    pub y: YGate,
    toggle: Option<ToggleReject<'a>>,
}

impl<'a> VeinFast<'a> {
    pub fn build(
        df: &'a DensityFunction,
        ctx: &mut VeinContext<'_>,
        min_y: i32,
        max_y: i32,
    ) -> Option<Self> {
        let y = YGate::build(df, ctx, min_y, max_y)?;
        Some(Self {
            y,
            toggle: ToggleReject::find(df),
        })
    }

    /// The density at `(x, y, z)` when it is decided without walking the tree.
    #[inline]
    pub fn quick(
        &self,
        grids: &mut VeinGrids,
        ctx: &mut VeinContext<'_>,
        x: i32,
        y: i32,
        z: i32,
    ) -> Option<f32> {
        if let Some(v) = self.y.constant_at(y) {
            return Some(v);
        }
        let toggle = self.toggle.as_ref()?;
        if !self.y.passes(y) {
            return None;
        }
        let t = sample_block(grids, ctx, toggle.node, x, y, z);
        (t >= toggle.lo && t < toggle.hi).then_some(toggle.value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn y_gradient_leaf_returns_the_block_height() {
        let y = DensityFunction::Gradient {
            axis: crate::density::Axis::Y,
            from_coordinate: -4064,
            to_coordinate: 4062,
            from_value: -4064.0,
            to_value: 4062.0,
        };
        let noises = NoiseMap::new();
        let mut cache = EvalCache::new(0);
        let mut ctx = VeinContext {
            noises: &noises,
            cache: &mut cache,
            base_x: 0,
            base_z: 0,
            min_y: -64,
        };
        let mut grids = VeinGrids::default();
        assert_eq!(sample_block(&mut grids, &mut ctx, &y, 3, 37, 5), 37.0);
        assert_eq!(sample_block(&mut grids, &mut ctx, &y, 3, -61, 5), -61.0);
    }

    #[test]
    fn range_choice_selects_by_the_float_input() {
        let tree = DensityFunction::RangeChoice {
            input: Box::new(DensityFunction::Constant(0.25)),
            min_inclusive: 0.0,
            max_exclusive: 0.5,
            when_in_range: Box::new(DensityFunction::Constant(0.7)),
            when_out_of_range: Box::new(DensityFunction::Constant(-1.0)),
        };
        let noises = NoiseMap::new();
        let mut cache = EvalCache::new(0);
        let mut ctx = VeinContext {
            noises: &noises,
            cache: &mut cache,
            base_x: 0,
            base_z: 0,
            min_y: -64,
        };
        assert_eq!(
            sample_block(&mut VeinGrids::default(), &mut ctx, &tree, 0, 0, 0),
            0.7
        );
    }

    #[test]
    fn an_interpolated_constant_stays_constant_inside_the_volume() {
        let tree = DensityFunction::Interpolated(Box::new(DensityFunction::Constant(0.5)));
        let noises = NoiseMap::new();
        let mut cache = EvalCache::new(0);
        let mut ctx = VeinContext {
            noises: &noises,
            cache: &mut cache,
            base_x: 32,
            base_z: -16,
            min_y: -64,
        };
        let mut grids = VeinGrids::default();
        for (x, y, z) in [(32, -64, -16), (47, 63, -1), (40, 0, -9)] {
            assert_eq!(sample_block(&mut grids, &mut ctx, &tree, x, y, z), 0.5);
        }
    }

    fn copper_like_tree() -> DensityFunction {
        // range_choice(y in [0, 50)) -> range_choice(noise-free x/z-free inner) else -1
        let y = || {
            Box::new(DensityFunction::Gradient {
                axis: crate::density::Axis::Y,
                from_coordinate: -4064,
                to_coordinate: 4062,
                from_value: -4064.0,
                to_value: 4062.0,
            })
        };
        DensityFunction::RangeChoice {
            input: y(),
            min_inclusive: 0.0,
            max_exclusive: 50.0,
            when_in_range: Box::new(DensityFunction::Constant(0.7)),
            when_out_of_range: Box::new(DensityFunction::Constant(-1.0)),
        }
    }

    #[test]
    fn y_gate_matches_the_full_tree_walk_at_every_height() {
        let tree = copper_like_tree();
        let noises = NoiseMap::new();
        let mut cache = EvalCache::new(0);
        let mut ctx = VeinContext {
            noises: &noises,
            cache: &mut cache,
            base_x: 32,
            base_z: -16,
            min_y: -64,
        };
        let gate = YGate::build(&tree, &mut ctx, -64, 319).expect("y-only range choice");
        let mut constant = 0;
        for y in -80..340 {
            let full = sample_block(&mut VeinGrids::default(), &mut ctx, &tree, 40, y, -9);
            match gate.constant_at(y) {
                Some(v) => {
                    constant += 1;
                    assert_eq!(v, full, "gated value at y={y}");
                }
                None => assert!((0..50).contains(&y) || !(-64..320).contains(&y), "y={y}"),
            }
        }
        assert_eq!(constant, 384 - 50);
    }

    #[test]
    fn y_gate_refuses_trees_that_read_horizontal_noise() {
        let noises = NoiseMap::new();
        let mut cache = EvalCache::new(0);
        let mut ctx = VeinContext {
            noises: &noises,
            cache: &mut cache,
            base_x: 0,
            base_z: 0,
            min_y: -64,
        };
        let x_input = DensityFunction::RangeChoice {
            input: Box::new(DensityFunction::Gradient {
                axis: crate::density::Axis::X,
                from_coordinate: 0,
                to_coordinate: 10,
                from_value: 0.0,
                to_value: 10.0,
            }),
            min_inclusive: 0.0,
            max_exclusive: 5.0,
            when_in_range: Box::new(DensityFunction::Constant(1.0)),
            when_out_of_range: Box::new(DensityFunction::Constant(-1.0)),
        };
        assert!(YGate::build(&x_input, &mut ctx, -64, 63).is_none());
        assert!(YGate::build(&DensityFunction::Constant(1.0), &mut ctx, -64, 63).is_none());
    }

    #[test]
    fn grids_are_built_once_per_interpolated_node() {
        let a = DensityFunction::Interpolated(Box::new(DensityFunction::Constant(0.25)));
        let b = DensityFunction::Interpolated(Box::new(DensityFunction::Constant(0.75)));
        let noises = NoiseMap::new();
        let mut cache = EvalCache::new(0);
        let mut ctx = VeinContext {
            noises: &noises,
            cache: &mut cache,
            base_x: 0,
            base_z: 0,
            min_y: -64,
        };
        let mut grids = VeinGrids::default();
        for _ in 0..3 {
            assert_eq!(sample_block(&mut grids, &mut ctx, &a, 1, 2, 3), 0.25);
            assert_eq!(sample_block(&mut grids, &mut ctx, &b, 4, 5, 6), 0.75);
        }
        assert_eq!(grids.grids.len(), 2);
    }

    /// `range_choice(y) { range_choice(mask) { 0.7 } else -1 } else -1` with
    /// `mask = range_choice(toggle in [-0.4, 0.4)) { -1 } else 0.5` and `toggle` an interpolated
    /// gradient along x, the exact shape of the vanilla copper and iron densities.
    fn vein_like_tree() -> DensityFunction {
        let y = || {
            Box::new(DensityFunction::Gradient {
                axis: crate::density::Axis::Y,
                from_coordinate: -4064,
                to_coordinate: 4062,
                from_value: -4064.0,
                to_value: 4062.0,
            })
        };
        let toggle = DensityFunction::Cached {
            id: 0,
            is_2d: false,
            input: Box::new(DensityFunction::Interpolated(Box::new(
                DensityFunction::Gradient {
                    axis: crate::density::Axis::X,
                    from_coordinate: 0,
                    to_coordinate: 32,
                    from_value: -1.0,
                    to_value: 1.0,
                },
            ))),
        };
        let mask = DensityFunction::Cached {
            id: 1,
            is_2d: false,
            input: Box::new(DensityFunction::RangeChoice {
                input: Box::new(toggle),
                min_inclusive: -0.4,
                max_exclusive: 0.4,
                when_in_range: Box::new(DensityFunction::Constant(-1.0)),
                when_out_of_range: Box::new(DensityFunction::Constant(0.5)),
            }),
        };
        DensityFunction::RangeChoice {
            input: y(),
            min_inclusive: 0.0,
            max_exclusive: 50.0,
            when_in_range: Box::new(DensityFunction::RangeChoice {
                input: Box::new(mask),
                min_inclusive: 0.0,
                max_exclusive: 1_000_000.0,
                when_in_range: Box::new(DensityFunction::Constant(0.7)),
                when_out_of_range: Box::new(DensityFunction::Constant(-1.0)),
            }),
            when_out_of_range: Box::new(DensityFunction::Constant(-1.0)),
        }
    }

    #[test]
    fn quick_density_matches_the_full_tree_for_every_block() {
        let tree = vein_like_tree();
        let noises = NoiseMap::new();
        let mut cache = EvalCache::new(2);
        let mut ctx = VeinContext {
            noises: &noises,
            cache: &mut cache,
            base_x: 0,
            base_z: 0,
            min_y: -64,
        };
        let fast = VeinFast::build(&tree, &mut ctx, -64, 319).expect("vein shape");
        assert!(fast.toggle.is_some(), "the toggle shortcut applies");
        let (mut grids_fast, mut grids_full) = (VeinGrids::default(), VeinGrids::default());
        let (mut quick, mut walked) = (0, 0);
        for y in -64..320 {
            for z in 0..16 {
                for x in 0..16 {
                    let full = sample_block(&mut grids_full, &mut ctx, &tree, x, y, z);
                    match fast.quick(&mut grids_fast, &mut ctx, x, y, z) {
                        Some(v) => {
                            quick += 1;
                            assert_eq!(v, full, "({x}, {y}, {z})");
                        }
                        None => {
                            walked += 1;
                            // Only a positive density can need the full evaluation.
                            assert!(
                                (0..50).contains(&y) && full == 0.7,
                                "({x}, {y}, {z}) {full}"
                            );
                        }
                    }
                }
            }
        }
        assert!(quick > walked, "most blocks are decided by the shortcuts");
        assert!(
            walked > 0,
            "veins with a toggle outside the band still evaluate"
        );
    }

    #[test]
    fn the_toggle_shortcut_needs_the_vanilla_shape() {
        // An inner mask value the outer range accepts would make `value` wrong: no shortcut.
        let mut tree = vein_like_tree();
        if let DensityFunction::RangeChoice { when_in_range, .. } = &mut tree
            && let DensityFunction::RangeChoice { min_inclusive, .. } = when_in_range.as_mut()
        {
            *min_inclusive = -2.0;
        }
        assert!(ToggleReject::find(&tree).is_none());
        assert!(ToggleReject::find(&DensityFunction::Constant(1.0)).is_none());
    }
}
