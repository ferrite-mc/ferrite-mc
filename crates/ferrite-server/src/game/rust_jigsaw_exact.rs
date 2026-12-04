//! Vanilla jigsaw assembly: the start piece, the pool selection, the shuffles and the free-space
//! checks of `JigsawPlacement.addPieces`, with the exact sequence of random draws, so a
//! jigsaw structure (village, outpost, trial chambers, bastion, ancient city, trail ruins,
//! abandoned camp) gets the same piece boxes as the 26.3 server.
//!
//! A Rust re-implementation written from the behaviour of the 26.3 server (`JigsawStructure`,
//! `JigsawPlacement`, `StructureTemplatePool`, `SinglePoolElement`, `StructureTemplate`, the
//! pool-alias bindings); it reads the generated `template_pool`/`structure` data and the
//! structure `.nbt` files from the local vanilla data and contains no Mojang code or assets.
//! Only the piece boxes are produced (what spawn overrides test), not their blocks.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ferrite_nbt::{List, Tag, binary};
use serde_json::Value;

use super::fortress::Legacy;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Dir {
    North,
    East,
    South,
    West,
    Up,
    Down,
}

impl Dir {
    fn parse(name: &str) -> Self {
        match name {
            "east" => Self::East,
            "south" => Self::South,
            "west" => Self::West,
            "up" => Self::Up,
            "down" => Self::Down,
            _ => Self::North,
        }
    }

    fn opposite(self) -> Self {
        match self {
            Self::North => Self::South,
            Self::South => Self::North,
            Self::East => Self::West,
            Self::West => Self::East,
            Self::Up => Self::Down,
            Self::Down => Self::Up,
        }
    }

    /// `Rotation.rotate(Direction)`: `steps` clockwise quarter turns.
    fn rotated(self, steps: u8) -> Self {
        let mut dir = self;
        for _ in 0..steps {
            dir = match dir {
                Self::North => Self::East,
                Self::East => Self::South,
                Self::South => Self::West,
                Self::West => Self::North,
                other => other,
            };
        }
        dir
    }

    fn step(self) -> [i32; 3] {
        match self {
            Self::North => [0, 0, -1],
            Self::East => [1, 0, 0],
            Self::South => [0, 0, 1],
            Self::West => [-1, 0, 0],
            Self::Up => [0, 1, 0],
            Self::Down => [0, -1, 0],
        }
    }

    fn is_horizontal(self) -> bool {
        !matches!(self, Self::Up | Self::Down)
    }
}

/// An inclusive block box `[min_x, min_y, min_z, max_x, max_y, max_z]`.
type Bounds = [i32; 6];

fn bounds_inside(b: &Bounds, p: [i32; 3]) -> bool {
    (0..3).all(|i| p[i] >= b[i] && p[i] <= b[i + 3])
}

fn bounds_overlap(a: &Bounds, b: &Bounds) -> bool {
    (0..3).all(|i| a[i] <= b[i + 3] && a[i + 3] >= b[i])
}

fn bounds_moved(b: &Bounds, d: [i32; 3]) -> Bounds {
    [
        b[0] + d[0],
        b[1] + d[1],
        b[2] + d[2],
        b[3] + d[0],
        b[4] + d[1],
        b[5] + d[2],
    ]
}

/// `StructureTemplate.transform` with pivot zero and no mirror: `steps` clockwise quarter turns.
fn transform(p: [i32; 3], steps: u8) -> [i32; 3] {
    match steps % 4 {
        0 => p,
        1 => [-p[2], p[1], p[0]],
        2 => [-p[0], p[1], -p[2]],
        _ => [p[2], p[1], -p[0]],
    }
}

/// One jigsaw block of a template (`StructureTemplate.JigsawBlockInfo`).
#[derive(Clone, Debug)]
struct Jigsaw {
    pos: [i32; 3],
    front: Dir,
    top: Dir,
    rollable: bool,
    /// `None` for the feature element's built-in jigsaw.
    name: Option<String>,
    pool: String,
    target: String,
    placement_priority: i32,
    selection_priority: i32,
}

impl Jigsaw {
    /// `JigsawBlock.canAttach`.
    fn can_attach(&self, target: &Self) -> bool {
        self.front == target.front.opposite()
            && (self.rollable || self.top == target.top)
            && target.name.as_ref().is_none_or(|name| *name == self.target)
    }
}

struct Template {
    size: [i32; 3],
    /// In the template's block-list order: by y, then x, then z.
    jigsaws: Vec<Jigsaw>,
}

enum Element {
    Empty,
    Single {
        template: Arc<Template>,
        rigid: bool,
        /// The element's `location` and `processors` (a list name or an inline list).
        location: String,
        processors: Value,
        /// `LegacySinglePoolElement` also ignores the template's air.
        ignore_air: bool,
    },
    List {
        elements: Vec<Arc<Element>>,
        rigid: bool,
    },
    Feature {
        rigid: bool,
        /// The placed feature (`minecraft:pile_hay`).
        feature: String,
    },
}

impl Element {
    /// The templates a piece with this element places, in order.
    fn templates(&self) -> Vec<PieceTemplate> {
        match self {
            Self::Single {
                location,
                processors,
                rigid,
                ignore_air,
                ..
            } => vec![PieceTemplate {
                location: location.clone(),
                processors: processors.clone(),
                rigid: *rigid,
                ignore_air: *ignore_air,
            }],
            Self::List { elements, .. } => elements.iter().flat_map(|e| e.templates()).collect(),
            Self::Empty | Self::Feature { .. } => Vec::new(),
        }
    }

    /// The placed features of the `feature_pool_element`s of this element, in order.
    fn features(&self) -> Vec<String> {
        match self {
            Self::Feature { feature, .. } => vec![feature.clone()],
            Self::List { elements, .. } => elements.iter().flat_map(|e| e.features()).collect(),
            Self::Empty | Self::Single { .. } => Vec::new(),
        }
    }

    fn rigid(&self) -> bool {
        match self {
            Self::Empty => true,
            Self::Single { rigid, .. } | Self::List { rigid, .. } | Self::Feature { rigid, .. } => {
                *rigid
            }
        }
    }

    /// `StructurePoolElement.getBoundingBox`.
    fn bounding_box(&self, position: [i32; 3], rotation: u8) -> Option<Bounds> {
        match self {
            Self::Empty => None,
            Self::Feature { .. } => Some([
                position[0],
                position[1],
                position[2],
                position[0],
                position[1],
                position[2],
            ]),
            Self::Single { template, .. } => {
                let delta = [
                    template.size[0] - 1,
                    template.size[1] - 1,
                    template.size[2] - 1,
                ];
                let a = transform([0, 0, 0], rotation);
                let b = transform(delta, rotation);
                Some([
                    a[0].min(b[0]) + position[0],
                    a[1].min(b[1]) + position[1],
                    a[2].min(b[2]) + position[2],
                    a[0].max(b[0]) + position[0],
                    a[1].max(b[1]) + position[1],
                    a[2].max(b[2]) + position[2],
                ])
            }
            Self::List { elements, .. } => elements
                .iter()
                .filter_map(|e| e.bounding_box(position, rotation))
                .reduce(|a, b| {
                    [
                        a[0].min(b[0]),
                        a[1].min(b[1]),
                        a[2].min(b[2]),
                        a[3].max(b[3]),
                        a[4].max(b[4]),
                        a[5].max(b[5]),
                    ]
                }),
        }
    }

    /// `getShuffledJigsawBlocks`: the template's jigsaws placed at `position`/`rotation`,
    /// shuffled with `Util.shuffle` and stably sorted by selection priority, highest first.
    fn shuffled_jigsaws(
        &self,
        position: [i32; 3],
        rotation: u8,
        random: &mut Legacy,
    ) -> Vec<Jigsaw> {
        match self {
            Self::Empty => Vec::new(),
            Self::Feature { .. } => vec![Jigsaw {
                pos: position,
                front: Dir::Down,
                top: Dir::South,
                rollable: true,
                name: None,
                pool: "minecraft:empty".to_owned(),
                target: "minecraft:empty".to_owned(),
                placement_priority: 0,
                selection_priority: 0,
            }],
            Self::List { elements, .. } => elements
                .first()
                .map(|e| e.shuffled_jigsaws(position, rotation, random))
                .unwrap_or_default(),
            Self::Single { template, .. } => {
                let mut jigsaws: Vec<Jigsaw> = template
                    .jigsaws
                    .iter()
                    .map(|j| {
                        let p = transform(j.pos, rotation);
                        Jigsaw {
                            pos: [p[0] + position[0], p[1] + position[1], p[2] + position[2]],
                            front: j.front.rotated(rotation),
                            top: j.top.rotated(rotation),
                            ..j.clone()
                        }
                    })
                    .collect();
                shuffle(&mut jigsaws, random);
                jigsaws.sort_by_key(|j| std::cmp::Reverse(j.selection_priority));
                jigsaws
            }
        }
    }
}

/// `Util.shuffle`.
fn shuffle<T>(list: &mut [T], random: &mut Legacy) {
    for i in (2..=list.len()).rev() {
        let swap_to = random.next_int(i as i32) as usize;
        list.swap(i - 1, swap_to);
    }
}

struct Pool {
    fallback: String,
    /// Each element repeated by its weight.
    templates: Vec<Arc<Element>>,
}

impl Pool {
    fn size(&self) -> usize {
        self.templates.len()
    }

    fn shuffled(&self, random: &mut Legacy) -> Vec<Arc<Element>> {
        let mut copy = self.templates.clone();
        shuffle(&mut copy, random);
        copy
    }

    /// `StructureTemplatePool.getMaxSize`: the tallest template, in blocks.
    fn max_size(&self) -> i32 {
        self.templates
            .iter()
            .filter_map(|e| e.bounding_box([0, 0, 0], 0))
            .map(|b| b[4] - b[1] + 1)
            .max()
            .unwrap_or(0)
    }
}

/// One `pool_aliases` binding.
enum Alias {
    Direct {
        alias: String,
        target: String,
    },
    Random {
        alias: String,
        targets: Vec<(String, i32)>,
    },
    Group(Vec<(Vec<Alias>, i32)>),
}

impl Alias {
    fn parse(value: &Value) -> Option<Self> {
        let kind = value.get("type")?.as_str()?;
        let text = |key: &str| value.get(key).and_then(Value::as_str).map(normalise);
        match kind.trim_start_matches("minecraft:") {
            "direct" => Some(Self::Direct {
                alias: text("alias")?,
                target: text("target")?,
            }),
            "random" => Some(Self::Random {
                alias: text("alias")?,
                targets: value
                    .get("targets")?
                    .as_array()?
                    .iter()
                    .filter_map(|t| {
                        Some((
                            normalise(t.get("data")?.as_str()?),
                            t.get("weight").and_then(Value::as_i64).unwrap_or(1) as i32,
                        ))
                    })
                    .collect(),
            }),
            "random_group" => Some(Self::Group(
                value
                    .get("groups")?
                    .as_array()?
                    .iter()
                    .filter_map(|g| {
                        let bindings = g
                            .get("data")?
                            .as_array()?
                            .iter()
                            .filter_map(Self::parse)
                            .collect();
                        Some((
                            bindings,
                            g.get("weight").and_then(Value::as_i64).unwrap_or(1) as i32,
                        ))
                    })
                    .collect(),
            )),
            _ => None,
        }
    }

    /// `PoolAliasBinding.forEachResolved`.
    fn resolve(&self, random: &mut Legacy, out: &mut HashMap<String, String>) {
        match self {
            Self::Direct { alias, target } => {
                out.insert(alias.clone(), target.clone());
            }
            Self::Random { alias, targets } => {
                let total: i32 = targets.iter().map(|(_, w)| w).sum();
                let mut selection = random.next_int(total);
                for (target, weight) in targets {
                    selection -= weight;
                    if selection < 0 {
                        out.insert(alias.clone(), target.clone());
                        break;
                    }
                }
            }
            Self::Group(groups) => {
                let total: i32 = groups.iter().map(|(_, w)| w).sum();
                let mut selection = random.next_int(total);
                for (bindings, weight) in groups {
                    selection -= weight;
                    if selection < 0 {
                        for binding in bindings {
                            binding.resolve(random, out);
                        }
                        break;
                    }
                }
            }
        }
    }
}

fn normalise(id: &str) -> String {
    if id.contains(':') {
        id.to_owned()
    } else {
        format!("minecraft:{id}")
    }
}

/// How a start's height is chosen: `start_height`.
#[derive(Clone, Copy, Debug)]
enum StartHeight {
    Absolute(i32),
    Uniform(i32, i32),
}

struct Def {
    start_pool: String,
    start_jigsaw: Option<String>,
    max_depth: i32,
    max_horizontal: i32,
    max_vertical: i32,
    expansion_hack: bool,
    project_to_heightmap: bool,
    start_height: StartHeight,
    padding_bottom: i32,
    padding_top: i32,
    aliases: Vec<Alias>,
}

/// The terrain a structure is assembled on.
pub(super) trait Terrain {
    /// `ChunkGenerator.getFirstFreeHeight` for `WORLD_SURFACE_WG`.
    fn base_height(&self, x: i32, z: i32) -> i32;
    /// `GenerationContext.couldStructureExistInColumn` over the whole height.
    fn could_exist_in_column(&self, x: i32, z: i32) -> bool;
    fn min_y(&self) -> i32;
    fn max_y(&self) -> i32;
}

/// One template of a piece (`SinglePoolElement`): what is placed and how it is processed.
#[derive(Clone, Debug)]
pub(super) struct PieceTemplate {
    pub location: String,
    pub processors: Value,
    pub rigid: bool,
    /// `BlockIgnoreProcessor.STRUCTURE_AND_AIR` instead of `STRUCTURE_BLOCK`.
    pub ignore_air: bool,
}

/// A placed piece's box.
#[derive(Clone, Debug)]
pub(super) struct Piece {
    /// The templates placed at `position` with `rotation` (a list element has several).
    pub templates: Vec<PieceTemplate>,
    /// The placed features a `feature_pool_element` runs at `position`, in order.
    pub features: Vec<String>,
    pub position: [i32; 3],
    pub rotation: u8,
    pub bounds: Bounds,
    /// `getElement().getProjection() == RIGID`.
    pub rigid: bool,
    /// `getGroundLevelDelta()`.
    pub ground_level_delta: i32,
    /// `JigsawJunction` source `(x, groundY, z)` of each junction of the piece.
    pub junctions: Vec<[i32; 3]>,
}

/// The start of a jigsaw structure: the stub position (for the biome check) and its pieces.
pub(super) struct Start {
    pub position: [i32; 3],
    pub pieces: Vec<Piece>,
}

/// Lazy loader and cache of the pool, template and structure data.
pub(super) struct Library {
    root: PathBuf,
    templates: Mutex<HashMap<String, Option<Arc<Template>>>>,
    pools: Mutex<HashMap<String, Option<Arc<Pool>>>>,
    defs: Mutex<HashMap<String, Option<Arc<Def>>>>,
    /// Structure id to `(index in its generation step, step ordinal)`, read on first use.
    decoration: std::sync::OnceLock<HashMap<String, (i64, i64)>>,
}

impl Library {
    pub(super) fn new(vanilla_data: &Path) -> Self {
        Self {
            root: vanilla_data.join("data/minecraft"),
            templates: Mutex::new(HashMap::new()),
            pools: Mutex::new(HashMap::new()),
            defs: Mutex::new(HashMap::new()),
            decoration: std::sync::OnceLock::new(),
        }
    }

    /// Where a structure's pieces draw from in `ChunkGenerator.applyBiomeDecoration`: its index
    /// among the structures of its generation step (the registry order, which is the sorted
    /// resource id order) and the step's ordinal. `structure` is the id without namespace.
    pub(super) fn decoration_index(&self, structure: &str) -> Option<(i64, i64)> {
        let map = self
            .decoration
            .get_or_init(|| decoration_indices(&self.root));
        map.get(structure).copied()
    }

    /// `<vanilla data>/data/minecraft`.
    pub(super) fn data_root(&self) -> &Path {
        &self.root
    }

    fn def(&self, structure: &str) -> Option<Arc<Def>> {
        if let Some(hit) = self
            .defs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(structure)
        {
            return hit.clone();
        }
        let loaded = std::fs::read_to_string(
            self.root
                .join(format!("worldgen/structure/{structure}.json")),
        )
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|json| parse_def(&json))
        .map(Arc::new);
        self.defs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(structure.to_owned(), loaded.clone());
        loaded
    }

    fn pool(&self, id: &str) -> Option<Arc<Pool>> {
        let short = id.strip_prefix("minecraft:").unwrap_or(id).to_owned();
        if let Some(hit) = self
            .pools
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&short)
        {
            return hit.clone();
        }
        let loaded = std::fs::read_to_string(
            self.root
                .join(format!("worldgen/template_pool/{short}.json")),
        )
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .map(|json| self.parse_pool(&json))
        .map(Arc::new);
        self.pools
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(short, loaded.clone());
        loaded
    }

    fn parse_pool(&self, json: &Value) -> Pool {
        let fallback = json
            .get("fallback")
            .and_then(Value::as_str)
            .map_or_else(|| "minecraft:empty".to_owned(), normalise);
        let mut templates = Vec::new();
        for entry in json
            .get("elements")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let weight = entry
                .get("weight")
                .and_then(Value::as_i64)
                .unwrap_or(1)
                .max(0);
            let Some(element) = entry.get("element").and_then(|e| self.parse_element(e)) else {
                continue;
            };
            let element = Arc::new(element);
            for _ in 0..weight {
                templates.push(Arc::clone(&element));
            }
        }
        Pool {
            fallback,
            templates,
        }
    }

    fn parse_element(&self, json: &Value) -> Option<Element> {
        let kind = json.get("element_type")?.as_str()?;
        let rigid = json
            .get("projection")
            .and_then(Value::as_str)
            .is_none_or(|p| p == "rigid");
        match kind.trim_start_matches("minecraft:") {
            "empty_pool_element" => Some(Element::Empty),
            "feature_pool_element" => Some(Element::Feature {
                rigid,
                feature: normalise(json.get("feature")?.as_str()?),
            }),
            "list_pool_element" => Some(Element::List {
                elements: json
                    .get("elements")?
                    .as_array()?
                    .iter()
                    .filter_map(|e| self.parse_element(e))
                    .map(Arc::new)
                    .collect(),
                rigid,
            }),
            "single_pool_element" | "legacy_single_pool_element" => {
                let location = json.get("location")?.as_str()?;
                // `StructureTemplateManager.getOrCreate`: a missing file (the data has one, in
                // `ancient_city/walls/no_corners`) is an empty template of size zero.
                let template = self.template(location).unwrap_or_else(|| {
                    Arc::new(Template {
                        size: [0, 0, 0],
                        jigsaws: Vec::new(),
                    })
                });
                Some(Element::Single {
                    template,
                    rigid,
                    location: location.to_owned(),
                    processors: json.get("processors").cloned().unwrap_or(Value::Null),
                    ignore_air: kind.ends_with("legacy_single_pool_element"),
                })
            }
            _ => None,
        }
    }

    fn template(&self, id: &str) -> Option<Arc<Template>> {
        let short = id.strip_prefix("minecraft:").unwrap_or(id).to_owned();
        if let Some(hit) = self
            .templates
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&short)
        {
            return hit.clone();
        }
        let loaded = std::fs::read(self.root.join(format!("structure/{short}.nbt")))
            .ok()
            .and_then(|bytes| binary::read_compressed(&bytes, binary::Compression::Gzip).ok())
            .and_then(|(_, root)| parse_template(&root))
            .map(Arc::new);
        self.templates
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(short, loaded.clone());
        loaded
    }

    /// The size of a structure template, or `None` when the file is missing.
    pub(super) fn template_size(&self, id: &str) -> Option<[i32; 3]> {
        self.template(id).map(|t| t.size)
    }

    /// The parsed `worldgen/structure/<id>.json` of a structure.
    pub(super) fn structure_json(&self, structure: &str) -> Option<Value> {
        let text = std::fs::read_to_string(
            self.root
                .join(format!("worldgen/structure/{structure}.json")),
        )
        .ok()?;
        serde_json::from_str(&text).ok()
    }

    /// Whether the data of a jigsaw structure is available.
    pub(super) fn knows(&self, structure: &str) -> bool {
        self.def(structure).is_some()
    }

    /// `JigsawStructure.findGenerationPoint` for the structure starting in chunk `(cx, cz)`.
    pub(super) fn assemble(
        &self,
        structure: &str,
        seed: u64,
        cx: i32,
        cz: i32,
        terrain: &dyn Terrain,
    ) -> Option<Start> {
        let def = self.def(structure)?;
        // `GenerationContext.random`: `setLargeFeatureSeed`.
        let mut random = Legacy::large_feature_seed(seed as i64, cx, cz);
        let height = match def.start_height {
            StartHeight::Absolute(y) => y,
            StartHeight::Uniform(min, max) => {
                if min > max {
                    min
                } else {
                    random.next_int(max - min + 1) + min
                }
            }
        };
        let position = [cx * 16, height, cz * 16];
        self.add_pieces(&def, seed, position, &mut random, terrain)
    }

    /// `JigsawPlacement.addPieces`.
    fn add_pieces(
        &self,
        def: &Def,
        seed: u64,
        position: [i32; 3],
        random: &mut Legacy,
        terrain: &dyn Terrain,
    ) -> Option<Start> {
        let aliases = alias_lookup(&def.aliases, position, seed);
        let lookup = |pool: &str| -> String {
            aliases
                .get(pool)
                .cloned()
                .unwrap_or_else(|| pool.to_owned())
        };
        let center_rotation = random.next_int(4) as u8;
        let center_pool = self.pool(&lookup(&def.start_pool))?;
        let center_element = if center_pool.size() == 0 {
            Arc::new(Element::Empty)
        } else {
            Arc::clone(&center_pool.templates[random.next_int(center_pool.size() as i32) as usize])
        };
        if matches!(*center_element, Element::Empty) {
            return None;
        }
        let anchored = match &def.start_jigsaw {
            Some(name) => {
                let jigsaws = center_element.shuffled_jigsaws(position, center_rotation, random);
                jigsaws
                    .into_iter()
                    .find(|j| j.name.as_deref() == Some(name))?
                    .pos
            }
            None => position,
        };
        let local_anchor = [
            anchored[0] - position[0],
            anchored[1] - position[1],
            anchored[2] - position[2],
        ];
        let adjusted = [
            position[0] - local_anchor[0],
            position[1] - local_anchor[1],
            position[2] - local_anchor[2],
        ];
        let mut center_bounds = center_element.bounding_box(adjusted, center_rotation)?;
        let center_x = (center_bounds[3] + center_bounds[0]) / 2;
        let center_z = (center_bounds[5] + center_bounds[2]) / 2;
        let bottom_y = if def.project_to_heightmap {
            if !terrain.could_exist_in_column(center_x, center_z) {
                return None;
            }
            position[1] + terrain.base_height(center_x, center_z)
        } else {
            adjusted[1]
        };
        let ground_level_delta = 1;
        let old_absolute_ground_y = center_bounds[1] + ground_level_delta;
        let dy = bottom_y - old_absolute_ground_y;
        center_bounds = bounds_moved(&center_bounds, [0, dy, 0]);
        let center_position = [adjusted[0], adjusted[1] + dy, adjusted[2]];
        if (def.padding_bottom, def.padding_top) != (0, 0) {
            let min_with_padding = terrain.min_y() + def.padding_bottom;
            let max_with_padding = terrain.max_y() - def.padding_top;
            if center_bounds[1] < min_with_padding || center_bounds[4] > max_with_padding {
                return None;
            }
        }
        let center_y = bottom_y + local_anchor[1];
        let mut pieces = vec![Placed {
            element: center_element,
            position: center_position,
            ground_level_delta,
            rotation: center_rotation,
            bounds: center_bounds,
            junctions: Vec::new(),
        }];
        if def.max_depth > 0 {
            let outer = [
                center_x - def.max_horizontal,
                (center_y - def.max_vertical).max(terrain.min_y() + def.padding_bottom),
                center_z - def.max_horizontal,
                center_x + def.max_horizontal + 1,
                (center_y + def.max_vertical + 1).min(terrain.max_y() + 1 - def.padding_top),
                center_z + def.max_horizontal + 1,
            ];
            let mut placer = Placer {
                library: self,
                def,
                lookup: &lookup,
                random,
                terrain,
                pieces: &mut pieces,
                frees: vec![Free {
                    outer,
                    used: vec![center_bounds],
                }],
                queue: Queue::default(),
            };
            placer.run(def.expansion_hack);
        }
        Some(Start {
            position: [center_x, center_y, center_z],
            pieces: pieces
                .into_iter()
                .map(|p| Piece {
                    templates: p.element.templates(),
                    features: p.element.features(),
                    position: p.position,
                    rotation: p.rotation,
                    bounds: p.bounds,
                    rigid: p.element.rigid(),
                    ground_level_delta: p.ground_level_delta,
                    junctions: p.junctions,
                })
                .collect(),
        })
    }
}

/// `(index in step, step ordinal)` of every structure under `<root>/worldgen/structure`.
fn decoration_indices(root: &Path) -> HashMap<String, (i64, i64)> {
    const STEPS: [&str; 11] = [
        "raw_generation",
        "lakes",
        "local_modifications",
        "underground_structures",
        "surface_structures",
        "strongholds",
        "underground_ores",
        "underground_decoration",
        "fluid_springs",
        "vegetal_decoration",
        "top_layer_modification",
    ];
    let mut by_step: Vec<Vec<String>> = vec![Vec::new(); STEPS.len()];
    for entry in std::fs::read_dir(root.join("worldgen/structure"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let path = entry.path();
        let Some(name) = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_suffix(".json"))
        else {
            continue;
        };
        let step = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .and_then(|json| json.get("step")?.as_str().map(str::to_owned));
        if let Some(at) = step.and_then(|step| STEPS.iter().position(|s| *s == step)) {
            by_step[at].push(name.to_owned());
        }
    }
    let mut map = HashMap::new();
    for (step, names) in by_step.iter_mut().enumerate() {
        names.sort();
        for (index, name) in names.iter().enumerate() {
            map.insert(name.clone(), (index as i64, step as i64));
        }
    }
    map
}

/// `PoolAliasLookup.create`.
fn alias_lookup(aliases: &[Alias], pos: [i32; 3], seed: u64) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if aliases.is_empty() {
        return map;
    }
    let mut base = Legacy::new(seed as i64);
    let factory_seed = base.next_long();
    let positional =
        ferrite_worldgen::random::get_seed(pos[0], pos[1], pos[2]) as i64 ^ factory_seed;
    let mut random = Legacy::new(positional);
    for alias in aliases {
        alias.resolve(&mut random, &mut map);
    }
    map
}

fn parse_def(json: &Value) -> Option<Def> {
    let height = json.get("start_height")?;
    let start_height = if let Some(y) = height.get("absolute").and_then(Value::as_i64) {
        StartHeight::Absolute(y as i32)
    } else {
        let anchor = |key: &str| {
            height
                .get(key)
                .and_then(|a| a.get("absolute"))
                .and_then(Value::as_i64)
                .map(|v| v as i32)
        };
        StartHeight::Uniform(anchor("min_inclusive")?, anchor("max_inclusive")?)
    };
    let (max_horizontal, max_vertical) = match json.get("max_distance_from_center")? {
        Value::Number(n) => {
            let v = n.as_i64()? as i32;
            (v, v)
        }
        other => (
            other.get("horizontal")?.as_i64()? as i32,
            other.get("vertical").and_then(Value::as_i64).unwrap_or(384) as i32,
        ),
    };
    let (padding_bottom, padding_top) = match json.get("dimension_padding") {
        Some(Value::Number(n)) => {
            let v = n.as_i64().unwrap_or(0) as i32;
            (v, v)
        }
        Some(other) => (
            other.get("bottom").and_then(Value::as_i64).unwrap_or(0) as i32,
            other.get("top").and_then(Value::as_i64).unwrap_or(0) as i32,
        ),
        None => (0, 0),
    };
    Some(Def {
        start_pool: normalise(json.get("start_pool")?.as_str()?),
        start_jigsaw: json
            .get("start_jigsaw_name")
            .and_then(Value::as_str)
            .map(normalise),
        max_depth: json.get("size")?.as_i64()? as i32,
        max_horizontal,
        max_vertical,
        expansion_hack: json
            .get("use_expansion_hack")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        project_to_heightmap: json.get("project_start_to_heightmap").is_some(),
        start_height,
        padding_bottom,
        padding_top,
        aliases: json
            .get("pool_aliases")
            .and_then(Value::as_array)
            .map(|list| list.iter().filter_map(Alias::parse).collect())
            .unwrap_or_default(),
    })
}

fn parse_template(root: &Tag) -> Option<Template> {
    let Tag::Compound(root) = root else {
        return None;
    };
    let size = match root.get("size") {
        Some(Tag::List(List::Int(v))) if v.len() == 3 => [v[0], v[1], v[2]],
        _ => return None,
    };
    // Multi-variant templates (shipwrecks) store `palettes`; the first one is the default.
    let first_of_palettes = match root.get("palettes") {
        Some(Tag::List(List::List(all))) => match all.first() {
            Some(List::Compound(first)) => Some(first),
            _ => None,
        },
        _ => None,
    };
    let palette = match root.get("palette") {
        Some(Tag::List(List::Compound(palette))) => palette,
        _ => first_of_palettes?,
    };
    // The palette entries that are jigsaw blocks, with their orientation.
    let mut orientations: BTreeMap<usize, (Dir, Dir)> = BTreeMap::new();
    for (index, entry) in palette.iter().enumerate() {
        // 26.3 palettes use `id`/`properties`; older files `Name`/`Properties`.
        let name = entry.get("id").or_else(|| entry.get("Name"));
        let is_jigsaw = matches!(name, Some(Tag::String(n)) if n == "minecraft:jigsaw");
        if !is_jigsaw {
            continue;
        }
        let orientation = match entry.get("properties").or_else(|| entry.get("Properties")) {
            Some(Tag::Compound(p)) => match p.get("orientation") {
                Some(Tag::String(s)) => s.clone(),
                _ => "north_up".to_owned(),
            },
            _ => "north_up".to_owned(),
        };
        let mut parts = orientation.split('_');
        let front = Dir::parse(parts.next().unwrap_or("north"));
        let top = Dir::parse(parts.next().unwrap_or("up"));
        orientations.insert(index, (front, top));
    }
    let Some(Tag::List(List::Compound(blocks))) = root.get("blocks") else {
        return None;
    };
    let text = |nbt: &ferrite_nbt::Compound, key: &str| match nbt.get(key) {
        Some(Tag::String(s)) => Some(s.clone()),
        _ => None,
    };
    let int = |nbt: &ferrite_nbt::Compound, key: &str| match nbt.get(key) {
        Some(Tag::Int(v)) => *v,
        _ => 0,
    };
    let mut jigsaws = Vec::new();
    for block in blocks {
        let Some(Tag::Int(state)) = block.get("state") else {
            continue;
        };
        let Some(&(front, top)) = usize::try_from(*state)
            .ok()
            .and_then(|s| orientations.get(&s))
        else {
            continue;
        };
        let pos = match block.get("pos") {
            Some(Tag::List(List::Int(v))) if v.len() == 3 => [v[0], v[1], v[2]],
            _ => continue,
        };
        let Some(Tag::Compound(nbt)) = block.get("nbt") else {
            continue;
        };
        let rollable = match text(nbt, "joint").as_deref() {
            Some("rollable") => true,
            Some("aligned") => false,
            _ => !front.is_horizontal(),
        };
        let empty = || "minecraft:empty".to_owned();
        jigsaws.push(Jigsaw {
            pos,
            front,
            top,
            rollable,
            name: Some(normalise(&text(nbt, "name").unwrap_or_else(empty))),
            pool: normalise(&text(nbt, "pool").unwrap_or_else(empty)),
            target: normalise(&text(nbt, "target").unwrap_or_else(empty)),
            placement_priority: int(nbt, "placement_priority"),
            selection_priority: int(nbt, "selection_priority"),
        });
    }
    // `StructureTemplate.buildInfoList` sorts block entities by y, then x, then z.
    jigsaws.sort_by_key(|j| (j.pos[1], j.pos[0], j.pos[2]));
    Some(Template { size, jigsaws })
}

/// A piece being assembled (`PoolElementStructurePiece`).
struct Placed {
    element: Arc<Element>,
    position: [i32; 3],
    ground_level_delta: i32,
    rotation: u8,
    bounds: Bounds,
    junctions: Vec<[i32; 3]>,
}

/// The free space of `JigsawPlacement`'s `VoxelShape`: an outer box minus the boxes used so far.
struct Free {
    /// `[min_x, min_y, min_z, max_x_exclusive, max_y_exclusive, max_z_exclusive]`.
    outer: [i32; 6],
    used: Vec<Bounds>,
}

impl Free {
    /// Whether the box, deflated by 0.25, lies wholly inside the free space.
    fn fits(&self, b: &Bounds) -> bool {
        (0..3).all(|i| b[i] >= self.outer[i] && b[i + 3] < self.outer[i + 3])
            && !self.used.iter().any(|used| bounds_overlap(used, b))
    }
}

/// `SequencedPriorityIterator`: the highest priority first, first in first out within one.
#[derive(Default)]
struct Queue {
    by_priority: BTreeMap<i32, VecDeque<(usize, usize, i32)>>,
}

impl Queue {
    fn add(&mut self, item: (usize, usize, i32), priority: i32) {
        self.by_priority
            .entry(priority)
            .or_default()
            .push_back(item);
    }

    fn next(&mut self) -> Option<(usize, usize, i32)> {
        let priority = *self
            .by_priority
            .iter()
            .rev()
            .find(|(_, queue)| !queue.is_empty())?
            .0;
        self.by_priority.get_mut(&priority)?.pop_front()
    }
}

struct Placer<'a> {
    library: &'a Library,
    def: &'a Def,
    lookup: &'a dyn Fn(&str) -> String,
    random: &'a mut Legacy,
    terrain: &'a dyn Terrain,
    pieces: &'a mut Vec<Placed>,
    /// Free-space shapes; index 0 is the whole structure's.
    frees: Vec<Free>,
    /// `(piece index, free index, depth)`.
    queue: Queue,
}

impl Placer<'_> {
    fn run(&mut self, expansion_hack: bool) {
        self.try_placing_children(0, 0, 0, expansion_hack);
        while let Some((piece, free, depth)) = self.queue.next() {
            self.try_placing_children(piece, free, depth, expansion_hack);
        }
    }

    /// `Placer.tryPlacingChildren`.
    fn try_placing_children(&mut self, source: usize, context_free: usize, depth: i32, hack: bool) {
        let (source_element, source_position, source_rotation, source_bounds, source_ground) = {
            let p = &self.pieces[source];
            (
                Arc::clone(&p.element),
                p.position,
                p.rotation,
                p.bounds,
                p.ground_level_delta,
            )
        };
        let source_rigid = source_element.rigid();
        let mut source_free: Option<usize> = None;
        let source_box_y = source_bounds[1];
        let jigsaws =
            source_element.shuffled_jigsaws(source_position, source_rotation, self.random);
        'jigsaws: for source_jigsaw in jigsaws {
            let step = source_jigsaw.front.step();
            let target_jigsaw_pos = [
                source_jigsaw.pos[0] + step[0],
                source_jigsaw.pos[1] + step[1],
                source_jigsaw.pos[2] + step[2],
            ];
            let source_local_y = source_jigsaw.pos[1] - source_box_y;
            let mut source_base_height = i32::MIN;
            let pool_name = (self.lookup)(&source_jigsaw.pool);
            let Some(target_pool) = self.library.pool(&pool_name) else {
                continue;
            };
            if target_pool.size() == 0 && pool_name != "minecraft:empty" {
                continue;
            }
            let Some(fallback) = self.library.pool(&target_pool.fallback) else {
                continue;
            };
            if fallback.size() == 0 && target_pool.fallback != "minecraft:empty" {
                continue;
            }
            let attach_inside = bounds_inside(&source_bounds, target_jigsaw_pos);
            let children_free = if attach_inside {
                *source_free.get_or_insert_with(|| {
                    self.frees.push(Free {
                        outer: [
                            source_bounds[0],
                            source_bounds[1],
                            source_bounds[2],
                            source_bounds[3] + 1,
                            source_bounds[4] + 1,
                            source_bounds[5] + 1,
                        ],
                        used: Vec::new(),
                    });
                    self.frees.len() - 1
                })
            } else {
                context_free
            };
            let mut target_elements: Vec<Arc<Element>> = Vec::new();
            if depth != self.def.max_depth {
                target_elements.extend(target_pool.shuffled(self.random));
            }
            target_elements.extend(fallback.shuffled(self.random));
            let placement_priority = source_jigsaw.placement_priority;
            for target_element in target_elements {
                if matches!(*target_element, Element::Empty) {
                    break;
                }
                let mut rotations = [0_u8, 1, 2, 3];
                shuffle(&mut rotations, self.random);
                for target_rotation in rotations {
                    let target_jigsaws =
                        target_element.shuffled_jigsaws([0, 0, 0], target_rotation, self.random);
                    let hack_box = target_element.bounding_box([0, 0, 0], target_rotation);
                    let expand_to = match hack_box {
                        Some(hb) if hack && hb[4] - hb[1] < 16 => target_jigsaws
                            .iter()
                            .map(|j| {
                                let s = j.front.step();
                                let front = [j.pos[0] + s[0], j.pos[1] + s[1], j.pos[2] + s[2]];
                                if !bounds_inside(&hb, front) {
                                    return 0;
                                }
                                let child_pool = self.library.pool(&(self.lookup)(&j.pool));
                                let size = child_pool.as_ref().map_or(0, |p| p.max_size());
                                let fallback_size = child_pool
                                    .as_ref()
                                    .and_then(|p| self.library.pool(&p.fallback))
                                    .map_or(0, |p| p.max_size());
                                size.max(fallback_size)
                            })
                            .max()
                            .unwrap_or(0),
                        _ => 0,
                    };
                    for target_jigsaw in &target_jigsaws {
                        if !source_jigsaw.can_attach(target_jigsaw) {
                            continue;
                        }
                        let local = target_jigsaw.pos;
                        let raw_position = [
                            target_jigsaw_pos[0] - local[0],
                            target_jigsaw_pos[1] - local[1],
                            target_jigsaw_pos[2] - local[2],
                        ];
                        let Some(raw_bounds) =
                            target_element.bounding_box(raw_position, target_rotation)
                        else {
                            continue;
                        };
                        let raw_y = raw_bounds[1];
                        let target_rigid = target_element.rigid();
                        let target_local_y = local[1];
                        let delta_y =
                            source_local_y - target_local_y + source_jigsaw.front.step()[1];
                        let target_box_y = if source_rigid && target_rigid {
                            source_box_y + delta_y
                        } else {
                            if source_base_height == i32::MIN {
                                source_base_height = self
                                    .terrain
                                    .base_height(source_jigsaw.pos[0], source_jigsaw.pos[2]);
                            }
                            source_base_height - target_local_y
                        };
                        let y_offset = target_box_y - raw_y;
                        let mut target_bounds = bounds_moved(&raw_bounds, [0, y_offset, 0]);
                        let target_position =
                            [raw_position[0], raw_position[1] + y_offset, raw_position[2]];
                        if expand_to > 0 {
                            let new_size = (expand_to + 1).max(target_bounds[4] - target_bounds[1]);
                            target_bounds[4] = target_bounds[4].max(target_bounds[1] + new_size);
                        }
                        if !self.frees[children_free].fits(&target_bounds) {
                            continue;
                        }
                        self.frees[children_free].used.push(target_bounds);
                        let target_ground = if target_rigid {
                            source_ground - delta_y
                        } else {
                            1
                        };
                        let junction_y = if source_rigid {
                            source_box_y + source_local_y
                        } else if target_rigid {
                            target_box_y + target_local_y
                        } else {
                            source_base_height + delta_y / 2
                        };
                        self.pieces[source].junctions.push([
                            target_jigsaw_pos[0],
                            junction_y - source_local_y + source_ground,
                            target_jigsaw_pos[2],
                        ]);
                        self.pieces.push(Placed {
                            element: Arc::clone(&target_element),
                            position: target_position,
                            ground_level_delta: target_ground,
                            rotation: target_rotation,
                            bounds: target_bounds,
                            junctions: vec![[
                                source_jigsaw.pos[0],
                                junction_y - target_local_y + target_ground,
                                source_jigsaw.pos[2],
                            ]],
                        });
                        if depth < self.def.max_depth {
                            self.queue.add(
                                (self.pieces.len() - 1, children_free, depth + 1),
                                placement_priority,
                            );
                        }
                        continue 'jigsaws;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A flat world: the surface is always at one height and every biome is allowed.
    struct Flat(i32);

    impl Terrain for Flat {
        fn base_height(&self, _x: i32, _z: i32) -> i32 {
            self.0
        }
        fn could_exist_in_column(&self, _x: i32, _z: i32) -> bool {
            true
        }
        fn min_y(&self) -> i32 {
            -64
        }
        fn max_y(&self) -> i32 {
            319
        }
    }

    fn library() -> Option<Library> {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        base.exists().then(|| Library::new(&base))
    }

    /// Piece boxes the real 26.3 server generated in a flat world (seed 777, surface at y -60):
    /// `(structure, chunk x, chunk z, piece count, fold of every box coordinate)`.
    #[test]
    fn assembly_matches_the_26_3_server_in_a_flat_world() {
        let Some(lib) = library() else { return };
        let expected: &[(&str, i32, i32, usize, u64)] = &[
            ("village_plains", 9, 37, 112, 10768467814528609639),
            ("village_plains", 13, 16, 96, 9226253087956590118),
            ("village_plains", 21, -10, 86, 12406136218110570886),
            ("village_plains", 38, 22, 122, 8266337242103406212),
            ("village_plains", 39, 55, 82, 7158667820856205495),
            ("village_plains", 71, 74, 74, 14444021052992977625),
            ("village_plains", 76, 0, 66, 6405792316713928619),
            ("pillager_outpost", 23, 34, 18, 13545980253531548304),
            ("pillager_outpost", 55, 22, 16, 6243130802412642592),
            ("trial_chambers", 4, 2, 260, 5857980447574190987),
            ("trial_chambers", 17, 53, 227, 6072984143594997976),
            ("trial_chambers", 46, 16, 330, 2057086670696685754),
            ("trial_chambers", 47, 36, 212, 8791337805640434231),
            ("trial_chambers", 69, 4, 238, 16751553553954295440),
            ("trial_chambers", 73, 70, 249, 16661797423583475571),
            ("abandoned_camp_forest", -12, 21, 3, 13477226317789809590),
            ("abandoned_camp_forest", 11, 14, 4, 4209146312191926479),
            ("abandoned_camp_forest", 22, 44, 2, 8912705379002294679),
            ("abandoned_camp_forest", 61, 23, 2, 6312499099262831253),
            ("abandoned_camp_forest", 62, 64, 3, 7735175220517054583),
            ("abandoned_camp_forest", 74, 20, 2, 11418505248087311447),
            ("trail_ruins", 2, 4, 2, 650863331908592641),
            ("trail_ruins", 24, 52, 2, 9615147976572397825),
            ("trail_ruins", 47, -13, 2, 593176464359863297),
            ("trail_ruins", 58, 37, 2, 4984839362518405121),
            ("trail_ruins", 59, 24, 2, 5487528040380555017),
            ("trail_ruins", 70, 1, 2, 9949681337383684745),
            ("ancient_city", -12, 35, 101, 17465981377735621806),
            ("ancient_city", -11, 75, 81, 16959091588451606354),
            ("ancient_city", 5, 30, 96, 11296710427077398165),
            ("ancient_city", 8, 12, 88, 13253077776067687369),
            ("ancient_city", 14, 60, 101, 11246643046348087499),
            ("ancient_city", 26, 60, 89, 3312839209972396390),
            ("ancient_city", 27, 13, 83, 17406707211534004691),
            ("ancient_city", 36, 39, 90, 11626138621262416308),
            ("ancient_city", 53, 61, 99, 9531567806683233672),
            ("ancient_city", 57, 5, 88, 10508001561224887957),
            ("ancient_city", 59, 38, 82, 3415929261052023417),
            ("ancient_city", 73, -11, 80, 6522269986185829509),
            ("ancient_city", 76, 27, 82, 10567125924108000539),
        ];
        for &(structure, cx, cz, count, want) in expected {
            let start = lib
                .assemble(structure, 777, cx, cz, &Flat(-60))
                .unwrap_or_else(|| panic!("{structure} {cx} {cz} starts"));
            let mut folded: u64 = 0;
            for piece in &start.pieces {
                for value in piece.bounds {
                    folded = folded
                        .wrapping_mul(31)
                        .wrapping_add(i64::from(value) as u64);
                }
            }
            assert_eq!(start.pieces.len(), count, "{structure} {cx} {cz}");
            assert_eq!(folded, want, "{structure} {cx} {cz}");
        }
    }

    #[test]
    fn a_jigsaw_start_is_the_first_piece_centre() {
        let Some(lib) = library() else { return };
        let start = lib
            .assemble("village_plains", 777, 9, 37, &Flat(-60))
            .unwrap();
        let first = start.pieces[0].bounds;
        assert_eq!(start.position[0], (first[0] + first[3]) / 2);
        assert_eq!(start.position[2], (first[2] + first[5]) / 2);
    }

    /// `applyBiomeDecoration` writes a step's structures before that step's features. Trial
    /// chambers and mineshafts are both `underground_structures`, so the chambers are placed
    /// before the `monster_room` dungeons that carve through them.
    #[test]
    fn trial_chambers_are_an_underground_structures_step_structure() {
        let Some(lib) = library() else { return };
        let step = Some(super::super::ore_features::UNDERGROUND_STRUCTURES_STEP as i64);
        assert_eq!(lib.decoration_index("trial_chambers").map(|(_, s)| s), step);
        assert_eq!(lib.decoration_index("mineshaft").map(|(_, s)| s), step);
        assert_eq!(lib.decoration_index("mineshaft_mesa").map(|(_, s)| s), step);
        assert_ne!(lib.decoration_index("village_plains").map(|(_, s)| s), step);
    }

    /// A `feature_pool_element` piece carries its placed feature and no template, and the
    /// structure's registry index (alphabetical among its step) seeds its random.
    #[test]
    fn feature_pieces_carry_their_feature_and_the_registry_index() {
        let Some(lib) = library() else { return };
        // `ruined_portal` draws from index 28 of `surface_structures` (step 4) in the oracle.
        assert_eq!(lib.decoration_index("ruined_portal"), Some((28, 4)));
        assert_eq!(lib.decoration_index("village_plains"), Some((40, 4)));
        assert_eq!(lib.decoration_index("no_such_structure"), None);

        let features: Vec<_> = (0..120)
            .filter_map(|cx| lib.assemble("village_plains", 777, cx, 37, &Flat(-60)))
            .flat_map(|start| start.pieces)
            .filter(|piece| !piece.features.is_empty())
            .collect();
        assert!(!features.is_empty(), "villages place feature pieces");
        for piece in &features {
            assert!(piece.templates.is_empty());
            assert_eq!(piece.bounds[0], piece.bounds[3]);
        }
        assert!(
            features
                .iter()
                .any(|p| p.features.iter().any(|f| f == "minecraft:pile_hay")),
            "some village has a hay pile"
        );
    }
}
