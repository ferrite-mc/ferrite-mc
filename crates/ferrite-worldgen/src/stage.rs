//! Opt-in per-stage wall-clock accounting for chunk generation.
//!
//! Compiled out unless the `stage-timers` cargo feature is on (benchmarks only), so the hot path
//! carries no timers: [`enter`] is then an empty inline function.
//! At runtime it also stays off until [`set_enabled`] is called. When enabled (benchmarks
//! only) every guard records its *exclusive* time, i.e. time spent in nested stages is
//! subtracted from the parent, so the table adds up to the outermost stage.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

macro_rules! stages {
    ($($name:ident => $label:literal,)*) => {
        /// A named slice of chunk generation.
        #[derive(Clone, Copy, Debug)]
        #[repr(usize)]
        pub enum Stage { $($name,)* }
        /// Display names, indexed by `Stage as usize`.
        pub const NAMES: &[&str] = &[$($label,)*];
    };
}

stages! {
    Generate => "generate (glue/other)",
    Beardifier => "beardifier setup",
    Prewarm2d => "density: 2d prewarm",
    Corners => "density: cell corners",
    CellFill => "density: cell fill + aquifer",
    Biomes => "biomes per quart",
    SurfaceRules => "surface rules",
    Carvers => "carvers",
    TerrainPost => "terrain post (mineshaft/structs)",
    HeightScan => "heightmap scan / floors",
    LakesGeodes => "features: lakes+geodes",
    StructBlocks => "structure blocks/templates",
    Decorate => "decorate (legacy pass)",
    Ores => "features: ores",
    UgDeco => "features: underground deco",
    Springs => "features: springs",
    Vegetation => "features: vegetation/trees",
    TopLayer => "features: top layer",
    Pack => "section palette pack",
    Heightmaps => "heightmaps",
    Light => "light",
}

const COUNT: usize = NAMES.len();
#[cfg_attr(not(feature = "stage-timers"), allow(dead_code))]
static ENABLED: AtomicBool = AtomicBool::new(false);
static TOTALS: [AtomicU64; COUNT] = [const { AtomicU64::new(0) }; COUNT];

thread_local! {
    static CHILD_NS: Cell<u64> = const { Cell::new(0) };
}

/// Turns accounting on or off for the whole process.
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

/// Returns `(label, exclusive nanoseconds)` for every stage and resets the counters.
pub fn take() -> Vec<(&'static str, u64)> {
    NAMES
        .iter()
        .zip(&TOTALS)
        .map(|(name, total)| (*name, total.swap(0, Ordering::Relaxed)))
        .collect()
}

/// Runs `f` as `stage`.
#[inline]
pub fn time<R>(stage: Stage, f: impl FnOnce() -> R) -> R {
    let _guard = enter(stage);
    f()
}

/// Guard returned by [`enter`]; records on drop.
pub struct Guard {
    active: Option<(Stage, Instant, u64)>,
}

/// Starts timing `stage` until the guard is dropped.
#[cfg(not(feature = "stage-timers"))]
#[inline(always)]
pub fn enter(_stage: Stage) -> Guard {
    Guard { active: None }
}

/// Starts timing `stage` until the guard is dropped.
#[cfg(feature = "stage-timers")]
#[inline]
pub fn enter(stage: Stage) -> Guard {
    if !ENABLED.load(Ordering::Relaxed) {
        return Guard { active: None };
    }
    let outer_children = CHILD_NS.with(|c| c.replace(0));
    Guard {
        active: Some((stage, Instant::now(), outer_children)),
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        if let Some((stage, start, outer_children)) = self.active.take() {
            let elapsed = start.elapsed().as_nanos() as u64;
            let children = CHILD_NS.with(|c| c.replace(outer_children + elapsed));
            TOTALS[stage as usize].fetch_add(elapsed.saturating_sub(children), Ordering::Relaxed);
        }
    }
}

#[cfg(all(test, feature = "stage-timers"))]
mod tests {
    use super::*;

    #[test]
    fn nested_stages_report_exclusive_time() {
        set_enabled(true);
        let _ = take();
        {
            let _outer = enter(Stage::Generate);
            std::thread::sleep(std::time::Duration::from_millis(5));
            {
                let _inner = enter(Stage::Ores);
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
        set_enabled(false);
        let table = take();
        let get = |s: Stage| table[s as usize].1;
        assert!(get(Stage::Ores) >= 20_000_000);
        assert!(get(Stage::Generate) >= 5_000_000);
        assert!(
            get(Stage::Generate) < 18_000_000,
            "children must be subtracted"
        );
    }
}
