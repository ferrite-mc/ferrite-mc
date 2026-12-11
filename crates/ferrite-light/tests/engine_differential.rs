//! Differential test of the light engine against a frozen copy of its previous implementation
//! (`tests/old_engine`): every light value, the pending-edge set and the behaviour of a reused,
//! recentred engine must be identical over varied synthetic terrain (caves, overhangs, water and
//! leaf attenuation, sky columns, emitters, shaped blocks, unloaded neighbours) and edit streams.

#[path = "old_engine/mod.rs"]
#[allow(dead_code)]
mod old;

use ferrite_light as new;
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

struct World {
    seed: u32,
    /// 0 rolling hills, 1 deep ravines, 2 large water basin with surface emitters, 3 sparse
    /// floating islands over a tall empty column.
    shape: u8,
    states: Vec<u16>,
    edits: HashMap<(i32, i32, i32), u16>,
    unloaded: Vec<(i32, i32)>,
    min_y: i32,
    height: i32,
}

impl World {
    fn hash(&self, x: i32, y: i32, z: i32) -> u32 {
        let mut h = self.seed
            ^ (x as u32).wrapping_mul(0x9e37_79b1)
            ^ (y as u32).wrapping_mul(0x85eb_ca6b)
            ^ (z as u32).wrapping_mul(0xc2b2_ae35);
        h ^= h >> 15;
        h = h.wrapping_mul(0x2c1b_3c6d);
        h ^= h >> 12;
        h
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
        match self.shape {
            1 => return self.ravines(x, y, z),
            2 => return self.basin(x, y, z),
            3 => return self.islands(x, y, z),
            _ => {}
        }
        // Rolling surface with a plateau, overhangs, caves, water pools and trees.
        let ground = 40
            + ((x.wrapping_mul(7) ^ z.wrapping_mul(13)).rem_euclid(9))
            + (x / 11 + z / 7).rem_euclid(5);
        let h = self.hash(x, y, z);
        if y < ground {
            if (x * x + z * z + y * 3).rem_euclid(53) < 7 {
                return 0; // cave pocket
            }
            if h.is_multiple_of(97) {
                return self.named("glowstone");
            }
            return self.named("stone");
        }
        if y < 44 && y >= ground {
            return self.named("water");
        }
        // Overhang ledge above a shaft.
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
    /// Flat plateau cut by narrow ravines down to bedrock with emitters on their walls.
    fn ravines(&self, x: i32, y: i32, z: i32) -> u16 {
        let h = self.hash(x, y, z);
        let ravine = (x + 2 * z).rem_euclid(19) < 2 || (3 * x - z).rem_euclid(23) < 2;
        if y < 2 {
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
    /// A broad basin filled with water up to y = 52 with glowstone and torches at water level.
    fn basin(&self, x: i32, y: i32, z: i32) -> u16 {
        let h = self.hash(x, y, z);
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
    /// Floating islands with glass roofs over otherwise empty sections.
    fn islands(&self, x: i32, y: i32, z: i32) -> u16 {
        let h = self.hash(x, y, z);
        let island = (x.rem_euclid(24) - 12).pow(2) + (z.rem_euclid(24) - 12).pow(2) < 60;
        if island && y == 20 + (x / 24 + z / 24).rem_euclid(3) * 8 {
            return self.named("stone");
        }
        if island && y == 21 + (x / 24 + z / 24).rem_euclid(3) * 8 && h.is_multiple_of(7) {
            return self.named("glass");
        }
        if y == 88 && h.is_multiple_of(53) {
            return self.named("glowstone");
        }
        0
    }
    fn is_loaded(&self, cx: i32, cz: i32) -> bool {
        !self.unloaded.contains(&(cx, cz))
    }
    fn section_all(&self, cx: i32, cz: i32, sy: usize, pred: impl Fn(u16) -> bool) -> bool {
        let base = self.min_y + sy as i32 * 16;
        (0..16).all(|ly| {
            (0..16)
                .all(|lz| (0..16).all(|lx| pred(self.block(cx * 16 + lx, base + ly, cz * 16 + lz))))
        })
    }
}

impl old::LightBlockView for World {
    fn state(&self, x: i32, y: i32, z: i32) -> u16 {
        self.block(x, y, z)
    }
    fn is_chunk_loaded(&self, cx: i32, cz: i32) -> bool {
        self.is_loaded(cx, cz)
    }
    fn section_is_empty(&self, cx: i32, cz: i32, sy: usize) -> bool {
        self.section_all(cx, cz, sy, |s| s == 0)
    }
    fn section_is_opaque(&self, cx: i32, cz: i32, sy: usize) -> bool {
        let stone = self.named("stone");
        self.section_all(cx, cz, sy, |s| s == stone)
    }
}
impl new::LightBlockView for World {
    fn state(&self, x: i32, y: i32, z: i32) -> u16 {
        self.block(x, y, z)
    }
    fn is_chunk_loaded(&self, cx: i32, cz: i32) -> bool {
        self.is_loaded(cx, cz)
    }
    fn section_is_empty(&self, cx: i32, cz: i32, sy: usize) -> bool {
        self.section_all(cx, cz, sy, |s| s == 0)
    }
    fn section_is_opaque(&self, cx: i32, cz: i32, sy: usize) -> bool {
        let stone = self.named("stone");
        self.section_all(cx, cz, sy, |s| s == stone)
    }
}

fn assert_same(
    old: &old::LightEngine,
    new: &new::LightEngine,
    world: &World,
    center: (i32, i32),
    what: &str,
) {
    for x in center.0 * 16 - 16..center.0 * 16 + 32 {
        for z in center.1 * 16 - 16..center.1 * 16 + 32 {
            for y in world.min_y - 16..world.min_y + world.height + 16 {
                let a = old.get(old::LightKind::Sky, x, y, z);
                let b = new.get(new::LightKind::Sky, x, y, z);
                assert_eq!(a, b, "{what}: sky at {x},{y},{z}");
                let a = old.get(old::LightKind::Block, x, y, z);
                let b = new.get(new::LightKind::Block, x, y, z);
                assert_eq!(a, b, "{what}: block light at {x},{y},{z}");
            }
        }
    }
    // The storage variant (null, zero, full, data) must match too: a uniform section stored as
    // data would be a regression even if every value agreed.
    for cx in center.0 - 1..=center.0 + 1 {
        for cz in center.1 - 1..=center.1 + 1 {
            for sy in -1..=(world.height / 16) {
                let a = old.section(old::LightKind::Sky, cx, sy, cz);
                let b = new.section(new::LightKind::Sky, cx, sy, cz);
                assert_eq!(
                    format!("{a:?}"),
                    format!("{b:?}"),
                    "{what}: sky variant {cx},{sy},{cz}"
                );
                let a = old.section(old::LightKind::Block, cx, sy, cz);
                let b = new.section(new::LightKind::Block, cx, sy, cz);
                assert_eq!(
                    format!("{a:?}"),
                    format!("{b:?}"),
                    "{what}: block variant {cx},{sy},{cz}"
                );
            }
        }
    }
    assert_eq!(
        old.pending_edges(),
        new.pending_edges(),
        "{what}: pending edges"
    );
}

fn world(seed: u32, unloaded: Vec<(i32, i32)>) -> World {
    shaped_world(seed, 0, unloaded)
}

fn shaped_world(seed: u32, shape: u8, unloaded: Vec<(i32, i32)>) -> World {
    World {
        seed,
        shape,
        states: NAMES
            .iter()
            .map(|n| ferrite_data::blocks::default_state(n).unwrap())
            .collect(),
        edits: HashMap::new(),
        unloaded,
        min_y: 0,
        height: 96,
    }
}

#[test]
fn relight_and_edits_match_the_previous_engine() {
    let unloaded_sets: [Vec<(i32, i32)>; 4] = [
        vec![],
        vec![(-1, 0)],
        vec![(1, 1), (-1, -1), (0, 1)],
        vec![
            (-1, -1),
            (0, -1),
            (1, -1),
            (-1, 0),
            (1, 0),
            (-1, 1),
            (0, 1),
            (1, 1),
        ],
    ];
    for (case, unloaded) in unloaded_sets.into_iter().enumerate() {
        for seed in 0..3u32 {
            let seed = seed * 7919 + case as u32;
            let mut w = world(seed, unloaded.clone());
            let mut old = old::LightEngine::new(0, 0, 0, 5, true);
            let mut new = new::LightEngine::new(0, 0, 0, 5, true);
            old.relight(&w);
            new.relight(&w);
            assert_same(
                &old,
                &new,
                &w,
                (0, 0),
                &format!("case {case} seed {seed} relight"),
            );
            // Edits: place and remove emitters, blockers and water at random positions.
            for step in 0..12 {
                let h = w.hash(step, case as i32, seed as i32);
                let x = (h % 40) as i32 - 12;
                let z = ((h >> 8) % 40) as i32 - 12;
                let y = ((h >> 16) % 90) as i32;
                let name = NAMES[((h >> 5) % NAMES.len() as u32) as usize];
                let state = w.named(name);
                w.edits.insert((x, y, z), state);
                old::LightEngine::block_changed(&mut old, &w, x, y, z);
                new::LightEngine::block_changed(&mut new, &w, x, y, z);
                assert_same(
                    &old,
                    &new,
                    &w,
                    (0, 0),
                    &format!("case {case} seed {seed} edit {step}"),
                );
            }
            // Reused engine moved to another centre: the stored section-state caches must not
            // change the result.
            w.edits.clear();
            for center in [(1, 0), (0, -1), (0, 0)] {
                old.recenter(center.0, center.1);
                new.recenter(center.0, center.1);
                old.relight(&w);
                new.relight(&w);
                assert_same(
                    &old,
                    &new,
                    &w,
                    center,
                    &format!("case {case} seed {seed} recenter {center:?}"),
                );
            }
        }
    }
}

fn pair(w: &World) -> (old::LightEngine, new::LightEngine) {
    let _ = w;
    (
        old::LightEngine::new(0, 0, 0, 5, true),
        new::LightEngine::new(0, 0, 0, 5, true),
    )
}

fn edit(w: &mut World, old: &mut old::LightEngine, new: &mut new::LightEngine, h: u32) {
    let x = (h % 44) as i32 - 14;
    let z = ((h >> 8) % 44) as i32 - 14;
    let y = ((h >> 16) % 96) as i32;
    let name = NAMES[((h >> 5) % NAMES.len() as u32) as usize];
    let state = w.named(name);
    w.edits.insert((x, y, z), state);
    old::LightEngine::block_changed(old, w, x, y, z);
    new::LightEngine::block_changed(new, w, x, y, z);
}

#[test]
fn terrain_shapes_relight_and_edit_identically() {
    for shape in 1..=3u8 {
        for (case, unloaded) in [vec![], vec![(1, 0), (0, 1)], vec![(-1, -1)]]
            .into_iter()
            .enumerate()
        {
            for seed in 0..2u32 {
                let mut w = shaped_world(seed * 31 + 5, shape, unloaded.clone());
                let (mut old, mut new) = pair(&w);
                old.relight(&w);
                new.relight(&w);
                let tag = format!("shape {shape} case {case} seed {seed}");
                assert_same(&old, &new, &w, (0, 0), &format!("{tag} relight"));
                for step in 0..16u32 {
                    let h = w.hash(step as i32, shape as i32, case as i32 + seed as i32);
                    edit(&mut w, &mut old, &mut new, h);
                    assert_same(&old, &new, &w, (0, 0), &format!("{tag} edit {step}"));
                }
            }
        }
    }
}

/// Many edits in a row on one engine: the working buffers must fold back every time, including
/// edits that cancel out (a section returning to a uniform array) and no-op edits.
#[test]
fn long_edit_streams_match_and_cancelling_edits_compact() {
    for shape in 0..=3u8 {
        let mut w = shaped_world(99 + u32::from(shape), shape, vec![(0, 1)]);
        let (mut old, mut new) = pair(&w);
        old.relight(&w);
        new.relight(&w);
        for step in 0..60u32 {
            let h = w.hash(step as i32 * 3, 17, shape as i32);
            edit(&mut w, &mut old, &mut new, h);
            if step % 20 == 19 {
                assert_same(
                    &old,
                    &new,
                    &w,
                    (0, 0),
                    &format!("shape {shape} step {step}"),
                );
            }
        }
        // Place then remove the same emitter: light must return to exactly the same arrays.
        let (x, y, z) = (5, 60, 5);
        let before = w.block(x, y, z);
        for state in [w.named("glowstone"), before] {
            w.edits.insert((x, y, z), state);
            old::LightEngine::block_changed(&mut old, &w, x, y, z);
            new::LightEngine::block_changed(&mut new, &w, x, y, z);
            assert_same(&old, &new, &w, (0, 0), &format!("shape {shape} round trip"));
        }
    }
}

/// A reused engine walking over many chunks, relit and edited at each one.
#[test]
fn chunk_sequence_with_one_reused_engine_matches() {
    for shape in 0..=3u8 {
        let mut w = shaped_world(7 + u32::from(shape), shape, vec![]);
        let (mut old, mut new) = pair(&w);
        for (n, center) in [
            (0, 0),
            (1, 0),
            (1, 1),
            (0, 1),
            (-1, 1),
            (-1, 0),
            (-2, -1),
            (0, 0),
        ]
        .into_iter()
        .enumerate()
        {
            old.recenter(center.0, center.1);
            new.recenter(center.0, center.1);
            old.relight(&w);
            new.relight(&w);
            let tag = format!("shape {shape} stop {n} {center:?}");
            assert_same(&old, &new, &w, center, &format!("{tag} relight"));
            for step in 0..4u32 {
                let h = w.hash(n as i32, step as i32, shape as i32 + 3);
                let x = center.0 * 16 + (h % 32) as i32 - 8;
                let z = center.1 * 16 + ((h >> 8) % 32) as i32 - 8;
                let y = ((h >> 16) % 96) as i32;
                let name = NAMES[((h >> 5) % NAMES.len() as u32) as usize];
                let state = w.named(name);
                w.edits.insert((x, y, z), state);
                old::LightEngine::block_changed(&mut old, &w, x, y, z);
                new::LightEngine::block_changed(&mut new, &w, x, y, z);
                assert_same(&old, &new, &w, center, &format!("{tag} edit {step}"));
            }
        }
    }
}

/// Neighbours start unloaded (light stops at the border and records pending edges), then load;
/// the recheck must produce identical light and identical pending sets at every stage.
#[test]
fn unloaded_then_loaded_neighbours_match() {
    for shape in 0..=3u8 {
        let all: Vec<(i32, i32)> = (-1..=1)
            .flat_map(|x| (-1..=1).map(move |z| (x, z)))
            .filter(|&c| c != (0, 0))
            .collect();
        let mut w = shaped_world(41 + u32::from(shape), shape, all.clone());
        let (mut old, mut new) = pair(&w);
        old.relight(&w);
        new.relight(&w);
        assert_same(&old, &new, &w, (0, 0), &format!("shape {shape} isolated"));
        assert_eq!(old.take_pending_edges(), new.take_pending_edges());
        for (stage, loaded) in all.iter().enumerate() {
            w.unloaded.retain(|c| c != loaded);
            old.check_edges(&w);
            new.check_edges(&w);
            assert_same(
                &old,
                &new,
                &w,
                (0, 0),
                &format!("shape {shape} loaded {loaded:?} (stage {stage})"),
            );
            let h = w.hash(stage as i32, 5, shape as i32);
            edit(&mut w, &mut old, &mut new, h);
            assert_same(
                &old,
                &new,
                &w,
                (0, 0),
                &format!("shape {shape} edit after {stage}"),
            );
        }
    }
}
