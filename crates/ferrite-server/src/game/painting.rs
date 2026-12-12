//! Painting variants and where one fits (vanilla `Painting.create` / `survives`).

use std::path::Path;
use std::sync::OnceLock;

/// Entity metadata slot of the painting variant (after the hanging entity's direction).
pub const VARIANT_INDEX: u8 = 9;

pub struct Variant {
    pub name: String,
    pub width: i32,
    pub height: i32,
    pub placeable: bool,
}

/// Every variant, in the registry order the client is sent (sorted by name), so an index is
/// the network id. Empty when the vanilla data is missing.
pub fn variants() -> &'static [Variant] {
    static VARIANTS: OnceLock<Vec<Variant>> = OnceLock::new();
    VARIANTS.get_or_init(|| {
        let root =
            ferrite_protocol::vanilla_generated_dir(Some(Path::new(env!("CARGO_MANIFEST_DIR"))));
        load(&root.join("data/minecraft")).unwrap_or_default()
    })
}

fn load(data: &Path) -> Option<Vec<Variant>> {
    let read = |path: &Path| -> Option<serde_json::Value> {
        serde_json::from_slice(&std::fs::read(path).ok()?).ok()
    };
    let tag = read(&data.join("tags/painting_variant/placeable.json"))?;
    let placeable: Vec<&str> = tag["values"]
        .as_array()?
        .iter()
        .filter_map(serde_json::Value::as_str)
        .collect();
    let mut names: Vec<String> = std::fs::read_dir(data.join("painting_variant"))
        .ok()?
        .filter_map(|entry| {
            let file = entry.ok()?.file_name();
            Some(file.to_str()?.strip_suffix(".json")?.to_owned())
        })
        .collect();
    names.sort();
    names
        .into_iter()
        .map(|name| {
            let json = read(&data.join(format!("painting_variant/{name}.json")))?;
            let name = format!("minecraft:{name}");
            Some(Variant {
                placeable: placeable.contains(&name.as_str()),
                width: i32::try_from(json["width"].as_i64()?).ok()?,
                height: i32::try_from(json["height"].as_i64()?).ok()?,
                name,
            })
        })
        .collect()
}

pub fn id_of(name: &str) -> Option<i32> {
    let at = variants().iter().position(|variant| variant.name == name)?;
    i32::try_from(at).ok()
}

/// The wall cells a painting hung at `origin` covers. `facing` is the direction it looks
/// (2 north, 3 south, 4 west, 5 east); even sizes grow left of the viewer and upwards.
pub fn cells(origin: [i32; 3], facing: i32, width: i32, height: i32) -> Vec<[i32; 3]> {
    // Vanilla `Direction.getCounterClockWise` of the facing.
    let (side_x, side_z) = match facing {
        2 => (-1, 0),
        3 => (1, 0),
        4 => (0, 1),
        _ => (0, -1),
    };
    let first = |size: i32| -((size - 1) / 2);
    let mut cells = Vec::new();
    for across in first(width)..first(width) + width {
        for up in first(height)..first(height) + height {
            cells.push([
                origin[0] + side_x * across,
                origin[1] + up,
                origin[2] + side_z * across,
            ]);
        }
    }
    cells
}

/// Picks one of the biggest placeable variants whose every cell passes `free`.
pub fn choose(
    origin: [i32; 3],
    facing: i32,
    free: impl Fn([i32; 3]) -> bool,
    pick: usize,
) -> Option<i32> {
    let fitting: Vec<(usize, i32)> = variants()
        .iter()
        .enumerate()
        .filter(|(_, v)| v.placeable)
        .filter(|(_, v)| {
            cells(origin, facing, v.width, v.height)
                .into_iter()
                .all(&free)
        })
        .map(|(id, v)| (id, v.width * v.height))
        .collect();
    let largest = fitting.iter().map(|(_, area)| *area).max()?;
    let best: Vec<usize> = fitting
        .iter()
        .filter(|(_, area)| *area == largest)
        .map(|(id, _)| *id)
        .collect();
    i32::try_from(best[pick % best.len()]).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_painting_takes_the_biggest_size_the_wall_allows() {
        if variants().is_empty() {
            return;
        }
        // A wall two wide and one high facing south, starting at the clicked cell.
        let wall = |cell: [i32; 3]| cell[1] == 0 && (0..2).contains(&cell[0]) && cell[2] == 0;
        let id = choose([0, 0, 0], 3, wall, 0).expect("something fits");
        let variant = &variants()[usize::try_from(id).unwrap()];
        assert_eq!((variant.width, variant.height), (2, 1));
        assert_eq!(id_of(&variant.name), Some(id));
        assert_eq!(choose([0, 0, 0], 3, |_| false, 0), None);
    }

    #[test]
    fn covered_cells_follow_the_viewer() {
        assert_eq!(cells([0, 0, 0], 3, 2, 1), [[0, 0, 0], [1, 0, 0]]);
        assert_eq!(cells([0, 0, 0], 2, 2, 1), [[0, 0, 0], [-1, 0, 0]]);
        assert_eq!(cells([5, 5, 5], 5, 1, 3), [[5, 4, 5], [5, 5, 5], [5, 6, 5]]);
    }
}
