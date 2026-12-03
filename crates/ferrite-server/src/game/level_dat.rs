//! `level.dat`: the vanilla 26.3 `Data` compound.
//!
//! A real 26.3 `level.dat` holds `DataVersion`, `version` (the level storage format),
//! `Version` (`Id`, `Name`, `Series`, `Snapshot`), `version_history`, `LevelName`, `LastPlayed`,
//! `GameType`, `difficulty_settings` (`difficulty`, `hardcore`, `locked`), `allowCommands`,
//! `initialized`, `WasModded`, `ServerBrands`, `DataPacks` and `spawn` (`pos`, `dimension`,
//! `yaw`, `pitch`). Weather, clocks, game rules, the world border and the world generation
//! settings live in their own `data/minecraft/*.dat` files in 26.x; the time and weather fields
//! Ferrite keeps in `Data` are written by `anvil::write_clock`.
//!
//! Every write is a merge: the modelled fields are set and every other field already in the
//! file (a vanilla world's, a plugin's, a newer version's) is kept untouched.

use std::path::Path;

use ferrite_nbt::{Compound, List, Tag, binary};

/// `DataVersion` of Minecraft 26.3.
pub const DATA_VERSION: i32 = 5023;
/// The `version` field: vanilla's `LevelVersion` storage format (`19133`, Anvil).
pub const LEVEL_STORAGE_VERSION: i32 = 19133;
const SERIES: &str = "main";

/// The vanilla `Data` fields Ferrite reads and writes.
#[derive(Debug, Clone, PartialEq)]
pub struct LevelInfo {
    /// `LevelName`.
    pub level_name: String,
    /// `LastPlayed`: milliseconds since the Unix epoch.
    pub last_played: i64,
    /// `GameType`: 0 survival, 1 creative, 2 adventure, 3 spectator.
    pub game_type: i32,
    /// `difficulty_settings.difficulty`: `peaceful`, `easy`, `normal` or `hard`.
    pub difficulty: String,
    /// `difficulty_settings.hardcore`.
    pub hardcore: bool,
    /// `difficulty_settings.locked`.
    pub difficulty_locked: bool,
    /// `allowCommands`.
    pub allow_commands: bool,
    /// `initialized`.
    pub initialized: bool,
    /// `WasModded`.
    pub was_modded: bool,
    /// `spawn.pos`.
    pub spawn: [i32; 3],
    /// `spawn.dimension`.
    pub spawn_dimension: String,
    /// `spawn.yaw` and `spawn.pitch`.
    pub spawn_angles: [f32; 2],
    /// `ServerBrands`.
    pub server_brands: Vec<String>,
}

impl LevelInfo {
    /// The values vanilla gives a new world.
    pub fn new(level_name: impl Into<String>) -> Self {
        Self {
            level_name: level_name.into(),
            last_played: now_millis(),
            game_type: 0,
            difficulty: "easy".to_owned(),
            hardcore: false,
            difficulty_locked: false,
            allow_commands: false,
            initialized: true,
            was_modded: false,
            spawn: [0, 64, 0],
            spawn_dimension: "minecraft:overworld".to_owned(),
            spawn_angles: [0.0, 0.0],
            server_brands: vec!["ferrite".to_owned()],
        }
    }

    /// Reads the modelled fields out of a `Data` compound; missing ones keep the new-world value.
    /// A pre-26 `Data` (flat `Difficulty`, `hardcore` and `DifficultyLocked`) is understood too.
    pub fn from_data(data: &Compound, fallback_name: &str) -> Self {
        let mut info = Self::new(fallback_name);
        if let Some(Tag::String(name)) = data.get("LevelName") {
            info.level_name.clone_from(name);
        }
        if let Some(Tag::Long(played)) = data.get("LastPlayed") {
            info.last_played = *played;
        }
        if let Some(Tag::Int(game_type)) = data.get("GameType") {
            info.game_type = *game_type;
        }
        let flag = |data: &Compound, key: &str| match data.get(key) {
            Some(Tag::Byte(value)) => Some(*value != 0),
            _ => None,
        };
        // Pre-26 worlds keep these flat in `Data`.
        if let Some(Tag::Byte(level)) = data.get("Difficulty") {
            info.difficulty = difficulty_name(i32::from(*level)).to_owned();
        }
        info.hardcore = flag(data, "hardcore").unwrap_or(info.hardcore);
        info.difficulty_locked = flag(data, "DifficultyLocked").unwrap_or(info.difficulty_locked);
        if let Some(Tag::Compound(settings)) = data.get("difficulty_settings") {
            match settings.get("difficulty") {
                Some(Tag::String(name)) => info.difficulty.clone_from(name),
                Some(Tag::Byte(level)) => {
                    info.difficulty = difficulty_name(i32::from(*level)).to_owned();
                }
                _ => {}
            }
            info.hardcore = flag(settings, "hardcore").unwrap_or(info.hardcore);
            info.difficulty_locked = flag(settings, "locked").unwrap_or(info.difficulty_locked);
        }
        info.allow_commands = flag(data, "allowCommands").unwrap_or(info.allow_commands);
        info.initialized = flag(data, "initialized").unwrap_or(info.initialized);
        info.was_modded = flag(data, "WasModded").unwrap_or(info.was_modded);
        if let Some(Tag::Compound(spawn)) = data.get("spawn") {
            if let Some(Tag::IntArray(pos)) = spawn.get("pos")
                && pos.len() == 3
            {
                info.spawn = [pos[0], pos[1], pos[2]];
            }
            if let Some(Tag::String(dimension)) = spawn.get("dimension") {
                info.spawn_dimension.clone_from(dimension);
            }
            if let Some(Tag::Float(yaw)) = spawn.get("yaw") {
                info.spawn_angles[0] = *yaw;
            }
            if let Some(Tag::Float(pitch)) = spawn.get("pitch") {
                info.spawn_angles[1] = *pitch;
            }
        }
        if let Some(Tag::List(List::String(brands))) = data.get("ServerBrands") {
            info.server_brands.clone_from(brands);
        }
        info
    }

    /// Sets the modelled fields in `data`; every other field stays as it is. `Version`,
    /// `version_history` and `DataPacks` are filled only when missing (a vanilla world's own are
    /// kept; the history gains the current `DataVersion`).
    pub fn apply_to(&self, data: &mut Compound) {
        data.insert("LevelName".into(), Tag::String(self.level_name.clone()));
        data.insert("LastPlayed".into(), Tag::Long(self.last_played));
        data.insert("GameType".into(), Tag::Int(self.game_type));
        let mut settings = match data.shift_remove("difficulty_settings") {
            Some(Tag::Compound(settings)) => settings,
            _ => Compound::new(),
        };
        settings.insert("difficulty".into(), Tag::String(self.difficulty.clone()));
        settings.insert("hardcore".into(), Tag::Byte(self.hardcore.into()));
        settings.insert("locked".into(), Tag::Byte(self.difficulty_locked.into()));
        data.insert("difficulty_settings".into(), Tag::Compound(settings));
        data.insert(
            "allowCommands".into(),
            Tag::Byte(self.allow_commands.into()),
        );
        data.insert("initialized".into(), Tag::Byte(self.initialized.into()));
        data.insert("WasModded".into(), Tag::Byte(self.was_modded.into()));
        let mut spawn = match data.shift_remove("spawn") {
            Some(Tag::Compound(spawn)) => spawn,
            _ => Compound::new(),
        };
        spawn.insert("pos".into(), Tag::IntArray(self.spawn.to_vec()));
        spawn.insert(
            "dimension".into(),
            Tag::String(self.spawn_dimension.clone()),
        );
        spawn.insert("yaw".into(), Tag::Float(self.spawn_angles[0]));
        spawn.insert("pitch".into(), Tag::Float(self.spawn_angles[1]));
        data.insert("spawn".into(), Tag::Compound(spawn));
        data.insert(
            "ServerBrands".into(),
            Tag::List(List::String(self.server_brands.clone())),
        );
        data.insert("DataVersion".into(), Tag::Int(DATA_VERSION));
        data.insert("version".into(), Tag::Int(LEVEL_STORAGE_VERSION));
        let mut version = Compound::new();
        version.insert("Id".into(), Tag::Int(DATA_VERSION));
        version.insert(
            "Name".into(),
            Tag::String(ferrite_protocol::GAME_VERSION.to_owned()),
        );
        version.insert("Series".into(), Tag::String(SERIES.to_owned()));
        version.insert("Snapshot".into(), Tag::Byte(0));
        data.insert("Version".into(), Tag::Compound(version));
        let mut history = match data.shift_remove("version_history") {
            Some(Tag::List(List::Int(history))) => history,
            _ => Vec::new(),
        };
        if !history.contains(&DATA_VERSION) {
            history.push(DATA_VERSION);
        }
        data.insert("version_history".into(), Tag::List(List::Int(history)));
        if !data.contains_key("DataPacks") {
            let mut packs = Compound::new();
            packs.insert(
                "Enabled".into(),
                Tag::List(List::String(vec!["vanilla".to_owned()])),
            );
            packs.insert("Disabled".into(), Tag::List(List::String(Vec::new())));
            data.insert("DataPacks".into(), Tag::Compound(packs));
        }
    }
}

fn difficulty_name(level: i32) -> &'static str {
    match level {
        0 => "peaceful",
        2 => "normal",
        3 => "hard",
        _ => "easy",
    }
}

fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| i64::try_from(elapsed.as_millis()).unwrap_or(0))
}

fn folder_name(world: &Path) -> String {
    world
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("world")
        .to_owned()
}

/// The root compound of `world/level.dat`, or an empty one when it is missing or unreadable.
fn read_root(world: &Path) -> Compound {
    match std::fs::read(world.join("level.dat"))
        .ok()
        .and_then(|bytes| binary::read_compressed(&bytes, binary::Compression::Gzip).ok())
    {
        Some((_, Tag::Compound(root))) => root,
        _ => Compound::new(),
    }
}

/// The modelled `Data` fields of `world/level.dat`, or `None` when there is no readable `Data`.
pub fn read_info(world: &Path) -> Option<LevelInfo> {
    let root = read_root(world);
    let Some(Tag::Compound(data)) = root.get("Data") else {
        return None;
    };
    Some(LevelInfo::from_data(data, &folder_name(world)))
}

/// Merges into `world/level.dat`: the modelled fields are read (or defaulted), `change` edits
/// them and the raw `Data` compound, and the file is rewritten atomically with `LastPlayed`
/// refreshed. Fields nothing here models are kept.
pub fn update(
    world: &Path,
    change: impl FnOnce(&mut LevelInfo, &mut Compound),
) -> anyhow::Result<()> {
    let mut root = read_root(world);
    let mut data = match root.shift_remove("Data") {
        Some(Tag::Compound(data)) => data,
        _ => Compound::new(),
    };
    let mut info = LevelInfo::from_data(&data, &folder_name(world));
    change(&mut info, &mut data);
    info.last_played = now_millis();
    info.apply_to(&mut data);
    root.insert("Data".into(), Tag::Compound(data));
    let bytes = binary::write_compressed("", &Tag::Compound(root), binary::Compression::Gzip)?;
    std::fs::create_dir_all(world)?;
    let tmp = world.join("level.dat.tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, world.join("level.dat"))?;
    Ok(())
}

/// Writes `info` (every modelled field) into `world/level.dat`, keeping the rest of the file.
pub fn write_info(world: &Path, info: &LevelInfo) -> anyhow::Result<()> {
    update(world, |current, _| *current = info.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_data(world: &Path) -> Compound {
        match read_root(world).get("Data") {
            Some(Tag::Compound(data)) => data.clone(),
            other => panic!("no Data: {other:?}"),
        }
    }

    #[test]
    fn a_new_level_dat_has_the_vanilla_fields() {
        let dir = tempfile::tempdir().unwrap();
        let world = dir.path().join("myworld");
        update(&world, |_, _| {}).unwrap();
        let data = read_data(&world);
        for key in [
            "LevelName",
            "LastPlayed",
            "GameType",
            "difficulty_settings",
            "allowCommands",
            "initialized",
            "WasModded",
            "spawn",
            "ServerBrands",
            "DataVersion",
            "version",
            "Version",
            "version_history",
            "DataPacks",
        ] {
            assert!(data.contains_key(key), "missing {key}");
        }
        assert_eq!(
            data.get("LevelName"),
            Some(&Tag::String("myworld".to_owned()))
        );
        assert_eq!(data.get("DataVersion"), Some(&Tag::Int(DATA_VERSION)));
        let Some(Tag::Compound(version)) = data.get("Version") else {
            panic!("Version")
        };
        assert_eq!(version.get("Id"), Some(&Tag::Int(DATA_VERSION)));
        assert_eq!(version.get("Name"), Some(&Tag::String("26.3".to_owned())));
        assert_eq!(version.get("Snapshot"), Some(&Tag::Byte(0)));
        let Some(Tag::Compound(settings)) = data.get("difficulty_settings") else {
            panic!("difficulty_settings")
        };
        assert_eq!(
            settings.get("difficulty"),
            Some(&Tag::String("easy".to_owned()))
        );
    }

    #[test]
    fn info_round_trips_and_unknown_fields_survive() {
        let dir = tempfile::tempdir().unwrap();
        let world = dir.path();
        update(world, |_, data| {
            data.insert("PluginField".into(), Tag::Int(42));
            data.insert("DataPacks".into(), {
                let mut packs = Compound::new();
                packs.insert(
                    "Enabled".into(),
                    Tag::List(List::String(vec!["vanilla".into(), "mine".into()])),
                );
                Tag::Compound(packs)
            });
        })
        .unwrap();
        let mut info = read_info(world).unwrap();
        info.level_name = "Renamed".into();
        info.game_type = 1;
        info.difficulty = "hard".into();
        info.hardcore = true;
        info.difficulty_locked = true;
        info.allow_commands = true;
        info.spawn = [5, 70, -9];
        info.spawn_dimension = "minecraft:the_nether".into();
        info.spawn_angles = [90.0, 10.0];
        write_info(world, &info).unwrap();
        let again = read_info(world).unwrap();
        assert_eq!(again.level_name, "Renamed");
        assert_eq!(again.game_type, 1);
        assert_eq!(again.difficulty, "hard");
        assert!(again.hardcore && again.difficulty_locked && again.allow_commands);
        assert_eq!(again.spawn, [5, 70, -9]);
        assert_eq!(again.spawn_dimension, "minecraft:the_nether");
        assert_eq!(again.spawn_angles, [90.0, 10.0]);
        let data = read_data(world);
        assert_eq!(data.get("PluginField"), Some(&Tag::Int(42)));
        let Some(Tag::Compound(packs)) = data.get("DataPacks") else {
            panic!("DataPacks")
        };
        assert_eq!(
            packs.get("Enabled"),
            Some(&Tag::List(List::String(vec![
                "vanilla".into(),
                "mine".into()
            ])))
        );
    }

    #[test]
    fn a_pre_26_data_compound_is_read_and_keeps_its_legacy_fields() {
        let dir = tempfile::tempdir().unwrap();
        let world = dir.path();
        let mut data = Compound::new();
        data.insert("LevelName".into(), Tag::String("Old".into()));
        data.insert("Difficulty".into(), Tag::Byte(3));
        data.insert("DifficultyLocked".into(), Tag::Byte(1));
        data.insert("hardcore".into(), Tag::Byte(1));
        data.insert("DataVersion".into(), Tag::Int(4000));
        data.insert("version_history".into(), Tag::List(List::Int(vec![4000])));
        let mut root = Compound::new();
        root.insert("Data".into(), Tag::Compound(data));
        let bytes =
            binary::write_compressed("", &Tag::Compound(root), binary::Compression::Gzip).unwrap();
        std::fs::write(world.join("level.dat"), bytes).unwrap();
        let info = read_info(world).unwrap();
        assert_eq!(info.level_name, "Old");
        assert_eq!(info.difficulty, "hard");
        assert!(info.hardcore && info.difficulty_locked);
        update(world, |_, _| {}).unwrap();
        let data = read_data(world);
        assert_eq!(data.get("Difficulty"), Some(&Tag::Byte(3)));
        assert_eq!(data.get("DataVersion"), Some(&Tag::Int(DATA_VERSION)));
        assert_eq!(
            data.get("version_history"),
            Some(&Tag::List(List::Int(vec![4000, DATA_VERSION])))
        );
        assert_eq!(read_info(world).unwrap().difficulty, "hard");
    }

    #[test]
    fn writing_the_spawn_and_seed_keeps_the_clock_and_foreign_fields() {
        use super::super::anvil;
        let dir = tempfile::tempdir().unwrap();
        let world = dir.path();
        anvil::write_clock(
            world,
            &anvil::WorldClock {
                game_time: 99,
                day_time: 7,
                raining: true,
                thundering: false,
                rain_time: 5,
                thunder_time: 6,
                clear_weather_time: 0,
            },
        )
        .unwrap();
        update(world, |_, data| {
            data.insert("Foreign".into(), Tag::String("kept".into()));
        })
        .unwrap();
        anvil::write_spawn_seed_and_dimension(
            world,
            [1, 2, 3],
            -77,
            crate::game::Dimension::Overworld,
        )
        .unwrap();
        assert_eq!(anvil::read_spawn(world).unwrap(), [1, 2, 3]);
        assert_eq!(anvil::read_seed(world).unwrap(), Some(-77));
        assert_eq!(anvil::read_clock(world).unwrap().game_time, 99);
        assert_eq!(
            read_data(world).get("Foreign"),
            Some(&Tag::String("kept".into()))
        );
    }

    #[test]
    fn a_real_vanilla_level_dat_reads_when_the_fixture_exists() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../vanilla/26.3/fixture-world/world");
        let Some(info) = read_info(&path) else {
            return;
        };
        assert_eq!(info.level_name, "world");
        assert_eq!(info.difficulty, "easy");
        assert_eq!(info.spawn_dimension, "minecraft:overworld");
        assert!(info.initialized);
    }
}
