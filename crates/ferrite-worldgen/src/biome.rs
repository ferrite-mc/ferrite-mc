//! Multi-noise biome source in 6D climate parameter space with R-tree acceleration.
//!
//! The tree is built exactly like vanilla's `Climate.RTree` (26.3): leaves of 19 or fewer
//! entries are ordered by the sum of their absolute quantised midpoints, larger nodes are split
//! along the cycling dimension with the smallest parameter-space cost, and the search keeps a
//! thread-local `lastResult` as the first candidate. The build order is observable: an exact
//! distance tie resolves to the first child in that order (or to the cached last result).

use crate::density::{DensityFunction, EvalCache, FunctionContext, NoiseMap};

/// `Climate.quantizeCoord`.
#[inline]
pub fn quantize(v: f32) -> i64 {
    (v * 10000.0) as i64
}

#[inline]
fn quantize_target(target: [f32; 6]) -> [i64; 6] {
    target.map(quantize)
}

/// A 1D parameter range `[min, max]` in climate space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Parameter {
    pub min: f32,
    pub max: f32,
}

impl Parameter {
    #[inline]
    pub const fn point(v: f32) -> Self {
        Self { min: v, max: v }
    }

    #[inline]
    pub const fn span(min: f32, max: f32) -> Self {
        Self { min, max }
    }

    /// `Climate.Parameter.distance` on the quantised (`(long)(x * 10000.0F)`) values; `target`
    /// is already quantised.
    #[inline]
    pub fn distance(self, target: i64) -> i64 {
        let above = target - quantize(self.max);
        let below = quantize(self.min) - target;
        if above > 0 { above } else { below.max(0) }
    }

    #[inline]
    pub fn union(self, other: Self) -> Self {
        Self {
            min: self.min.min(other.min),
            max: self.max.max(other.max),
        }
    }
}

/// 6D climate parameter hypercube for a biome entry.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParameterPoint {
    pub temperature: Parameter,
    pub humidity: Parameter,
    pub continentalness: Parameter,
    pub erosion: Parameter,
    pub depth: Parameter,
    pub weirdness: Parameter,
    pub offset: f32,
}

impl ParameterPoint {
    /// Squared Euclidean distance from `target` to this hypercube, including `offset^2`.
    #[inline]
    pub fn fitness(&self, target: [i64; 6]) -> i64 {
        let d0 = self.temperature.distance(target[0]);
        let d1 = self.humidity.distance(target[1]);
        let d2 = self.continentalness.distance(target[2]);
        let d3 = self.erosion.distance(target[3]);
        let d4 = self.depth.distance(target[4]);
        let d5 = self.weirdness.distance(target[5]);
        d0 * d0 + d1 * d1 + d2 * d2 + d3 * d3 + d4 * d4 + d5 * d5 + quantize(self.offset).pow(2)
    }

    #[inline]
    fn as_array(&self) -> [Parameter; 7] {
        [
            self.temperature,
            self.humidity,
            self.continentalness,
            self.erosion,
            self.depth,
            self.weirdness,
            Parameter::point(self.offset),
        ]
    }
}

/// Climate sampler evaluating the 6 climate density functions.
#[derive(Debug, Clone)]
pub struct ClimateSampler {
    pub temperature: DensityFunction,
    pub humidity: DensityFunction,
    pub continentalness: DensityFunction,
    pub erosion: DensityFunction,
    pub depth: DensityFunction,
    pub weirdness: DensityFunction,
}

impl ClimateSampler {
    /// Pre-binds noise pointers on all 6 climate density functions.
    pub fn bind_noises(&mut self, noises: &NoiseMap) {
        self.temperature.bind_noises(noises);
        self.humidity.bind_noises(noises);
        self.continentalness.bind_noises(noises);
        self.erosion.bind_noises(noises);
        self.depth.bind_noises(noises);
        self.weirdness.bind_noises(noises);
    }

    /// Returns `true` if any climate density function depends on `ctx.y`.
    pub fn depends_on_y(&self) -> bool {
        self.temperature.depends_on_y()
            || self.humidity.depends_on_y()
            || self.continentalness.depends_on_y()
            || self.erosion.depends_on_y()
            || self.depth.depends_on_y()
            || self.weirdness.depends_on_y()
    }

    pub fn sample(&self, ctx: FunctionContext, noises: &NoiseMap) -> [f32; 6] {
        [
            self.temperature.compute(ctx, noises) as f32,
            self.humidity.compute(ctx, noises) as f32,
            self.continentalness.compute(ctx, noises) as f32,
            self.erosion.compute(ctx, noises) as f32,
            self.depth.compute(ctx, noises) as f32,
            self.weirdness.compute(ctx, noises) as f32,
        ]
    }

    pub fn sample_cached(
        &self,
        ctx: FunctionContext,
        noises: &NoiseMap,
        cache: &mut EvalCache,
    ) -> [f32; 6] {
        [
            self.temperature.compute_cached(ctx, noises, cache) as f32,
            self.humidity.compute_cached(ctx, noises, cache) as f32,
            self.continentalness.compute_cached(ctx, noises, cache) as f32,
            self.erosion.compute_cached(ctx, noises, cache) as f32,
            self.depth.compute_cached(ctx, noises, cache) as f32,
            self.weirdness.compute_cached(ctx, noises, cache) as f32,
        ]
    }

    /// Evaluates the five 2D climate channels (`temperature`, `humidity`, `continentalness`,
    /// `erosion`, `weirdness`) once per `(x, z)` column so vertical slices only need to update `depth`.
    pub fn sample_2d_channels_cached(
        &self,
        ctx: FunctionContext,
        noises: &NoiseMap,
        cache: &mut EvalCache,
    ) -> [f32; 6] {
        [
            self.temperature.compute_cached(ctx, noises, cache) as f32,
            self.humidity.compute_cached(ctx, noises, cache) as f32,
            self.continentalness.compute_cached(ctx, noises, cache) as f32,
            self.erosion.compute_cached(ctx, noises, cache) as f32,
            0.0,
            self.weirdness.compute_cached(ctx, noises, cache) as f32,
        ]
    }

    /// Evaluates up to 16 `(x, z)` columns at fixed `y` in one batched SIMD pass per channel.
    pub fn sample_batch_2d_cached_16(
        &self,
        xs: &[i32; 16],
        y: i32,
        zs: &[i32; 16],
        noises: &NoiseMap,
        cache: &mut EvalCache,
        include_depth: bool,
    ) -> [[f32; 6]; 16] {
        let mut t = [0.0f64; 16];
        let mut h = [0.0f64; 16];
        let mut c = [0.0f64; 16];
        let mut e = [0.0f64; 16];
        let mut d = [0.0f64; 16];
        let mut w = [0.0f64; 16];
        self.temperature
            .compute_batch_xz(xs, y, zs, noises, cache, &mut t);
        self.humidity
            .compute_batch_xz(xs, y, zs, noises, cache, &mut h);
        self.continentalness
            .compute_batch_xz(xs, y, zs, noises, cache, &mut c);
        self.erosion
            .compute_batch_xz(xs, y, zs, noises, cache, &mut e);
        if include_depth {
            self.depth
                .compute_batch_xz(xs, y, zs, noises, cache, &mut d);
        }
        self.weirdness
            .compute_batch_xz(xs, y, zs, noises, cache, &mut w);
        let mut out = [[0.0f32; 6]; 16];
        for i in 0..16 {
            out[i] = [
                t[i] as f32,
                h[i] as f32,
                c[i] as f32,
                e[i] as f32,
                d[i] as f32,
                w[i] as f32,
            ];
        }
        out
    }

    /// Evaluates `depth` at `ctx` and combines it with precomputed 2D channels.
    #[inline]
    pub fn sample_depth_with_2d(
        &self,
        ctx: FunctionContext,
        noises: &NoiseMap,
        cache: &mut EvalCache,
        mut base_2d: [f32; 6],
    ) -> [f32; 6] {
        base_2d[4] = self.depth.compute_cached(ctx, noises, cache) as f32;
        base_2d
    }

    /// Returns `true` when any channel other than `depth` depends on `Y`.
    pub fn horizontal_channels_depend_on_y(&self) -> bool {
        self.temperature.depends_on_y()
            || self.humidity.depends_on_y()
            || self.continentalness.depends_on_y()
            || self.erosion.depends_on_y()
            || self.weirdness.depends_on_y()
    }
}

/// Pre-quantised 6D climate bounding box (plus pre-squared 7th `offset` distance term).
/// Storing quantised `i64` bounds avoids 14 `f32 -> i64` conversions on every R-tree node visit.
#[derive(Debug, Clone, Copy)]
struct QBox {
    min: [i64; 6],
    max: [i64; 6],
    offset_dist_sq: i64,
}

impl QBox {
    #[inline]
    fn from_bounds(b: &[Parameter; 7]) -> Self {
        let d6 = b[6].distance(0);
        Self {
            min: [
                quantize(b[0].min),
                quantize(b[1].min),
                quantize(b[2].min),
                quantize(b[3].min),
                quantize(b[4].min),
                quantize(b[5].min),
            ],
            max: [
                quantize(b[0].max),
                quantize(b[1].max),
                quantize(b[2].max),
                quantize(b[3].max),
                quantize(b[4].max),
                quantize(b[5].max),
            ],
            offset_dist_sq: d6 * d6,
        }
    }

    #[inline]
    fn from_point(p: &ParameterPoint) -> Self {
        let off = quantize(p.offset);
        Self {
            min: [
                quantize(p.temperature.min),
                quantize(p.humidity.min),
                quantize(p.continentalness.min),
                quantize(p.erosion.min),
                quantize(p.depth.min),
                quantize(p.weirdness.min),
            ],
            max: [
                quantize(p.temperature.max),
                quantize(p.humidity.max),
                quantize(p.continentalness.max),
                quantize(p.erosion.max),
                quantize(p.depth.max),
                quantize(p.weirdness.max),
            ],
            offset_dist_sq: off * off,
        }
    }

    #[inline(always)]
    fn dist_sq(&self, target: [i64; 6]) -> i64 {
        let d0 = axis_dist(self.min[0], self.max[0], target[0]);
        let d1 = axis_dist(self.min[1], self.max[1], target[1]);
        let d2 = axis_dist(self.min[2], self.max[2], target[2]);
        let d3 = axis_dist(self.min[3], self.max[3], target[3]);
        let d4 = axis_dist(self.min[4], self.max[4], target[4]);
        let d5 = axis_dist(self.min[5], self.max[5], target[5]);
        d0 * d0 + d1 * d1 + d2 * d2 + d3 * d3 + d4 * d4 + d5 * d5 + self.offset_dist_sq
    }
}

#[inline(always)]
fn axis_dist(min: i64, max: i64, target: i64) -> i64 {
    let above = target - max;
    let below = min - target;
    if above > 0 { above } else { below.max(0) }
}

#[derive(Debug, Clone, Copy)]
struct QLeaf {
    qbox: QBox,
    id: u32,
    is_zero_depth: bool,
}

#[derive(Debug, Clone, Copy)]
struct FlatNode {
    bounds: QBox,
    start: u32,
    len: u16,
    is_leaf: bool,
}

/// Contiguous flat R-tree with pre-quantised integer bounds.
#[derive(Debug, Clone)]
struct FlatRTree {
    nodes: Vec<FlatNode>,
    leaves: Vec<QLeaf>,
}

impl FlatRTree {
    fn from_node(root: &RTreeNode) -> Self {
        let mut tree = Self {
            nodes: Vec::new(),
            leaves: Vec::new(),
        };
        tree.flatten(root);
        tree
    }

    fn flatten(&mut self, node: &RTreeNode) -> usize {
        let idx = self.nodes.len();
        self.nodes.push(FlatNode {
            bounds: QBox::from_bounds(node.bounds()),
            start: 0,
            len: 0,
            is_leaf: false,
        });
        match node {
            RTreeNode::Leaf { entries, .. } => {
                let start = self.leaves.len() as u32;
                for &(point, id) in entries {
                    self.leaves.push(QLeaf {
                        qbox: QBox::from_point(&point),
                        id,
                        is_zero_depth: point.depth.min == 0.0 && point.depth.max == 0.0,
                    });
                }
                self.nodes[idx].start = start;
                self.nodes[idx].len = entries.len() as u16;
                self.nodes[idx].is_leaf = true;
            }
            RTreeNode::Branch { children, .. } => {
                // Allocate all direct children contiguously so branch iteration is a flat slice.
                let start = self.nodes.len();
                self.nodes[idx].start = start as u32;
                self.nodes[idx].len = children.len() as u16;
                self.nodes[idx].is_leaf = false;
                for child in children {
                    self.nodes.push(FlatNode {
                        bounds: QBox::from_bounds(child.bounds()),
                        start: 0,
                        len: 0,
                        is_leaf: false,
                    });
                }
                for (i, child) in children.iter().enumerate() {
                    self.populate_existing(start + i, child);
                }
            }
        }
        idx
    }

    fn populate_existing(&mut self, idx: usize, node: &RTreeNode) {
        match node {
            RTreeNode::Leaf { entries, .. } => {
                let start = self.leaves.len() as u32;
                for &(point, id) in entries {
                    self.leaves.push(QLeaf {
                        qbox: QBox::from_point(&point),
                        id,
                        is_zero_depth: point.depth.min == 0.0 && point.depth.max == 0.0,
                    });
                }
                self.nodes[idx].start = start;
                self.nodes[idx].len = entries.len() as u16;
                self.nodes[idx].is_leaf = true;
            }
            RTreeNode::Branch { children, .. } => {
                let start = self.nodes.len();
                self.nodes[idx].start = start as u32;
                self.nodes[idx].len = children.len() as u16;
                self.nodes[idx].is_leaf = false;
                for child in children {
                    self.nodes.push(FlatNode {
                        bounds: QBox::from_bounds(child.bounds()),
                        start: 0,
                        len: 0,
                        is_leaf: false,
                    });
                }
                for (i, child) in children.iter().enumerate() {
                    self.populate_existing(start + i, child);
                }
            }
        }
    }

    /// `Climate.RTree.Node.search`: a node descends only into children strictly closer than the
    /// current best, so an equal-distance tie keeps the earlier leaf (or the seeded `lastResult`).
    #[inline]
    fn search(&self, target: [i64; 6], best: &mut (u32, i64, bool, Option<QLeaf>)) {
        if self.nodes.is_empty() || best.1 == 0 {
            return;
        }
        self.search_node(0, target, best);
    }

    fn search_node(
        &self,
        idx: usize,
        target: [i64; 6],
        best: &mut (u32, i64, bool, Option<QLeaf>),
    ) {
        let node = self.nodes[idx];
        if node.bounds.dist_sq(target) >= best.1 {
            return;
        }
        let start = node.start as usize;
        let end = start + node.len as usize;
        if node.is_leaf {
            for &leaf in &self.leaves[start..end] {
                let d = leaf.qbox.dist_sq(target);
                if d < best.1 {
                    *best = (leaf.id, d, leaf.is_zero_depth, Some(leaf));
                    if d == 0 {
                        return;
                    }
                }
            }
        } else {
            for child_idx in start..end {
                self.search_node(child_idx, target, best);
                if best.1 == 0 {
                    return;
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
enum RTreeNode {
    Leaf {
        bounds: [Parameter; 7],
        entries: Vec<(ParameterPoint, u32)>,
    },
    Branch {
        bounds: [Parameter; 7],
        children: Vec<RTreeNode>,
    },
}

impl RTreeNode {
    fn bounds(&self) -> &[Parameter; 7] {
        match self {
            RTreeNode::Leaf { bounds, .. } => bounds,
            RTreeNode::Branch { bounds, .. } => bounds,
        }
    }
}

fn union_bounds(items: &[[Parameter; 7]]) -> [Parameter; 7] {
    let mut acc = items[0];
    for b in &items[1..] {
        for i in 0..7 {
            acc[i] = acc[i].union(b[i]);
        }
    }
    acc
}

/// `Climate.ParameterList`'s default `maxChildren` (vanilla `Climate.RTree.create`).
const RTREE_MAX_CHILDREN: usize = 19;
/// `Climate.ParameterPoint.parameterSpace().size()`.
const RTREE_DIMS: usize = 7;

/// `Climate.Parameter`'s quantised midpoint, `(min + max) / 2L` (Java truncates toward zero).
#[inline]
fn midpoint(p: Parameter) -> i64 {
    (quantize(p.min) + quantize(p.max)) / 2
}

/// `Climate.RTree.lambda$build$0`: the sort key when a node has `maxChildren` or fewer children.
fn abs_midpoint_sum(node: &RTreeNode, dims: usize) -> i64 {
    let bounds = node.bounds();
    (0..dims).map(|d| midpoint(bounds[d]).abs()).sum()
}

/// `Climate.RTree.cost`: the total span of a node's parameter space.
fn parameter_space_cost(bounds: &[Parameter; 7]) -> i64 {
    bounds
        .iter()
        .map(|p| (quantize(p.max) - quantize(p.min)).abs())
        .sum()
}

/// `Climate.RTree.sort`: order nodes by `dim`, then the remaining dimensions cyclically.
/// `abs` selects the variant that compares `abs(midpoint)`, used for the final bucket order.
fn sort_cyclic(nodes: &mut [RTreeNode], dims: usize, dim: usize, abs: bool) {
    nodes.sort_by(|a, b| {
        for i in 0..dims {
            let d = (dim + i) % dims;
            let ka = midpoint(a.bounds()[d]);
            let kb = midpoint(b.bounds()[d]);
            let (ka, kb) = if abs { (ka.abs(), kb.abs()) } else { (ka, kb) };
            match ka.cmp(&kb) {
                std::cmp::Ordering::Equal => {}
                ord => return ord,
            }
        }
        std::cmp::Ordering::Equal
    });
}

/// `Climate.RTree.SubTree`: the union of the children's parameter spaces.
fn subtree(children: Vec<RTreeNode>) -> RTreeNode {
    let boxes: Vec<[Parameter; 7]> = children.iter().map(|child| *child.bounds()).collect();
    RTreeNode::Branch {
        bounds: union_bounds(&boxes),
        children,
    }
}

/// `Climate.RTree.bucketize`: split the sorted nodes into buckets of
/// `maxChildren^floor(log_maxChildren(n - 0.01))` nodes.
fn bucketize(nodes: &[RTreeNode], max_children: usize) -> Vec<RTreeNode> {
    let max = max_children as f64;
    let size = max.powf(((nodes.len() as f64 - 0.01).ln() / max.ln()).floor()) as usize;
    let size = size.max(1);
    let mut buckets = Vec::new();
    let mut bucket = Vec::new();
    for node in nodes {
        bucket.push(node.clone());
        if bucket.len() >= size {
            buckets.push(subtree(std::mem::take(&mut bucket)));
        }
    }
    if !bucket.is_empty() {
        buckets.push(subtree(bucket));
    }
    buckets
}

/// `Climate.RTree.build`: the exact split that fixes the child order the nearest-neighbour search
/// walks, and with it the biome an exact distance tie resolves to.
fn build_node(dims: usize, mut nodes: Vec<RTreeNode>, max_children: usize) -> RTreeNode {
    assert!(!nodes.is_empty(), "need at least one child to build a node");
    if nodes.len() == 1 {
        return nodes.pop().unwrap();
    }
    if nodes.len() <= max_children {
        nodes.sort_by_key(|node| abs_midpoint_sum(node, dims));
        return subtree(nodes);
    }
    let mut best_cost = i64::MAX;
    let mut best_dim = 0usize;
    let mut best_buckets: Vec<RTreeNode> = Vec::new();
    for dim in 0..dims {
        sort_cyclic(&mut nodes, dims, dim, false);
        let buckets = bucketize(&nodes, max_children);
        let cost: i64 = buckets
            .iter()
            .map(|bucket| parameter_space_cost(bucket.bounds()))
            .sum();
        if best_cost > cost {
            best_cost = cost;
            best_dim = dim;
            best_buckets = buckets;
        }
    }
    // Vanilla re-sorts the winning buckets with `abs(midpoint)` before rebuilding them.
    sort_cyclic(&mut best_buckets, dims, best_dim, true);
    let children: Vec<RTreeNode> = best_buckets
        .into_iter()
        .map(|bucket| {
            let RTreeNode::Branch { children, .. } = bucket else {
                unreachable!("bucketize only builds subtrees")
            };
            build_node(dims, children, max_children)
        })
        .collect();
    subtree(children)
}

fn build_rtree(entries: Vec<(ParameterPoint, u32)>) -> Option<RTreeNode> {
    if entries.is_empty() {
        return None;
    }
    let leaves: Vec<RTreeNode> = entries
        .into_iter()
        .map(|(point, id)| RTreeNode::Leaf {
            bounds: point.as_array(),
            entries: vec![(point, id)],
        })
        .collect();
    Some(build_node(RTREE_DIMS, leaves, RTREE_MAX_CHILDREN))
}

/// Nearest-neighbor biome lookup in 6D climate space.
#[derive(Debug, Clone)]
pub struct MultiNoiseBiomeSource {
    pub entries: Vec<(ParameterPoint, u32)>,
    tree: Option<Box<FlatRTree>>,
    zero_depth_tree: Option<Box<FlatRTree>>,
    non_zero_depth_tree: Option<Box<FlatRTree>>,
    zero_depth_invariant: bool,
}

impl MultiNoiseBiomeSource {
    pub fn new(entries: Vec<(ParameterPoint, u32)>) -> Self {
        let zero_depth_invariant = !entries.is_empty()
            && entries
                .iter()
                .all(|(p, _)| (p.depth.min == 0.0 && p.depth.max == 0.0) || p.depth.min > 0.0);
        let (zero_depth_tree, non_zero_depth_tree) = if zero_depth_invariant {
            let zero_entries: Vec<_> = entries
                .iter()
                .copied()
                .filter(|(p, _)| p.depth.min == 0.0 && p.depth.max == 0.0)
                .collect();
            let non_zero_entries: Vec<_> = entries
                .iter()
                .copied()
                .filter(|(p, _)| p.depth.min > 0.0)
                .collect();
            (
                build_rtree(zero_entries).map(|n| Box::new(FlatRTree::from_node(&n))),
                build_rtree(non_zero_entries).map(|n| Box::new(FlatRTree::from_node(&n))),
            )
        } else {
            (None, None)
        };
        let tree = build_rtree(entries.clone()).map(|n| Box::new(FlatRTree::from_node(&n)));
        Self {
            entries,
            tree,
            zero_depth_tree,
            non_zero_depth_tree,
            zero_depth_invariant,
        }
    }

    pub fn find_biome(&self, target: [f32; 6]) -> u32 {
        self.find_biome_with_zero_depth_flag(target).0
    }

    /// Evaluates the closest `depth == [0.0, 0.0]` surface biome for a 2D column `base_2d`
    /// (with `base_2d[4] == 0.0`), returning `Some((biome_id, dist_sq_5d))` (in quantised
    /// units) when `zero_depth_invariant` holds.
    ///
    /// Because every `depth == [0.0, 0.0]` biome's 6D squared fitness at any depth `d` is
    /// `dist_sq_5d + d * d`, this single column lookup determines the best surface biome across
    /// all 64 vertical biome cells in the column; vertical queries only need to test the tiny
    /// [`Self::non_zero_depth_tree`] (cave biomes).
    #[inline]
    pub fn find_zero_depth_column_biome(&self, mut base_2d: [f32; 6]) -> Option<(u32, i64)> {
        if !self.zero_depth_invariant {
            return None;
        }
        base_2d[4] = 0.0;
        let tree = self.zero_depth_tree.as_ref()?;
        let q = quantize_target(base_2d);
        let key = std::ptr::from_ref(tree.as_ref()) as usize;
        let mut best = last_rtree_hint(key, q, true);
        tree.search(q, &mut best);
        if let Some(leaf) = best.3 {
            store_rtree_hint(key, leaf);
        }
        Some((best.0, best.1))
    }

    /// Given the precomputed best `depth == [0.0, 0.0]` surface biome `(zero_biome, zero_dist_sq_5d)`
    /// for a column, returns the winning biome at `target` by checking only non-zero-depth (cave)
    /// biomes when `target[4] > 0.0`.
    #[inline]
    pub fn find_biome_with_column_zero_depth(
        &self,
        target: [f32; 6],
        zero_biome: u32,
        zero_dist_sq_5d: i64,
    ) -> u32 {
        let q = quantize_target(target);
        let d = q[4];
        if target[4] <= 0.0 {
            return zero_biome;
        }
        let Some(cave_tree) = &self.non_zero_depth_tree else {
            return zero_biome;
        };
        let mut best = (zero_biome, zero_dist_sq_5d + d * d, true, None);
        cave_tree.search(q, &mut best);
        best.0
    }

    /// Evaluates the winning biome at `target` and returns `(biome_id, holds_for_all_non_positive_depth)`.
    /// When `target[4] == 0.0` and the second element is `true`, any query with the same 5 horizontal
    /// climate channels and `depth <= 0.0` is mathematically guaranteed to return `biome_id`.
    #[inline]
    pub fn find_biome_with_zero_depth_flag(&self, target: [f32; 6]) -> (u32, bool) {
        let q = quantize_target(target);
        if let Some(tree) = &self.tree {
            let key = std::ptr::from_ref(tree.as_ref()) as usize;
            let mut best = last_rtree_hint(key, q, false);
            tree.search(q, &mut best);
            if let Some(leaf) = best.3 {
                store_rtree_hint(key, leaf);
            }
            return (best.0, self.zero_depth_invariant && best.2);
        }
        let mut best_id = 0u32;
        let mut best_dist = i64::MAX;
        let mut best_zero = false;
        for &(point, biome_id) in &self.entries {
            let d = point.fitness(q);
            if d < best_dist {
                best_dist = d;
                best_id = biome_id;
                best_zero = point.depth.min == 0.0 && point.depth.max == 0.0;
            }
        }
        (best_id, self.zero_depth_invariant && best_zero)
    }
}

thread_local! {
    /// Vanilla `Climate.RTree.lastResult`: thread-local hint used to seed each nearest-neighbor
    /// search so exact distance ties keep the previous winning leaf.
    static RTREE_LAST: std::cell::Cell<Option<(usize, QLeaf)>> =
        const { std::cell::Cell::new(None) };
}

#[inline]
fn last_rtree_hint(
    key: usize,
    target: [i64; 6],
    default_zero: bool,
) -> (u32, i64, bool, Option<QLeaf>) {
    if let Some((k, leaf)) = RTREE_LAST.with(std::cell::Cell::get)
        && k == key
    {
        return (
            leaf.id,
            leaf.qbox.dist_sq(target),
            leaf.is_zero_depth,
            Some(leaf),
        );
    }
    (0u32, i64::MAX, default_zero, None)
}

#[inline]
fn store_rtree_hint(key: usize, leaf: QLeaf) {
    RTREE_LAST.with(|c| c.set(Some((key, leaf))));
}

/// Vanilla End biome selection (`TheEndBiomeSource` thresholds on `erosion` / `end/islands`).
#[derive(Debug, Clone, Copy)]
pub struct EndBiomeSource {
    pub the_end: u32,
    pub highlands: u32,
    pub midlands: u32,
    pub islands: u32,
    pub barrens: u32,
}

impl EndBiomeSource {
    #[inline]
    pub fn find_biome(&self, block_x: i32, block_z: i32, erosion: f32) -> u32 {
        if self.is_central_island(block_x, block_z) {
            self.the_end
        } else if erosion > 0.25 {
            self.highlands
        } else if erosion >= -0.0625 {
            self.midlands
        } else if erosion < -0.21875 {
            self.islands
        } else {
            self.barrens
        }
    }

    /// `TheEndBiomeSource`: chunk coordinates within 64 chunks of the origin are the main island.
    #[inline]
    pub fn is_central_island(&self, block_x: i32, block_z: i32) -> bool {
        let chunk_x = i64::from(block_x >> 4);
        let chunk_z = i64::from(block_z >> 4);
        chunk_x * chunk_x + chunk_z * chunk_z <= 4096
    }

    /// The block position `TheEndBiomeSource` samples the erosion (height) at: the chunk's
    /// `(chunk * 2 + 1) * 8` weird coordinates.
    #[inline]
    pub fn erosion_sample_xz(block_x: i32, block_z: i32) -> (i32, i32) {
        (((block_x >> 4) * 2 + 1) * 8, ((block_z >> 4) * 2 + 1) * 8)
    }
}

/// [PATCH NOTE: AVX2-BIOME-6D] Computes 6D climate squared distance between `target` and
/// parameter range `[min[i], max[i]]` using runtime-dispatched AVX2 `__m256` (8-lane f32).
#[inline]
pub fn climate_dist_sq_6d(target: [f32; 6], mins: [f32; 6], maxs: [f32; 6]) -> f32 {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        if std::arch::is_x86_feature_detected!("avx2") {
            return unsafe { climate_dist_sq_6d_avx2(target, mins, maxs) };
        }
    }
    let mut sum = 0.0f32;
    for i in 0..6 {
        let d = if target[i] < mins[i] {
            mins[i] - target[i]
        } else if target[i] > maxs[i] {
            target[i] - maxs[i]
        } else {
            0.0
        };
        sum += d * d;
    }
    sum
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[target_feature(enable = "avx2")]
unsafe fn climate_dist_sq_6d_avx2(target: [f32; 6], mins: [f32; 6], maxs: [f32; 6]) -> f32 {
    #[cfg(target_arch = "x86")]
    use std::arch::x86::*;
    #[cfg(target_arch = "x86_64")]
    use std::arch::x86_64::*;

    let t = _mm256_set_ps(
        0.0, 0.0, target[5], target[4], target[3], target[2], target[1], target[0],
    );
    let lo = _mm256_set_ps(
        0.0, 0.0, mins[5], mins[4], mins[3], mins[2], mins[1], mins[0],
    );
    let hi = _mm256_set_ps(
        0.0, 0.0, maxs[5], maxs[4], maxs[3], maxs[2], maxs[1], maxs[0],
    );
    let zero = _mm256_setzero_ps();
    let d_lo = _mm256_max_ps(_mm256_sub_ps(lo, t), zero);
    let d_hi = _mm256_max_ps(_mm256_sub_ps(t, hi), zero);
    let d = _mm256_add_ps(d_lo, d_hi);
    let sq = _mm256_mul_ps(d, d);
    let mut out = [0.0f32; 8];
    unsafe { _mm256_storeu_ps(out.as_mut_ptr(), sq) };
    out[0] + out[1] + out[2] + out[3] + out[4] + out[5]
}

#[cfg(test)]
mod tests {
    /// Regression: the end's main island is 64 *chunks* wide (not 64 quarts), and its height noise
    /// is sampled at each chunk's `(chunk * 2 + 1) * 8` weird coordinates.
    #[test]
    fn end_main_island_spans_64_chunks() {
        let end = EndBiomeSource {
            the_end: 1,
            highlands: 2,
            midlands: 3,
            islands: 4,
            barrens: 5,
        };
        assert!(end.is_central_island(1000, 0));
        assert!(!end.is_central_island(1100, 0));
        assert!(end.is_central_island(-1008, 0));
        assert_eq!(end.find_biome(1000, 0, 0.9), 1);
        assert_eq!(end.find_biome(1100, 0, 0.9), 2);
        assert_eq!(end.find_biome(1100, 0, 0.0), 3);
        assert_eq!(end.find_biome(1100, 0, -0.1), 5);
        assert_eq!(end.find_biome(1100, 0, -0.5), 4);
        assert_eq!(EndBiomeSource::erosion_sample_xz(-1, 17), (-8, 24));
    }

    use super::*;

    #[test]
    fn nearest_biome_matches_closest_climate_point() {
        let source = MultiNoiseBiomeSource::new(vec![
            (
                ParameterPoint {
                    temperature: Parameter::span(-1.0, -0.2),
                    humidity: Parameter::span(-1.0, 1.0),
                    continentalness: Parameter::span(-1.0, 1.0),
                    erosion: Parameter::span(-1.0, 1.0),
                    depth: Parameter::point(0.0),
                    weirdness: Parameter::span(-1.0, 1.0),
                    offset: 0.0,
                },
                1,
            ),
            (
                ParameterPoint {
                    temperature: Parameter::span(0.2, 1.0),
                    humidity: Parameter::span(-1.0, 1.0),
                    continentalness: Parameter::span(-1.0, 1.0),
                    erosion: Parameter::span(-1.0, 1.0),
                    depth: Parameter::point(0.0),
                    weirdness: Parameter::span(-1.0, 1.0),
                    offset: 0.0,
                },
                2,
            ),
        ]);
        assert_eq!(source.find_biome([-0.5, 0.0, 0.0, 0.0, 0.0, 0.0]), 1);
        assert_eq!(source.find_biome([0.6, 0.0, 0.0, 0.0, 0.0, 0.0]), 2);
    }

    /// The five 26.3 nether parameter points in report order (`reports/biome_parameters/
    /// minecraft/nether.json`); ids identify nether_wastes, soul_sand_valley, crimson_forest,
    /// warped_forest and basalt_deltas.
    fn nether_parameter_points() -> Vec<(ParameterPoint, u32)> {
        fn point(temperature: f32, humidity: f32, offset: f32) -> ParameterPoint {
            ParameterPoint {
                temperature: Parameter::point(temperature),
                humidity: Parameter::point(humidity),
                continentalness: Parameter::point(0.0),
                erosion: Parameter::point(0.0),
                depth: Parameter::point(0.0),
                weirdness: Parameter::point(0.0),
                offset,
            }
        }
        vec![
            (point(0.0, 0.0, 0.0), 10),
            (point(0.0, -0.5, 0.0), 11),
            (point(0.4, 0.0, 0.0), 12),
            (point(0.0, 0.5, 0.375), 13),
            (point(-0.5, 0.0, 0.175), 14),
        ]
    }

    /// Regression: vanilla `Climate.RTree` orders a node of at most 19 entries by the sum of its
    /// absolute quantised midpoints, so a target exactly between two biomes resolves to the
    /// earlier one: wastes (0), crimson (4000), soul (5000), basalt (6750), warped (8750). The
    /// previous insertion-order tree returned `soul_sand_valley` on the crimson/soul tie.
    #[test]
    fn distance_ties_follow_vanillas_rtree_child_order() {
        let source = MultiNoiseBiomeSource::new(nether_parameter_points());
        // Quantised temperature exactly 2000: wastes and crimson_forest are equidistant.
        assert_eq!(source.find_biome([0.2, 0.1, 0.0, 0.0, 0.0, 0.0]), 10);
        // Quantised humidity exactly -2500: wastes and soul_sand_valley are equidistant.
        assert_eq!(source.find_biome([0.1, -0.25, 0.0, 0.0, 0.0, 0.0]), 10);
        // temperature 8000 and humidity -7300 put crimson_forest and soul_sand_valley at the
        // same (smallest) distance; crimson sorts before soul.
        assert_eq!(source.find_biome([0.8, -0.73, 0.0, 0.0, 0.0, 0.0]), 12);
    }

    /// Regression: vanilla `Climate.RTree.search` seeds every query with the thread-local
    /// `lastResult`, so an exact tie keeps the biome the previous query returned.
    #[test]
    fn a_cached_last_result_wins_a_distance_tie() {
        let source = MultiNoiseBiomeSource::new(nether_parameter_points());
        // Deep in soul_sand_valley's humidity band.
        assert_eq!(source.find_biome([0.0, -0.6, 0.0, 0.0, 0.0, 0.0]), 11);
        // The crimson/soul tie now keeps the cached soul_sand_valley instead of crimson_forest.
        assert_eq!(source.find_biome([0.8, -0.73, 0.0, 0.0, 0.0, 0.0]), 11);
    }

    /// Regression: `lastResult` is a field of the RTree instance (26.3 `Climate.RTree`), so the
    /// cached tie winner of one source never leaks into another source built from the same points.
    /// This is why a fresh thread/tree resolves the tie by build order.
    #[test]
    fn a_last_result_hint_is_per_tree_not_global() {
        let warmed = MultiNoiseBiomeSource::new(nether_parameter_points());
        assert_eq!(warmed.find_biome([0.0, -0.6, 0.0, 0.0, 0.0, 0.0]), 11);
        assert_eq!(warmed.find_biome([0.8, -0.73, 0.0, 0.0, 0.0, 0.0]), 11);
        let fresh = MultiNoiseBiomeSource::new(nether_parameter_points());
        assert_eq!(fresh.find_biome([0.8, -0.73, 0.0, 0.0, 0.0, 0.0]), 12);
    }
}
