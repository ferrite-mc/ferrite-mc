//! Property test: after every edit (or batch of edits) `block_changed` must leave the engine in
//! exactly the state a fresh full `relight` of the final world produces: every sky and block
//! light value, the stored section variant (what the server sends to clients), and the pending
//! border-edge set.

use ferrite_light::{LightBlockView, LightEngine, LightKind, NibbleArray};
use std::collections::HashMap;

const NAMES: [&str; 12] = [
    "air",
    "stone",
    "dirt",
    "water",
    "oak_leaves",
    "glowstone",
    "torch",
    "glass",
    "oak_slab",
    "ice",
    "lava",
    "cobweb",
];

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as u32
    }
    fn below(&mut self, n: u32) -> u32 {
        self.next() % n
    }
}

struct World {
    seed: u32,
    shape: u8,
    states: Vec<u16>,
    edits: HashMap<(i32, i32, i32), u16>,
    unloaded: Vec<(i32, i32)>,
    min_y: i32,
    height: i32,
}

impl World {
    fn new(seed: u32, shape: u8, unloaded: Vec<(i32, i32)>, min_y: i32, height: i32) -> Self {
        Self {
            seed,
            shape,
            states: NAMES
                .iter()
                .map(|n| ferrite_data::blocks::default_state(n).unwrap())
                .collect(),
            edits: HashMap::new(),
            unloaded,
            min_y,
            height,
        }
    }
    fn hash(&self, x: i32, y: i32, z: i32) -> u32 {
        let mut h = self.seed
            ^ (x as u32).wrapping_mul(0x9e37_79b1)
            ^ (y as u32).wrapping_mul(0x85eb_ca6b)
            ^ (z as u32).wrapping_mul(0xc2b2_ae35);
        h ^= h >> 15;
        h = h.wrapping_mul(0x2c1b_3c6d);
        h ^ (h >> 12)
    }
    fn named(&self, name: &str) -> u16 {
        self.states[NAMES.iter().position(|n| *n == name).unwrap()]
    }
    fn block(&self, x: i32, y: i32, z: i32) -> u16 {
        if let Some(&s) = self.edits.get(&(x, y, z)) {
            return s;
        }
        if y < self.min_y || y >= self.min_y + self.height {
            return 0;
        }
        let h = self.hash(x, y, z);
        match self.shape {
            1 => {
                let ravine = (x + 2 * z).rem_euclid(19) < 2 || (3 * x - z).rem_euclid(23) < 2;
                if y < self.min_y + 2 {
                    return self.named("stone");
                }
                if y < 70 {
                    if ravine {
                        return match h % 61 {
                            0 => self.named("torch"),
                            1 => self.named("glowstone"),
                            _ => 0,
                        };
                    }
                    return self.named("stone");
                }
                if y < 73 && !ravine && h.is_multiple_of(5) {
                    return self.named("oak_leaves");
                }
                0
            }
            2 => {
                let dist = (x - 8).abs().max((z - 8).abs());
                let floor = if dist < 40 { 30 } else { 60 };
                if y < floor {
                    return self.named("stone");
                }
                if y < 52 && dist < 40 {
                    return self.named("water");
                }
                if y == 52 && dist < 40 {
                    return match h % 13 {
                        0 => self.named("glowstone"),
                        1 => self.named("torch"),
                        2 => self.named("ice"),
                        _ => 0,
                    };
                }
                if y == 53 && h.is_multiple_of(29) {
                    return self.named("lava");
                }
                0
            }
            3 => {
                let island = (x.rem_euclid(24) - 12).pow(2) + (z.rem_euclid(24) - 12).pow(2) < 60;
                let band = (x / 24 + z / 24).rem_euclid(3) * 8;
                if island && y == 20 + band {
                    return self.named("stone");
                }
                if island && y == 21 + band && h.is_multiple_of(7) {
                    return self.named("glass");
                }
                if y == 88 && h.is_multiple_of(53) {
                    return self.named("glowstone");
                }
                0
            }
            _ => {
                let ground = 40
                    + ((x.wrapping_mul(7) ^ z.wrapping_mul(13)).rem_euclid(9))
                    + (x / 11 + z / 7).rem_euclid(5);
                if y < ground {
                    if (x * x + z * z + y * 3).rem_euclid(53) < 7 {
                        return 0;
                    }
                    if h.is_multiple_of(97) {
                        return self.named("glowstone");
                    }
                    return self.named("stone");
                }
                if y < 44 {
                    return self.named("water");
                }
                if (y == ground + 6 || y == ground + 7) && (x + z).rem_euclid(5) < 3 {
                    return self.named("stone");
                }
                if y > ground + 9 && y < ground + 12 && h.is_multiple_of(4) {
                    return self.named("oak_leaves");
                }
                match h % 211 {
                    0 => self.named("torch"),
                    1 => self.named("glass"),
                    2 => self.named("oak_slab"),
                    3 => self.named("ice"),
                    4 => self.named("lava"),
                    5 => self.named("cobweb"),
                    _ => 0,
                }
            }
        }
    }
    fn section_all(&self, cx: i32, cz: i32, sy: usize, pred: impl Fn(u16) -> bool) -> bool {
        let base = self.min_y + sy as i32 * 16;
        (0..16).all(|ly| {
            (0..16)
                .all(|lz| (0..16).all(|lx| pred(self.block(cx * 16 + lx, base + ly, cz * 16 + lz))))
        })
    }
}

impl LightBlockView for World {
    fn state(&self, x: i32, y: i32, z: i32) -> u16 {
        self.block(x, y, z)
    }
    fn is_chunk_loaded(&self, cx: i32, cz: i32) -> bool {
        !self.unloaded.contains(&(cx, cz))
    }
    fn section_is_empty(&self, cx: i32, cz: i32, sy: usize) -> bool {
        self.section_all(cx, cz, sy, |s| s == 0)
    }
    fn section_is_opaque(&self, cx: i32, cz: i32, sy: usize) -> bool {
        let stone = self.named("stone");
        self.section_all(cx, cz, sy, |s| s == stone)
    }
}

/// What the server sends for a section: Null and Zero both become an empty section.
fn wire(a: Option<&NibbleArray>) -> String {
    match a {
        None => "none".into(),
        Some(NibbleArray::Null | NibbleArray::Zero) => "empty".into(),
        Some(NibbleArray::Full) => "full".into(),
        Some(NibbleArray::Data(d)) => format!("data{:?}", &d[..]),
    }
}

/// Compares every light value, the client-visible section data and the pending edges.
fn compare(inc: &LightEngine, fresh: &LightEngine, w: &World, what: &str) -> Result<(), String> {
    for x in -16..32 {
        for z in -16..32 {
            for y in w.min_y - 16..w.min_y + w.height + 16 {
                for kind in [LightKind::Sky, LightKind::Block] {
                    let a = inc.get(kind, x, y, z);
                    let b = fresh.get(kind, x, y, z);
                    if a != b {
                        return Err(format!("{what}: {kind:?} at {x},{y},{z}: {a:?} vs {b:?}"));
                    }
                }
            }
        }
    }
    for cx in -1..=1 {
        for cz in -1..=1 {
            for sy in -1..=(w.height / 16) {
                for kind in [LightKind::Sky, LightKind::Block] {
                    let a = wire(inc.section(kind, cx, sy, cz));
                    let b = wire(fresh.section(kind, cx, sy, cz));
                    if a != b {
                        return Err(format!("{what}: wire {kind:?} section {cx},{sy},{cz}"));
                    }
                }
            }
        }
    }
    // The incremental engine accumulates pending edges until they are taken, while a relight
    // starts from an empty set, so the guarantee is that nothing a relight would report is lost.
    if !fresh.pending_edges().is_subset(inc.pending_edges()) {
        return Err(format!(
            "{what}: pending {:?} misses {:?}",
            inc.pending_edges(),
            fresh.pending_edges()
        ));
    }
    Ok(())
}

/// Random edit class: returns a position and a state.
fn random_edit(w: &World, rng: &mut Rng) -> ((i32, i32, i32), u16) {
    let border = [-17, -16, -15, -1, 0, 1, 14, 15, 16, 17, 31, 32];
    let pick = |rng: &mut Rng| -> i32 {
        match rng.below(3) {
            0 => border[rng.below(border.len() as u32) as usize],
            _ => rng.below(48) as i32 - 16,
        }
    };
    let x = pick(rng);
    let z = pick(rng);
    let y = match rng.below(4) {
        // Around the surface and the sky-column boundary.
        0 => 36 + rng.below(30) as i32,
        // High above the terrain: closes or opens sky.
        1 => w.min_y + w.height - 1 - rng.below(8) as i32,
        // Section boundaries.
        2 => {
            w.min_y + (rng.below(w.height as u32 / 16) as i32) * 16 + [0, 15][rng.below(2) as usize]
        }
        _ => w.min_y + rng.below(w.height as u32) as i32,
    };
    let name = NAMES[rng.below(NAMES.len() as u32) as usize];
    ((x, y, z), w.named(name))
}

fn run_case(seed: u64, shape: u8, batch: bool, tall: bool) -> Result<(), String> {
    let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let mut unloaded = Vec::new();
    for dx in -1..=1 {
        for dz in -1..=1 {
            if (dx, dz) != (0, 0) && rng.below(4) == 0 {
                unloaded.push((dx, dz));
            }
        }
    }
    let (min_y, height, lo, hi) = if tall {
        (-64, 384, -4, 19)
    } else {
        (0, 96, 0, 5)
    };
    let mut w = World::new(seed as u32, shape, unloaded, min_y, height);
    let mut inc = LightEngine::new(0, 0, lo, hi, true);
    let mut fresh = LightEngine::new(0, 0, lo, hi, true);
    inc.relight(&w);
    let steps = if tall { 6 } else { 24 };
    for step in 0..steps {
        let count = if batch { 1 + rng.below(12) } else { 1 };
        let mut positions = Vec::new();
        for _ in 0..count {
            let (pos, state) = random_edit(&w, &mut rng);
            w.edits.insert(pos, state);
            positions.push(pos);
            // Cancelling edit pair in the same tick.
            if batch && rng.below(6) == 0 {
                let back = w.hash(pos.0, pos.1, pos.2) as usize % NAMES.len();
                w.edits.insert(pos, w.states[back]);
                w.edits.insert(pos, state);
            }
        }
        for &(x, y, z) in &positions {
            inc.block_changed(&w, x, y, z);
        }
        fresh.relight(&w);
        compare(
            &inc,
            &fresh,
            &w,
            &format!("seed {seed} shape {shape} batch {batch} tall {tall} step {step}"),
        )?;
    }
    Ok(())
}

fn sweep(batch: bool, tall: bool, seeds: u64) {
    let mut failures = Vec::new();
    for seed in 1..=seeds {
        for shape in 0..4u8 {
            if let Err(e) = run_case(seed, shape, batch, tall) {
                failures.push(e);
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} diverging cases, first: {}",
        failures.len(),
        failures[0]
    );
}

#[test]
fn single_edits_match_a_fresh_relight() {
    sweep(false, false, 40);
}

#[test]
fn batched_edits_match_a_fresh_relight() {
    sweep(true, false, 40);
}

#[test]
fn tall_world_edits_match_a_fresh_relight() {
    sweep(false, true, 3);
    sweep(true, true, 3);
}
