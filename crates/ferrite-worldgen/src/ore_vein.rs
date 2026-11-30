//! Ore veins (`OreVeinRule`): the copper and iron veins of the overworld, sampled from three
//! density functions exactly like vanilla's `DensitySampler` volumes (`float` arithmetic, with the
//! `interpolated` nodes sampled at 4x8x4 cell corners and filled by `InterpolatedFunction`).
//!
//! Callers: `vanilla_loader::load_dimension_generator` compiles [`OreVeinFunctions`] for every
//! `ore_vein` rule of the dimension's `material_rule`; `chunk_gen::GenSurfaceEnv` owns a
//! [`VeinGrids`] per chunk and answers `material::SurfaceEnv::vein_*` through [`sample_block`].
//! Data in: compiled density trees, the chunk origin and the dimension's min y; data out: one
//! `f32` per block and function.

use std::collections::HashMap;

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
    grids: HashMap<usize, Vec<f32>>,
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
            let grid = grids.grids.entry(key).or_insert_with(|| {
                build_grid(
                    input, ctx.noises, ctx.cache, ctx.base_x, ctx.base_z, ctx.min_y,
                )
            });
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
}
