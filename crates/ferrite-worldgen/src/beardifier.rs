//! `Beardifier`: the terrain adaptation around structures (villages, outposts, ancient cities,
//! trial chambers ...), added to the final density of every block near a structure piece.
//!
//! Callers: `chunk_gen::NoiseChunkGenerator::generate_chunk_into_u16_with` (per block, after the
//! interpolated density) and `ferrite-server`'s `rust_gen.rs` (builds one per chunk from the
//! structure starts around it). No other file serves this purpose; `vanilla_loader` maps the
//! `minecraft:beardifier` density node to 0 because this is applied per block outside the router.
//! Data: pieces as `[min_x, min_y, min_z, max_x, max_y, max_z]` boxes plus junction
//! `(x, ground_y, z)` triples in, one `f32` density term out.

use std::sync::OnceLock;

/// `TerrainAdjustment`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerrainAdjustment {
    None,
    Bury,
    BeardThin,
    BeardBox,
    Encapsulate,
}

impl TerrainAdjustment {
    pub fn parse(name: &str) -> Self {
        match name.strip_prefix("minecraft:").unwrap_or(name) {
            "bury" => Self::Bury,
            "beard_thin" => Self::BeardThin,
            "beard_box" => Self::BeardBox,
            "encapsulate" => Self::Encapsulate,
            _ => Self::None,
        }
    }
}

/// `Beardifier.Rigid`.
#[derive(Clone, Copy, Debug)]
pub struct Rigid {
    pub bounds: [i32; 6],
    pub adjustment: TerrainAdjustment,
    pub ground_level_delta: i32,
}

/// One structure piece as the beardifier sees it.
#[derive(Clone, Debug)]
pub struct BeardPiece {
    pub bounds: [i32; 6],
    /// Pool-element pieces are only rigid when their projection is `rigid`; other pieces always.
    pub rigid: bool,
    pub ground_level_delta: i32,
    /// `(source_x, source_ground_y, source_z)` of each `JigsawJunction`.
    pub junctions: Vec<[i32; 3]>,
    /// A pool-element piece (its junctions count even when it is not rigid).
    pub pool_element: bool,
}

const RADIUS: i32 = 12;
const SIZE: usize = 24;

fn kernel() -> &'static [f32] {
    static KERNEL: OnceLock<Vec<f32>> = OnceLock::new();
    KERNEL.get_or_init(|| {
        let mut kernel = vec![0.0f32; SIZE * SIZE * SIZE];
        for zi in 0..SIZE {
            for xi in 0..SIZE {
                for yi in 0..SIZE {
                    let dx = f64::from(xi as i32 - RADIUS);
                    let dy = f64::from(yi as i32 - RADIUS) + 0.5;
                    let dz = f64::from(zi as i32 - RADIUS);
                    let distance_sq = dx * dx + dy * dy + dz * dz;
                    kernel[zi * SIZE * SIZE + xi * SIZE + yi] =
                        std::f64::consts::E.powf(-distance_sq / 16.0) as f32;
                }
            }
        }
        kernel
    })
}

/// `Mth.fastInvSqrt`.
fn fast_inv_sqrt(x: f64) -> f64 {
    let half = 0.5 * x;
    let bits = x.to_bits() as i64;
    let bits = 6_910_469_410_427_058_090_i64.wrapping_sub(bits >> 1);
    let x = f64::from_bits(bits as u64);
    x * (1.5 - half * x * x)
}

fn bury(dx: f32, dy: f32, dz: f32) -> f32 {
    let distance_sq = dx * dx + dy * dy + dz * dz;
    if distance_sq >= 36.0 {
        0.0
    } else {
        1.0 - distance_sq.sqrt() / 6.0
    }
}

fn beard(dx: i32, dy: i32, dz: i32, y_to_ground: i32) -> f32 {
    let (xi, yi, zi) = (dx + RADIUS, dy + RADIUS, dz + RADIUS);
    let range = 0..SIZE as i32;
    if range.contains(&xi) && range.contains(&yi) && range.contains(&zi) {
        let dy_offset = y_to_ground as f32 + 0.5;
        let (fx, fz) = (dx as f32, dz as f32);
        let distance_sq = fx * fx + dy_offset * dy_offset + fz * fz;
        let value = -dy_offset * fast_inv_sqrt(f64::from(distance_sq / 2.0)) as f32 / 2.0;
        value * kernel()[zi as usize * SIZE * SIZE + xi as usize * SIZE + yi as usize]
    } else {
        0.0
    }
}

/// The density contribution of every structure piece near one chunk.
#[derive(Clone, Debug, Default)]
pub struct Beardifier {
    rigids: Vec<Rigid>,
    junctions: Vec<[i32; 3]>,
    affected: Option<[i32; 6]>,
}

impl Beardifier {
    /// `Beardifier.forStructuresInChunk`: `starts` are the structures with a terrain adaptation
    /// whose start bounds touch the chunk, each with its adjustment and pieces.
    pub fn for_chunk(
        chunk_x: i32,
        chunk_z: i32,
        starts: &[(TerrainAdjustment, Vec<BeardPiece>)],
    ) -> Self {
        let (min_x, min_z) = (chunk_x * 16, chunk_z * 16);
        let mut rigids = Vec::new();
        let mut junctions = Vec::new();
        let mut any: Option<[i32; 6]> = None;
        let include = |any: &mut Option<[i32; 6]>, b: [i32; 6]| {
            *any = Some(match *any {
                None => b,
                Some(a) => [
                    a[0].min(b[0]),
                    a[1].min(b[1]),
                    a[2].min(b[2]),
                    a[3].max(b[3]),
                    a[4].max(b[4]),
                    a[5].max(b[5]),
                ],
            });
        };
        for (adjustment, pieces) in starts {
            for piece in pieces {
                let b = piece.bounds;
                let close = b[0] <= min_x + 15 + RADIUS
                    && b[3] >= min_x - RADIUS
                    && b[2] <= min_z + 15 + RADIUS
                    && b[5] >= min_z - RADIUS;
                if !close {
                    continue;
                }
                if piece.pool_element {
                    if piece.rigid {
                        rigids.push(Rigid {
                            bounds: b,
                            adjustment: *adjustment,
                            ground_level_delta: piece.ground_level_delta,
                        });
                        include(&mut any, b);
                    }
                    for j in &piece.junctions {
                        if j[0] > min_x - RADIUS
                            && j[2] > min_z - RADIUS
                            && j[0] < min_x + 15 + RADIUS
                            && j[2] < min_z + 15 + RADIUS
                        {
                            junctions.push(*j);
                            include(&mut any, [j[0], j[1], j[2], j[0], j[1], j[2]]);
                        }
                    }
                } else {
                    rigids.push(Rigid {
                        bounds: b,
                        adjustment: *adjustment,
                        ground_level_delta: 0,
                    });
                    include(&mut any, b);
                }
            }
        }
        let affected = any.map(|a| {
            [
                a[0] - 24,
                a[1] - 24,
                a[2] - 24,
                a[3] + 24,
                a[4] + 24,
                a[5] + 24,
            ]
        });
        Self {
            rigids,
            junctions,
            affected,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.affected.is_none()
    }

    /// Whether the block box `[x0..=x1] x [y0..=y1] x [z0..=z1]` can receive a non-zero term.
    pub fn affects_box(&self, min: [i32; 3], max: [i32; 3]) -> bool {
        self.affected.is_some_and(|a| {
            min[0] <= a[3]
                && max[0] >= a[0]
                && min[1] <= a[4]
                && max[1] >= a[1]
                && min[2] <= a[5]
                && max[2] >= a[2]
        })
    }

    /// `sampleValue`: the term to add to the final density at a block.
    pub fn sample(&self, x: i32, y: i32, z: i32) -> f32 {
        let Some(a) = self.affected else {
            return 0.0;
        };
        if x < a[0] || x > a[3] || y < a[1] || y > a[4] || z < a[2] || z > a[5] {
            return 0.0;
        }
        let mut noise = 0.0f32;
        for rigid in &self.rigids {
            let b = rigid.bounds;
            let dx = 0.max((b[0] - x).max(x - b[3]));
            let dz = 0.max((b[2] - z).max(z - b[5]));
            let ground_y = b[1] + rigid.ground_level_delta;
            let dy_to_ground = y - ground_y;
            let dy = match rigid.adjustment {
                TerrainAdjustment::None => 0,
                TerrainAdjustment::Bury | TerrainAdjustment::BeardThin => dy_to_ground,
                TerrainAdjustment::BeardBox => 0.max((ground_y - y).max(y - b[4])),
                TerrainAdjustment::Encapsulate => 0.max((b[1] - y).max(y - b[4])),
            };
            noise += match rigid.adjustment {
                TerrainAdjustment::None => 0.0,
                TerrainAdjustment::Bury => bury(dx as f32, dy as f32 / 2.0, dz as f32),
                TerrainAdjustment::BeardThin | TerrainAdjustment::BeardBox => {
                    beard(dx, dy, dz, dy_to_ground) * 0.8
                }
                TerrainAdjustment::Encapsulate => {
                    bury(dx as f32 / 2.0, dy as f32 / 2.0, dz as f32 / 2.0) * 0.8
                }
            };
        }
        for j in &self.junctions {
            let (dx, dy, dz) = (x - j[0], y - j[1], z - j[2]);
            noise += beard(dx, dy, dz, dy) * 0.4;
        }
        noise
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(bounds: [i32; 6]) -> BeardPiece {
        BeardPiece {
            bounds,
            rigid: true,
            ground_level_delta: 1,
            junctions: Vec::new(),
            pool_element: true,
        }
    }

    #[test]
    fn no_structures_adds_nothing() {
        let beardifier = Beardifier::for_chunk(0, 0, &[]);
        assert!(beardifier.is_empty());
        assert_eq!(beardifier.sample(3, 64, 3), 0.0);
    }

    #[test]
    fn beard_thin_raises_density_below_the_ground_and_lowers_it_above() {
        let beardifier = Beardifier::for_chunk(
            0,
            0,
            &[(
                TerrainAdjustment::BeardThin,
                vec![piece([0, 64, 0, 10, 70, 10])],
            )],
        );
        // groundY = 65: below it the term is positive (fills the terrain), above it negative.
        assert!(beardifier.sample(5, 62, 5) > 0.0);
        assert!(beardifier.sample(5, 68, 5) < 0.0);
        // Far outside the 24-block inflated box nothing is added.
        assert_eq!(beardifier.sample(5, 64, 200), 0.0);
    }

    #[test]
    fn bury_and_encapsulate_fall_off_to_zero_at_six_blocks() {
        for adjustment in [TerrainAdjustment::Bury, TerrainAdjustment::Encapsulate] {
            let beardifier =
                Beardifier::for_chunk(0, 0, &[(adjustment, vec![piece([0, 0, 0, 4, 4, 4])])]);
            assert!(beardifier.sample(2, 2, 2) > 0.0);
            assert_eq!(beardifier.sample(30, 2, 2), 0.0);
        }
    }

    #[test]
    fn fast_inv_sqrt_is_close_to_the_exact_value() {
        for x in [0.5f64, 1.0, 2.0, 100.0] {
            assert!((fast_inv_sqrt(x) - 1.0 / x.sqrt()).abs() < 0.01 / x.sqrt());
        }
    }

    #[test]
    fn non_rigid_pool_pieces_only_contribute_their_junctions() {
        let mut p = piece([0, 64, 0, 10, 70, 10]);
        p.rigid = false;
        p.junctions = vec![[5, 64, 5]];
        let beardifier = Beardifier::for_chunk(0, 0, &[(TerrainAdjustment::BeardThin, vec![p])]);
        assert!(!beardifier.is_empty());
        assert!(beardifier.sample(5, 62, 5) > 0.0);
    }
}
