//! World carvers (`cave`, `cave_extra_underground`, `canyon`, `nether_cave`): the tunnels, rooms
//! and ravines cut into the terrain after the noise stage.
//!
//! Callers: `chunk_gen::NoiseChunkGenerator::generate_chunk_into_u16_with` (after the terrain
//! fill, via [`carve_chunk`]) and `vanilla_loader` (builds the per-dimension list with
//! [`load_carvers`]). No other file serves this purpose.
//! Data: the `worldgen/carver/*.json` configs in, a per-chunk mask of carved `(x, y, z)` out.
//! Written from the behaviour of the 26.3 server (`WorldCarver`, `CaveWorldCarver`,
//! `CanyonWorldCarver`, and the carving loop of `NoiseBasedChunkGenerator`).

use std::path::Path;
use std::sync::OnceLock;

use serde_json::Value;

/// `java.util.Random` / `LegacyRandomSource`.
struct Lcg(u64);

const MULTIPLIER: u64 = 0x5_DEEC_E66D;
const MASK: u64 = (1 << 48) - 1;

impl Lcg {
    fn new(seed: i64) -> Self {
        Self((seed as u64 ^ MULTIPLIER) & MASK)
    }

    fn set_seed(&mut self, seed: i64) {
        self.0 = (seed as u64 ^ MULTIPLIER) & MASK;
    }

    fn next(&mut self, bits: u32) -> i32 {
        self.0 = self.0.wrapping_mul(MULTIPLIER).wrapping_add(0xB) & MASK;
        (self.0 >> (48 - bits)) as i64 as i32
    }

    fn next_int(&mut self, bound: i32) -> i32 {
        if bound & (bound - 1) == 0 {
            return ((i64::from(bound) * i64::from(self.next(31))) >> 31) as i32;
        }
        loop {
            let bits = self.next(31);
            let value = bits % bound;
            if bits.wrapping_sub(value).wrapping_add(bound - 1) >= 0 {
                return value;
            }
        }
    }

    fn next_long(&mut self) -> i64 {
        (i64::from(self.next(32)) << 32).wrapping_add(i64::from(self.next(32)))
    }

    fn next_float(&mut self) -> f32 {
        self.next(24) as f32 / (1 << 24) as f32
    }

    /// `WorldgenRandom.setLargeFeatureSeed`.
    fn set_large_feature_seed(&mut self, seed: i64, chunk_x: i32, chunk_z: i32) {
        self.set_seed(seed);
        let x_scale = self.next_long();
        let z_scale = self.next_long();
        self.set_seed(
            i64::from(chunk_x).wrapping_mul(x_scale)
                ^ i64::from(chunk_z).wrapping_mul(z_scale)
                ^ seed,
        );
    }

    /// `Mth.randomBetween(random, min, max)`.
    fn between(&mut self, min: f32, max: f32) -> f32 {
        self.next_float() * (max - min) + min
    }
}

fn sin_table() -> &'static [f32] {
    static TABLE: OnceLock<Vec<f32>> = OnceLock::new();
    TABLE.get_or_init(|| {
        (0..65536)
            .map(|i| (f64::from(i) / 10430.378350470453).sin() as f32)
            .collect()
    })
}

/// `Mth.sin`.
fn sin(x: f32) -> f32 {
    sin_table()[((f64::from(x) * 10430.378350470453) as i64 & 65535) as usize]
}

/// `Mth.cos`.
fn cos(x: f32) -> f32 {
    sin_table()[((f64::from(x) * 10430.378350470453 + 16384.0) as i64 & 65535) as usize]
}

/// A `FloatProvider`.
#[derive(Clone, Debug)]
pub enum Float {
    Constant(f32),
    Uniform(f32, f32),
    Trapezoid { min: f32, max: f32, plateau: f32 },
}

impl Float {
    fn parse(v: &Value) -> Option<Self> {
        if let Some(n) = v.as_f64() {
            return Some(Self::Constant(n as f32));
        }
        let f = |k: &str| v.get(k).and_then(Value::as_f64).map(|n| n as f32);
        match v.get("type")?.as_str()?.trim_start_matches("minecraft:") {
            "constant" => Some(Self::Constant(f("value")?)),
            "uniform" => Some(Self::Uniform(f("min_inclusive")?, f("max_exclusive")?)),
            "trapezoid" => Some(Self::Trapezoid {
                min: f("min")?,
                max: f("max")?,
                plateau: f("plateau")?,
            }),
            _ => None,
        }
    }

    fn sample(&self, random: &mut Lcg) -> f32 {
        match *self {
            Self::Constant(c) => c,
            Self::Uniform(min, max) => random.between(min, max),
            Self::Trapezoid { min, max, plateau } => {
                let range = max - min;
                let plateau_start = (range - plateau) / 2.0;
                let plateau_end = range - plateau_start;
                min + random.next_float() * plateau_end + random.next_float() * plateau_start
            }
        }
    }
}

/// An `IntProvider`.
#[derive(Clone, Debug)]
pub enum Int {
    Constant(i32),
    Uniform(i32, i32),
    BiasedToBottom(i32, i32),
    VeryBiasedToBottom(i32, i32),
}

impl Int {
    fn parse(v: &Value) -> Option<Self> {
        if let Some(n) = v.as_i64() {
            return Some(Self::Constant(n as i32));
        }
        let i = |k: &str| v.get(k).and_then(Value::as_i64).map(|n| n as i32);
        match v.get("type")?.as_str()?.trim_start_matches("minecraft:") {
            "constant" => Some(Self::Constant(i("value")?)),
            "uniform" => Some(Self::Uniform(i("min_inclusive")?, i("max_inclusive")?)),
            "biased_to_bottom" => Some(Self::BiasedToBottom(
                i("min_inclusive")?,
                i("max_inclusive")?,
            )),
            "very_biased_to_bottom" => Some(Self::VeryBiasedToBottom(
                i("min_inclusive")?,
                i("max_inclusive")?,
            )),
            _ => None,
        }
    }

    fn sample(&self, random: &mut Lcg) -> i32 {
        match *self {
            Self::Constant(c) => c,
            Self::Uniform(min, max) => random.next_int(max - min + 1) + min,
            Self::BiasedToBottom(min, max) => {
                let inner = random.next_int(max - min + 1) + 1;
                min + random.next_int(inner)
            }
            Self::VeryBiasedToBottom(min, max) => {
                let a = random.next_int(max - min + 1) + 1;
                let b = random.next_int(a) + 1;
                min + random.next_int(b)
            }
        }
    }
}

/// A `VerticalAnchor`.
#[derive(Clone, Copy, Debug)]
pub enum Anchor {
    Absolute(i32),
    AboveBottom(i32),
    BelowTop(i32),
}

impl Anchor {
    fn parse(v: &Value) -> Option<Self> {
        let n = |k: &str| v.get(k).and_then(Value::as_i64).map(|n| n as i32);
        n("absolute")
            .map(Self::Absolute)
            .or_else(|| n("above_bottom").map(Self::AboveBottom))
            .or_else(|| n("below_top").map(Self::BelowTop))
    }

    fn resolve(self, min_gen_y: i32, gen_depth: i32) -> i32 {
        match self {
            Self::Absolute(y) => y,
            Self::AboveBottom(o) => min_gen_y + o,
            Self::BelowTop(o) => gen_depth - 1 + min_gen_y - o,
        }
    }
}

/// The context `WorldGenerationContext` gives the carvers.
#[derive(Clone, Copy)]
struct Context {
    min_gen_y: i32,
    gen_depth: i32,
}

/// A `canyon` carver's shape.
#[derive(Clone, Debug)]
pub struct CanyonShape {
    distance_factor: Float,
    thickness: Float,
    width_smoothness: i32,
    horizontal_radius_factor: Float,
    vertical_radius_default_factor: f32,
    vertical_radius_center_factor: f32,
    y_scale: Float,
}

/// A configured carver.
#[derive(Clone, Debug)]
pub enum Carver {
    Cave {
        probability: f32,
        y: (Anchor, Anchor),
        count: Int,
        thickness: Float,
        weird_thickness_bias: bool,
        room_vertical_radius_multiplier: Float,
        horizontal_radius_multiplier: Float,
        vertical_radius_multiplier: Float,
        start_vertical_radius_multiplier: Float,
        floor_level: Float,
    },
    Canyon {
        probability: f32,
        y: (Anchor, Anchor),
        vertical_rotation: Float,
        shape: CanyonShape,
    },
}

impl Carver {
    fn parse(v: &Value) -> Option<Self> {
        let probability = v.get("probability")?.as_f64()? as f32;
        let y = v.get("y")?;
        let y = (
            Anchor::parse(y.get("min_inclusive")?)?,
            Anchor::parse(y.get("max_inclusive")?)?,
        );
        match v.get("type")?.as_str()?.trim_start_matches("minecraft:") {
            "cave" | "nether_cave" => Some(Self::Cave {
                probability,
                y,
                count: Int::parse(v.get("count")?)?,
                thickness: Float::parse(v.get("thickness")?)?,
                weird_thickness_bias: v
                    .get("weird_thickness_bias")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                room_vertical_radius_multiplier: Float::parse(
                    v.get("room_vertical_radius_multiplier")?,
                )?,
                horizontal_radius_multiplier: Float::parse(v.get("horizontal_radius_multiplier")?)?,
                vertical_radius_multiplier: Float::parse(v.get("vertical_radius_multiplier")?)?,
                start_vertical_radius_multiplier: v
                    .get("start_vertical_radius_multiplier")
                    .and_then(Float::parse)
                    .unwrap_or(Float::Constant(1.0)),
                floor_level: Float::parse(v.get("floor_level")?)?,
            }),
            "canyon" => {
                let s = v.get("shape")?;
                Some(Self::Canyon {
                    probability,
                    y,
                    vertical_rotation: Float::parse(v.get("vertical_rotation")?)?,
                    shape: CanyonShape {
                        distance_factor: Float::parse(s.get("distance_factor")?)?,
                        thickness: Float::parse(s.get("thickness")?)?,
                        width_smoothness: s.get("width_smoothness")?.as_i64()? as i32,
                        horizontal_radius_factor: Float::parse(s.get("horizontal_radius_factor")?)?,
                        vertical_radius_default_factor: s
                            .get("vertical_radius_default_factor")?
                            .as_f64()?
                            as f32,
                        vertical_radius_center_factor: s
                            .get("vertical_radius_center_factor")?
                            .as_f64()?
                            as f32,
                        y_scale: Float::parse(s.get("y_scale")?)?,
                    },
                })
            }
            _ => None,
        }
    }

    fn probability(&self) -> f32 {
        match self {
            Self::Cave { probability, .. } | Self::Canyon { probability, .. } => *probability,
        }
    }
}

/// The carvers a dimension's biomes list (`overworld`: cave, cave_extra_underground, canyon;
/// `nether`: nether_cave; the End has none). Every overworld biome lists the same three.
pub fn load_carvers(worldgen_dir: &Path, dimension: &str) -> Vec<Carver> {
    let names: &[&str] = match dimension {
        "overworld" => &["cave", "cave_extra_underground", "canyon"],
        "nether" => &["nether_cave"],
        _ => &[],
    };
    names
        .iter()
        .filter_map(|name| {
            let text =
                std::fs::read_to_string(worldgen_dir.join(format!("carver/{name}.json"))).ok()?;
            Carver::parse(&serde_json::from_str(&text).ok()?)
        })
        .collect()
}

/// `CarvingMask`: which blocks of a chunk the carvers cut, for `y` in `min_y..=max_y`.
pub struct CarvingMask {
    min_y: i32,
    max_y: i32,
    height: usize,
    bits: Vec<bool>,
}

impl CarvingMask {
    fn new(min_y: i32, max_y: i32) -> Self {
        let height = (max_y - min_y + 1) as usize;
        Self {
            min_y,
            max_y,
            height,
            bits: vec![false; 256 * height],
        }
    }

    fn index(&self, x: usize, y: i32, z: usize) -> usize {
        (y - self.min_y) as usize + (z + (x << 4)) * self.height
    }

    fn carve(&mut self, x: usize, y: i32, z: usize) {
        let i = self.index(x, y, z);
        self.bits[i] = true;
    }

    pub fn is_carved(&self, x: usize, y: i32, z: usize) -> bool {
        y >= self.min_y && y <= self.max_y && self.bits[self.index(x, y, z)]
    }

    pub fn is_empty(&self) -> bool {
        !self.bits.iter().any(|&b| b)
    }

    pub fn min_y(&self) -> i32 {
        self.min_y
    }

    pub fn max_y(&self) -> i32 {
        self.max_y
    }
}

/// `WorldCarver.carveEllipsoid`.
#[allow(clippy::too_many_arguments)]
fn carve_ellipsoid(
    chunk: (i32, i32),
    x: f64,
    y: f64,
    z: f64,
    horizontal_radius: f64,
    vertical_radius: f64,
    mask: &mut CarvingMask,
    skip: &dyn Fn(f64, f64, f64, i32) -> bool,
) {
    let center_x = f64::from(chunk.0 * 16 + 8);
    let center_z = f64::from(chunk.1 * 16 + 8);
    let max_delta = 16.0 + horizontal_radius * 2.0;
    if (x - center_x).abs() > max_delta || (z - center_z).abs() > max_delta {
        return;
    }
    let (min_x, min_z) = (chunk.0 * 16, chunk.1 * 16);
    let floor = |v: f64| v.floor() as i32;
    let min_x_index = (floor(x - horizontal_radius) - min_x - 1).max(0);
    let max_x_index = (floor(x + horizontal_radius) - min_x).min(15);
    let min_y = (floor(y - vertical_radius) - 1).max(mask.min_y());
    let max_y = (floor(y + vertical_radius) + 1).min(mask.max_y());
    let min_z_index = (floor(z - horizontal_radius) - min_z - 1).max(0);
    let max_z_index = (floor(z + horizontal_radius) - min_z).min(15);
    for x_index in min_x_index..=max_x_index {
        let xd = (f64::from(min_x + x_index) + 0.5 - x) / horizontal_radius;
        for z_index in min_z_index..=max_z_index {
            let zd = (f64::from(min_z + z_index) + 0.5 - z) / horizontal_radius;
            if xd * xd + zd * zd >= 1.0 {
                continue;
            }
            let mut world_y = max_y;
            while world_y > min_y {
                let yd = (f64::from(world_y) - 0.5 - y) / vertical_radius;
                if !skip(xd, yd, zd, world_y) {
                    mask.carve(x_index as usize, world_y, z_index as usize);
                }
                world_y -= 1;
            }
        }
    }
}

/// `WorldCarver.canReach`.
fn can_reach(chunk: (i32, i32), x: f64, z: f64, step: i32, total: i32, thickness: f32) -> bool {
    let xd = x - f64::from(chunk.0 * 16 + 8);
    let zd = z - f64::from(chunk.1 * 16 + 8);
    let remaining = f64::from(total - step);
    let rr = f64::from(thickness + 2.0 + 16.0);
    xd * xd + zd * zd - remaining * remaining <= rr * rr
}

const TWO_PI: f32 = (std::f64::consts::PI * 2.0) as f32;
const HALF_PI: f32 = (std::f64::consts::PI / 2.0) as f32;
const PI: f32 = std::f64::consts::PI as f32;

fn sample_height(y: &(Anchor, Anchor), random: &mut Lcg, ctx: Context) -> i32 {
    let min = y.0.resolve(ctx.min_gen_y, ctx.gen_depth);
    let max = y.1.resolve(ctx.min_gen_y, ctx.gen_depth);
    if min > max {
        min
    } else {
        random.next_int(max - min + 1) + min
    }
}

#[allow(clippy::too_many_arguments)]
fn create_tunnel(
    chunk: (i32, i32),
    tunnel_seed: i64,
    mut x: f64,
    mut y: f64,
    mut z: f64,
    horizontal_multiplier: f64,
    vertical_multiplier: f64,
    thickness: f32,
    mut horizontal_rotation: f32,
    mut vertical_rotation: f32,
    step: i32,
    dist: i32,
    y_scale: f64,
    mask: &mut CarvingMask,
    skip: &dyn Fn(f64, f64, f64, i32) -> bool,
) {
    let mut random = Lcg::new(tunnel_seed);
    let split_point = random.next_int(dist / 2) + dist / 4;
    let steep = random.next_int(6) == 0;
    let mut y_rota = 0.0f32;
    let mut x_rota = 0.0f32;
    let mut current = step;
    while current < dist {
        let horizontal_radius = 1.5 + f64::from(sin(PI * current as f32 / dist as f32) * thickness);
        let vertical_radius = horizontal_radius * y_scale;
        let cos_x = cos(vertical_rotation);
        x += f64::from(cos(horizontal_rotation) * cos_x);
        y += f64::from(sin(vertical_rotation));
        z += f64::from(sin(horizontal_rotation) * cos_x);
        vertical_rotation *= if steep { 0.92 } else { 0.7 };
        vertical_rotation += x_rota * 0.1;
        horizontal_rotation += y_rota * 0.1;
        x_rota *= 0.9;
        y_rota *= 0.75;
        x_rota += (random.next_float() - random.next_float()) * random.next_float() * 2.0;
        y_rota += (random.next_float() - random.next_float()) * random.next_float() * 4.0;
        if current == split_point && thickness > 1.0 {
            for sign in [-1.0f32, 1.0] {
                let seed = random.next_long();
                let split_thickness = random.next_float() * 0.5 + 0.5;
                create_tunnel(
                    chunk,
                    seed,
                    x,
                    y,
                    z,
                    horizontal_multiplier,
                    vertical_multiplier,
                    split_thickness,
                    horizontal_rotation + sign * HALF_PI,
                    vertical_rotation / 3.0,
                    current,
                    dist,
                    1.0,
                    mask,
                    skip,
                );
            }
            return;
        }
        if random.next_int(4) != 0 {
            if !can_reach(chunk, x, z, current, dist, thickness) {
                return;
            }
            carve_ellipsoid(
                chunk,
                x,
                y,
                z,
                horizontal_radius * horizontal_multiplier,
                vertical_radius * vertical_multiplier,
                mask,
                skip,
            );
        }
        current += 1;
    }
}

fn carve_cave(
    carver: &Carver,
    ctx: Context,
    random: &mut Lcg,
    chunk: (i32, i32),
    source: (i32, i32),
    mask: &mut CarvingMask,
) {
    let Carver::Cave {
        y,
        count,
        thickness,
        weird_thickness_bias,
        room_vertical_radius_multiplier,
        horizontal_radius_multiplier,
        vertical_radius_multiplier,
        start_vertical_radius_multiplier,
        floor_level,
        ..
    } = carver
    else {
        return;
    };
    let max_distance = (4 * 2 - 1) * 16;
    let cave_count = count.sample(random);
    for _ in 0..cave_count {
        let x = f64::from(source.0 * 16 + random.next_int(16));
        let cy = f64::from(sample_height(y, random, ctx));
        let z = f64::from(source.1 * 16 + random.next_int(16));
        let horizontal_multiplier = f64::from(horizontal_radius_multiplier.sample(random));
        let vertical_multiplier = f64::from(vertical_radius_multiplier.sample(random));
        let start_vertical_multiplier = f64::from(start_vertical_radius_multiplier.sample(random));
        let floor = f64::from(floor_level.sample(random));
        let skip = move |xd: f64, yd: f64, zd: f64, _y: i32| {
            if yd <= floor {
                true
            } else {
                xd * xd + yd * yd + zd * zd >= 1.0
            }
        };
        let mut tunnels = 1;
        if random.next_int(4) == 0 {
            let y_scale = f64::from(room_vertical_radius_multiplier.sample(random));
            let room_thickness = 1.0 + random.next_float() * 6.0;
            let horizontal_radius = 1.5 + f64::from(sin(HALF_PI) * room_thickness);
            carve_ellipsoid(
                chunk,
                x + 1.0,
                cy,
                z,
                horizontal_radius,
                horizontal_radius * y_scale,
                mask,
                &skip,
            );
            tunnels += random.next_int(4);
        }
        for _ in 0..tunnels {
            let horizontal_rotation = random.next_float() * TWO_PI;
            let vertical_rotation = (random.next_float() - 0.5) / 4.0;
            let mut t = thickness.sample(random);
            if *weird_thickness_bias && random.next_int(10) == 0 {
                t *= random.next_float() * random.next_float() * 3.0 + 1.0;
            }
            let distance = max_distance - random.next_int(max_distance / 4);
            let seed = random.next_long();
            create_tunnel(
                chunk,
                seed,
                x,
                cy,
                z,
                horizontal_multiplier,
                vertical_multiplier,
                t,
                horizontal_rotation,
                vertical_rotation,
                0,
                distance,
                start_vertical_multiplier,
                mask,
                &skip,
            );
        }
    }
}

fn carve_canyon(
    carver: &Carver,
    ctx: Context,
    random: &mut Lcg,
    chunk: (i32, i32),
    source: (i32, i32),
    mask: &mut CarvingMask,
) {
    let Carver::Canyon {
        y,
        vertical_rotation,
        shape,
        ..
    } = carver
    else {
        return;
    };
    let max_distance = (4 * 2 - 1) * 16;
    let mut x = f64::from(source.0 * 16 + random.next_int(16));
    let mut cy = f64::from(sample_height(y, random, ctx));
    let mut z = f64::from(source.1 * 16 + random.next_int(16));
    let mut horizontal_rotation = random.next_float() * TWO_PI;
    let mut vertical = vertical_rotation.sample(random);
    let y_scale = f64::from(shape.y_scale.sample(random));
    let thickness = shape.thickness.sample(random);
    let distance = (max_distance as f32 * shape.distance_factor.sample(random)) as i32;
    let tunnel_seed = random.next_long();

    let mut random = Lcg::new(tunnel_seed);
    // `initWidthFactors`.
    let mut width_factors = vec![0.0f32; ctx.gen_depth as usize];
    let mut width_factor = 1.0f32;
    for (index, slot) in width_factors.iter_mut().enumerate() {
        if index == 0 || random.next_int(shape.width_smoothness) == 0 {
            width_factor = 1.0 + random.next_float() * random.next_float();
        }
        *slot = width_factor * width_factor;
    }
    let min_gen_y = ctx.min_gen_y;
    let skip = move |xd: f64, yd: f64, zd: f64, world_y: i32| {
        let index = (world_y - min_gen_y) as usize;
        (xd * xd + zd * zd) * f64::from(width_factors[index - 1]) + yd * yd / 6.0 >= 1.0
    };
    let mut y_rota = 0.0f32;
    let mut x_rota = 0.0f32;
    for current in 0..distance {
        let mut horizontal_radius =
            1.5 + f64::from(sin(current as f32 * PI / distance as f32) * thickness);
        let mut vertical_radius = horizontal_radius * y_scale;
        horizontal_radius *= f64::from(shape.horizontal_radius_factor.sample(&mut random));
        // `updateVerticalRadius`.
        let multiplier = 1.0 - (0.5 - current as f32 / distance as f32).abs() * 2.0;
        let factor =
            shape.vertical_radius_default_factor + shape.vertical_radius_center_factor * multiplier;
        vertical_radius =
            f64::from(factor) * vertical_radius * f64::from(random.between(0.75, 1.0));
        let xc = cos(vertical);
        let xs = sin(vertical);
        x += f64::from(cos(horizontal_rotation) * xc);
        cy += f64::from(xs);
        z += f64::from(sin(horizontal_rotation) * xc);
        vertical *= 0.7;
        vertical += x_rota * 0.05;
        horizontal_rotation += y_rota * 0.05;
        x_rota *= 0.8;
        y_rota *= 0.5;
        x_rota += (random.next_float() - random.next_float()) * random.next_float() * 2.0;
        y_rota += (random.next_float() - random.next_float()) * random.next_float() * 4.0;
        if random.next_int(4) != 0 {
            if !can_reach(chunk, x, z, current, distance, thickness) {
                return;
            }
            carve_ellipsoid(
                chunk,
                x,
                cy,
                z,
                horizontal_radius,
                vertical_radius,
                mask,
                &skip,
            );
        }
    }
}

/// The carving loop of `NoiseBasedChunkGenerator.generateCarvers`: every carver of every chunk
/// within 8 chunks may cut into `(chunk_x, chunk_z)`. `min_gen_y` and `gen_depth` are the
/// generator's `getMinGenY` / `getGenDepth`.
pub fn carve_chunk(
    carvers: &[Carver],
    seed: u64,
    chunk_x: i32,
    chunk_z: i32,
    min_gen_y: i32,
    gen_depth: i32,
) -> CarvingMask {
    let ctx = Context {
        min_gen_y,
        gen_depth,
    };
    let max_y = min_gen_y + gen_depth - 1 - 7;
    let mut mask = CarvingMask::new(min_gen_y + 1, max_y);
    if carvers.is_empty() {
        return mask;
    }
    let mut random = Lcg::new(0);
    for dx in -8..=8 {
        for dz in -8..=8 {
            let source = (chunk_x + dx, chunk_z + dz);
            for (index, carver) in carvers.iter().enumerate() {
                random.set_large_feature_seed(seed as i64 + index as i64, source.0, source.1);
                if random.next_float() <= carver.probability() {
                    match carver {
                        Carver::Cave { .. } => carve_cave(
                            carver,
                            ctx,
                            &mut random,
                            (chunk_x, chunk_z),
                            source,
                            &mut mask,
                        ),
                        Carver::Canyon { .. } => carve_canyon(
                            carver,
                            ctx,
                            &mut random,
                            (chunk_x, chunk_z),
                            source,
                            &mut mask,
                        ),
                    }
                }
            }
        }
    }
    mask
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_legacy_random_matches_java_util_random() {
        // `new java.util.Random(0).nextLong()`.
        assert_eq!(Lcg::new(0).next_long(), -4_962_768_465_676_381_896);
    }

    #[test]
    fn very_biased_to_bottom_stays_in_range_and_prefers_low_values() {
        let provider = Int::VeryBiasedToBottom(0, 14);
        let mut random = Lcg::new(7);
        let samples: Vec<i32> = (0..2000).map(|_| provider.sample(&mut random)).collect();
        assert!(samples.iter().all(|n| (0..=14).contains(n)));
        let low = samples.iter().filter(|&&n| n < 4).count();
        assert!(low > samples.len() / 2);
    }

    #[test]
    fn carving_is_deterministic_and_cuts_something_in_a_busy_area() {
        let cave = serde_json::json!({
            "type": "minecraft:cave", "count": 10, "floor_level": -0.7,
            "horizontal_radius_multiplier": 1.0, "probability": 1.0,
            "room_vertical_radius_multiplier": 0.5, "start_vertical_radius_multiplier": 5.0,
            "thickness": {"type": "minecraft:trapezoid", "max": 6.0, "min": 0.0, "plateau": 2.0},
            "vertical_radius_multiplier": 1.0,
            "y": {"min_inclusive": {"absolute": 0}, "max_inclusive": {"below_top": 1}}
        });
        let carvers = vec![Carver::parse(&cave).unwrap()];
        let a = carve_chunk(&carvers, 777, 3, -2, 0, 128);
        let b = carve_chunk(&carvers, 777, 3, -2, 0, 128);
        assert!(!a.is_empty());
        assert_eq!(a.bits, b.bits);
        assert_eq!(a.min_y(), 1);
        assert_eq!(a.max_y(), 120);
        let c = carve_chunk(&carvers, 778, 3, -2, 0, 128);
        assert_ne!(a.bits, c.bits);
    }

    #[test]
    fn anchors_resolve_like_the_server() {
        assert_eq!(Anchor::AboveBottom(8).resolve(-64, 384), -56);
        assert_eq!(Anchor::BelowTop(1).resolve(0, 128), 126);
        assert_eq!(Anchor::Absolute(180).resolve(-64, 384), 180);
    }
}
