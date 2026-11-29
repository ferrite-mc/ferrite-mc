//! Start positions and piece boxes of the template-piece structures that are not jigsaw
//! structures: nether fossils and ruined portals, after vanilla `NetherFossilStructure`,
//! `NetherFossilPieces`, `RuinedPortalStructure` and `StructureTemplate.getBoundingBox`.

use super::fortress::Legacy;
use super::{Arc, Dimension, HashMap, RustGenerator};

/// `StructureTemplate.transform` for the mirror `NONE` / `FRONT_BACK` and the four rotations.
fn transform(p: [i32; 3], front_back: bool, rotation: u8, pivot: [i32; 2]) -> [i32; 3] {
    let (mut x, y, z) = (p[0], p[1], p[2]);
    if front_back {
        x = -x;
    }
    let [px, pz] = pivot;
    match rotation & 3 {
        // CLOCKWISE_90
        1 => [px + pz - z, y, pz - px + x],
        // CLOCKWISE_180
        2 => [px + px - x, y, pz + pz - z],
        // COUNTERCLOCKWISE_90
        3 => [px - pz + z, y, px + pz - x],
        _ => [x, y, z],
    }
}

/// `StructureTemplate.getBoundingBox(position, rotation, pivot, mirror)`.
fn template_box(
    size: [i32; 3],
    position: [i32; 3],
    rotation: u8,
    front_back: bool,
    pivot: [i32; 2],
) -> [i32; 6] {
    let a = transform([0, 0, 0], front_back, rotation, pivot);
    let b = transform(
        [size[0] - 1, size[1] - 1, size[2] - 1],
        front_back,
        rotation,
        pivot,
    );
    [
        a[0].min(b[0]) + position[0],
        a[1].min(b[1]) + position[1],
        a[2].min(b[2]) + position[2],
        a[0].max(b[0]) + position[0],
        a[1].max(b[1]) + position[1],
        a[2].max(b[2]) + position[2],
    ]
}

/// A chunk's raw block ids, cached for the base-column reads of structure placement.
type Columns = std::sync::Mutex<HashMap<(u64, u8, i32, i32), Arc<(i32, Vec<u16>)>>>;

impl RustGenerator {
    /// `ChunkGenerator.getBaseColumn(x, z).getBlock(y)`: the generated block id at a position.
    pub(super) fn base_block(&self, dimension: Dimension, x: i32, y: i32, z: i32) -> u16 {
        static CACHE: std::sync::OnceLock<Columns> = std::sync::OnceLock::new();
        let (cx, cz) = (x.div_euclid(16), z.div_euclid(16));
        let key = (self.seed, dimension as u8, cx, cz);
        let hit = CACHE
            .get_or_init(Default::default)
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .get(&key)
            .cloned();
        let chunk = hit.unwrap_or_else(|| {
            let mut raw = Vec::new();
            let (chunk, _) = self
                .generator_for(dimension)
                .generate_chunk_into_u16(cx, cz, &mut raw);
            let value = Arc::new((chunk.min_y(), raw));
            let mut cache = CACHE
                .get_or_init(Default::default)
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            if cache.len() > 128 {
                cache.clear();
            }
            cache.insert(key, Arc::clone(&value));
            value
        });
        let index = (y - chunk.0) * 256 + z.rem_euclid(16) * 16 + x.rem_euclid(16);
        usize::try_from(index)
            .ok()
            .and_then(|i| chunk.1.get(i).copied())
            .unwrap_or(self.deco.air as u16)
    }

    /// `NetherFossilStructure.findGenerationPoint` and the piece it adds: the start position
    /// and the piece box, for the structure whose start chunk is `(cx, cz)`.
    pub(super) fn nether_fossil(&self, cx: i32, cz: i32) -> Option<([i32; 3], [i32; 6])> {
        let dimension = Dimension::Nether;
        let mut random = Legacy::large_feature_seed(self.seed as i64, cx, cz);
        let x = cx * 16 + random.next_int(16);
        let z = cz * 16 + random.next_int(16);
        let settings = &self.generator_for(dimension).settings;
        let sea = settings.sea_level;
        let top = settings.min_y + settings.gen_height - 1 - 2;
        let mut y = 32 + random.next_int(top - 32 + 1);
        let (air, water, lava) = (
            self.deco.air as u16,
            self.deco.water as u16,
            self.deco.lava as u16,
        );
        while y > sea {
            let current = self.base_block(dimension, x, y, z);
            y -= 1;
            let below = self.base_block(dimension, x, y, z);
            if current == air && below != air && below != water && below != lava {
                break;
            }
        }
        if y <= sea {
            return None;
        }
        // `NetherFossilPieces.addPieces`: a random rotation, then one of the 14 fossils.
        let rotation = random.next_int(4) as u8;
        let fossil = random.next_int(14) + 1;
        let size = self
            .assembly
            .template_size(&format!("nether_fossils/fossil_{fossil}"))?;
        let position = [x, y, z];
        Some((
            position,
            template_box(size, position, rotation, false, [0, 0]),
        ))
    }

    /// `RuinedPortalStructure.findGenerationPoint`: the start position and the piece box of the
    /// ruined portal structure `id` whose start chunk is `(cx, cz)`.
    pub(super) fn ruined_portal(
        &self,
        dimension: Dimension,
        id: &str,
        cx: i32,
        cz: i32,
    ) -> Option<([i32; 3], [i32; 6])> {
        struct Setup {
            placement: String,
            air_pocket: f32,
            weight: f32,
        }
        let short = id.strip_prefix("minecraft:").unwrap_or(id);
        let json = self.assembly.structure_json(short)?;
        let setups: Vec<Setup> = json["setups"]
            .as_array()?
            .iter()
            .map(|s| Setup {
                placement: s["placement"]
                    .as_str()
                    .unwrap_or("on_land_surface")
                    .to_owned(),
                air_pocket: s["air_pocket_probability"].as_f64().unwrap_or(0.0) as f32,
                weight: s["weight"].as_f64().unwrap_or(1.0) as f32,
            })
            .collect();
        let mut random = Legacy::large_feature_seed(self.seed as i64, cx, cz);
        let setup = if setups.len() > 1 {
            let mut total = 0.0f32;
            for s in &setups {
                total += s.weight;
            }
            let mut pick = random.next_float();
            let mut chosen = None;
            for s in &setups {
                pick -= s.weight / total;
                if pick < 0.0 {
                    chosen = Some(s);
                    break;
                }
            }
            chosen?
        } else {
            setups.first()?
        };
        let air_pocket = if setup.air_pocket == 0.0 {
            false
        } else if setup.air_pocket == 1.0 {
            true
        } else {
            random.next_float() < setup.air_pocket
        };
        let template = if random.next_float() < 0.05 {
            format!("ruined_portal/giant_portal_{}", random.next_int(3) + 1)
        } else {
            format!("ruined_portal/portal_{}", random.next_int(10) + 1)
        };
        let size = self.assembly.template_size(&template)?;
        let rotation = random.next_int(4) as u8;
        let front_back = random.next_float() >= 0.5;
        let pivot = [size[0] / 2, size[2] / 2];
        let base = [cx * 16, 0, cz * 16];
        let bounds = template_box(size, base, rotation, front_back, pivot);
        let center_x = bounds[0] + (bounds[3] - bounds[0] + 1) / 2;
        let center_z = bounds[2] + (bounds[5] - bounds[2] + 1) / 2;
        let ocean_floor = setup.placement == "on_ocean_floor";
        let surface_y = || self.base_height(dimension, center_x, center_z, ocean_floor) - 1;
        let span = bounds[4] - bounds[1] + 1;
        let min_y = self.generator_for(dimension).settings.min_y + 15;
        let between = |random: &mut Legacy, lo: i32, hi: i32| random.next_int(hi - lo + 1) + lo;
        let interval = |random: &mut Legacy, lo: i32, hi: i32| {
            if lo < hi { between(random, lo, hi) } else { hi }
        };
        let start_y = match setup.placement.as_str() {
            "in_nether" => {
                if air_pocket {
                    between(&mut random, 32, 100)
                } else if random.next_float() < 0.5 {
                    between(&mut random, 27, 29)
                } else {
                    between(&mut random, 29, 100)
                }
            }
            "in_mountain" => interval(&mut random, 70, surface_y() - span),
            "underground" => interval(&mut random, min_y, surface_y() - span),
            "partly_buried" => surface_y() - span + between(&mut random, 2, 8),
            _ => surface_y(),
        };
        let corners = [
            (bounds[0], bounds[2]),
            (bounds[3], bounds[2]),
            (bounds[0], bounds[5]),
            (bounds[3], bounds[5]),
        ];
        let (air, water, lava) = (
            self.deco.air as u16,
            self.deco.water as u16,
            self.deco.lava as u16,
        );
        let opaque = |state: u16| {
            if ocean_floor {
                state != air && state != water && state != lava
            } else {
                state != air
            }
        };
        let mut y = start_y;
        let mut found = None;
        while y > min_y {
            let solid = corners
                .iter()
                .filter(|&&(x, z)| opaque(self.base_block(dimension, x, y, z)))
                .count();
            if solid >= 3 {
                found = Some(y);
                break;
            }
            y -= 1;
        }
        let projected = found.unwrap_or(y);
        let origin = [base[0], projected, base[2]];
        Some((
            origin,
            template_box(size, origin, rotation, front_back, pivot),
        ))
    }

    /// The piece boxes of a template-piece structure that is neither a jigsaw nor a fortress.
    pub(super) fn template_piece_boxes(
        &self,
        dimension: Dimension,
        id: &str,
        cx: i32,
        cz: i32,
    ) -> Option<Vec<[i32; 6]>> {
        let short = id.strip_prefix("minecraft:").unwrap_or(id);
        if short == "nether_fossil" {
            return self.nether_fossil(cx, cz).map(|(_, b)| vec![b]);
        }
        if short.starts_with("ruined_portal") {
            return self
                .ruined_portal(dimension, short, cx, cz)
                .map(|(_, b)| vec![b]);
        }
        None
    }
}
