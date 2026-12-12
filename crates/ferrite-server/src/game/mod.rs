mod advancement_packets;
pub mod anti_xray;
mod anvil;
#[allow(dead_code)] // not yet wired into the persistence path
pub(crate) mod anvil_io;
mod attributes;
pub mod backup;
mod biome_spawns;
mod chunk_level;
pub mod core_types;
mod enchant_table;
pub(crate) mod fx;
#[allow(dead_code)]
pub mod level_dat;
mod offload;
pub mod plugin_types;
mod recipe_packets;
mod recipe_unlock;
mod recipe_wire;
pub(crate) mod ride;
mod slot_ops;
pub mod spatial;
mod structure_template;
mod targeting;
mod variants;
mod waypoints;
pub use anvil::{
    AnvilChunkSource, read_difficulty, read_spawn as load_spawn, write_difficulty, write_spawn,
};
#[cfg(test)]
mod block_tests;
mod block_ticks;
mod blocks;
mod composter;
mod consume;
mod generator;
mod lighting;
mod painting;
#[cfg(test)]
mod persistence_tests;
pub use generator::{ChunkGenerator, Generated, Placed, TreeContext};
mod rust_gen;
pub use rust_gen::RustGenerator;
pub mod playerdata;
pub use brewing::BrewingData;
pub use campfire::CampfireData;
pub fn new_anvil_source(
    path: std::path::PathBuf,
    registry: ferrite_world::RuntimeRegistry,
) -> Arc<AnvilChunkSource> {
    AnvilChunkSource::new(path, registry)
}
pub fn new_anvil_source_with(
    path: std::path::PathBuf,
    registry: ferrite_world::RuntimeRegistry,
    terrain: Option<Arc<dyn ChunkGenerator>>,
) -> Arc<AnvilChunkSource> {
    AnvilChunkSource::new_with_terrain(path, registry, terrain)
}
pub fn new_anvil_source_with_compression(
    path: std::path::PathBuf,
    registry: ferrite_world::RuntimeRegistry,
    terrain: Option<Arc<dyn ChunkGenerator>>,
    compression: ferrite_world::RegionCompression,
) -> Arc<AnvilChunkSource> {
    AnvilChunkSource::with_dimension_and_compression(
        path,
        Arc::new(registry),
        terrain,
        Dimension::Overworld,
        compression,
    )
}
pub fn new_fworld_source(
    blob_path: std::path::PathBuf,
    registry: ferrite_world::RuntimeRegistry,
    terrain: Option<Arc<dyn ChunkGenerator>>,
    compression: ferrite_world::BlobCompression,
    spawn: [i32; 3],
) -> anyhow::Result<Arc<AnvilChunkSource>> {
    AnvilChunkSource::with_fworld(
        blob_path,
        Arc::new(registry),
        terrain,
        Dimension::Overworld,
        compression,
        spawn,
    )
}
pub fn new_memory_source(terrain: Option<Arc<dyn ChunkGenerator>>) -> Arc<AnvilChunkSource> {
    AnvilChunkSource::new_memory_with_terrain(terrain)
}
pub mod beacon;
mod beehive;
mod block_container;
pub mod block_entities_extra;
pub mod bookshelf;
mod brewing;
mod campfire;
mod chat;
mod chunk;
mod command_block;
mod command_save;
mod commands;
pub mod conduit;
mod dimension;
mod end_fight;
mod end_frame;
mod equine_chest;
mod jukebox;
pub mod map;
mod map_menu;
pub mod movement;
pub mod sculk;
pub mod special_items;
pub use map::primary_store as primary_map_store;
/// Registers the primary world directory every world's saved maps live under.
pub use map::set_server_root as set_map_server_root;
mod portal;
mod vault;
pub use dimension::{
    Dimension, DimensionRegistry, RuntimeWorldCatalog, RuntimeWorldDescriptor, RuntimeWorldRequest,
};
mod block_tags;
mod commands_data;
mod commands_exec;
mod commands_exec_more;
mod commands_extras;
mod commands_item;
mod commands_late;
mod commands_loot;
mod commands_meta;
mod commands_more;
mod commands_progress;
mod commands_server;
mod commands_time;
#[cfg(test)]
mod commands_tree_parity;
mod commands_world;
mod container;
mod crafting;
mod damage_source;
pub use crafting::campfire_recipe;
mod dispenser;
pub(crate) mod drops;
pub(crate) mod entity_index;
mod entity_save;
mod item_keep;
mod runtime_persist;
mod shulker;
pub use explosion::{CHARGED_CREEPER_POWER, CREEPER_POWER, TNT_POWER};
mod explosion;
mod feedback;
mod functions;
pub mod interaction;
mod item_modifier;
mod nbt_path;
pub mod profile;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_chunk_uses_one_region_holder_until_last_viewer_leaves() {
        let scheduler = Scheduler::new(
            Regionizer::<Region>::new(0, 1),
            GlobalRegion::default(),
            1,
            |_| {},
            |_| {},
        );
        let worlds = Worlds {
            schedulers: [(WorldId::Vanilla(Dimension::Overworld), scheduler)]
                .into_iter()
                .collect(),
            scheduler_factory: Arc::new(|_, _| {
                Scheduler::new(
                    Regionizer::<Region>::new(0, 1),
                    GlobalRegion::default(),
                    1,
                    |_| {},
                    |_| {},
                )
            }),
            transient_entities: Some(Arc::default()),
            persistent_entities: false,
            tracking: Arc::default(),
        };
        let mut holds = HashMap::new();
        let (signals, _) = mpsc::unbounded_channel();
        let chunk = ChunkPos(0, 0);
        add_holds(
            &worlds,
            &mut holds,
            None,
            WorldId::Vanilla(Dimension::Overworld),
            [chunk],
        );
        add_holds(
            &worlds,
            &mut holds,
            None,
            WorldId::Vanilla(Dimension::Overworld),
            [chunk],
        );
        assert_eq!(
            worlds.scheduler(Dimension::Overworld).holder_count(chunk),
            1
        );
        release_hold(
            &worlds,
            &mut holds,
            &signals,
            WorldId::Vanilla(Dimension::Overworld),
            chunk,
        );
        assert_eq!(
            worlds.scheduler(Dimension::Overworld).holder_count(chunk),
            1
        );
        worlds.shutdown();
    }

    fn two_world_fixture() -> (Worlds, WorldId) {
        let make = || {
            Scheduler::new(
                Regionizer::<Region>::new(0, 1),
                GlobalRegion::default(),
                1,
                |_| {},
                |_| {},
            )
        };
        let runtime = WorldId::Runtime(Uuid::from_u128(77));
        let worlds = Worlds {
            schedulers: [
                (WorldId::Vanilla(Dimension::Overworld), make()),
                (runtime, make()),
            ]
            .into_iter()
            .collect(),
            scheduler_factory: Arc::new(move |_, _| make()),
            transient_entities: Some(Arc::default()),
            persistent_entities: false,
            tracking: Arc::default(),
        };
        (worlds, runtime)
    }

    fn in_world(worlds: &Worlds, world: WorldId, chunk: ChunkPos) -> usize {
        let (tx, rx) = std::sync::mpsc::channel();
        worlds.schedule_at_world_chunk(world, chunk, move |region| {
            let _ = tx.send(region.entities.len());
        });
        rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap()
    }

    #[test]
    fn summon_from_a_runtime_world_player_lands_in_that_world() {
        let (worlds, runtime) = two_world_fixture();
        let vanilla = WorldId::Vanilla(Dimension::Overworld);
        let chunk = ChunkPos(0, 0);
        let mut holds = HashMap::new();
        add_holds(&worlds, &mut holds, None, vanilla, [chunk]);
        add_holds(&worlds, &mut holds, None, runtime, [chunk]);
        let player = Uuid::from_u128(5);
        let player_worlds = HashMap::from([(player, runtime)]);
        // The player's dimension is Overworld (runtime worlds reuse vanilla rules).
        assert!(summon_for_player(
            &worlds,
            &player_worlds,
            player,
            Dimension::Overworld,
            ferrite_entity::mob::MobKind::Cow,
            [8.5, 64.0, 8.5],
            false,
        ));
        assert_eq!(in_world(&worlds, runtime, chunk), 1);
        assert_eq!(in_world(&worlds, vanilla, chunk), 0);
        worlds.shutdown();
    }

    #[test]
    fn summon_chain_spawns_the_mob_under_the_published_uuid() {
        let (worlds, _runtime) = two_world_fixture();
        let vanilla = WorldId::Vanilla(Dimension::Overworld);
        let chunk = ChunkPos(0, 0);
        let mut holds = HashMap::new();
        add_holds(&worlds, &mut holds, None, vanilla, [chunk]);
        let sender = Uuid::from_u128(5);
        let summoned = Uuid::from_u128(0x5eed);
        let player_worlds = HashMap::new();
        assert!(summon_chain_in(
            &worlds,
            summon_chain_world(
                &player_worlds,
                sender,
                Dimension::Overworld,
                Dimension::Overworld
            ),
            ferrite_entity::mob::MobKind::Pig,
            [8.5, 64.0, 8.5],
            summoned,
        ));
        let (tx, rx) = std::sync::mpsc::channel();
        worlds.schedule_at_world_chunk(vanilla, chunk, move |region| {
            let mut index = entity_index::EntityIndex::default();
            index.sync(
                &mut std::collections::HashSet::new(),
                &region.entities,
                Dimension::Overworld,
            );
            let _ = tx.send(index.get(summoned).map(|entry| entry.pos));
        });
        assert_eq!(
            rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap(),
            Some([8.5, 64.0, 8.5]),
            "the region entity carries the uuid the chain already used"
        );
        // An unloaded chunk is refused so the caller can withdraw the provisional entry.
        assert!(!summon_chain_in(
            &worlds,
            summon_chain_world(
                &player_worlds,
                sender,
                Dimension::Overworld,
                Dimension::Overworld
            ),
            ferrite_entity::mob::MobKind::Pig,
            [1600.5, 64.0, 8.5],
            Uuid::from_u128(1),
        ));
        let mut nbt = ferrite_nbt::Compound::new();
        nbt.insert("fuse".into(), ferrite_nbt::Tag::Int(30));
        let tnt_uuid = Uuid::from_u128(0x7474);
        assert!(summon_entity_in(
            &worlds,
            vanilla,
            "minecraft:tnt".into(),
            [4.5, 65.0, 4.5],
            nbt,
            Some(tnt_uuid),
        ));
        let (tx, rx) = std::sync::mpsc::channel();
        worlds.schedule_at_world_chunk(vanilla, chunk, move |region| {
            let found = region.entities.keys().iter().find_map(|&k| {
                let d = region.entities.data(k)?;
                (d.uuid == tnt_uuid).then_some(d.fuse)
            });
            let _ = tx.send(found);
        });
        assert_eq!(
            rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap(),
            Some(Some(30))
        );
        worlds.shutdown();
    }

    #[test]
    fn crystal_from_a_runtime_world_player_lands_in_that_world() {
        let (worlds, runtime) = two_world_fixture();
        let vanilla = WorldId::Vanilla(Dimension::Overworld);
        let chunk = ChunkPos(0, 0);
        let mut holds = HashMap::new();
        add_holds(&worlds, &mut holds, None, vanilla, [chunk]);
        add_holds(&worlds, &mut holds, None, runtime, [chunk]);
        let player = Uuid::from_u128(5);
        let player_worlds = HashMap::from([(player, runtime)]);
        assert!(summon_crystal_for_player(
            &worlds,
            &player_worlds,
            player,
            Dimension::Overworld,
            [8.5, 64.0, 8.5],
        ));
        assert_eq!(in_world(&worlds, runtime, chunk), 1);
        assert_eq!(in_world(&worlds, vanilla, chunk), 0);
        // A chunk the player's world does not own keeps the "not loaded" outcome.
        assert!(!summon_crystal_for_player(
            &worlds,
            &player_worlds,
            player,
            Dimension::Overworld,
            [1608.5, 64.0, 8.5],
        ));
        worlds.shutdown();
    }

    #[test]
    fn holds_and_entities_are_keyed_per_world_across_travel() {
        let (worlds, runtime) = two_world_fixture();
        let vanilla = WorldId::Vanilla(Dimension::Overworld);
        let chunk = ChunkPos(0, 0);
        let mut holds = HashMap::new();
        let (signals, mut received) = mpsc::unbounded_channel();

        // The player views chunk (0, 0) of the default world, which holds a cow.
        add_holds(&worlds, &mut holds, None, vanilla, [chunk]);
        let (tx, rx) = std::sync::mpsc::channel();
        worlds.schedule_at_world_chunk(vanilla, chunk, move |region| {
            let mut rng = ferrite_entity::Rng::default();
            region.entities.insert(ferrite_entity::mob::new_mob(
                ferrite_entity::mob::MobKind::Cow,
                ferrite_math::Vec3::new(8.5, 64.0, 8.5),
                &mut rng,
            ));
            let _ = tx.send(());
        });
        rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();

        // Travel: the same chunk coordinates in the runtime world are an independent hold.
        add_holds(&worlds, &mut holds, None, runtime, [chunk]);
        release_holds(&worlds, &mut holds, &signals, vanilla, [chunk]);
        assert_eq!(holds.get(&(runtime, chunk)), Some(&1));
        assert!(!holds.contains_key(&(vanilla, chunk)));
        assert_eq!(worlds.scheduler_world(runtime).holder_count(chunk), 1);
        assert_eq!(
            in_world(&worlds, runtime, chunk),
            0,
            "worlds never share entities"
        );

        // The release parked the cow under the default world's key, not the runtime's.
        let finished = loop {
            match received.blocking_recv().unwrap() {
                Signal::FinishRelease { world, chunk, .. } => break (world, chunk),
                _ => continue,
            }
        };
        assert_eq!(finished, (vanilla, chunk));
        {
            let cache = worlds
                .transient_entities
                .as_ref()
                .unwrap()
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            assert_eq!(cache.get(&(vanilla, chunk)).map(|e| e.len()), Some(1));
            assert!(!cache.contains_key(&(runtime, chunk)));
        }
        worlds.remove_chunk(finished.0, finished.1);

        // Travel back: the runtime hold drops and the parked cow returns to the default world.
        add_holds(&worlds, &mut holds, None, vanilla, [chunk]);
        release_holds(&worlds, &mut holds, &signals, runtime, [chunk]);
        assert_eq!(holds.get(&(vanilla, chunk)), Some(&1));
        assert!(!holds.contains_key(&(runtime, chunk)));
        assert_eq!(
            in_world(&worlds, vanilla, chunk),
            1,
            "the cow survived the round trip"
        );
        assert!(
            !worlds
                .transient_entities
                .as_ref()
                .unwrap()
                .lock()
                .unwrap()
                .contains_key(&(vanilla, chunk))
        );
        worlds.shutdown();
    }

    #[test]
    fn runtime_world_holds_survive_region_merge_and_split() {
        let scheduler = Scheduler::new(
            Regionizer::<Region>::default(),
            GlobalRegion::default(),
            2,
            |_| {},
            |_| {},
        );
        let runtime = WorldId::Runtime(Uuid::from_u128(78));
        let worlds = Worlds {
            schedulers: [(runtime, scheduler)].into_iter().collect(),
            scheduler_factory: Arc::new(|_, _| unreachable!("no world is created here")),
            transient_entities: None,
            persistent_entities: false,
            tracking: Arc::default(),
        };
        let (west, east) = (ChunkPos(0, 0), ChunkPos(200, 0));
        let mut holds = HashMap::new();
        let (signals, mut received) = mpsc::unbounded_channel();
        add_holds(&worlds, &mut holds, None, runtime, [west, east]);
        let scheduler = worlds.scheduler_world(runtime);
        assert_eq!(scheduler.region_count(), 2);
        let (tx, rx) = std::sync::mpsc::channel();
        worlds.schedule_at_world_chunk(runtime, west, move |region| {
            let mut rng = ferrite_entity::Rng::default();
            region.entities.insert(ferrite_entity::mob::new_mob(
                ferrite_entity::mob::MobKind::Cow,
                ferrite_math::Vec3::new(8.5, 64.0, 8.5),
                &mut rng,
            ));
            let _ = tx.send(());
        });
        rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();

        // A traveller's chunks bridge the gap: regions merge, every hold and the cow survive.
        let bridge: Vec<_> = (1..7).map(|i| ChunkPos(i * 30, 0)).collect();
        add_holds(&worlds, &mut holds, None, runtime, bridge.clone());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while worlds.scheduler_world(runtime).region_count() != 1 {
            assert!(std::time::Instant::now() < deadline, "regions never merged");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(in_world(&worlds, runtime, west), 1);

        // The traveller leaves: the bridge is released, the region splits, holds stay exact.
        release_holds(&worlds, &mut holds, &signals, runtime, bridge);
        // The world loop would finish the release; do the same here.
        loop {
            match received.blocking_recv().unwrap() {
                Signal::FinishReleaseBatch { world, chunks, .. } => {
                    worlds.remove_chunks(world, chunks);
                    break;
                }
                _ => continue,
            }
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while worlds.scheduler_world(runtime).region_count() != 2 {
            assert!(std::time::Instant::now() < deadline, "region never split");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(holds.len(), 2);
        assert_eq!(in_world(&worlds, runtime, west), 1);
        assert_eq!(in_world(&worlds, runtime, east), 0);
        worlds.shutdown();
    }

    #[test]
    fn holds_for_an_unloaded_world_are_dropped_instead_of_panicking() {
        let (mut worlds, runtime) = two_world_fixture();
        let _ = worlds.schedulers.remove(&runtime).map(Scheduler::shutdown);
        let mut holds = HashMap::new();
        let (signals, _rx) = mpsc::unbounded_channel();
        add_holds(&worlds, &mut holds, None, runtime, [ChunkPos(1, 1)]);
        assert!(holds.is_empty());
        release_holds(&worlds, &mut holds, &signals, runtime, [ChunkPos(1, 1)]);
        worlds.shutdown();
    }

    #[test]
    fn world_state_actions_and_abilities_encode_expected_vanilla_packets() {
        use ferrite_net::game::{Outbound, OutboundSender};
        use ferrite_protocol::{Decode, Packet};

        assert_eq!(region::abilities_for_mode(0).flags, 0);
        assert_eq!(region::abilities_for_mode(1).flags, 0x01 | 0x04 | 0x08);
        assert_eq!(region::abilities_for_mode(3).flags, 0x01 | 0x02 | 0x04);

        let (outbound, mut rx) = OutboundSender::channel(1 << 16);
        let id = Uuid::from_u128(99);
        let mut online = HashMap::new();
        online.insert(
            id,
            commands::OnlinePlayer {
                name: "Tester".into(),
                entity: 1,
                outbound,
                pos: [0.0, 64.0, 0.0],
                yaw: 0.0,
                pitch: 0.0,
                dimension: Dimension::Overworld,
                view: 6,
            },
        );
        let state = Arc::new(Mutex::new(commands::GameState::new(0, 1, 20)));
        {
            let mut g = state.lock().unwrap_or_else(|e| e.into_inner());
            g.difficulty = 3;
            g.clock_time = 13_000;
            g.game_time = 200;
            g.weather = commands::Weather::Rain;
        }
        broadcast_world_state_action(&commands::Action::Difficulty(3), &state, &online);
        broadcast_world_state_action(&commands::Action::TimeSet(13_000), &state, &online);
        broadcast_world_state_action(
            &commands::Action::Weather {
                kind: commands::Weather::Rain,
                duration: Some(6000),
            },
            &state,
            &online,
        );

        let mut packets = Vec::new();
        while let Some(Outbound::Packet(bytes)) = rx.try_recv() {
            packets.push(bytes);
        }
        assert!(packets.len() >= 3);

        let mut s0 = packets[0].as_ref();
        assert_eq!(VarInt::decode(&mut s0).unwrap().0, ChangeDifficulty::ID);
        let diff = ChangeDifficulty::decode(&mut s0).unwrap();
        assert_eq!(diff.difficulty.0, 3);
        assert!(!diff.locked);

        let mut s1 = packets[1].as_ref();
        assert_eq!(VarInt::decode(&mut s1).unwrap().0, SetTime::ID);
        let time = SetTime::decode(&mut s1).unwrap();
        assert_eq!(time.game_time, 200);
        assert!(
            time.clock_updates
                .iter()
                .any(|u| u.state.total_ticks.0 == 13_000)
        );
    }

    #[test]
    fn persistent_unload_keeps_latest_entities_available_before_disk_save() {
        let chunk = ChunkPos(0, 0);
        let mut region = Region::default();
        region.hold_chunk(chunk);
        let mut rng = ferrite_entity::Rng::default();
        let mob = ferrite_entity::mob::new_mob(
            ferrite_entity::mob::MobKind::Zombie,
            ferrite_math::Vec3::new(1.5, 70.0, 2.5),
            &mut rng,
        );
        let uuid = mob.data.uuid;
        region.entities.insert(mob);
        let cache = Arc::new(Mutex::new(HashMap::new()));
        let transient = Some(Arc::clone(&cache));
        let tracking = Arc::default();
        let (signals, mut received) = mpsc::unbounded_channel();
        release_chunk_entities(
            &mut region,
            &signals,
            &transient,
            &tracking,
            WorldId::Vanilla(Dimension::Overworld),
            chunk,
            true,
        );
        let saved = cache
            .lock()
            .unwrap()
            .remove(&(WorldId::Vanilla(Dimension::Overworld), chunk))
            .unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].data.uuid, uuid);
        assert!(
            matches!(received.try_recv(), Ok(Signal::SaveCachedEntities { entities, .. }) if entities.len() == 1 && entities[0].data.uuid == uuid)
        );
    }
    /// A persistent single-world fixture plus a handler that applies the world loop's entity
    /// save and release signals, so reload races can be driven step by step.
    fn persistent_fixture() -> (Worlds, WorldId, tempfile::TempDir) {
        let make = || {
            Scheduler::new(
                Regionizer::<Region>::new(0, 1),
                GlobalRegion::default(),
                2,
                |_| {},
                |_| {},
            )
        };
        let world = WorldId::Vanilla(Dimension::Overworld);
        let worlds = Worlds {
            schedulers: [(world, make())].into_iter().collect(),
            scheduler_factory: Arc::new(move |_, _| make()),
            transient_entities: Some(Arc::default()),
            persistent_entities: true,
            tracking: Arc::default(),
        };
        (worlds, world, tempfile::tempdir().unwrap())
    }

    fn apply_signal(worlds: &Worlds, root: &std::path::Path, signal: Signal) {
        match signal {
            Signal::SaveCachedEntities {
                world,
                chunk,
                entities,
            } => {
                entity_save::save(root, (chunk.0, chunk.1), &entities).unwrap();
                if let Some(cache) = &worlds.transient_entities {
                    let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
                    if cache
                        .get(&(world, chunk))
                        .is_some_and(|cached| Arc::ptr_eq(cached, &entities))
                    {
                        cache.remove(&(world, chunk));
                    }
                }
            }
            Signal::SaveEntities {
                chunk, entities, ..
            } => entity_save::save(root, (chunk.0, chunk.1), &entities).unwrap(),
            Signal::FinishRelease { world, chunk, .. } => worlds.remove_chunk(world, chunk),
            Signal::FinishReleaseBatch { world, chunks, .. } => worlds.remove_chunks(world, chunks),
            _ => {}
        }
    }

    fn drain_signals(
        worlds: &Worlds,
        root: &std::path::Path,
        received: &mut mpsc::UnboundedReceiver<Signal>,
        until_finish: bool,
    ) {
        loop {
            let signal = if until_finish {
                received
                    .try_recv()
                    .or_else(|_| {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                        received.try_recv()
                    })
                    .ok()
            } else {
                received.try_recv().ok()
            };
            let Some(signal) = signal else {
                if until_finish {
                    continue;
                }
                break;
            };
            let finished = matches!(
                signal,
                Signal::FinishRelease { .. } | Signal::FinishReleaseBatch { .. }
            );
            apply_signal(worlds, root, signal);
            if until_finish && finished {
                break;
            }
        }
    }

    fn live_mobs(
        worlds: &Worlds,
        world: WorldId,
        chunk: ChunkPos,
    ) -> Vec<(Uuid, ferrite_math::Vec3, f32)> {
        let (tx, rx) = std::sync::mpsc::channel();
        worlds.schedule_at_world_chunk(world, chunk, move |region| {
            let mut found = Vec::new();
            for key in region.entities.keys().to_vec() {
                let pos = region.entities.pos(key).unwrap();
                let data = region.entities.data(key).unwrap();
                if let Some(mob) = &data.mob {
                    found.push((data.uuid, pos, mob.health));
                }
            }
            let _ = tx.send(found);
        });
        rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap()
    }

    fn spawn_wounded_cow(
        worlds: &Worlds,
        world: WorldId,
        chunk: ChunkPos,
    ) -> (Uuid, ferrite_math::Vec3, f32) {
        let (tx, rx) = std::sync::mpsc::channel();
        worlds.schedule_at_world_chunk(world, chunk, move |region| {
            let mut rng = ferrite_entity::Rng::default();
            let mut cow = ferrite_entity::mob::new_mob(
                ferrite_entity::mob::MobKind::Cow,
                ferrite_math::Vec3::new(8.5, 64.0, 8.5),
                &mut rng,
            );
            cow.data.mob.as_mut().unwrap().health = 3.5;
            let _ = tx.send((cow.data.uuid, cow.pos, 3.5));
            region.entities.insert(cow);
        });
        rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap()
    }

    #[test]
    fn reload_before_the_entity_save_settles_keeps_the_same_entity() {
        let (worlds, world, dir) = persistent_fixture();
        let chunk = ChunkPos(0, 0);
        let mut holds = HashMap::new();
        let (signals, mut received) = mpsc::unbounded_channel();
        add_holds(
            &worlds,
            &mut holds,
            Some(dir.path().to_path_buf()),
            world,
            [chunk],
        );
        let expected = spawn_wounded_cow(&worlds, world, chunk);

        // Leave and come straight back before the world loop handles any save signal.
        release_holds(&worlds, &mut holds, &signals, world, [chunk]);
        add_holds(
            &worlds,
            &mut holds,
            Some(dir.path().to_path_buf()),
            world,
            [chunk],
        );
        assert_eq!(live_mobs(&worlds, world, chunk), vec![expected]);

        // The late save and release signals must neither duplicate nor drop the entity.
        drain_signals(&worlds, dir.path(), &mut received, true);
        assert_eq!(live_mobs(&worlds, world, chunk), vec![expected]);
        assert_eq!(worlds.scheduler_world(world).holder_count(chunk), 1);

        // And a second, fully settled round trip still returns the same entity.
        release_holds(&worlds, &mut holds, &signals, world, [chunk]);
        drain_signals(&worlds, dir.path(), &mut received, true);
        add_holds(
            &worlds,
            &mut holds,
            Some(dir.path().to_path_buf()),
            world,
            [chunk],
        );
        assert_eq!(live_mobs(&worlds, world, chunk), vec![expected]);
        worlds.shutdown();
    }

    #[test]
    fn two_viewers_one_leaving_first_then_reentry_keeps_one_entity() {
        let (worlds, world, dir) = persistent_fixture();
        let chunk = ChunkPos(0, 0);
        let root = Some(dir.path().to_path_buf());
        let mut holds = HashMap::new();
        let (signals, mut received) = mpsc::unbounded_channel();
        add_holds(&worlds, &mut holds, root.clone(), world, [chunk]);
        add_holds(&worlds, &mut holds, root.clone(), world, [chunk]);
        let expected = spawn_wounded_cow(&worlds, world, chunk);

        // The first viewer leaves; the second keeps the chunk and its cow loaded.
        release_holds(&worlds, &mut holds, &signals, world, [chunk]);
        drain_signals(&worlds, dir.path(), &mut received, false);
        assert_eq!(live_mobs(&worlds, world, chunk), vec![expected]);

        // The first viewer re-enters, then the second leaves: still one cow.
        add_holds(&worlds, &mut holds, root.clone(), world, [chunk]);
        release_holds(&worlds, &mut holds, &signals, world, [chunk]);
        drain_signals(&worlds, dir.path(), &mut received, false);
        assert_eq!(live_mobs(&worlds, world, chunk), vec![expected]);

        // Last viewer leaves and one returns immediately: same uuid, position and health.
        release_holds(&worlds, &mut holds, &signals, world, [chunk]);
        add_holds(&worlds, &mut holds, root, world, [chunk]);
        drain_signals(&worlds, dir.path(), &mut received, true);
        assert_eq!(live_mobs(&worlds, world, chunk), vec![expected]);
        worlds.shutdown();
    }

    #[test]
    fn an_entity_handed_to_an_unheld_chunk_survives_until_the_chunk_loads() {
        let (worlds, world, dir) = persistent_fixture();
        let (home, away) = (ChunkPos(0, 0), ChunkPos(40, 0));
        let root = Some(dir.path().to_path_buf());
        let mut holds = HashMap::new();
        let (signals, mut received) = mpsc::unbounded_channel();
        add_holds(&worlds, &mut holds, root.clone(), world, [home]);
        let mut rng = ferrite_entity::Rng::default();
        let mut cow = ferrite_entity::mob::new_mob(
            ferrite_entity::mob::MobKind::Cow,
            ferrite_math::Vec3::new(40.0 * 16.0 + 2.5, 64.0, 8.5),
            &mut rng,
        );
        cow.data.mob.as_mut().unwrap().health = 4.5;
        let expected = (cow.data.uuid, cow.pos, 4.5);
        // The cow walked out of its region into a chunk nobody holds.
        hand_off(worlds.scheduler_world(world), away, Box::new(cow));
        release_holds(&worlds, &mut holds, &signals, world, [home]);
        drain_signals(&worlds, dir.path(), &mut received, true);

        add_holds(&worlds, &mut holds, root, world, [away]);
        assert_eq!(live_mobs(&worlds, world, away), vec![expected]);
        worlds.shutdown();
    }

    #[test]
    fn a_blocked_cross_region_melee_knocks_the_attacking_mob_back() {
        let (worlds, world, _dir) = persistent_fixture();
        let chunk = ChunkPos(0, 0);
        let mut holds = HashMap::new();
        add_holds(&worlds, &mut holds, None, world, [chunk]);
        let (tx, rx) = std::sync::mpsc::channel();
        worlds.schedule_at_world_chunk(world, chunk, move |region| {
            let mut rng = ferrite_entity::Rng::default();
            let zombie = ferrite_entity::mob::new_mob(
                ferrite_entity::mob::MobKind::Zombie,
                ferrite_math::Vec3::new(8.5, 64.0, 8.5),
                &mut rng,
            );
            let _ = tx.send(zombie.data.uuid);
            region.entities.insert(zombie);
        });
        let attacker = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();

        // The blocking player stands west of the zombie, in a region this one cannot reach.
        route_mob_knockback(&worlds, world, attacker, [8.5, 64.0, 8.5], [6.5, 64.0, 8.5]);
        let (tx, rx) = std::sync::mpsc::channel();
        worlds.schedule_at_world_chunk(world, chunk, move |region| {
            let key = region.entities.keys()[0];
            let _ = tx.send(region.entities.vel(key).unwrap());
        });
        let vel = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        assert!(vel.x > 0.3, "pushed away from the shield, got {vel:?}");
        worlds.shutdown();
    }

    #[test]
    fn movement_validation_rejects_large_and_nonfinite_moves() {
        assert!(valid_move([0.0, 65.0, 0.0], [5.0, 65.0, 0.0]));
        assert!(!valid_move([0.0, 65.0, 0.0], [101.0, 65.0, 0.0]));
        assert!(!valid_move([0.0, 65.0, 0.0], [f64::NAN, 65.0, 0.0]));
    }

    #[test]
    fn plugin_world_id_follows_the_players_world() {
        let id = Uuid::from_u128(77);
        let runtime = WorldId::Runtime(id);
        assert_eq!(plugin_world_id(runtime), id);
        assert_eq!(
            plugin_world_id(WorldId::Vanilla(Dimension::Overworld)),
            crate::game::plugin_types::default_world_id()
        );
    }

    #[test]
    fn plugin_location_reports_the_players_current_world() {
        let id = Uuid::from_u128(77);
        let player = Uuid::from_u128(5);
        let pos = [1.5, 64.0, -3.5];
        let tracked = HashMap::from([(player, WorldId::Runtime(id))]);
        let location = plugin_location(&tracked, player, Dimension::Overworld, pos, 90.0, -10.0);
        assert_eq!(location.world, id);
        assert_eq!((location.x, location.y, location.z), (1.5, 64.0, -3.5));
        assert_eq!((location.yaw, location.pitch), (90.0, -10.0));
        let vanilla = HashMap::from([(player, WorldId::Vanilla(Dimension::Nether))]);
        assert_eq!(
            plugin_location(&vanilla, player, Dimension::Overworld, pos, 0.0, 0.0).world,
            crate::game::plugin_types::default_world_id()
        );
        assert_eq!(
            plugin_location(&HashMap::new(), player, Dimension::Overworld, pos, 0.0, 0.0).world,
            crate::game::plugin_types::default_world_id()
        );
    }

    #[test]
    fn plugin_inventory_snapshot_keeps_components_in_nbt() {
        let mut inventory = ferrite_inventory::PlayerInventory::new();
        let mut sword = ferrite_item::ItemStack::from_name("minecraft:diamond_sword").unwrap();
        sword.components.insert(
            ferrite_item::component_ids::DAMAGE,
            ferrite_item::Component::Damage(7),
        );
        inventory.set(0, sword);
        let (items, data) = plugin_inventory_snapshot(&inventory);
        assert_eq!(items.len(), ferrite_inventory::SIZE);
        assert_eq!(data.len(), ferrite_inventory::SIZE);
        assert_eq!(
            items[0]
                .as_ref()
                .map(|item| (item.material.as_str(), item.amount)),
            Some(("minecraft:diamond_sword", 1))
        );
        assert!(items[1..].iter().all(Option::is_none));
        let bytes = base64::Engine::decode(
            &base64::engine::general_purpose::STANDARD,
            data[0].as_ref().expect("the sword has NBT"),
        )
        .unwrap();
        let (_, tag) = ferrite_nbt::binary::read_named(&bytes).unwrap();
        let ferrite_nbt::Tag::Compound(root) = tag else {
            panic!("item stack root is a compound");
        };
        let decoded = ferrite_item::ItemStack::from_nbt(&root).unwrap();
        assert_eq!(
            decoded.effective_component(ferrite_item::component_ids::DAMAGE),
            Some(ferrite_item::Component::Damage(7))
        );
    }

    fn routed(command: crate::game::plugin_types::PlayerCommand, player: Uuid) -> Vec<Outbound> {
        let (outbound, mut rx) = OutboundSender::channel(1 << 20);
        let mut mailboxes = fx::FxMap::default();
        mailboxes.insert(player, (1, Mailbox::default(), outbound));
        let state = Arc::new(Mutex::new(commands::GameState::default()));
        route_plugin_command(
            command,
            &mailboxes,
            &mut HashMap::new(),
            &|_| None,
            &state,
            None,
        );
        std::iter::from_fn(|| rx.try_recv()).collect()
    }

    #[test]
    fn plugin_entity_tasks_queue_on_the_owning_player() {
        let player = Uuid::from_u128(7);
        let (outbound, _rx) = OutboundSender::channel(1 << 20);
        let mailbox = Mailbox::default();
        let mut mailboxes = fx::FxMap::default();
        mailboxes.insert(player, (1, mailbox.clone(), outbound));
        let task = |entity: String| crate::game::plugin_types::EntityTask {
            id: 3,
            entity,
            region_aware: true,
        };
        route_entity_task(task(player.to_string()), &mailboxes);
        route_entity_task(task(Uuid::from_u128(8).to_string()), &mailboxes);
        route_entity_task(task("not-a-uuid".into()), &mailboxes);
        let queued: Vec<_> = mailbox
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
            .collect();
        assert!(
            matches!(queued.as_slice(), [Command::PluginEntityTask(t)] if *t == task(player.to_string())),
            "only the online player's task is queued"
        );
    }

    fn bytes(message: &Outbound) -> Vec<u8> {
        message
            .raw_bytes()
            .map(|b| b.to_vec())
            .unwrap_or_else(|| panic!("unexpected disconnect"))
    }

    #[test]
    fn plugin_visual_experience_reaches_only_the_target() {
        let player = Uuid::from_u128(7);
        let mailbox = Mailbox::default();
        let (outbound, _rx) = OutboundSender::channel(1 << 20);
        let mut mailboxes = fx::FxMap::default();
        mailboxes.insert(player, (1, mailbox.clone(), outbound));
        let state = Arc::new(Mutex::new(commands::GameState::default()));
        for target in [Uuid::from_u128(8), player] {
            route_plugin_command(
                crate::game::plugin_types::PlayerCommand::VisualExperience {
                    player: target,
                    progress: 0.75,
                    level: 12,
                },
                &mailboxes,
                &mut HashMap::new(),
                &|_| None,
                &state,
                None,
            );
        }
        let commands: Vec<_> = mailbox
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
            .collect();
        assert!(
            matches!(commands.as_slice(), [Command::PluginVisualExperience { progress, level: Some(12) }] if *progress == 0.75)
        );
    }

    #[test]
    fn plugin_gamemode_updates_locator_spectators() {
        let player = Uuid::from_u128(7);
        let (outbound, _rx) = OutboundSender::channel(1 << 20);
        let mut mailboxes = fx::FxMap::default();
        mailboxes.insert(player, (1, Mailbox::default(), outbound));
        let state = Arc::new(Mutex::new(commands::GameState::default()));
        for (mode, spectator) in [
            (crate::game::plugin_types::GameMode::Spectator, true),
            (crate::game::plugin_types::GameMode::Survival, false),
        ] {
            route_plugin_command(
                crate::game::plugin_types::PlayerCommand::SetGameMode { player, mode },
                &mailboxes,
                &mut HashMap::new(),
                &|_| None,
                &state,
                None,
            );
            assert_eq!(
                state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .more
                    .spectators
                    .contains(&player),
                spectator
            );
        }
    }

    #[test]
    fn plugin_completions_reach_only_the_target() {
        let player = Uuid::from_u128(7);
        let entries = vec!["hello".into(), "".into()];
        let command = crate::game::plugin_types::PlayerCommand::CustomChatCompletions {
            player,
            action: 2,
            entries: entries.clone(),
        };
        assert_eq!(
            routed(command.clone(), player)
                .iter()
                .map(bytes)
                .collect::<Vec<_>>(),
            vec![bytes(&game::packet(&CustomChatCompletions {
                action: VarInt(2),
                entries
            }))]
        );
        assert!(routed(command, Uuid::from_u128(8)).is_empty());
    }

    #[test]
    fn plugin_virtual_sign_reaches_only_the_target() {
        let player = Uuid::from_u128(7);
        let position = ferrite_protocol::types::BlockPos::new(1, 64, -2).pack();
        let command = crate::game::plugin_types::PlayerCommand::OpenVirtualSign {
            player,
            position,
            front: false,
        };
        assert_eq!(
            routed(command.clone(), player)
                .iter()
                .map(bytes)
                .collect::<Vec<_>>(),
            vec![bytes(&game::packet(&OpenSignEditor {
                location: position,
                is_front_text: false
            }))]
        );
        assert!(routed(command, Uuid::from_u128(8)).is_empty());
    }

    #[test]
    fn plugin_block_damage_reaches_only_the_target() {
        let player = Uuid::from_u128(7);
        let position = ferrite_protocol::types::BlockPos::new(1, 64, 2).pack();
        let command = crate::game::plugin_types::PlayerCommand::VisualBlockDamage {
            player,
            position,
            source: 99,
            progress: 5,
        };
        let sent = routed(command.clone(), player);
        assert_eq!(
            sent.iter().map(bytes).collect::<Vec<_>>(),
            vec![bytes(&game::packet(&BlockDestruction {
                entity_id: VarInt(99),
                position,
                progress: 5
            }))]
        );
        assert!(routed(command, Uuid::from_u128(8)).is_empty());
    }

    #[test]
    fn plugin_visual_health_reaches_only_the_target() {
        let player = Uuid::from_u128(7);
        let command = crate::game::plugin_types::PlayerCommand::VisualHealth {
            player,
            health: 12.5,
            food: 9,
            saturation: 2.5,
        };
        let sent = routed(command.clone(), player);
        assert_eq!(
            sent.iter().map(bytes).collect::<Vec<_>>(),
            vec![bytes(&game::packet(&SetHealth {
                health: 12.5,
                food: VarInt(9),
                saturation: 2.5
            }))]
        );
        assert!(routed(command, Uuid::from_u128(8)).is_empty());
    }

    #[test]
    fn plugin_action_bar_clear_title_and_tab_list_reach_the_player() {
        let player = Uuid::from_u128(7);
        let plain = |text: &str| ferrite_protocol::types::PlainText(text.into());
        let bar = routed(
            crate::game::plugin_types::PlayerCommand::ActionBar {
                player,
                component_json: r#"{"text":"Low ","extra":["health"]}"#.into(),
            },
            player,
        );
        assert_eq!(
            bar.iter().map(bytes).collect::<Vec<_>>(),
            [game::packet(&SetActionBarText {
                text: plain("Low health")
            })]
            .iter()
            .map(bytes)
            .collect::<Vec<_>>()
        );
        for reset in [false, true] {
            let cleared = routed(
                crate::game::plugin_types::PlayerCommand::ClearTitle { player, reset },
                player,
            );
            assert_eq!(
                cleared.iter().map(bytes).collect::<Vec<_>>(),
                vec![bytes(&game::packet(&ClearTitles { reset }))]
            );
        }
        let list = routed(
            crate::game::plugin_types::PlayerCommand::ListHeaderFooter {
                player,
                header_json: r#"{"text":"Ferrite"}"#.into(),
                footer_json: r#"{"text":""}"#.into(),
            },
            player,
        );
        assert_eq!(
            list.iter().map(bytes).collect::<Vec<_>>(),
            vec![bytes(&game::packet(&TabList {
                header: plain("Ferrite"),
                footer: plain(""),
            }))]
        );
    }

    #[test]
    fn plugin_title_sends_times_then_texts() {
        let player = Uuid::from_u128(7);
        let sent = routed(
            crate::game::plugin_types::PlayerCommand::Title {
                player,
                title: Some("Hello".into()),
                subtitle: Some("World".into()),
                fade_in: 10,
                stay: 70,
                fade_out: 20,
            },
            player,
        );
        let expected = [
            game::packet(&SetTitlesAnimation {
                fade_in: 10,
                stay: 70,
                fade_out: 20,
            }),
            game::packet(&SetTitleText {
                text: ferrite_protocol::types::PlainText("Hello".into()),
            }),
            game::packet(&SetSubtitleText {
                text: ferrite_protocol::types::PlainText("World".into()),
            }),
        ];
        assert_eq!(
            sent.iter().map(bytes).collect::<Vec<_>>(),
            expected.iter().map(bytes).collect::<Vec<_>>()
        );
        let sent = routed(
            crate::game::plugin_types::PlayerCommand::Title {
                player,
                title: None,
                subtitle: None,
                fade_in: 1,
                stay: 2,
                fade_out: 3,
            },
            player,
        );
        assert_eq!(sent.len(), 1);
    }

    #[test]
    fn plugin_kick_disconnects_with_the_reason() {
        let player = Uuid::from_u128(8);
        let kick = |component_json: Option<&str>| {
            let sent = routed(
                crate::game::plugin_types::PlayerCommand::Kick {
                    player,
                    component_json: component_json.map(str::to_owned),
                },
                player,
            );
            match sent.as_slice() {
                [Outbound::Disconnect(reason)] => reason.clone(),
                other => panic!("expected one disconnect, got {other:?}"),
            }
        };
        assert_eq!(kick(Some(r#"{"text":"Go ","extra":["away"]}"#)), "Go away");
        assert_eq!(kick(None), "Kicked by an operator");
    }

    #[test]
    fn plugin_sound_uses_the_registry_holder_and_category() {
        let player = Uuid::from_u128(9);
        let sound = |world: Uuid, name: &str| {
            routed(
                crate::game::plugin_types::PlayerCommand::PlaySound {
                    player,
                    world,
                    sound: name.into(),
                    category: crate::game::plugin_types::SoundCategory::Players,
                    x: 1.5,
                    y: 64.0,
                    z: -2.25,
                    volume: 0.8,
                    pitch: 1.2,
                    seed: Some(42),
                },
                player,
            )
        };
        let id = ferrite_data::registries::id(
            "minecraft:sound_event",
            "minecraft:entity.player.levelup",
        )
        .unwrap();
        let expected = game::packet(&SoundEffect {
            sound: VarInt(id + 1),
            source: VarInt(7),
            x: 12,
            y: 512,
            z: -18,
            volume: 0.8,
            pitch: 1.2,
            seed: 42,
        });
        let world = crate::game::plugin_types::default_world_id();
        let sent = sound(world, "minecraft:entity.player.levelup");
        assert_eq!(
            sent.iter().map(bytes).collect::<Vec<_>>(),
            vec![bytes(&expected)]
        );
        assert!(sound(world, "example:not_a_sound").is_empty());
        assert!(sound(Uuid::from_u128(99), "minecraft:entity.player.levelup").is_empty());
    }
}
fn valid_move(from: [f64; 3], to: [f64; 3]) -> bool {
    to.iter().all(|v| v.is_finite() && v.abs() <= 30_000_000.0)
        && from
            .iter()
            .zip(to)
            .map(|(a, b)| (a - b) * (a - b))
            .sum::<f64>()
            <= 10_000.0
}
mod fire;
mod fluid;
mod furnace;
mod global;
mod golem;
mod gravity;
mod hopper;
mod mob_spawner;
mod neighbors;
mod observers;
pub mod piston;
mod raid;
mod random_tick;
mod redstone;
mod region;
mod selectors;
mod survival;
mod trial_spawner;
mod wandering_trader;

use self::{
    global::{GlobalPlayer, GlobalRegion},
    region::{Command, Mailbox, Player, Region, Signal, TickContext},
};
use ferrite_admin::AdminLists;
use ferrite_net::game::{self, GameMessage, Outbound, OutboundSender, ServerboundPlay};
use ferrite_protocol::{Encode, VarInt, packets::play::*};
use ferrite_region::{ChunkPos, Regionizer, Scheduler};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering},
    },
};
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

/// Identity of an independently ticking world. `Dimension` describes its vanilla rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum WorldId {
    Vanilla(Dimension),
    Runtime(Uuid),
}

impl From<Dimension> for WorldId {
    fn from(dimension: Dimension) -> Self {
        Self::Vanilla(dimension)
    }
}

/// Deterministic vanilla-shaped tree placement for worlds without a worldgen host (e.g., superflat),
/// so stage-1 saplings grow into real trees while respecting solid obstructions in `context`.
fn fallback_place_tree(
    feature: &str,
    origin: [i32; 3],
    is_mega: bool,
    context: &generator::TreeContext,
) -> generator::Placed {
    let key = feature.strip_prefix("minecraft:").unwrap_or(feature);
    let (log_name, leaves_name) = if key.contains("birch") {
        ("minecraft:birch_log", "minecraft:birch_leaves")
    } else if key.contains("spruce") || key.contains("pine") {
        ("minecraft:spruce_log", "minecraft:spruce_leaves")
    } else if key.contains("jungle") {
        ("minecraft:jungle_log", "minecraft:jungle_leaves")
    } else if key.contains("acacia") {
        ("minecraft:acacia_log", "minecraft:acacia_leaves")
    } else if key.contains("dark_oak") {
        ("minecraft:dark_oak_log", "minecraft:dark_oak_leaves")
    } else if key.contains("cherry") {
        ("minecraft:cherry_log", "minecraft:cherry_leaves")
    } else if key.contains("pale_oak") {
        ("minecraft:pale_oak_log", "minecraft:pale_oak_leaves")
    } else if key.contains("mangrove") {
        ("minecraft:mangrove_log", "minecraft:mangrove_leaves")
    } else if key.contains("azalea") {
        ("minecraft:oak_log", "minecraft:azalea_leaves")
    } else {
        ("minecraft:oak_log", "minecraft:oak_leaves")
    };
    let Some(log_state) = ferrite_data::blocks::default_state(log_name) else {
        return generator::Placed::default();
    };
    let Some(leaves_state) = ferrite_data::blocks::default_state(leaves_name) else {
        return generator::Placed::default();
    };
    let can_replace = |pos: [i32; 3]| -> bool {
        let rx = pos[0] - context.min[0];
        let ry = pos[1] - context.min[1];
        let rz = pos[2] - context.min[2];
        if rx < 0 || ry < 0 || rz < 0 {
            return false;
        }
        let (ux, uy, uz) = (rx as usize, ry as usize, rz as usize);
        if ux >= context.size[0] || uy >= context.size[1] || uz >= context.size[2] {
            return false;
        }
        let state = context.blocks[(uy * context.size[2] + uz) * context.size[0] + ux];
        let Ok(id) = u16::try_from(state) else {
            return false;
        };
        if ferrite_data::block_props::get(id).is_air {
            return true;
        }
        ferrite_data::blocks::state(id)
            .is_some_and(|(name, _)| name.ends_with("_leaves") || name.ends_with("_sapling"))
    };

    let trunk_height = if is_mega { 7 } else { 5 };
    let trunk_span = if is_mega { 0..=1 } else { 0..=0 };
    // Check trunk clearance first.
    for dy in 0..trunk_height {
        for dx in trunk_span.clone() {
            for dz in trunk_span.clone() {
                let p = [origin[0] + dx, origin[1] + dy, origin[2] + dz];
                if !can_replace(p) {
                    return generator::Placed::default();
                }
            }
        }
    }

    let mut blocks = Vec::with_capacity(if is_mega { 96 } else { 48 });
    // Canopy layers (leaves placed only in replaceable air/leaf cells).
    let leaf_min_y = trunk_height - 2;
    let leaf_max_y = trunk_height + 1;
    let max_r = if is_mega { 3 } else { 2 };
    for dy in leaf_min_y..=leaf_max_y {
        let r = if dy == leaf_max_y {
            1
        } else if dy == leaf_max_y - 1 {
            max_r - 1
        } else {
            max_r
        };
        for dx in -r..=(r + if is_mega { 1 } else { 0 }) {
            for dz in -r..=(r + if is_mega { 1 } else { 0 }) {
                let in_trunk =
                    dy < trunk_height && trunk_span.contains(&dx) && trunk_span.contains(&dz);
                if in_trunk {
                    continue;
                }
                // Trim outer corners of the top layer for a natural vanilla silhouette.
                if dy == leaf_max_y && dx.abs() == 1 && dz.abs() == 1 && !is_mega {
                    continue;
                }
                let p = [origin[0] + dx, origin[1] + dy, origin[2] + dz];
                if can_replace(p) {
                    blocks.push((p, leaves_state));
                }
            }
        }
    }
    // Trunk blocks.
    for dy in 0..trunk_height {
        for dx in trunk_span.clone() {
            for dz in trunk_span.clone() {
                blocks.push(([origin[0] + dx, origin[1] + dy, origin[2] + dz], log_state));
            }
        }
    }
    generator::Placed {
        blocks,
        entities: Vec::new(),
    }
}

/// `/summon` from a player: spawns in the world the player stands in. False when the chunk is not loaded.
#[cfg(test)]
fn summon_for_player(
    worlds: &Worlds,
    player_worlds: &HashMap<Uuid, WorldId>,
    uuid: Uuid,
    fallback: Dimension,
    kind: ferrite_entity::mob::MobKind,
    pos: [f64; 3],
    no_ai: bool,
) -> bool {
    summon_for_player_difficulty(
        worlds,
        player_worlds,
        uuid,
        fallback,
        kind,
        pos,
        no_ai,
        true,
    )
}

#[allow(clippy::too_many_arguments)]
fn summon_for_player_difficulty(
    worlds: &Worlds,
    player_worlds: &HashMap<Uuid, WorldId>,
    uuid: Uuid,
    fallback: Dimension,
    kind: ferrite_entity::mob::MobKind,
    pos: [f64; 3],
    no_ai: bool,
    hard: bool,
) -> bool {
    let chunk = ChunkPos((pos[0].floor() as i32) >> 4, (pos[2].floor() as i32) >> 4);
    let world = player_worlds
        .get(&uuid)
        .copied()
        .unwrap_or(WorldId::Vanilla(fallback));
    if worlds.owner_world(world, chunk).is_none() {
        return false;
    }
    worlds.schedule_at_world_chunk(world, chunk, move |region| {
        region.summon_with_difficulty(kind, pos, no_ai, hard);
    });
    true
}

/// The world an `execute summon` lands in: the sender's own, unless the chain moved to another
/// dimension with `execute in`.
fn summon_chain_world(
    player_worlds: &HashMap<Uuid, WorldId>,
    sender: Uuid,
    sender_dimension: Dimension,
    dimension: Dimension,
) -> WorldId {
    if dimension == sender_dimension {
        player_worlds
            .get(&sender)
            .copied()
            .unwrap_or(WorldId::Vanilla(dimension))
    } else {
        WorldId::Vanilla(dimension)
    }
}

/// `execute summon`, phase two: spawns a mob that already has its uuid (the command thread
/// published a provisional snapshot entry under it). False when the chunk is not loaded; the
/// caller then withdraws the provisional entry.
#[cfg(test)]
fn summon_chain_in(
    worlds: &Worlds,
    world: WorldId,
    kind: ferrite_entity::mob::MobKind,
    pos: [f64; 3],
    uuid: Uuid,
) -> bool {
    summon_chain_in_difficulty(worlds, world, kind, pos, uuid, true)
}

fn summon_chain_in_difficulty(
    worlds: &Worlds,
    world: WorldId,
    kind: ferrite_entity::mob::MobKind,
    pos: [f64; 3],
    uuid: Uuid,
    hard: bool,
) -> bool {
    if !pos
        .iter()
        .all(|value| value.is_finite() && value.abs() <= 30_000_000.0)
    {
        return false;
    }
    let chunk = ChunkPos((pos[0].floor() as i32) >> 4, (pos[2].floor() as i32) >> 4);
    if worlds.owner_world(world, chunk).is_none() {
        return false;
    }
    worlds.schedule_at_world_chunk(world, chunk, move |region| {
        let mut record = ferrite_entity::mob::new_mob_with_difficulty(
            kind,
            ferrite_math::Vec3::new(pos[0], pos[1], pos[2]),
            &mut ferrite_entity::Rng::new(uuid.as_u128() as u64),
            hard,
        );
        record.data.uuid = uuid;
        region.roll_summoned_doors(&mut record);
        region.entities.insert(record);
    });
    true
}

/// `/summon end_crystal` from a player: lands in the world the player stands in. False when the chunk is not loaded.
fn summon_crystal_for_player(
    worlds: &Worlds,
    player_worlds: &HashMap<Uuid, WorldId>,
    uuid: Uuid,
    fallback: Dimension,
    pos: [f64; 3],
) -> bool {
    let chunk = ChunkPos((pos[0].floor() as i32) >> 4, (pos[2].floor() as i32) >> 4);
    let world = player_worlds
        .get(&uuid)
        .copied()
        .unwrap_or(WorldId::Vanilla(fallback));
    if worlds.owner_world(world, chunk).is_none() {
        return false;
    }
    worlds.schedule_at_world_chunk(world, chunk, move |region| {
        region.summon_end_crystal(pos);
    });
    true
}

#[cfg(test)]
fn summon_entity_in(
    worlds: &Worlds,
    world: WorldId,
    entity: String,
    pos: [f64; 3],
    nbt: ferrite_nbt::Compound,
    uuid: Option<Uuid>,
) -> bool {
    summon_entity_in_difficulty(worlds, world, entity, pos, nbt, uuid, true)
}

fn summon_entity_in_difficulty(
    worlds: &Worlds,
    world: WorldId,
    entity: String,
    pos: [f64; 3],
    nbt: ferrite_nbt::Compound,
    uuid: Option<Uuid>,
    hard: bool,
) -> bool {
    if !pos
        .iter()
        .all(|value| value.is_finite() && value.abs() <= 30_000_000.0)
    {
        return false;
    }
    let chunk = ChunkPos((pos[0].floor() as i32) >> 4, (pos[2].floor() as i32) >> 4);
    if worlds.owner_world(world, chunk).is_none() {
        return false;
    }
    worlds.schedule_at_world_chunk(world, chunk, move |region| {
        region.summon_entity_with_difficulty(&entity, pos, nbt, uuid, hard);
    });
    true
}

fn summon_display_name(entity: &str) -> String {
    if let Some(kind) = ferrite_entity::mob::MobKind::from_name(entity) {
        return kind.display_name().to_owned();
    }
    let path = entity.strip_prefix("minecraft:").unwrap_or(entity);
    path.split('_')
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Debug, Clone)]
pub struct Operator {
    pub uuid: Uuid,
    pub level: u8,
}

/// The world id plugins see for one world: runtime worlds keep their UUID, vanilla maps to the default world.
pub(crate) fn plugin_world_id(world: WorldId) -> Uuid {
    match world {
        WorldId::Runtime(id) => id,
        WorldId::Vanilla(_) => crate::game::plugin_types::default_world_id(),
    }
}

/// The location plugins see for a player: the world they are in now (by UUID for runtime worlds) plus position.
fn plugin_location(
    player_worlds: &HashMap<Uuid, WorldId>,
    uuid: Uuid,
    fallback: Dimension,
    pos: [f64; 3],
    yaw: f32,
    pitch: f32,
) -> crate::game::plugin_types::PlayerLocation {
    crate::game::plugin_types::PlayerLocation {
        world: plugin_world_id(
            player_worlds
                .get(&uuid)
                .copied()
                .unwrap_or(WorldId::Vanilla(fallback)),
        ),
        x: pos[0],
        y: pos[1],
        z: pos[2],
        yaw,
        pitch,
    }
}

/// The join snapshot a plugin sees: material/amount for every stack, plus the exact NBT save
/// form when it can be encoded. The JVM uses the NBT form for `Player#getInventory` so item
/// components are not lost at the host boundary.
fn plugin_inventory_snapshot(
    inventory: &ferrite_inventory::PlayerInventory,
) -> (
    Vec<Option<crate::game::plugin_types::ItemSnapshot>>,
    Vec<Option<String>>,
) {
    let mut items = Vec::with_capacity(ferrite_inventory::SIZE);
    let mut data = Vec::with_capacity(ferrite_inventory::SIZE);
    for slot in 0..ferrite_inventory::SIZE {
        let stack = inventory.get(slot);
        if stack.is_empty() {
            items.push(None);
            data.push(None);
            continue;
        }
        let material = stack.name().unwrap_or("minecraft:air").to_owned();
        items.push(Some(crate::game::plugin_types::ItemSnapshot {
            material,
            amount: u8::try_from(stack.count).unwrap_or(u8::MAX),
        }));
        let encoded = stack
            .to_nbt()
            .ok()
            .and_then(|nbt| {
                ferrite_nbt::binary::write_named("", &ferrite_nbt::Tag::Compound(nbt)).ok()
            })
            .map(|bytes| base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes));
        data.push(encoded);
    }
    (items, data)
}
/// What a failed plugin event (for example a JVM exception) means for the action it guards.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PluginEventPolicy {
    /// Bukkit-compatible (the default): the action proceeds as if nothing was cancelled.
    #[default]
    Allow,
    /// Treat the failure like a cancellation: undo the action and resend block/teleport state.
    Deny,
}
/// Milliseconds the coordinator task spent in each `select!` arm (events, signals, clock tick),
/// one entry per run of the arm. Read by the load-test example to show where it is serialized.
/// Turns on `COORDINATOR_MS`; off by default so a long-running server does not keep growing it.
pub static RECORD_COORDINATOR: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub static COORDINATOR_MS: Mutex<[Vec<f64>; 10]> = Mutex::new([const { Vec::new() }; 10]);

/// Prints the sections of a coordinator tick that took over 200 ms, to find stalls.
struct Laps(std::time::Instant);

impl Laps {
    fn lap(&mut self, label: &str) {
        let ms = self.0.elapsed().as_secs_f64() * 1000.0;
        if ms > 200.0 {
            tracing::warn!("coordinator stall: {ms:.0} ms before '{label}'");
        }
        self.0 = std::time::Instant::now();
    }
}

struct CoordinatorTimer(usize, std::time::Instant);

impl CoordinatorTimer {
    fn new(arm: usize) -> Self {
        Self(arm, std::time::Instant::now())
    }
}

impl Drop for CoordinatorTimer {
    fn drop(&mut self) {
        if !RECORD_COORDINATOR.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let ms = self.1.elapsed().as_secs_f64() * 1000.0;
        COORDINATOR_MS.lock().unwrap_or_else(|e| e.into_inner())[self.0].push(ms);
    }
}

pub struct WorldSettings {
    pub gamemode: i32,
    /// Which dimension this world is; `Dimension::Overworld` unless configured otherwise.
    pub dimension: Dimension,
    /// Whether it is currently raining, for fire and cauldron rules.
    pub raining: bool,
    pub max_players: i32,
    /// `simulation-distance`: the radius (in chunks) clients are told entities and blocks tick in.
    pub simulation_distance: i32,
    pub ops: Vec<Operator>,
    /// Plugin event and command hooks; `None` when the server runs without plugins.
    pub plugins: Option<Arc<dyn crate::game::plugin_types::ServerHooks>>,
    /// What a failed plugin event means for the action it guards.
    pub plugin_event_errors: PluginEventPolicy,
    /// Vanilla `ops.json`/`whitelist.json`/ban lists, when the server has a data directory.
    pub admin: Option<Arc<AdminLists>>,
    /// Whether the whitelist starts enabled.
    pub whitelist: bool,
    /// Where `playerdata/<uuid>.json` lives. `None` keeps no player state, which is what test
    /// worlds use: one process-wide directory made a bot resume the gamemode and position a
    /// same-named bot from another test world had saved.
    pub playerdata: Option<std::path::PathBuf>,
    /// Player mutations plugins made through the Bukkit API, delivered to the owning region.
    pub plugin_commands: Option<mpsc::UnboundedReceiver<crate::game::plugin_types::PlayerCommand>>,
    /// Per-dimension chunk sources. `None` opens the standard three dimensions from the
    /// primary source's world directory (or in memory for a world without one).
    pub dimensions: Option<Arc<DimensionRegistry>>,
    /// Paper's `misc.disable-end-credits`: suppress the credits screen after the exit portal
    /// while still moving the player home.
    pub disable_end_credits: bool,
    /// Optional plugin host v2 state provider for syncing live player inventories.
    pub state_provider: Option<Arc<crate::plugin_host::WorldStateProvider>>,
    /// Worker thread count for region schedulers (`None` = hardware parallelism).
    pub threads: Option<usize>,
    /// Enable batched parallel chunk relighting via `ferrite-light` (default off).
    pub lighting_pool: bool,
    /// Optional server wire-compression params `(threshold, level, skip_incompressible)` for
    /// shared multi-viewer frame encoding in [`GlobalRegion`].
    pub shared_compression: Option<(Option<usize>, u32, bool)>,
    /// `spigot.yml` `settings.moved-too-quickly-multiplier`, applied to the player movement
    /// speed check (default 10).
    pub moved_too_quickly_multiplier: f64,
    /// `spigot.yml` `settings.moved-wrongly-threshold`, the slack added to the squared
    /// movement limit (default 0.0625).
    pub moved_wrongly_threshold: f64,
    /// `server.properties` `spawn-protection`: the radius around the world spawn that
    /// non-operators may not modify (default 16; 0 disables it).
    pub spawn_protection: i32,
}
impl WorldSettings {
    fn permission(&self, uuid: Uuid) -> u8 {
        self.ops
            .iter()
            .find(|op| op.uuid == uuid)
            .map_or(0, |op| op.level)
    }
}
impl Default for WorldSettings {
    fn default() -> Self {
        Self {
            gamemode: 1,
            dimension: Dimension::Overworld,
            raining: false,
            max_players: 20,
            simulation_distance: 10,
            ops: Vec::new(),
            plugins: None,
            plugin_event_errors: PluginEventPolicy::Allow,
            admin: None,
            whitelist: false,
            playerdata: None,
            plugin_commands: None,
            dimensions: None,
            disable_end_credits: false,
            state_provider: None,
            threads: None,
            lighting_pool: false,
            shared_compression: None,
            moved_too_quickly_multiplier: movement::DEFAULT_MULTIPLIER,
            moved_wrongly_threshold: movement::DEFAULT_MOVED_WRONGLY_THRESHOLD,
            spawn_protection: 16,
        }
    }
}
/// Feedback a console or RCON command produced (vanilla `CommandSourceStack.sendSuccess` /
/// `sendFailure` as seen by an RCON client), collected while the command runs. A command that
/// finishes on a region thread (`/setblock`, `/fill`) registers itself with [`Self::begin`] so
/// the caller can wait for its message.
#[derive(Default)]
pub struct ConsoleCapture {
    lines: Mutex<Vec<String>>,
    pending: AtomicU32,
}
impl ConsoleCapture {
    /// Records one feedback line with its formatting codes removed (RCON output is plain text).
    pub fn push(&self, text: &str) {
        let plain = strip_formatting(text);
        self.lines
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(plain);
    }
    fn begin(&self) {
        self.pending.fetch_add(1, Ordering::AcqRel);
    }
    fn finish(&self) {
        self.pending.fetch_sub(1, Ordering::AcqRel);
    }
    fn settled(&self) -> bool {
        self.pending.load(Ordering::Acquire) == 0
    }
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.lines.lock().unwrap_or_else(|e| e.into_inner()))
    }
}
/// Where a region-run player command sends its result line.
pub enum CommandReply {
    Player(OutboundSender),
    /// Console or RCON. The caller waits until this is dropped.
    Console(Option<Arc<ConsoleCapture>>),
}
impl CommandReply {
    fn console(capture: Option<&Arc<ConsoleCapture>>) -> Self {
        if let Some(capture) = capture {
            capture.begin();
        }
        Self::Console(capture.cloned())
    }
}
impl Drop for CommandReply {
    fn drop(&mut self) {
        if let Self::Console(Some(capture)) = self {
            capture.finish();
        }
    }
}
/// Removes `§x` legacy formatting codes.
pub fn strip_formatting(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\u{a7}' {
            chars.next();
        } else {
            out.push(c);
        }
    }
    out
}
/// Captures waiting for the game loop to pick up their command.
#[derive(Default)]
struct CaptureSlots(Mutex<Vec<(String, Arc<ConsoleCapture>)>>);
impl CaptureSlots {
    fn put(&self, command: String, capture: Arc<ConsoleCapture>) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((command, capture));
    }
    fn take_for(&self, command: &str) -> Option<Arc<ConsoleCapture>> {
        let mut slots = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let at = slots.iter().position(|(queued, _)| queued == command)?;
        Some(slots.remove(at).1)
    }
}
pub struct World {
    pub sender: mpsc::UnboundedSender<GameMessage>,
    /// The world loop's region signal channel (tests inject entities through it).
    #[cfg_attr(not(test), allow(dead_code))]
    signals: mpsc::UnboundedSender<Signal>,
    task: tokio::task::JoinHandle<()>,
    pub tick_samples: Arc<Mutex<Vec<f64>>>,
    profiler: Arc<profile::Profiler>,
    random_tick_speed: Arc<AtomicU32>,
    source: Arc<anvil::AnvilChunkSource>,
    dimensions: Arc<DimensionRegistry>,
    stop: tokio::sync::watch::Receiver<bool>,
    game_rules: Arc<Mutex<ferrite_command::gamerule::GameRules>>,
    batch_chunk_holders: Arc<AtomicBool>,
    console_capture: Arc<CaptureSlots>,
}
impl World {
    pub fn start() -> Self {
        Self::start_with(None, [0, 65, 0])
    }

    /// Tick statistics and profiling sessions recorded by this world.
    pub fn profiler(&self) -> Arc<profile::Profiler> {
        Arc::clone(&self.profiler)
    }
    /// Chunk packet cache counters (encodes, hit rate) for this world.
    pub fn cache_stats(&self) -> anvil::CacheStats {
        self.source.cache_stats()
    }
    /// The per-dimension chunk sources of this world.
    pub fn dimensions(&self) -> &Arc<DimensionRegistry> {
        &self.dimensions
    }
    pub fn start_with(source: Option<Arc<anvil::AnvilChunkSource>>, spawn: [i32; 3]) -> Self {
        Self::start_configured(source, spawn, WorldSettings::default())
    }
    pub fn start_configured(
        source: Option<Arc<anvil::AnvilChunkSource>>,
        spawn: [i32; 3],
        settings: WorldSettings,
    ) -> Self {
        let flat = source.as_ref().is_none_or(|source| source.is_flat());
        let source = source.unwrap_or_else(anvil::AnvilChunkSource::new_memory);
        let dimensions = settings.dimensions.clone().unwrap_or_else(|| {
            DimensionRegistry::with_source(settings.dimension, Arc::clone(&source), spawn)
        });
        let (sender, rx) = mpsc::unbounded_channel();
        let (signals, signal_rx) = mpsc::unbounded_channel();
        let (stop_tx, stop) = tokio::sync::watch::channel(false);
        let tick_samples = Arc::new(Mutex::new(Vec::new()));
        let profiler = Arc::new(profile::Profiler::new());
        crate::metrics::publish(&profiler);
        let rules = source.load_game_rules().unwrap_or_default();
        ferrite_command::limits::set_from_rules(&rules);
        let random_tick_speed = Arc::new(AtomicU32::new(
            rules.get_integer("random_tick_speed").unwrap_or(3).max(0) as u32,
        ));
        let game_rules = Arc::new(Mutex::new(rules));
        let batch_chunk_holders = Arc::new(AtomicBool::new(true));
        let console_capture = Arc::new(CaptureSlots::default());
        let metrics = LoopMetrics {
            game_rules: Arc::clone(&game_rules),
            random_tick_speed: Arc::clone(&random_tick_speed),
            tick_samples: tick_samples.clone(),
            profiler: Arc::clone(&profiler),
            stop: stop_tx,
            batch_chunk_holders: Arc::clone(&batch_chunk_holders),
            console_capture: Arc::clone(&console_capture),
        };
        let task = tokio::spawn(run(
            Channels {
                events: rx,
                event_tx: sender.clone(),
                signal_tx: signals.clone(),
                signals: signal_rx,
            },
            Some(Arc::clone(&source)),
            Arc::clone(&dimensions),
            flat,
            spawn,
            metrics,
            settings,
        ));
        Self {
            sender,
            signals,
            task,
            tick_samples,
            profiler,
            random_tick_speed,
            source,
            dimensions,
            stop,
            game_rules,
            batch_chunk_holders,
            console_capture,
        }
    }
    /// Controls whether player chunk-stream and `/forceload` holder updates batch into one
    /// scheduler topology lock/wake (`true`, default) or submit one chunk at a time (`false`).
    pub fn set_batch_chunk_holders(&self, enabled: bool) {
        self.batch_chunk_holders.store(enabled, Ordering::Relaxed);
    }
    /// Waits until every chunk in `chunks` has settled in `dimension`'s region scheduler
    /// (`expect_held == true` after holds are added, `false` after they are released).
    pub async fn sync_chunk_holds(
        &self,
        dimension: Dimension,
        chunks: Vec<ChunkPos>,
        expect_held: bool,
    ) -> anyhow::Result<()> {
        let (complete, done) = oneshot::channel();
        self.signals
            .send(Signal::SyncHolds {
                world: WorldId::Vanilla(dimension),
                chunks,
                expect_held,
                complete,
            })
            .map_err(|_| anyhow::anyhow!("game loop stopped"))?;
        done.await
            .map_err(|_| anyhow::anyhow!("hold sync response lost"))
    }
    pub fn set_random_tick_speed(&self, speed: u32) {
        if let Err(error) = apply_game_rule(
            &self.game_rules,
            Some(&self.source),
            &self.random_tick_speed,
            "random_tick_speed",
            Some(&speed.to_string()),
        ) {
            tracing::warn!(%error, "setting random tick speed failed");
        }
    }

    /// A signal that becomes `true` once `/stop` (or shutdown) was requested.
    pub fn stop_signal(&self) -> tokio::sync::watch::Receiver<bool> {
        self.stop.clone()
    }

    pub fn stop_requested(&self) -> bool {
        *self.stop.borrow()
    }
    pub async fn console_command(&self, command: String) -> anyhow::Result<bool> {
        let (complete, done) = oneshot::channel();
        self.sender
            .send(GameMessage::Console { command, complete })
            .map_err(|_| anyhow::anyhow!("game loop stopped"))?;
        done.await
            .map_err(|_| anyhow::anyhow!("console response lost"))?
            .map_err(anyhow::Error::msg)
    }
    /// Runs `command` as the server console and returns its feedback as plain text, one line
    /// per message (what an RCON client receives), and whether it asked the server to stop. `Err`
    /// carries the failure message.
    pub async fn console_command_output(&self, command: String) -> Result<(bool, String), String> {
        let capture = Arc::new(ConsoleCapture::default());
        self.console_capture
            .put(command.clone(), Arc::clone(&capture));
        let (complete, done) = oneshot::channel();
        if self
            .sender
            .send(GameMessage::Console {
                command: command.clone(),
                complete,
            })
            .is_err()
        {
            self.console_capture.take_for(&command);
            return Err("game loop stopped".to_owned());
        }
        let Ok(result) = done.await else {
            return Err("console response lost".to_owned());
        };
        // Region-side effects (`/setblock`, `/fill`) report once the region ran them.
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
        while !capture.settled() && tokio::time::Instant::now() < deadline {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let text = capture.take().join("\n");
        match result {
            Ok(stop) => Ok((stop, text)),
            Err(error) => Err(strip_formatting(&error)),
        }
    }
    pub async fn create_runtime_world(
        &self,
        name: impl Into<String>,
        dimension: Dimension,
        spawn: [i32; 3],
        seed: i64,
    ) -> anyhow::Result<(Uuid, String, [i32; 3], i64, String)> {
        let (complete, done) = oneshot::channel();
        self.sender
            .send(GameMessage::CreateRuntimeWorld {
                name: name.into(),
                dimension: dimension.key().to_owned(),
                spawn,
                seed,
                complete,
            })
            .map_err(|_| anyhow::anyhow!("game loop stopped"))?;
        done.await
            .map_err(|_| anyhow::anyhow!("runtime world response lost"))?
            .map_err(anyhow::Error::msg)
    }
    /// How long an unload that finds a player "inside" keeps asking before it refuses. A player
    /// whose departure `Respawn` the client has already seen can still be listed as inside for a
    /// moment: the region queues the packet, then hands the player to the coordinator in a
    /// separate signal, and a starved region thread can sit between the two. The coordinator
    /// stays the authority (each ask is answered from its own bookkeeping, after the signals it
    /// has queued); this only gives that signal time to arrive.
    const UNLOAD_DEPARTURE_GRACE: std::time::Duration = std::time::Duration::from_millis(500);
    const UNLOAD_DEPARTURE_POLL: std::time::Duration = std::time::Duration::from_millis(10);

    pub async fn unload_runtime_world(&self, id: Uuid, save: bool) -> anyhow::Result<bool> {
        let deadline = tokio::time::Instant::now() + Self::UNLOAD_DEPARTURE_GRACE;
        loop {
            let (complete, done) = oneshot::channel();
            self.sender
                .send(GameMessage::UnloadRuntimeWorld { id, save, complete })
                .map_err(|_| anyhow::anyhow!("game loop stopped"))?;
            let answer = done
                .await
                .map_err(|_| anyhow::anyhow!("runtime world response lost"))?;
            match answer {
                Err(message)
                    if message.contains(runtime_persist::PLAYERS_INSIDE)
                        && tokio::time::Instant::now() < deadline =>
                {
                    tokio::time::sleep(Self::UNLOAD_DEPARTURE_POLL).await;
                }
                other => return other.map_err(anyhow::Error::msg),
            }
        }
    }
    pub async fn shutdown(self) -> anyhow::Result<()> {
        let result: anyhow::Result<()> = if *self.stop.borrow() {
            // `/stop` already queued the shutdown event; just wait for the loop to finish.
            Ok(())
        } else {
            let (complete, done) = oneshot::channel();
            self.sender
                .send(GameMessage::Shutdown { complete })
                .map_err(|_| anyhow::anyhow!("game loop stopped"))?;
            done.await
                .map_err(|_| anyhow::anyhow!("shutdown response lost"))?
                .map_err(anyhow::Error::msg)
        };
        self.task.await?;
        result
    }
}
fn apply_game_rule(
    rules: &Mutex<ferrite_command::gamerule::GameRules>,
    source: Option<&Arc<anvil::AnvilChunkSource>>,
    speed: &AtomicU32,
    name: &str,
    value: Option<&str>,
) -> Result<String, String> {
    use ferrite_command::gamerule::RuleValue;
    let name = ferrite_command::gamerule::canonical_name(name);
    let mut rules = rules.lock().map_err(|error| error.to_string())?;
    let result = if let Some(value) = value {
        let mut updated = rules.clone();
        let result = updated.set(&name, value)?;
        if let Some(source) = source {
            source
                .save_game_rules(&updated)
                .map_err(|error| format!("failed to save game rules: {error:#}"))?;
        }
        *rules = updated;
        ferrite_command::limits::set_from_rules(&rules);
        if name == "random_tick_speed"
            && let RuleValue::Integer(value) = result
        {
            speed.store(value.max(0) as u32, Ordering::Relaxed);
        }
        result
    } else {
        rules
            .get(&name)
            .ok_or_else(|| format!("Unknown game rule: {name}"))?
    };
    Ok(format!("{name} = {}", result.text()))
}

fn game_rule_values_packet(
    rules: &Mutex<ferrite_command::gamerule::GameRules>,
) -> Option<ferrite_protocol::packets::play::GameRuleValues> {
    let rules = rules.lock().ok()?;
    let values = ferrite_command::gamerule::GameRules::specs()
        .iter()
        .filter_map(|spec| {
            let value = rules.get(spec.name)?;
            Some((format!("minecraft:{}", spec.name), value.text()))
        })
        .collect();
    Some(ferrite_protocol::packets::play::GameRuleValues { values })
}

fn broadcast_game_rule_updates(
    online: &HashMap<Uuid, commands::OnlinePlayer>,
    values: Vec<(String, String)>,
) {
    if values.is_empty() || online.is_empty() {
        return;
    }
    let pkt = game::packet(&ferrite_protocol::packets::play::GameRuleValues { values });
    for player in online.values() {
        let _ = player.outbound.send(pkt.clone());
    }
}
type TransientEntities =
    Arc<Mutex<HashMap<(WorldId, ChunkPos), Arc<Vec<ferrite_entity::EntityRecord>>>>>;

/// One region scheduler per dimension: Folia's regionizer is per world, so chunks from two
/// dimensions never share ownership.
struct Worlds {
    schedulers: HashMap<WorldId, Scheduler<Region, GlobalRegion>>,
    scheduler_factory:
        Arc<dyn Fn(TickContext, bool) -> Scheduler<Region, GlobalRegion> + Send + Sync>,
    transient_entities: Option<TransientEntities>,
    persistent_entities: bool,
    tracking: region::Tracking,
}

impl Worlds {
    fn set_period(&self, period: std::time::Duration) {
        for scheduler in self.schedulers.values() {
            scheduler.set_period(period);
        }
    }

    fn scheduler(&self, dimension: Dimension) -> &Scheduler<Region, GlobalRegion> {
        self.scheduler_world(WorldId::Vanilla(dimension))
    }
    /// Resolve the scheduler for one concrete world identity. Runtime worlds can share the
    /// same dimension rules while keeping region ownership isolated from vanilla worlds.
    fn scheduler_world(&self, world: WorldId) -> &Scheduler<Region, GlobalRegion> {
        &self.schedulers[&world]
    }
    fn remove_runtime_world(
        &mut self,
        id: Uuid,
    ) -> Option<ferrite_region::Shutdown<Region, GlobalRegion>> {
        self.schedulers
            .remove(&WorldId::Runtime(id))
            .map(Scheduler::shutdown)
    }
    fn owner(&self, dimension: Dimension, chunk: ChunkPos) -> Option<ferrite_region::RegionId> {
        self.scheduler(dimension).owner(chunk)
    }
    fn owner_world(&self, world: WorldId, chunk: ChunkPos) -> Option<ferrite_region::RegionId> {
        self.schedulers.get(&world)?.owner(chunk)
    }
    fn add_chunk_world(&self, world: WorldId, chunk: ChunkPos) {
        self.scheduler_world(world).add_chunk(chunk);
    }
    /// Chunk bookkeeping for a world that may already be unloaded is a no-op, never a panic.
    fn add_chunks(&self, world: WorldId, chunks: impl IntoIterator<Item = ChunkPos>) {
        if let Some(scheduler) = self.schedulers.get(&world) {
            scheduler.add_chunks(chunks);
        }
    }
    fn remove_chunk(&self, world: WorldId, chunk: ChunkPos) {
        if let Some(scheduler) = self.schedulers.get(&world) {
            scheduler.remove_chunk(chunk);
        }
    }
    fn remove_chunks(&self, world: WorldId, chunks: impl IntoIterator<Item = ChunkPos>) {
        if let Some(scheduler) = self.schedulers.get(&world) {
            scheduler.remove_chunks(chunks);
        }
    }
    fn schedule_at_chunk(
        &self,
        dimension: Dimension,
        chunk: ChunkPos,
        task: impl FnOnce(&mut Region) + Send + 'static,
    ) {
        self.scheduler(dimension).schedule_at_chunk(chunk, task);
    }
    fn schedule_at_world_chunk(
        &self,
        world: WorldId,
        chunk: ChunkPos,
        task: impl FnOnce(&mut Region) + Send + 'static,
    ) {
        self.scheduler_world(world).schedule_at_chunk(chunk, task);
    }
    fn schedule_immediate_at_world_chunk(
        &self,
        world: WorldId,
        chunk: ChunkPos,
        task: impl FnOnce(&mut Region) + Send + 'static,
    ) {
        self.scheduler_world(world)
            .schedule_immediate_at_chunk(chunk, task);
    }
    fn insert_runtime_scheduler(&mut self, id: Uuid, ctx: TickContext) -> bool {
        if ctx.world_id != WorldId::Runtime(id) || self.schedulers.contains_key(&ctx.world_id) {
            return false;
        }
        let scheduler = (self.scheduler_factory)(ctx, false);
        self.schedulers.insert(WorldId::Runtime(id), scheduler);
        true
    }
    fn schedule_at_chunks(
        &self,
        world: WorldId,
        tasks: impl IntoIterator<Item = (ChunkPos, ferrite_region::RegionTask<Region>)>,
    ) {
        if let Some(scheduler) = self.schedulers.get(&world) {
            scheduler.schedule_at_chunks(tasks);
        }
    }
    /// Chat, tab list and scoreboards are global; the overworld scheduler owns them.
    fn schedule_global(&self, task: impl FnOnce(&mut GlobalRegion) + Send + 'static) {
        self.scheduler(Dimension::Overworld).schedule_global(task);
    }
    fn shutdown(self) -> HashMap<WorldId, ferrite_region::Shutdown<Region, GlobalRegion>> {
        self.schedulers
            .into_iter()
            .map(|(dimension, scheduler)| (dimension, scheduler.shutdown()))
            .collect()
    }
}

#[allow(clippy::too_many_arguments)]
fn create_world_scheduler(
    ctx: TickContext,
    profiler: Arc<profile::Profiler>,
    speed: Arc<AtomicU32>,
    samples: Arc<Mutex<Vec<f64>>>,
    tick_control: Arc<commands_more::TickControl>,
    owns_global_region: bool,
    threads: Option<usize>,
    shared_compression: Option<(Option<usize>, u32, bool)>,
) -> Scheduler<Region, GlobalRegion> {
    let fluid_source = ctx
        .source
        .clone()
        .expect("a ticking world needs a chunk source");
    let fluid_tracking = ctx.tracking.clone();
    let region_profiler = Arc::clone(&profiler);
    let tick = move |region: &mut Region| {
        let now = std::time::Instant::now();
        let slot = region_profiler.region_slot(&mut region.profile_slot);
        region
            .timings
            .get_or_insert_with(|| Arc::clone(region_profiler.timings()));
        region.tick(&ctx);
        if tick_control.simulating() {
            let rules = ctx.rules.lock().unwrap_or_else(|error| error.into_inner());
            let water_conversion = rules.get_bool("water_source_conversion").unwrap_or(true);
            let lava_conversion = rules.get_bool("lava_source_conversion").unwrap_or(false);
            let spread_vines = rules.get_bool("spread_vines").unwrap_or(true);
            let max_snow_height = rules
                .get_integer("max_snow_accumulation_height")
                .unwrap_or(1);
            drop(rules);
            let timings = region_profiler.timings();
            {
                let _fluids = timings.scope("region-fluids");
                region.tick_fluids(
                    &fluid_source,
                    &fluid_tracking,
                    &ctx.signals,
                    water_conversion,
                    lava_conversion,
                );
            }
            let (turtle_hatch_chance, snow_raining) = if ctx.dimension == Dimension::Overworld {
                let state = ctx.state.lock().unwrap_or_else(|error| error.into_inner());
                (
                    ferrite_entity::turtle::hatch_chance(state.clock_time),
                    state.weather != commands::Weather::Clear,
                )
            } else {
                (0.0, false)
            };
            let _random = timings.scope("region-random");
            region.tick_random(
                &fluid_source,
                &fluid_tracking,
                ctx.signals.clone(),
                random_tick::RandomTickOptions {
                    speed: speed.load(Ordering::Relaxed),
                    spread_vines,
                    turtle_hatch_chance,
                    raining: snow_raining,
                    max_snow_height,
                },
            );
        }
        let elapsed = now.elapsed();
        tick_control.record_mspt(elapsed.as_secs_f64() * 1000.0);
        region_profiler.record_region(slot, elapsed);
        let mut samples = samples.lock().unwrap_or_else(|e| e.into_inner());
        if samples.len() < 100_000 {
            samples.push(elapsed.as_secs_f64() * 1000.0);
        }
    };
    let global: Box<dyn Fn(&mut GlobalRegion) + Send + Sync> = if owns_global_region {
        Box::new(move |region| {
            let now = std::time::Instant::now();
            region
                .timings
                .get_or_insert_with(|| Arc::clone(profiler.timings()));
            GlobalRegion::tick(region);
            profiler.record_global(now.elapsed());
        })
    } else {
        Box::new(|_| {})
    };
    let mut global_region = GlobalRegion::default();
    if let Some((threshold, level, skip_incompressible)) = shared_compression {
        global_region.set_shared_compression(threshold, level, skip_incompressible);
    }
    match threads {
        Some(n) => Scheduler::new(
            Regionizer::<Region>::default(),
            global_region,
            n.max(1),
            tick,
            global,
        ),
        None => Scheduler::with_default_threads(
            Regionizer::<Region>::default(),
            global_region,
            tick,
            global,
        ),
    }
}

fn set_time_packet(game: &commands::GameState) -> SetTime {
    let (overworld_id, the_end_id) = commands_time::world_clock_ids();
    let mut clock_updates = Vec::with_capacity(2);
    if let Some(id) = overworld_id {
        clock_updates.push(WorldClockUpdate {
            clock: VarInt(id),
            state: ClockNetworkState {
                total_ticks: ferrite_protocol::VarLong(game.clock_time),
                partial_tick: 0.0,
                rate: if game.clock_paused {
                    0.0
                } else {
                    game.clock_rate
                },
            },
        });
    }
    if let Some(id) = the_end_id {
        clock_updates.push(WorldClockUpdate {
            clock: VarInt(id),
            state: ClockNetworkState {
                total_ticks: ferrite_protocol::VarLong(game.end_clock.time),
                partial_tick: 0.0,
                rate: if game.end_clock.paused {
                    0.0
                } else {
                    game.end_clock.rate
                },
            },
        });
    }
    SetTime {
        game_time: game.game_time,
        clock_updates,
    }
}

fn broadcast_world_state_action(
    action: &commands::Action,
    command_state: &Arc<Mutex<commands::GameState>>,
    online: &HashMap<Uuid, commands::OnlinePlayer>,
) {
    match action {
        commands::Action::Difficulty(value) => {
            tracing::info!(value, "difficulty changed");
            let bytes = game::packet(&ChangeDifficulty {
                difficulty: VarInt(*value),
                locked: false,
            });
            for player in online.values() {
                let _ = player.outbound.send(bytes.clone());
            }
        }
        commands::Action::TimeSet(ticks) => {
            tracing::info!(ticks, "time set");
            let pkt = set_time_packet(&command_state.lock().unwrap_or_else(|e| e.into_inner()));
            let bytes = game::packet(&pkt);
            for player in online.values() {
                let _ = player.outbound.send(bytes.clone());
            }
        }
        commands::Action::TimeAdd(ticks) => {
            tracing::info!(ticks, "time added");
            let pkt = set_time_packet(&command_state.lock().unwrap_or_else(|e| e.into_inner()));
            let bytes = game::packet(&pkt);
            for player in online.values() {
                let _ = player.outbound.send(bytes.clone());
            }
        }
        commands::Action::Weather { kind, duration } => {
            tracing::info!(?kind, ?duration, "weather changed");
            let events = command_state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .weather_events(true);
            for (event, value) in events {
                let bytes = game::packet(&GameEvent { event, value });
                for player in online.values() {
                    let _ = player.outbound.send(bytes.clone());
                }
            }
        }
        _ => {}
    }
}

fn emit<P: ferrite_protocol::Packet>(tx: &OutboundSender, p: &P) {
    let _ = tx.send(game::packet(p));
}
fn plugin_command_line(name: &str, args: &[String]) -> String {
    if args.is_empty() {
        name.to_owned()
    } else {
        format!("{name} {}", args.join(" "))
    }
}
fn plugin_message_text(content: &crate::game::plugin_types::MessageContent) -> String {
    match content {
        crate::game::plugin_types::MessageContent::Plain(text) => text.clone(),
        crate::game::plugin_types::MessageContent::AdventureJson(json) => json_text(json),
    }
}
fn json_text(json: &str) -> String {
    fn collect(value: &serde_json::Value, out: &mut String) {
        match value {
            serde_json::Value::String(text) => out.push_str(text),
            serde_json::Value::Array(values) => {
                for value in values {
                    collect(value, out);
                }
            }
            serde_json::Value::Object(map) => {
                if let Some(value) = map.get("text") {
                    collect(value, out);
                }
                if let Some(value) = map.get("extra") {
                    collect(value, out);
                }
            }
            _ => {}
        }
    }
    // Only text that is not JSON at all is shown as-is: an empty component such as
    // Adventure's `Component.empty()` (`{"text":""}`) must stay empty.
    match serde_json::from_str(json) {
        Ok(value) => {
            let mut out = String::new();
            collect(&value, &mut out);
            out
        }
        Err(_) => json.to_owned(),
    }
}
fn chat(tx: &OutboundSender, text: &str) {
    emit(
        tx,
        &SystemChat {
            content: ferrite_protocol::types::PlainText(text.into()),
            overlay: false,
        },
    );
}
/// Per-tick measurements owned by the game loop's instrumentation.
struct LoopMetrics {
    game_rules: Arc<Mutex<ferrite_command::gamerule::GameRules>>,
    random_tick_speed: Arc<AtomicU32>,
    /// Raw region tick durations consumed by the load-test example.
    tick_samples: Arc<Mutex<Vec<f64>>>,
    profiler: Arc<profile::Profiler>,
    /// Set once `/stop` or an explicit shutdown is requested.
    stop: tokio::sync::watch::Sender<bool>,
    batch_chunk_holders: Arc<AtomicBool>,
    console_capture: Arc<CaptureSlots>,
}
/// Both ends of the world loop's event and region signal channels.
struct Channels {
    events: mpsc::UnboundedReceiver<GameMessage>,
    event_tx: mpsc::UnboundedSender<GameMessage>,
    signal_tx: mpsc::UnboundedSender<Signal>,
    signals: mpsc::UnboundedReceiver<Signal>,
}
/// What the recipe book worker gets each tick: online players, unlocked recipes, book flags.
/// Resolves the `/pregen` dimension argument; unknown names fall back to the overworld.
fn pregen_dimension(name: Option<&str>) -> (Dimension, &'static str) {
    match name.map(str::to_ascii_lowercase).as_deref() {
        Some("nether" | "the_nether" | "minecraft:the_nether") => (Dimension::Nether, "nether"),
        Some("end" | "the_end" | "minecraft:the_end") => (Dimension::End, "end"),
        _ => (Dimension::Overworld, "overworld"),
    }
}

/// Spawns a non-blocking chunk pregeneration job over `(-radius..=radius)^2`.
fn spawn_pregen_job(
    dimensions: Arc<DimensionRegistry>,
    radius: i32,
    dim_name: Option<String>,
) -> String {
    let radius = radius.clamp(1, 64);
    spawn_pregen_area(
        dimensions,
        -radius,
        -radius,
        (radius * 2 + 1).pow(2) as usize,
        dim_name,
    )
}

/// Generates `count` chunks from an exact chunk coordinate, row by row, while publishing
/// live progress to the dashboard. The job runs off the tick thread.
fn spawn_pregen_area(
    dimensions: Arc<DimensionRegistry>,
    start_x: i32,
    start_z: i32,
    count: usize,
    dim_name: Option<String>,
) -> String {
    // Pick the dimension's own source: the old code always loaded the overworld source while
    // labelling the job `nether`/`end`, so those jobs wrote overworld chunks.
    let (dim, label) = pregen_dimension(dim_name.as_deref());
    let source = dimensions.source(dim).clone();
    if source.terrain().is_none() {
        return "Pregen unavailable: server has no active terrain generator (flat/memory mode)."
            .to_owned();
    }
    let count = count.clamp(1, 65_536);
    let width = (count as f64).sqrt().ceil() as i32;
    crate::metrics::begin_pregen(label, start_x, start_z, width, count as u64);
    // Generation writes each column straight to the backing store: pregen does not need the
    // cache or a wire frame, and flushing the whole `.fworld` blob every 256 chunks rewrote
    // gigabytes that had not changed. One flush at the end commits the batch once.
    let runtime = tokio::runtime::Handle::try_current().ok();
    // Workers pull chunk indices from a shared counter; the generator itself runs on the
    // source's chunk-generation pool.
    std::thread::spawn(move || {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let t0 = std::time::Instant::now();
        let next = AtomicUsize::new(0);
        let done = AtomicUsize::new(0);
        let ok = AtomicUsize::new(0);
        let reported = AtomicUsize::new(0);
        let workers = std::thread::available_parallelism()
            .map_or(4, std::num::NonZero::get)
            .clamp(2, 32);
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| {
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        if index >= count {
                            break;
                        }
                        let cx = start_x + (index as i32 % width);
                        let cz = start_z + (index as i32 / width);
                        if source.pregenerate_chunk(cx, cz).unwrap_or(false) {
                            ok.fetch_add(1, Ordering::Relaxed);
                        }
                        let finished = done.fetch_add(1, Ordering::AcqRel) + 1;
                        if finished.is_multiple_of(16) || finished == count {
                            let before = reported.fetch_max(finished, Ordering::AcqRel);
                            if finished > before {
                                crate::metrics::record_pregen(
                                    (finished - before) as u64,
                                    t0.elapsed().as_secs_f64(),
                                );
                            }
                        }
                    }
                });
            }
        });
        if let Some(runtime) = &runtime {
            let _ = runtime.block_on(source.flush_all());
        }
        let ok = ok.load(Ordering::Relaxed);
        let secs = t0.elapsed().as_secs_f64().max(1e-6);
        crate::metrics::finish_pregen(secs);
        tracing::info!(
            dimension = label,
            start_x,
            start_z,
            generated = ok,
            total = count,
            chunks_per_sec = format!("{:.1}", ok as f64 / secs),
            "chunk pregeneration finished"
        );
    });
    format!(
        "Started {label} pregen from ({start_x},{start_z}): {count} chunks ({width}x{width} rows)."
    )
}

type RecipeSnapshot = (
    HashMap<Uuid, commands::OnlinePlayer>,
    std::collections::BTreeMap<Uuid, std::collections::BTreeSet<String>>,
    std::collections::BTreeMap<Uuid, [u8; 8]>,
);

async fn run(
    channels: Channels,
    source: Option<Arc<anvil::AnvilChunkSource>>,
    dimensions: Arc<DimensionRegistry>,
    flat: bool,
    _spawn: [i32; 3],
    metrics: LoopMetrics,
    mut settings: WorldSettings,
) {
    let Channels {
        mut events,
        event_tx,
        signal_tx,
        mut signals,
    } = channels;
    let tracking: region::Tracking = Arc::default();
    let positions = Arc::new(Mutex::new(HashMap::new()));

    let LoopMetrics {
        game_rules,
        random_tick_speed,
        tick_samples,
        profiler,
        stop: stop_tx,
        batch_chunk_holders,
        console_capture,
    } = metrics;
    let command_entities: Arc<Mutex<entity_index::EntityIndex>> = Default::default();
    // The command tree and state exist before the tick context: command blocks run through
    // the same dispatcher as players and the world loop.
    let mut tree = commands::dispatcher();
    if let Some(plugins) = &settings.plugins {
        match plugins.plugin_commands() {
            Ok(commands) => commands::register_plugin_commands(&mut tree, &commands),
            Err(error) => tracing::warn!(%error, "plugin commands unavailable"),
        }
    }

    let command_tree = Arc::new(tree);
    let shared_tree = Arc::new(region::SharedCommandTree::new(Arc::clone(&command_tree)));
    let shared_hooks = Arc::new(region::SharedPluginHooks::default());
    shared_hooks.publish(settings.plugins.clone(), settings.plugin_event_errors);
    let registry_dir = ferrite_protocol::vanilla_generated_dir(Some(std::path::Path::new(env!(
        "CARGO_MANIFEST_DIR"
    ))))
    .join("reports");
    let parser_registry = ferrite_command::ParserRegistry::load(&registry_dir).ok();
    commands::load_lang(&registry_dir);
    commands_more::load_version(&registry_dir);
    commands_more::load_dialogs(&registry_dir.join("../data"));
    // A `.fworld` blob holds chunks only; entities, world time/weather and difficulty live in a
    // sidecar folder next to it (`world.fworld` -> `world/`), or restarts would lose them.
    let fworld_sidecar = source.as_ref().and_then(|source| source.fworld_sidecar());
    let world_path = source
        .as_ref()
        .and_then(|source| source.path())
        .or(fworld_sidecar.as_deref());
    let entity_world = world_path.map(std::path::Path::to_path_buf);
    let mut runtime_world_catalog = RuntimeWorldCatalog::default();
    let disabled_packs = world_path.map(functions::read_disabled).unwrap_or_default();
    let mut initial_state = commands::GameState::new(settings.gamemode, 0, settings.max_players);
    initial_state.entities = command_entities.clone();
    if let Some(clock) = world_path.and_then(anvil::read_clock) {
        initial_state.restore_world_clock(&clock);
    }
    if let Some(level) = world_path.and_then(anvil::read_difficulty) {
        initial_state.difficulty = level;
    }
    if let Some(world) = world_path {
        command_save::load(world, &mut initial_state);
    }
    if let Some(spawn) = initial_state.more.moved_spawn {
        dimensions.set_spawn(Dimension::Overworld, spawn);
    }
    initial_state.functions = Arc::new(functions::FunctionStore::load_with_disabled(
        world_path,
        &disabled_packs,
    ));
    // `/forceload`ed chunks come back with the world: each dimension keeps its own tickets.
    for dimension in Dimension::ALL {
        for (key, x, z) in dimensions.source(dimension).load_forced_chunks() {
            let _ = signal_tx.send(Signal::Hold {
                world: WorldId::Vanilla(dimension),
                chunk: ChunkPos(x, z),
                add: true,
            });
            initial_state.more.forced.insert((key, x, z));
        }
    }
    initial_state.more.simulation_distance =
        chunk_level::server_simulation(settings.simulation_distance);
    let command_state = Arc::new(Mutex::new(initial_state));
    // Runtime worlds read the live command tree through the shared handle, so commands
    // registered after a world was created still reach its command blocks.
    let make_runtime_ctx =
        |descriptor: &RuntimeWorldDescriptor, tree: &Arc<region::SharedCommandTree>| TickContext {
            signals: signal_tx.clone(),
            tracking: tracking.clone(),
            positions: positions.clone(),
            source: Some(Arc::clone(&descriptor.source)),
            dimension: descriptor.dimension,
            world_id: WorldId::Runtime(descriptor.id),
            spawn: [
                descriptor.spawn[0] as f64 + 0.5,
                descriptor.spawn[1] as f64,
                descriptor.spawn[2] as f64 + 0.5,
            ],
            raining: false,
            rules: Arc::clone(&game_rules),
            command_entities: Arc::clone(&command_entities),
            state: Arc::clone(&command_state),
            trader_spawner: Default::default(),
            patrol_spawner: Default::default(),
            profiler: Some(Arc::clone(&profiler)),
            tree: Some(Arc::clone(tree)),
            hooks: Some(Arc::clone(&shared_hooks)),
        };
    let command_speed = Arc::clone(&random_tick_speed);
    let tick_control = command_state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .more
        .tick
        .clone();
    let scheduler_factory: Arc<
        dyn Fn(TickContext, bool) -> Scheduler<Region, GlobalRegion> + Send + Sync,
    > = {
        let profiler = Arc::clone(&profiler);
        let speed = Arc::clone(&random_tick_speed);
        let samples = Arc::clone(&tick_samples);
        let threads = settings.threads;
        let shared_compression = settings.shared_compression;
        Arc::new(move |ctx, owns_global_region| {
            create_world_scheduler(
                ctx,
                Arc::clone(&profiler),
                Arc::clone(&speed),
                Arc::clone(&samples),
                Arc::clone(&tick_control),
                owns_global_region,
                threads,
                shared_compression,
            )
        })
    };
    let lighting_pool_enabled = settings.lighting_pool;
    let lighting_workers = settings
        .threads
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get()))
        .max(1);
    let mut schedulers = HashMap::new();
    for dimension in Dimension::ALL {
        dimensions
            .source(dimension)
            .enable_lighting_pool(lighting_pool_enabled);
        if let Some((threshold, level, skip_incompressible)) = settings.shared_compression {
            dimensions.source(dimension).set_shared_compression(
                threshold,
                level,
                skip_incompressible,
            );
        }
        let dimension_spawn = dimensions.spawn(dimension);
        let ctx = TickContext {
            signals: signal_tx.clone(),
            tracking: tracking.clone(),
            positions: positions.clone(),
            source: Some(dimensions.source(dimension).clone()),
            rules: Arc::clone(&game_rules),
            spawn: [
                dimension_spawn[0] as f64 + 0.5,
                dimension_spawn[1] as f64,
                dimension_spawn[2] as f64 + 0.5,
            ],
            dimension,
            world_id: WorldId::Vanilla(dimension),
            raining: settings.raining && dimension == Dimension::Overworld,
            command_entities: command_entities.clone(),
            state: command_state.clone(),
            trader_spawner: Default::default(),
            patrol_spawner: Default::default(),
            profiler: Some(profiler.clone()),
            tree: Some(Arc::clone(&shared_tree)),
            hooks: Some(Arc::clone(&shared_hooks)),
        };
        let scheduler = (scheduler_factory)(ctx, dimension == Dimension::Overworld);
        schedulers.insert(WorldId::Vanilla(dimension), scheduler);
    }
    let mut worlds = Worlds {
        schedulers,
        scheduler_factory,
        transient_entities: Some(Arc::default()),
        persistent_entities: entity_world.is_some(),
        tracking: tracking.clone(),
    };
    // Raids are per-village state, so they are loaded into the region that owns the village
    // chunk before any player can join. Unloaded villages keep their raid on disk until a
    // region holds them again.
    for dimension in Dimension::ALL {
        let Some(root) = dimensions
            .source(dimension)
            .path()
            .map(|path| dimension.storage_root(path))
        else {
            continue;
        };
        for raid in raid::load_raids(&root) {
            if raid.dimension != dimension {
                continue;
            }
            let chunk = ChunkPos(raid.center[0].div_euclid(16), raid.center[2].div_euclid(16));
            worlds.schedule_at_world_chunk(WorldId::Vanilla(dimension), chunk, move |region| {
                region.raids.add(raid);
            });
        }
        for spawner in trial_spawner::load_spawners(&root) {
            let pos = spawner.pos();
            let chunk = ChunkPos(pos[0].div_euclid(16), pos[2].div_euclid(16));
            worlds.schedule_at_world_chunk(WorldId::Vanilla(dimension), chunk, move |region| {
                region.trial_spawners.add(spawner);
            });
        }
    }
    let mut mailboxes: fx::FxMap<Uuid, (u64, Mailbox, OutboundSender)> = fx::FxMap::default();
    let mut pending: fx::FxMap<Uuid, GameMessage> = fx::FxMap::default();
    type PreloadedJoinData = (
        Option<playerdata::Saved>,
        Option<(
            std::collections::BTreeSet<String>,
            [u8; 8],
            std::collections::BTreeSet<String>,
        )>,
    );
    let (preload_tx, mut preload_rx) =
        mpsc::unbounded_channel::<(Uuid, u64, GameMessage, PreloadedJoinData)>();
    let mut preloaded_joins: fx::FxMap<(Uuid, u64), PreloadedJoinData> = fx::FxMap::default();
    let mut in_flight_preloads: fx::FxSet<(Uuid, u64)> = fx::FxSet::default();
    let mut aborted_preloads: fx::FxSet<(Uuid, u64)> = fx::FxSet::default();
    let mut plugin_payload_scratch: Vec<u8> = Vec::new();
    let mut permissions: HashMap<Uuid, u8> = HashMap::new();
    let mut names: fx::FxMap<Uuid, String> = fx::FxMap::default();
    let mut active_players: fx::FxSet<Uuid> = fx::FxSet::default();
    let mut server_view_distances: fx::FxMap<Uuid, u8> = fx::FxMap::default();
    let mut plugin_commands = settings.plugin_commands.take();
    let mut online: HashMap<Uuid, commands::OnlinePlayer> = HashMap::new();
    let mut online_spatial_rev: u64 = 1;
    let mut online_membership_rev: u64 = 1;
    let mut last_locator_state: Option<(u64, u64, std::collections::BTreeSet<Uuid>, bool, bool)> =
        None;
    // The locator bar is an O(players²) offload. Between 256 and 512 players it is sampled at
    // 10 Hz to keep CPU flat; outside that band it stays at 20 Hz (see waypoints::update_interval).
    let mut locator_ticks: u64 = 0;
    let mut last_adv_state: Option<(u64, u64)> = None;
    let mut last_rec_state: Option<(u64, u64)> = None;
    let mut player_worlds: HashMap<Uuid, WorldId> = HashMap::new();
    let (inv_sync_tx, mut inv_sync_rx) =
        mpsc::unbounded_channel::<(Uuid, ferrite_inventory::PlayerInventory)>();
    let (equip_sync_tx, mut equip_sync_rx) = mpsc::unbounded_channel::<(
        Uuid,
        ferrite_entity::EquipmentSlot,
        Option<ferrite_item::ItemStack>,
    )>();
    let (drop_chance_sync_tx, mut drop_chance_sync_rx) =
        mpsc::unbounded_channel::<(Uuid, ferrite_entity::EquipmentSlot, f32)>();
    if let Some(provider) = settings.state_provider.as_ref() {
        let tx = inv_sync_tx.clone();
        provider.set_inventory_sync(Arc::new(move |uuid, inv| {
            let _ = tx.send((uuid, inv));
        }));
        let eq_tx = equip_sync_tx.clone();
        provider.set_entity_equipment_sync(Arc::new(move |uuid, slot, item| {
            let _ = eq_tx.send((uuid, slot, item));
        }));
        let dc_tx = drop_chance_sync_tx.clone();
        provider.set_entity_drop_chance_sync(Arc::new(move |uuid, slot, chance| {
            let _ = dc_tx.send((uuid, slot, chance));
        }));
        provider.set_entity_index(Arc::clone(&command_entities));
    }
    // The locator bar is O(players²); it runs on its own thread from a snapshot each tick.
    let locator = {
        let mut locator = waypoints::Locator::default();
        offload::Latest::spawn(
            "ferrite-locator",
            move |(online, styles, spectators, ranges, extra, disabled): (
                HashMap<Uuid, commands::OnlinePlayer>,
                _,
                _,
                _,
                Vec<waypoints::Extra>,
                bool,
            )| {
                locator.ranges = ranges;
                locator.disabled = disabled;
                let packets = locator.sync(&online, &styles, &spectators, &extra);
                if online.len() >= 512 {
                    // At this size the per-viewer batches are large enough that writers fall
                    // behind and the 16 MiB outbound queues fill; keep individual sends so the
                    // writer drains continuously instead of in 100k-packet bursts.
                    for (receiver, bytes) in packets {
                        if let Some(player) = online.get(&receiver) {
                            let _ = player.outbound.send(Outbound::Packet(bytes));
                        }
                    }
                } else {
                    // The locator emits packets in sender order; collect them per receiver so a
                    // crowded sync sends one channel message per viewer instead of ~85.
                    for (receiver, batch) in waypoints::group_by_receiver(packets) {
                        if let Some(player) = online.get(&receiver) {
                            let _ = player.outbound.send(Outbound::Batch(batch));
                        }
                    }
                }
            },
        )
    };
    // Advancement and recipe book sync (packet building and the progress files) run on their own
    // threads; completions come back through `completed_rx` for the coordinator to reward.
    let (completed_tx, completed_rx) = std::sync::mpsc::channel::<(Uuid, String)>();
    let advancement_worker = {
        let dir = settings.playerdata.clone();
        let mut sync = advancement_packets::AdvancementSync::default();
        offload::Latest::spawn(
            "ferrite-advancements",
            move |(online, owned): (
                HashMap<Uuid, commands::OnlinePlayer>,
                std::collections::BTreeMap<Uuid, std::collections::BTreeSet<String>>,
            )| {
                for (target, bytes) in sync.sync(&online, &owned, dir.as_deref()) {
                    if let Some(player) = online.get(&target) {
                        let _ = player.outbound.send(Outbound::Packet(bytes.into()));
                    }
                }
                for done in std::mem::take(&mut sync.completed) {
                    let _ = completed_tx.send(done);
                }
            },
        )
    };
    let recipe_worker = {
        let dir = settings.playerdata.clone();
        let mut sync = recipe_packets::RecipeSync::default();
        offload::Latest::spawn(
            "ferrite-recipes",
            move |(online, owned, flags): RecipeSnapshot| {
                for (target, bytes) in sync.sync(&online, &owned, &flags, dir.as_deref()) {
                    if let Some(player) = online.get(&target) {
                        let _ = player.outbound.send(Outbound::Packet(bytes.into()));
                    }
                }
            },
        )
    };
    let mut scan_tick: u32 = 0;
    let mut last_held: fx::FxMap<Uuid, std::collections::BTreeSet<String>> = fx::FxMap::default();
    // Where each player stood in the overworld when they entered the Nether (`nether_travel`).
    let mut entered_nether: fx::FxMap<Uuid, [f64; 3]> = fx::FxMap::default();
    let mut admin = settings.admin.clone();
    let mut whitelist_enabled = settings.whitelist;
    let mut saving_enabled = true;
    // Keep the live world in memory, but persist the cached Anvil columns often enough that a
    // process crash does not discard several minutes of block changes.
    let autosave_period = std::time::Duration::from_secs(60);
    let mut autosave = tokio::time::interval_at(
        tokio::time::Instant::now() + autosave_period,
        autosave_period,
    );
    autosave.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut holds: HashMap<(WorldId, ChunkPos), usize> = HashMap::new();
    let mut clock = tokio::time::interval(std::time::Duration::from_millis(50));
    let mut applied_rate = 20.0_f32;
    clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut load_ran = false;
    let join_shared_encoder =
        settings
            .shared_compression
            .map(|(threshold, level, skip_incompressible)| {
                Arc::new(ferrite_protocol::FrameEncoder::new_compressed(
                    threshold,
                    level,
                    skip_incompressible,
                ))
            });
    let mut cached_commands: fx::FxMap<u8, Outbound> = fx::FxMap::default();
    loop {
        tokio::select! {
                 biased;
                 // Biased: a signal the regions already queued (a player's `ChangeDimension`, a
                 // `Leave`) is applied before any command or queued signal that was handled
                 // after it. With the default random choice a console `tp` or `unloadWorld` that
                 // arrived right after the client saw `Respawn` could run against the old world
                 // bookkeeping. Events come second so console commands and shutdown are never
                 // starved behind `clock.tick()` at high `/tick rate` (e.g. 10000).
                 signal=signals.recv()=>{let Some(signal)=signal else {break};let _timer=CoordinatorTimer::new(1); match signal {
                  Signal::Hold{world,chunk,add}=>if add{add_holds(&worlds,&mut holds,world_storage_root(entity_world.as_deref(),world,&runtime_world_catalog),world,[chunk]);}else{release_hold(&worlds,&mut holds,&signal_tx,world,chunk);},
                  Signal::HoldBatch{world,chunks,add}=>if add{add_holds(&worlds,&mut holds,world_storage_root(entity_world.as_deref(),world,&runtime_world_catalog),world,chunks);}else{release_holds(&worlds,&mut holds,&signal_tx,world,chunks);},
                  Signal::CrossClone(clone) => {
                      let tell = |reply: &Option<OutboundSender>, text: &str| match reply {
                          Some(tx) => chat(tx, text),
                          None => tracing::info!("{text}"),
                      };
                      let clone = *clone;
                      match &clone.read {
                          Err(error) => tell(&clone.reply, error),
                          Ok(_) => {
                              let Some(target) = world_source(&dimensions, &runtime_world_catalog, clone.target_world) else {
                                  tell(&clone.reply, "Chunk not loaded");
                                  continue;
                              };
                              let tracking = tracking.clone();
                              let signals = signal_tx.clone();
                              let chunk = ChunkPos(
                                  clone.destination[0].div_euclid(16),
                                  clone.destination[2].div_euclid(16),
                              );
                              worlds.schedule_at_world_chunk(clone.target_world, chunk, move |_region| {
                                  let Ok(read) = &clone.read else { return };
                                  match commands_world::apply_clone_write(
                                      read,
                                      clone.destination,
                                      &*target,
                                      &tracking,
                                  ) {
                                      Ok(outcome) => {
                                          if let Some(tx) = &clone.reply {
                                              chat(tx, &outcome.message);
                                          } else {
                                              tracing::info!("{}", outcome.message);
                                          }
                                          if clone.mover == commands_world::CloneMove::Move {
                                              let _ = signals
                                                  .send(Signal::CrossCloneClear(Box::new(clone.clone())));
                                          }
                                      }
                                      Err(error) => tell(&clone.reply, &error),
                                  }
                              });
                          }
                      }
                  },
                  Signal::CrossCloneClear(clone) => {
                      let clone = *clone;
                      if let Ok(read) = &clone.read {
                          let Some(origin) = world_source(&dimensions, &runtime_world_catalog, clone.source_world) else { continue };
                          let tracking = tracking.clone();
                          let chunk = ChunkPos(
                              read.min[0].div_euclid(16),
                              read.min[2].div_euclid(16),
                          );
                          let read = read.clone();
                          worlds.schedule_at_world_chunk(clone.source_world, chunk, move |_region| {
                              let _ = commands_world::apply_clone_clear(&read, &*origin, &tracking);
                          });
                      }
                  },
                  Signal::LevelEvent{dimension,event,at,data,global}=>{worlds.schedule_global(move |g| g.level_event(dimension,event,at,data,global));},
                  Signal::EnderPearlTeleport{dimension,player,pos}=>{if let Some((_,mailbox,_))=mailboxes.get(&player){mailbox.lock().unwrap_or_else(|e| e.into_inner()).push_back(Command::EnderPearlTeleport{dimension,pos});}},
                  Signal::MobMelee{dimension,player,damage,from,attacker,knockback_xz,launch_y,poison_ticks}=>{if let Some((_,mailbox,_))=mailboxes.get(&player){mailbox.lock().unwrap_or_else(|e| e.into_inner()).push_back(Command::MobMelee{dimension,damage,from,attacker,knockback_xz,launch_y,poison_ticks});}},
                  Signal::MobKnockback{world_id,attacker,at,source}=>route_mob_knockback(&worlds,world_id,attacker,at,source),
                  Signal::PiglinGuardAlert{world_id,player,pos,require_los,chunks}=>route_piglin_guard_alert(&worlds,&dimensions,&runtime_world_catalog,world_id,player,pos,require_los,chunks),
                  Signal::SaveEntities{world,chunk,entities}=>{if let Some(dir)=world_storage_root(entity_world.as_deref(),world,&runtime_world_catalog) && let Err(error)=entity_save::save(&dir, (chunk.0, chunk.1), &entities){tracing::error!(%error, chunk=?chunk, "failed to save chunk entities");}},
                  Signal::SaveCachedEntities{world,chunk,entities}=>{if let Some(dir)=world_storage_root(entity_world.as_deref(),world,&runtime_world_catalog) {match entity_save::save(&dir,(chunk.0,chunk.1),&entities){Ok(())=>if let Some(cache)=&worlds.transient_entities{let mut cache=cache.lock().unwrap_or_else(|e| e.into_inner());if cache.get(&(world,chunk)).is_some_and(|cached| Arc::ptr_eq(cached,&entities)){cache.remove(&(world,chunk));}},Err(error)=>tracing::error!(%error,chunk=?chunk,"failed to save chunk entities")}}},
                  Signal::FinishRelease{world,chunk,flush}=>{worlds.remove_chunk(world,chunk);if flush&&let Some(source)=world_source(&dimensions,&runtime_world_catalog,world){tokio::spawn(async move {if let Err(error)=source.flush_chunk(chunk.0,chunk.1).await{tracing::error!(%error,"failed to save unloaded chunk");}});}},
                  Signal::FinishReleaseBatch{world,chunks,flush}=>{worlds.remove_chunks(world,chunks.iter().copied());if flush&&let Some(source)=world_source(&dimensions,&runtime_world_catalog,world){for chunk in chunks{let source=source.clone();tokio::spawn(async move {if let Err(error)=source.flush_chunk(chunk.0,chunk.1).await{tracing::error!(%error,"failed to save unloaded chunk");}});}}},
                  Signal::SyncHolds{world,chunks,expect_held,complete}=>sync_holds_with_regions(&worlds,&signal_tx,world,chunks,expect_held,complete),
                  Signal::FluidChange{dimension,x,y,z}=>{
                    for (dx,dy,dz) in [(0,0,0),(1,0,0),(-1,0,0),(0,1,0),(0,-1,0),(0,0,1),(0,0,-1)] {
                      let (Some(x),Some(y),Some(z))=(x.checked_add(dx),y.checked_add(dy),z.checked_add(dz)) else {continue;};
                      let chunk=ChunkPos(x.div_euclid(16),z.div_euclid(16));
                      if worlds.owner(dimension,chunk).is_some(){worlds.schedule_at_chunk(dimension,chunk,move |r|r.schedule_fluid((x,y,z)));}
                    }
                  },
                  Signal::NeighborUpdate{dimension,origin,target}=>{
                    let chunk=ChunkPos(target[0].div_euclid(16),target[2].div_euclid(16));
                    if worlds.owner(dimension,chunk).is_some(){worlds.schedule_at_chunk(dimension,chunk,move |r|r.remote_block_changed(origin));}
                  },
                  Signal::FluidPlace{dimension,x,y,z,expected,state}=>{
                    let chunk=ChunkPos(x.div_euclid(16),z.div_euclid(16));
                    if worlds.owner(dimension,chunk).is_some(){
                      let source=dimensions.source(dimension).clone();
                      let tracking=tracking.clone();
                      let signals=signal_tx.clone();
                      worlds.schedule_at_chunk(dimension,chunk,move |r|r.apply_fluid_place(&source,&tracking,&signals,(x,y,z),expected,state));
                    }
                  },
                  Signal::RedstoneChange{dimension,positions}=>{
                    for (pos,origin) in positions {
                      let chunk=ChunkPos(pos[0].div_euclid(16),pos[2].div_euclid(16));
                      if worlds.owner(dimension,chunk).is_some(){
                        let source=dimensions.source(dimension).clone();
                        let tracking=tracking.clone();
                        worlds.schedule_at_chunk(dimension,chunk,move |r|r.wake_redstone(&source,&tracking,pos,origin));
                      }
                    }
                  },
                  Signal::Update{uuid,pos,yaw,pitch,ground}=>{
                    if let Some(player)=online.get_mut(&uuid){
                      if player.pos != pos || player.yaw != yaw || player.pitch != pitch {
                        online_spatial_rev = online_spatial_rev.wrapping_add(1);
                      }
                      player.pos=pos;player.yaw=yaw;player.pitch=pitch;
                    }
                    command_state.lock().unwrap_or_else(|e| e.into_inner()).set_position(uuid,pos,yaw,pitch);
                    if let Some(provider) = &settings.state_provider {
                        provider.update_player_location(uuid, None, pos, yaw, pitch);
                    }
                    if let Some(plugins) = &settings.plugins {
                        let location = plugin_location(&player_worlds, uuid, Dimension::Overworld, pos, yaw, pitch);
                        if let Err(error) = plugins.update_player_location(uuid, &location) {
                            tracing::warn!(%error, "updating the plugin player snapshot failed");
                        }
                    }

                    worlds.schedule_global(move |g|g.update(uuid,pos,yaw,pitch,ground));
                  },
                  Signal::Transfer{to,player}=>{let world=player.world_id;worlds.add_chunk_world(world,to);let id=player.uuid;worlds.schedule_at_world_chunk(world,to,move |r|{r.players.insert(id,*player);});},
                  Signal::EntityTransfer{world_id,to,entity}=>hand_off(worlds.scheduler_world(world_id), to, entity),
                  Signal::Summon{world_id,chunk,kind,pos}=>{
                    if worlds.scheduler_world(world_id).owner(chunk).is_some(){
                      let hard = command_state.lock().unwrap_or_else(|e| e.into_inner()).difficulty == 3;
                      worlds.schedule_at_world_chunk(world_id,chunk,move |region|{region.summon_with_difficulty(kind,pos,false,hard);});
                    }
                  },
                  Signal::GrowSapling{world,dimension,origin,saplings,feature,context}=>{
                    if let Some(source)=world_source(&dimensions,&runtime_world_catalog,world) && let Some(terrain)=source.terrain() {
                      let signals=signal_tx.clone();
                      tokio::task::spawn_blocking(move || {
                        let placed = terrain.place_tree(dimension, feature, origin, Some(&context));
                        let _ = signals.send(Signal::ApplyTree {
                          world,
                          origin,
                          saplings,
                          placed: placed.map_err(|error| error.to_string()),
                        });
                      });
                    } else {
                      let placed = fallback_place_tree(feature, origin, saplings.len() == 4, &context);
                      let _ = signal_tx.send(Signal::ApplyTree {
                        world,
                        origin,
                        saplings,
                        placed: Ok(placed),
                      });
                    }
                  },
                  Signal::ApplyTree{world,origin,saplings,placed}=>{
                    let chunk = ChunkPos(origin[0].div_euclid(16), origin[2].div_euclid(16));
                    if worlds.owner_world(world, chunk).is_some()
                      && let Some(source) = world_source(&dimensions, &runtime_world_catalog, world)
                    {
                      let tracking = tracking.clone();
                      let signals = signal_tx.clone();
                      worlds.schedule_at_world_chunk(world, chunk, move |region| {
                        region.apply_tree(&source, &tracking, &signals, origin, &saplings, placed);
                      });
                    }
                  },
                  Signal::TreePlaceChunk{world,chunk,blocks,entities}=>{
                    if worlds.owner_world(world, chunk).is_some()
                      && let Some(source) = world_source(&dimensions, &runtime_world_catalog, world)
                    {
                      let tracking = tracking.clone();
                      let signals = signal_tx.clone();
                      worlds.schedule_at_world_chunk(world, chunk, move |region| {
                        region.apply_tree_chunk(&source, &tracking, &signals, chunk, &blocks, &entities);
                      });
                    }
                  },
                  Signal::ChangeDimension{player}=>{
                    let dimension=player.dimension;let world=player.world_id;let chunk=player.chunk;let id=player.uuid;
                    let (arrived_pos, arrived_yaw, arrived_pitch) = (player.pos, player.yaw, player.pitch);
                    let online_before = online.get(&id).map(|p| (p.dimension, p.pos));
                    worlds.add_chunk_world(world,chunk);worlds.schedule_at_world_chunk(world,chunk,move |r|{r.players.insert(id,*player);});
                    tracking.lock().unwrap_or_else(|e| e.into_inner()).set_world(id, world);
                    if let Some(online)=online.get_mut(&id){
                        online.dimension=dimension;
                        online_spatial_rev = online_spatial_rev.wrapping_add(1);
                    }
                    player_worlds.insert(id, world);
                    if let Some(provider) = &settings.state_provider {
                        provider.update_player_location(id, Some(dimension.key()), arrived_pos, arrived_yaw, arrived_pitch);
                    }
                    if let Some(plugins) = &settings.plugins {
                        let location = plugin_location(&player_worlds, id, dimension, arrived_pos, arrived_yaw, arrived_pitch);
                        if let Err(error) = plugins.update_player_location(id, &location) {
                            tracing::warn!(%error, "updating the plugin player snapshot failed");
                        }
                    }

                    {
                        let mut game = command_state.lock().unwrap_or_else(|e| e.into_inner());
                        let entry = game.more.advancements.entry(id).or_default();
                        let before = entry.len();
                        entry.extend(recipe_unlock::criteria_for_dimension(dimension.key()));
                        if entry.len() != before {
                            game.more.advancements_rev = game.more.advancements_rev.wrapping_add(1);
                        }
                    }
                    // `ServerPlayer.triggerDimensionChangeTriggers`: the overworld position where a
                    // player went into the Nether is kept; coming back out measures the distance.
                    if let Some(before) = online_before {
                        if dimension == Dimension::Nether && before.0 != Dimension::Nether { entered_nether.insert(id, before.1); }
                        else if dimension == Dimension::Overworld && before.0 == Dimension::Nether && let Some(entered) = entered_nether.get(&id) {
                            recipe_unlock::push_event(id, recipe_unlock::Event::NetherTravel { delta: [arrived_pos[0] - entered[0], arrived_pos[1] - entered[1], arrived_pos[2] - entered[2]] });
                        }
                        if dimension != Dimension::Nether { entered_nether.remove(&id); }
                    }
                    command_state.lock().unwrap_or_else(|e| e.into_inner()).set_dimension(id,dimension);
                    worlds.schedule_global(move |g| g.set_world(id, dimension, world));
                  },
                  Signal::Leave{world,uuid,chunk,held}=>{
                    tracking.lock().unwrap_or_else(|e| e.into_inner()).remove(uuid);
                    positions.lock().unwrap_or_else(|e| e.into_inner()).remove(&uuid);
                    {
                        let mut game = command_state.lock().unwrap_or_else(|e| e.into_inner());
                        game.leave(uuid);
                        if game.more.spectators.remove(&uuid) {
                            game.more.waypoints_rev = game.more.waypoints_rev.wrapping_add(1);
                        }
                    }
                    permissions.remove(&uuid);
                    if online.remove(&uuid).is_some() {
                        online_spatial_rev = online_spatial_rev.wrapping_add(1);
                        online_membership_rev = online_membership_rev.wrapping_add(1);
                        if saving_enabled && online.is_empty() {
                            let mut flushed = std::collections::BTreeSet::new();
                            for dim in Dimension::ALL {
                                let dim_source = dimensions.source(dim);
                                if flushed.insert(Arc::as_ptr(dim_source) as usize) {
                                    drop(dim_source.spawn_background_flush());
                                }
                            }
                        }
                    }
                    player_worlds.remove(&uuid);
                    mailboxes.remove(&uuid);
                    active_players.remove(&uuid);
                    let preheld=!held.contains(&chunk)&&!holds.contains_key(&(world,chunk));
                    if batch_chunk_holders.load(Ordering::Relaxed){release_holds(&worlds,&mut holds,&signal_tx,world,held);}else{for pos in held{release_hold(&worlds,&mut holds,&signal_tx,world,pos);}}
                   if preheld {defer_release(&worlds,&signal_tx,world,chunk,false);}
                    let name = names.remove(&uuid).unwrap_or_default();
                    if let Some(provider) = &settings.state_provider {
                        provider.remove_player_inventory(uuid);
                        provider.remove_player_state(uuid);
                    }
                    if let Some(plugins) = &settings.plugins
                        && let Err(error) = plugins.player_left(uuid, &name)
                    {
                        tracing::warn!(%error, "player quit event failed");
                    }

                    worlds.schedule_global(move |g|g.leave(uuid));if let Some(join)=pending.remove(&uuid){let _=event_tx.send(join);}}
                 }},
                 Some((uuid, inv)) = inv_sync_rx.recv() => {
                     if let Some(&world) = player_worlds.get(&uuid)
                         && let Some(&pos) = positions.lock().unwrap_or_else(|e| e.into_inner()).get(&uuid)
                     {
                         let chunk = ChunkPos(
                             (pos[0].floor() as i32).div_euclid(16),
                             (pos[2].floor() as i32).div_euclid(16),
                         );
                         worlds.schedule_at_world_chunk(world, chunk, move |region| {
                             if let Some(player) = region.players.get_mut(&uuid) {
                                 player.apply_host_inventory(inv);
                             }
                         });
                     }
                 },
                 Some((uuid, slot, item)) = equip_sync_rx.recv() => {
                     let target = command_entities
                         .lock()
                         .unwrap()
                         .get(uuid)
                         .map(|e| (e.dimension, e.pos));
                     if let Some((dimension, pos)) = target {
                         let chunk = ChunkPos(
                             (pos[0].floor() as i32).div_euclid(16),
                             (pos[2].floor() as i32).div_euclid(16),
                         );
                         worlds.schedule_at_chunk(dimension, chunk, move |region| {
                             if let Some(key) = region.entities.keys().iter().copied().find(|k| {
                                 region.entities.data(*k).is_some_and(|d| d.uuid == uuid)
                             }) && !ferrite_entity::mob::set_equipment_stack(
                                 &mut region.entities,
                                 key,
                                 slot,
                                 item.clone(),
                             ) && let Some(data) = region.entities.data_mut(key)
                             {
                                 data.equipment.set(slot, item);
                             }
                         });
                     }
                 },
                 Some((uuid, slot, chance)) = drop_chance_sync_rx.recv() => {
                     let target = command_entities
                         .lock()
                         .unwrap()
                         .get(uuid)
                         .map(|e| (e.dimension, e.pos));
                     if let Some((dimension, pos)) = target {
                         let chunk = ChunkPos(
                             (pos[0].floor() as i32).div_euclid(16),
                             (pos[2].floor() as i32).div_euclid(16),
                         );
                         worlds.schedule_at_chunk(dimension, chunk, move |region| {
                             if let Some(key) = region.entities.keys().iter().copied().find(|k| {
                                 region.entities.data(*k).is_some_and(|d| d.uuid == uuid)
                             }) && let Some(data) = region.entities.data_mut(key)
                             {
                                 data.equipment.set_drop_chance(slot, chance);
                             }
                         });
                     }
                 },
                 notified_dim = async {
                     tokio::select! {
                         _ = dimensions.source(Dimension::Overworld).pending_done_notify().notified() => Dimension::Overworld,
                         _ = dimensions.source(Dimension::Nether).pending_done_notify().notified() => Dimension::Nether,
                         _ = dimensions.source(Dimension::End).pending_done_notify().notified() => Dimension::End,
                     }
                 } => {
                     let target_world = WorldId::Vanilla(notified_dim);
                     for (&uuid, op) in &online {
                         let world = player_worlds.get(&uuid).copied().unwrap_or(WorldId::Vanilla(Dimension::Overworld));
                         if world != target_world {
                             continue;
                         }
                         let chunk = ferrite_region::ChunkPos((op.pos[0].floor() as i32).div_euclid(16), (op.pos[2].floor() as i32).div_euclid(16));
                         worlds.schedule_immediate_at_world_chunk(world, chunk, move |r| {
                             if let Some(p) = r.players.get_mut(&uuid) && !p.awaiting_batch && !p.queue.is_empty() {
                                 p.chunks_tick(&mut r.generator, r.moving_pistons.active());
                             }
                         });
                     }
                 },
                 Some((pre_uuid, pre_session, pre_event, pre_data)) = preload_rx.recv() => {
                     in_flight_preloads.remove(&(pre_uuid, pre_session));
                     if !aborted_preloads.remove(&(pre_uuid, pre_session)) {
                         preloaded_joins.insert((pre_uuid, pre_session), pre_data);
                         let _ = event_tx.send(pre_event);
                     }
                 },
                 event=events.recv()=>{let Some(event)=event else {break};let _timer=CoordinatorTimer::new(0);
                  if let GameMessage::Input { uuid, packet, .. } = &event {
                      // Movement packets arrive every tick per player: skip the re-encode entirely
                      // when no loaded plugin registered an inbound packet hook.
                      if let Some(plugins) = &settings.plugins
                          && plugins.has_inbound_packet_listeners()
                      {
                          use ferrite_protocol::{Encode as _, Packet as _};
                          let mut payload = std::mem::take(&mut plugin_payload_scratch);
                          payload.clear();
                          let packet_id = match packet {
                              ServerboundPlay::Chat(p) => { p.encode(&mut payload); ferrite_protocol::packets::play::ServerboundChat::ID }
                              ServerboundPlay::ChatCommand(p) => { p.encode(&mut payload); ferrite_protocol::packets::play::ServerboundChatCommand::ID }
                              ServerboundPlay::ChatCommandSigned(p) => { p.encode(&mut payload); ferrite_protocol::packets::play::ServerboundChatCommandSigned::ID }
                              ServerboundPlay::Position(p) => { p.encode(&mut payload); ferrite_protocol::packets::play::MovePosition::ID }
                              ServerboundPlay::PositionRotation(p) => { p.encode(&mut payload); ferrite_protocol::packets::play::MovePositionRotation::ID }
                              ServerboundPlay::Rotation(p) => { p.encode(&mut payload); ferrite_protocol::packets::play::MoveRotation::ID }
                              ServerboundPlay::Flags(p) => { p.encode(&mut payload); ferrite_protocol::packets::play::MoveFlags::ID }
                              ServerboundPlay::PlayerAction(p) => { p.encode(&mut payload); ferrite_protocol::packets::play::PlayerAction::ID }
                              ServerboundPlay::UseItemOn(p) => { p.encode(&mut payload); ferrite_protocol::packets::play::UseItemOn::ID }
                              ServerboundPlay::UseItem(p) => { p.encode(&mut payload); ferrite_protocol::packets::play::ServerboundUseItem::ID }
                              ServerboundPlay::CustomPayload(p) => { p.encode(&mut payload); ferrite_protocol::packets::play::ServerboundCustomPayload::ID }
                              ServerboundPlay::ContainerClick(p) => { p.encode(&mut payload); ferrite_protocol::packets::play::ContainerClick::<ferrite_item::HashedSlot>::ID }
                              ServerboundPlay::SetHeldItem(p) => { p.encode(&mut payload); ferrite_protocol::packets::play::SetHeldItem::ID }
                              ServerboundPlay::Attack(p) => { p.encode(&mut payload); ferrite_protocol::packets::play::ServerboundAttack::ID }
                              _ => -1,
                          };
                          let allowed = plugins.packet_inbound(*uuid, packet_id, &payload);
                          plugin_payload_scratch = payload;
                          if matches!(allowed, Ok(false)) {
                              continue;
                          }
                      }
                      if commands_more::counts_as_activity(packet) { active_players.insert(*uuid); }
                  }
                  match event {
                  GameMessage::Joined{session,uuid,name,properties,address,dimension_type,biome,view_distance,online_mode,secure_chat,chat_type,chat_visibility,max_players,outbound}=>{
                    static GAMEPLAY_PRELOAD: std::sync::Once = std::sync::Once::new();
                    GAMEPLAY_PRELOAD.call_once(|| {
                        drops::preload();
                        crafting::preload();
                        recipe_unlock::preload();
                    });
                    server_view_distances.insert(uuid, view_distance);
                   if let Some((_, mailbox, old)) = mailboxes.get(&uuid) {
                     let _ = old.send(Outbound::Disconnect("You logged in from another location".into()));
                     mailbox.lock().unwrap_or_else(|e| e.into_inner()).push_back(Command::Leave);
                     if let Some(GameMessage::Joined { outbound: displaced, .. }) = pending.insert(uuid, GameMessage::Joined { session, uuid, name, properties, address, dimension_type, biome, view_distance, online_mode, secure_chat, chat_type, chat_visibility, max_players, outbound }) { let _ = displaced.send(Outbound::Disconnect("You logged in from another location".into())); }
                     continue;
                   }
                   // Vanilla checks bans before the whitelist (`PlayerList.canPlayerLogin`).
                   if let Some(ban) = admin.as_ref().and_then(|lists| lists.bans.player_ban(uuid)) {
                     // `multiplayer.disconnect.banned.reason`.
                     let _ = outbound.send(Outbound::Disconnect(format!("You are banned from this server!\nReason: {}", ban.reason)));
                     continue;
                   }
                   if let Some(ip) = address && let Some(ban) = admin.as_ref().and_then(|lists| lists.bans.ip_ban(&ip.to_string())) {
                     // `multiplayer.disconnect.banned_ip.reason`.
                     let _ = outbound.send(Outbound::Disconnect(format!("Your IP address is banned from this server!\nReason: {}", ban.reason)));
                     continue;
                   }
                   if whitelist_enabled && let Some(lists) = &admin && !lists.whitelist.contains(uuid) {
                     let _ = outbound.send(Outbound::Disconnect("You are not white-listed on this server!".into()));
                     continue;
                   }
                   if mailboxes.len() + pending.len() >= usize::try_from(max_players).unwrap_or(0) {
                     let _ = outbound.send(Outbound::Disconnect("The server is full!".into()));
                     continue;
                   }
                   let permission = settings
                     .permission(uuid)
                     .max(admin.as_ref().and_then(|lists| lists.ops.level_of(uuid)).unwrap_or(0));
                   if let Some(lists) = &admin {
                       lists.usercache.cache(&name, uuid);
                   }
                   // Resume where the player left off without blocking the coordinator loop on disk I/O.
                   let (saved, loaded_adv_rec) = if let Some(dir) = settings.playerdata.as_ref() {
                       if let Some(data) = preloaded_joins.remove(&(uuid, session)) {
                           data
                       } else {
                           let dir = dir.clone();
                           let tx = preload_tx.clone();
                           in_flight_preloads.insert((uuid, session));
                           let deferred = GameMessage::Joined {
                               session,
                               uuid,
                               name,
                               properties,
                               address,
                               dimension_type,
                               biome,
                               view_distance,
                               online_mode,
                               secure_chat,
                               chat_type,
                               chat_visibility,
                               max_players,
                               outbound,
                           };
                           tokio::task::spawn_blocking(move || {
                               let saved = playerdata::load_from(&dir, &uuid);
                               let adv_rec = Some((
                                   advancement_packets::load(&dir, &uuid),
                                   recipe_packets::load_settings(&dir, &uuid),
                                   recipe_packets::load(&dir, &uuid),
                               ));
                               let _ = tx.send((uuid, session, deferred, (saved, adv_rec)));
                           });
                           continue;
                       }
                   } else {
                       (None, None)
                   };
                   // A player who logged out inside a runtime world rejoins there while that world is
                   // loaded; otherwise they fall back to the dimension they were saved in.
                   let saved_runtime = saved.as_ref().and_then(|s| s.world).and_then(|id| runtime_world_catalog.get(id));
                   let start_dimension = saved_runtime.map_or_else(|| saved.as_ref().map_or(settings.dimension, |s| s.dimension()), |d| d.dimension);
                   let start_world = saved_runtime.map_or(WorldId::Vanilla(start_dimension), |d| WorldId::Runtime(d.id));
                   let dimension_spawn = saved_runtime.map_or_else(|| dimensions.spawn(start_dimension), |d| d.spawn);
                   let default_pos = [dimension_spawn[0] as f64 + 0.5, dimension_spawn[1] as f64, dimension_spawn[2] as f64 + 0.5];
                   let start_pos = saved.as_ref().map_or(default_pos, |s| s.pos);
                   let (start_yaw, start_pitch) = saved.as_ref().map_or((0.0, 0.0), |s| (s.yaw, s.pitch));
                   let (reduced_debug, limited_crafting) = game_rules
                       .lock()
                       .map(|rules| {
                           (
                               rules.get_bool("reduced_debug_info").unwrap_or(false),
                               rules.get_bool("limited_crafting").unwrap_or(false),
                           )
                       })
                       .unwrap_or((false, false));
                   let (start_mode, seed, difficulty, join_time_pkt) = {
                       let mut game = command_state.lock().unwrap_or_else(|e| e.into_inner());
                       if let Some((owned, flags, recipes)) = loaded_adv_rec {
                           if !owned.is_empty() {
                               game.more.advancements.insert(uuid, owned);
                               game.more.advancements_rev = game.more.advancements_rev.wrapping_add(1);
                           }
                           game.more.recipe_settings.insert(uuid, flags);
                           if !recipes.is_empty() {
                               game.more.recipes.insert(uuid, recipes);
                           }
                           game.more.recipes_rev = game.more.recipes_rev.wrapping_add(1);
                       }
                       let mode = saved.as_ref().map_or(game.default_gamemode, |s| s.gamemode);
                       game.join_session(uuid, session, name.clone(), mode, max_players as i32);
                       if mode == 3 && game.more.spectators.insert(uuid) {
                           game.more.waypoints_rev = game.more.waypoints_rev.wrapping_add(1);
                       }
                       game.set_position(uuid, start_pos, start_yaw, start_pitch);
                       game.set_dimension(uuid, start_dimension);
                       (mode, game.seed, game.difficulty, set_time_packet(&game))
                   };
                   if let Some(vehicle) = saved.as_ref().and_then(|s| s.vehicle) { ride::restore(uuid, vehicle); }
                   let start_chunk = ChunkPos((start_pos[0].floor() as i32).div_euclid(16), (start_pos[2].floor() as i32).div_euclid(16));
                   let start_inventory = container::restore(saved.as_ref());
                   if let Some(provider) = &settings.state_provider {
                       provider.register_player_inventory(uuid, start_inventory.clone());
                   }
                   let (plugin_inventory, plugin_inventory_data) = plugin_inventory_snapshot(&start_inventory);
                   let start_source = saved_runtime.map_or_else(|| dimensions.source(start_dimension).clone(), |d| Arc::clone(&d.source));
                   permissions.insert(uuid, permission);
                   let entity=ferrite_entity::allocate_id();
                   if let Some(provider) = &settings.state_provider {
                       let (health, food_level) = saved
                           .as_ref()
                           .and_then(|s| s.vitals.as_ref())
                           .map_or((20.0, 20), |v| (v.health, v.food));
                       let game_mode = match start_mode {
                           1 => "CREATIVE",
                           2 => "ADVENTURE",
                           3 => "SPECTATOR",
                           _ => "SURVIVAL",
                       };
                       provider.register_player_snapshot(
                           uuid,
                           name.clone(),
                           start_dimension.key().to_owned(),
                           start_pos,
                           start_yaw,
                           start_pitch,
                           game_mode,
                           health,
                           food_level,
                           entity,
                       );
                   }
                   let mut join_batch_pre: Vec<Arc<[u8]>> = Vec::with_capacity(4);
                   let push_pkt = |batch: &mut Vec<Arc<[u8]>>, msg: Outbound| {
                       if let Outbound::Packet(raw) = msg {
                           batch.push(raw);
                       }
                   };
                   push_pkt(&mut join_batch_pre, game::packet(&PlayLogin{entity_id:entity,hardcore:false,dimensions:Dimension::ALL.iter().map(|d| d.key().to_owned()).collect(),max_players:VarInt(max_players as i32),view_distance:VarInt(view_distance as i32),simulation_distance:VarInt(settings.simulation_distance),reduced_debug,respawn_screen:true,limited_crafting,dimension_type:VarInt(start_dimension.dimension_type_id()),dimension:start_dimension.key().into(),seed,game_mode:VarInt(start_mode),previous_game_mode:VarInt(0),debug:false,flat,death_location:region::death_location(&saved.as_ref().and_then(|s|s.last_death.clone())),portal_cooldown:VarInt(0),sea_level:VarInt(start_dimension.sea_level()),online_mode,secure_chat}));
                   push_pkt(&mut join_batch_pre, game::packet(&ChangeDifficulty { difficulty: VarInt(difficulty), locked: false }));
                   if let Some(pkt) = game_rule_values_packet(&game_rules) {
                       push_pkt(&mut join_batch_pre, game::packet(&pkt));
                   }
                   push_pkt(&mut join_batch_pre, game::packet(&region::abilities_for_mode(start_mode)));
                   let _ = outbound.send(Outbound::Batch(join_batch_pre));
                   if let Some(cmd_packet) = cached_commands.get(&permission) {
                       let _ = outbound.send(cmd_packet.clone());
                   } else if let Some(registry) = &parser_registry {
                       let (actions, _) = mpsc::unbounded_channel();
                       if let Ok(tree) = command_tree.serialize_commands(&commands::Source { permission, origin: start_pos, yaw: start_yaw, pitch: start_pitch, uuid: Some(uuid), name: Some(name.clone()), anchor: ferrite_command::EntityAnchor::Feet, dimension: start_dimension, world: source.clone(), admin: admin.clone(), state: command_state.clone(), actions, tree: Some(Arc::clone(&command_tree)), function_depth: 0 }, registry) {
                           let mut packet = Vec::with_capacity(tree.body.len() + 2); VarInt(16).encode(&mut packet); packet.extend(tree.body);
                           let raw: Arc<[u8]> = packet.into();
                           let msg = match &join_shared_encoder {
                               Some(enc) => game::shared_frame(enc, raw),
                               None => Outbound::Packet(raw),
                           };
                           cached_commands.insert(permission, msg.clone());
                           let _ = outbound.send(msg);
                       }
                   }
                   let join_max_health = command_state.lock().unwrap_or_else(|e| e.into_inner()).more.attributes.get(&(uuid, "max_health".to_owned())).zip(attributes::range_of("max_health")).map(|(stored, limits)| stored.value(limits, limits.default) as f32);
                   // Vanilla sends the saved health bar and experience right after the join position;
                   // hard-coding 20/0 made a GUI or command heal revert on the next relog.
                   let join_vitals = saved
                       .as_ref()
                       .and_then(|s| s.vitals.clone())
                       .and_then(|v| v.sanitized(join_max_health.unwrap_or(20.0)));
                   let join_vitals = join_vitals.unwrap_or(crate::game::playerdata::Vitals {
                       health: 20.0,
                       absorption: 0.0,
                       food: 20,
                       saturation: 5.0,
                       exhaustion: 0.0,
                       xp_level: 0,
                       xp_progress: 0.0,
                       xp_total: 0,
                       air: 300,
                       fire: 0,
                   });
                   let mut join_batch_post: Vec<Arc<[u8]>> = Vec::with_capacity(9);
                   push_pkt(&mut join_batch_post, game::packet(&SetHeldSlot { slot: VarInt(start_inventory.selected_slot() as i32) }));
                   push_pkt(&mut join_batch_post, game::packet(&SetHealth {
                       health: join_vitals.health,
                       food: VarInt(join_vitals.food),
                       saturation: join_vitals.saturation,
                   }));
                   push_pkt(&mut join_batch_post, game::packet(&SetExperience {
                       progress: join_vitals.xp_progress,
                       level: VarInt(join_vitals.xp_level),
                       total: VarInt(join_vitals.xp_total),
                   }));
                   push_pkt(&mut join_batch_post, game::packet(&PositionSync{teleport_id:VarInt(1),x:start_pos[0],y:start_pos[1],z:start_pos[2],velocity_x:0.0,velocity_y:0.0,velocity_z:0.0,yaw:start_yaw,pitch:start_pitch,flags:0}));
                   push_pkt(&mut join_batch_post, game::packet(&DefaultSpawn{dimension:start_dimension.key().into(),position:ferrite_protocol::types::BlockPos::new(dimension_spawn[0],dimension_spawn[1],dimension_spawn[2]).pack(),yaw:0.0,pitch:0.0}));
                   push_pkt(&mut join_batch_post, game::packet(&join_time_pkt));
                   push_pkt(&mut join_batch_post, game::packet(&GameEvent{event:13,value:0.0}));
                   {
                       let state = command_state.lock().unwrap_or_else(|e| e.into_inner());
                       push_pkt(&mut join_batch_post, game::packet(&command_save::border_packet(&state)));
                       for packet in command_save::join_packets(&state, uuid) {
                           push_pkt(&mut join_batch_post, packet);
                       }
                       if let Some(packet) = command_save::rejoin_packet(&state, uuid) {
                           for (other, player) in &online {
                               if *other != uuid {
                                   let _ = player.outbound.send(packet.clone());
                               }
                           }
                       }
                   }
                   push_pkt(&mut join_batch_post, game::packet(&ferrite_protocol::packets::play::EntityEvent {
                       entity_id: entity,
                       status: 24 + permission.min(4),
                   }));
                   let _ = outbound.send(Outbound::Batch(join_batch_post));
                   let mailbox=Arc::new(Mutex::new(VecDeque::new()));mailboxes.insert(uuid,(session,mailbox.clone(),outbound.clone()));
                   online.insert(uuid, commands::OnlinePlayer { name: name.clone(), entity, outbound: outbound.clone(), pos: start_pos, yaw: start_yaw, pitch: start_pitch, dimension: start_dimension, view: chunk_level::effective_view(ferrite_net::settings::get(uuid).map(|s| i32::from(s.view_distance)), i32::from(view_distance)) });
                   player_worlds.insert(uuid, start_world);
                   online_spatial_rev = online_spatial_rev.wrapping_add(1);
                   online_membership_rev = online_membership_rev.wrapping_add(1);
                   positions.lock().unwrap_or_else(|e| e.into_inner()).insert(uuid, start_pos);
                   tracking.lock().unwrap_or_else(|e| e.into_inner()).insert(uuid, (start_world, Arc::new(Default::default()), outbound.clone()));
                   let mut player=Player{uuid,name:name.clone(),permission,plugins:settings.plugins.clone(),plugin_event_errors:settings.plugin_event_errors,session,entity,broken:Vec::new(),ignited:Vec::new(),placed_pumpkins:Vec::new(),dimension:start_dimension,world_id:start_world,sleeping:None,spawn:None,explosions:Vec::new(),button_press:Vec::new(),pending_block_ticks:Vec::new(),rng:ferrite_entity::Rng::new(uuid.as_u128() as u64 ^ 0x51ed_2701_c4e5_9b3d),editing_sign:None,changed_blocks:Vec::new(),primed_tnt:Vec::new(),firework_launches:Vec::new(),eye_throws:Vec::new(),bobber_cast:None,last_death:saved.as_ref().and_then(|s|s.last_death.clone()),enchant_seed:saved.as_ref().and_then(|s|s.enchant_seed).unwrap_or_else(||uuid::Uuid::new_v4().as_u128() as i32),crystals:Vec::new(),tracking:tracking.clone(),positions:positions.clone(),source:Some(start_source),playerdata:settings.playerdata.clone(),effects:Default::default(),pos:start_pos,yaw:start_yaw,pitch:start_pitch,ground:true,gliding:false,flying:false,chunk:start_chunk,mailbox,outbound:outbound.clone(),signals:signal_tx.clone(),biome,gamemode:start_mode,spectators_generate_chunks:game_rules.lock().unwrap_or_else(|e|e.into_inner()).get_bool("spectators_generate_chunks").unwrap_or(true),experience_level:0,experience_progress:0.0,experience_total:0,inventory:start_inventory,menus:Default::default(),breaking:None,view:chunk_level::effective_view(ferrite_net::settings::get(uuid).map(|s| i32::from(s.view_distance)), i32::from(view_distance)),simulation_sent:chunk_level::server_simulation(settings.simulation_distance),pending_teleport:Some(1),next_teleport:2,loaded:Default::default(),queue:VecDeque::new(),prefetched:0,awaiting_batch:false,rate:12.0,survival:Default::default(),rules:game_rules.clone(),recipe_state:command_state.clone(),dimension_type:start_dimension.dimension_type_id(),dimensions:dimensions.clone(),published_vitals:None,spawn_forced:false,dragon_bar:None,wither_bar:None,portal_ticks:0,portal_cooldown:0,portal_pending:None,gateway_used:None,maps_sent:HashMap::new(),seen_credits:playerdata::credits_seen(saved.as_ref(),settings.disable_end_credits),watching_credits:false,shoulder_loaded:false,batch_chunk_holders:Arc::clone(&batch_chunk_holders),seed,flat,respawn_requested:false,attacks:Vec::new(),uses:Vec::new(),pick_entities:Vec::new(),boat_paddle:None,attack_ticks:0,blocking:false,shield_disabled:0,bow_charge:0,using_bow:false,trident_draw:false,vehicle_moves:Vec::new(),boost_ride:None,open_animal_chest:false,sneaking:false,spin_ticks:0,spin_damage:0.0,spin_hit:Vec::new(),bow_released:false,using_kinetic:false,kinetic_ticks:0,stab_cooldowns:Vec::new(),player_stab_cooldowns:Vec::new(),velocity:[0.0;3],note_blocks:Vec::new(),piglin_alerts:Vec::new(),hive_harvests:Vec::new(),broken_hives:Vec::new()};player.init_inventory_menu();player.refresh_chunks();if let Some(src)=player.source.clone(){let count=player.queue.len().min(25);let slice=&player.queue.make_contiguous()[..count];let (_,accepted)=src.prefetch_batch(slice,player.biome);player.prefetched=accepted;}
                   player.survival.moved_too_quickly_multiplier = settings.moved_too_quickly_multiplier;
                   player.survival.moved_wrongly_threshold = settings.moved_wrongly_threshold;
                   player.survival.spawn_protection = settings.spawn_protection;
                   if let Some(s)=saved.as_ref(){player.menus.ender_chest=s.ender_chest();player.spawn=s.respawn_point();player.spawn_forced=s.spawn_forced;}
                   // `/attribute` health outlasts a relog, and must be there before the saved health.
                   if let Some(max)=join_max_health{player.survival.base_max_health=max;player.survival.set_max_health(max);}
                   if let Some(s)=saved.as_ref(){player.restore_effects(s.active_effects());}
                   if let Some(vitals)=saved.as_ref().and_then(|s|s.vitals.clone()){player.apply_vitals(&vitals);}
                   worlds.add_chunk_world(start_world,player.chunk);worlds.schedule_immediate_at_world_chunk(start_world,player.chunk,move |r|{r.hold_chunk(player.chunk);player.chunks_tick(&mut r.generator, r.moving_pistons.active());r.players.insert(uuid,player);});
                   names.insert(uuid, name.clone());
                   if let Some(plugins) = &settings.plugins {
                       let snapshot = crate::game::plugin_types::PlayerSnapshot {
                           id: uuid,
                           name: name.clone(),
                           operator: permission > 0,
                           health: 20.0,
                           food: 20,
                           mode: match start_mode {
                               1 => crate::game::plugin_types::GameMode::Creative,
                               2 => crate::game::plugin_types::GameMode::Adventure,
                               3 => crate::game::plugin_types::GameMode::Spectator,
                               _ => crate::game::plugin_types::GameMode::Survival,
                           },
                           location: plugin_location(&player_worlds, uuid, start_dimension, start_pos, start_yaw, start_pitch),
                           inventory: plugin_inventory,
                           inventory_data: plugin_inventory_data,
                       };
                       if let Err(error) = plugins.register_player(&snapshot) { tracing::warn!(%error, "registering player with plugins failed"); }
                       if let Some(provider) = &settings.state_provider {
                           provider.set_player_op(uuid, permissions.get(&uuid).copied().unwrap_or(0) >= 2);
                       }
                   }
                   if let Some(plugins) = &settings.plugins && let Err(error) = plugins.player_joined(uuid, &name) { tracing::warn!(%error, "player join event failed"); }

                   let mode = start_mode; worlds.schedule_global(move |g|{let mut player = GlobalPlayer::new(uuid,entity,name,properties,outbound,secure_chat,chat_type,chat_visibility); player.pos = start_pos; player.game_mode = mode; player.dimension = start_dimension; player.world_id = start_world; g.join(player)});tracing::info!(%uuid,"player joined");
                  },
                  GameMessage::Input{session,uuid,packet:ServerboundPlay::Chat(chat)}=>{if mailboxes.get(&uuid).is_some_and(|m| m.0 == session) && chat.message.chars().count()<=256 {
                      let mut chat = chat;
                      let mut deliver = true;
                      if let Some(plugins) = &settings.plugins {
                          let name = names.get(&uuid).cloned().unwrap_or_default();
                          match plugins.chat(uuid, &name, &chat.message) {
                              Ok(Some(text)) => {
                                  // A plugin-edited message no longer matches the client signature.
                                  if text != chat.message { chat.message = text; chat.signature = None; }
                              }
                              Ok(None) => deliver = false,
                              Err(error) => tracing::warn!(%error, "chat event failed"),
                          }
                      }

                      if deliver { worlds.schedule_global(move |g|g.chat(uuid,&chat)); }
                  }},
                  // Vanilla `ServerPlaceRecipe`: only recipes in the player's recipe book can be placed.
                  GameMessage::Input{uuid,packet:ServerboundPlay::PlaceRecipe(ref place),..} if !command_state.lock().unwrap_or_else(|e| e.into_inner()).more.recipes.get(&uuid).is_some_and(|owned| recipe_packets::display_is_unlocked(owned, place.display_id.0)) => {}
                  GameMessage::Input{session,uuid,packet:ServerboundPlay::RecipeSeen{display}}=>{
                      if mailboxes.get(&uuid).is_some_and(|m| m.0 == session) { recipe_packets::mark_seen(uuid, display, settings.playerdata.as_deref()); }
                  }
                  GameMessage::Input{session,uuid,packet:ServerboundPlay::RecipeBookSettings{book,open,filtering}}=>{
                      if mailboxes.get(&uuid).is_some_and(|m| m.0 == session) {
                          let mut game = command_state.lock().unwrap_or_else(|e| e.into_inner());
                          let flags = game.more.recipe_settings.entry(uuid).or_default();
                          recipe_packets::change_settings(flags, book, open, filtering);
                          if let Some(dir) = settings.playerdata.as_deref() { recipe_packets::save_settings(dir, &uuid, flags); }
                          game.more.recipes_rev = game.more.recipes_rev.wrapping_add(1);
                      }
                  }
                  GameMessage::Input{session,uuid,packet:ServerboundPlay::ChatAck(ack)}=>{if mailboxes.get(&uuid).is_some_and(|m| m.0 == session) {worlds.schedule_global(move |g|g.chat_ack(uuid,ack.offset.0));}},
                  GameMessage::Input{session,uuid,packet:ServerboundPlay::ChatSessionUpdate(update)}=>{if mailboxes.get(&uuid).is_some_and(|m| m.0 == session) {worlds.schedule_global(move |g|g.chat_session(uuid,update.chat_session));}},
                  GameMessage::Input{session,uuid,packet:ServerboundPlay::ChatCommandSigned(signed)}=>{if mailboxes.get(&uuid).is_some_and(|m| m.0 == session) {
                      let ServerboundChatCommandSigned { command, last_seen, .. } = signed;
                      worlds.schedule_global(move |g|g.apply_chat_update(uuid,&last_seen));
                      let _ = event_tx.send(GameMessage::Input{session,uuid,packet:ServerboundPlay::ChatCommand(ServerboundChatCommand{command})});
                  }},
                  GameMessage::Input{session,uuid,packet:ServerboundPlay::ChatCommand(command)}=>{let command = command.command; if let Some((_, mailbox, outbound)) = mailboxes.get(&uuid).filter(|m| m.0 == session) {
                      let message = format!("/{}", command.trim_start_matches('/'));
                      if let (Some(plugins), Some(name)) = (&settings.plugins, names.get(&uuid)) {
                          match plugins.player_command(uuid, name, &message) {
                              Ok(true) => {}
                              Ok(false) => continue,
                              Err(error) => tracing::warn!(%error, "command preprocess event failed"),
                          }
                      }
                      if permissions.get(&uuid).copied().unwrap_or(0) >= 2
                          && game_rules
                              .lock()
                              .unwrap_or_else(|e| e.into_inner())
                              .get_bool("log_admin_commands")
                              .unwrap_or(true)
                      {
                          tracing::info!(player = ?names.get(&uuid), command = %message, "admin command");
                      }
                      let (actions, mut received) = mpsc::unbounded_channel();
                      let (origin, yaw, pitch) = online.get(&uuid).map_or(([0.0; 3], 0.0, 0.0), |player| (player.pos, player.yaw, player.pitch));
                      let name = command_state.lock().unwrap_or_else(|e| e.into_inner()).players.iter().find(|p| p.uuid == uuid).map(|p| p.name.clone());
                      let command_source = commands::Source { permission: *permissions.get(&uuid).unwrap_or(&0), origin, yaw, pitch, uuid: Some(uuid), name, anchor: ferrite_command::EntityAnchor::Feet, dimension: online.get(&uuid).map_or(Dimension::Overworld, |player| player.dimension), world: source.clone(), admin: admin.clone(), state: command_state.clone(), actions, tree: Some(Arc::clone(&command_tree)), function_depth: 0 };
                      if entity_index::reads_entity_slots(&command) { let entities = command_state.lock().unwrap_or_else(|e| e.into_inner()).entities.clone(); entity_index::publish_player_slots(&entities, mailboxes.iter().map(|(player, entry)| (*player, &entry.1)), entity_index::PLAYER_SLOT_WAIT); }
                      if let Err(error) = command_tree.execute(command.trim_start_matches('/'), command_source) {
                          if let Some(plugins) = settings.plugins.clone() {
                              let line = format!("/{command}");
                              let reply = outbound.clone();
                              tokio::task::spawn_blocking(move || match plugins.run_plugin_command(
                                  crate::game::plugin_types::CommandSender::Player(uuid),
                                  &line,
                              ) {
                                  Ok(result) if result.handled => {
                                      for message in result.messages {
                                          if message.player == uuid {
                                              chat(&reply, &plugin_message_text(&message.content));
                                          }
                                      }
                                  }
                                  Ok(_) => emit(
                                      &reply,
                                      &SystemChat {
                                          content: ferrite_protocol::types::PlainText::colored(
                                              &error.to_string(),
                                              "red",
                                          ),
                                          overlay: false,
                                      },
                                  ),
                                  Err(err) => {
                                      tracing::warn!(%err, "plugin command fallback failed")
                                  }
                              });
                          } else {
                              emit(outbound, &SystemChat { content:ferrite_protocol::types::PlainText::colored(&error.to_string(), "red"), overlay:false });
                          }
                      }
                      command_state.lock().unwrap_or_else(|e| e.into_inner()).entities.lock().unwrap_or_else(|e| e.into_inner()).clear_player_slots();
                      let source_name = online.get(&uuid).map_or_else(|| "Server".to_owned(), |player| player.name.clone());
                      let runtime_dimension = online.get(&uuid).map_or(Dimension::Overworld, |p| p.dimension);
                      let runtime_world = player_worlds.get(&uuid).copied().unwrap_or(WorldId::Vanilla(runtime_dimension));
                      let mut runtime = CommandRuntime {
                          reply: Reply { outbound: Some(outbound), capture: None },
                          source_uuid: Some(uuid),
                          source_name,
                          origin,
                          state: &command_state,
                          online: &mut online,
                          permissions: &mut permissions,
                          admin: &mut admin,
                          whitelist: &mut whitelist_enabled,
                          saving: &mut saving_enabled,
                          mailboxes: &mailboxes,
                          positions: &positions,
                          profiler: &profiler,
                          source: &source,
                          events: &event_tx,
                          stop: &stop_tx,
                          signals: &signal_tx,
                          worlds: &worlds,
                          dimensions: &dimensions,
                          dimension: runtime_dimension,
                          world_id: runtime_world,
                          catalog: &runtime_world_catalog,
                          tracking: &tracking,
                          batch_chunk_holders: &batch_chunk_holders,
                          command_tree: &command_tree,
                          parser_registry: &parser_registry,
                          state_provider: settings.state_provider.as_ref(),
                      };
                      while let Ok(action) = received.try_recv() { match action {
                          commands::Action::GameMode { mode, targets } => {
                              let mode_name = match mode {
                                  1 => "CREATIVE",
                                  2 => "ADVENTURE",
                                  3 => "SPECTATOR",
                                  _ => "SURVIVAL",
                              };
                              for target in targets {
                                  {
                                      let more = &mut command_state.lock().unwrap_or_else(|e| e.into_inner()).more;
                                      let changed = if mode == 3 {
                                          more.spectators.insert(target)
                                      } else {
                                          more.spectators.remove(&target)
                                      };
                                      if changed {
                                          more.waypoints_rev = more.waypoints_rev.wrapping_add(1);
                                      }
                                  }
                                  if let Some(provider) = &settings.state_provider {
                                      provider.update_player_game_mode(target, mode_name);
                                  }
                                  if let Some((_, target_mailbox, _)) = mailboxes.get(&target) {
                                      target_mailbox.lock().unwrap_or_else(|e| e.into_inner()).push_back(Command::SetMode(mode));
                                  }
                                  worlds.schedule_global(move |g| g.set_mode(target, mode));
                              }
                          },
                          commands::Action::DefaultGameMode(mode) => tracing::info!(mode, "default game mode changed"),
                          action @ (commands::Action::Difficulty(_)
                          | commands::Action::TimeSet(_)
                          | commands::Action::TimeAdd(_)
                          | commands::Action::Weather { .. }) => {
                              broadcast_world_state_action(&action, &command_state, runtime.online);
                          }
                          commands::Action::Feedback(feedback) => { if game_rules.lock().unwrap_or_else(|e| e.into_inner()).get_bool("send_command_feedback").unwrap_or(true) { emit(outbound, &SystemChat { content:feedback.to_plain_text(), overlay:false }); } }
                          commands::Action::PlayerFeedback { uuid: target, feedback } => { if let Some((_, _, target_outbound)) = mailboxes.get(&target) { emit(target_outbound, &SystemChat { content:feedback.to_plain_text(), overlay:false }); } },
                          commands::Action::Broadcast(feedback) => { let text = feedback.text; worlds.schedule_global(move |g| g.broadcast_text(&text)); },
                          commands::Action::Plugin { name, args } => {
                              // Off the loop: a command may call `createWorld`/`unloadWorld`, which wait on this loop.
                              if let Some(plugins) = settings.plugins.clone() {
                                  let line = plugin_command_line(&name, &args);
                                  let reply = outbound.clone();
                                  tokio::task::spawn_blocking(move || match plugins.run_plugin_command(crate::game::plugin_types::CommandSender::Player(uuid), &line) {
                                      Ok(result) => for message in result.messages {
                                          if message.player == uuid { chat(&reply, &plugin_message_text(&message.content)); }
                                      },
                                      Err(error) => tracing::warn!(%error, "plugin command failed"),
                                  });
                              }
                          },
                          commands::Action::GameRule(name, value) => match apply_game_rule(&game_rules, source.as_ref(), &command_speed, &name, value.as_deref()) {
                              Ok(message) => {
                                  chat(outbound, &message);
                                  if let Some(value) = value
                                      && let Some(parsed) = game_rules.lock().ok().and_then(|r| {
                                          let canon = ferrite_command::gamerule::canonical_name(&name);
                                          r.get(&canon).map(|v| (format!("minecraft:{canon}"), v.text()))
                                      })
                                  {
                                      let _ = value;
                                      broadcast_game_rule_updates(runtime.online, vec![parsed]);
                                  }
                              }
                              Err(error) => chat(outbound, &error),
                          },
                          commands::Action::World(command) => { mailbox.lock().unwrap_or_else(|e| e.into_inner()).push_back(Command::World(command)); },
                          commands::Action::Clear { targets, item, max_count } => { for target in targets { if let Some((_, target_mailbox, _)) = mailboxes.get(&target) { let target_name = names.get(&target).cloned().unwrap_or_default(); target_mailbox.lock().unwrap_or_else(|e| e.into_inner()).push_back(Command::Clear { target, target_name, item, max_count, feedback: Some(CommandReply::Player(outbound.clone())) }); } } },
                          commands::Action::Give { targets, item, count, item_name, components } => { for target in targets { if let Some((_, target_mailbox, _)) = mailboxes.get(&target) { let target_name = names.get(&target).cloned().unwrap_or_default(); target_mailbox.lock().unwrap_or_else(|e| e.into_inner()).push_back(Command::Give { target, target_name, item, count, item_name: item_name.clone(), components: components.clone(), feedback: Some(CommandReply::Player(outbound.clone())) }); } } },
                          commands::Action::Experience { operation, targets, amount, unit } => { for target in targets { if let Some((_, target_mailbox, _)) = mailboxes.get(&target) { let target_name = names.get(&target).cloned().unwrap_or_default(); target_mailbox.lock().unwrap_or_else(|e| e.into_inner()).push_back(Command::Experience { target, target_name, operation, amount, unit, feedback: Some(CommandReply::Player(outbound.clone())) }); } } },
                          commands::Action::SummonCrystal { pos, dimension } => {
                              if !summon_crystal_for_player(&worlds, &player_worlds, uuid, dimension, pos) {
                                  chat(outbound, "That position is not loaded");
                              }
                          }
                          commands::Action::Summon { kind, pos, no_ai } => {
                              let hard = command_state.lock().unwrap_or_else(|e| e.into_inner()).difficulty == 3;
                              if summon_for_player_difficulty(&worlds, &player_worlds, uuid, runtime.dimension, kind, pos, no_ai, hard) {
                                  chat(outbound, &format!("Summoned new {}", kind.display_name()));
                              } else {
                                  chat(outbound, "That position is not loaded");
                              }
                          },
                          commands::Action::SummonEntity { entity, pos, dimension, nbt } => {
                              let world = summon_chain_world(&player_worlds, uuid, runtime.dimension, dimension);
                              let label = summon_display_name(&entity);
                              let hard = command_state.lock().unwrap_or_else(|e| e.into_inner()).difficulty == 3;
                              if summon_entity_in_difficulty(&worlds, world, entity, pos, nbt, None, hard) {
                                  chat(outbound, &format!("Summoned new {label}"));
                              } else {
                                  chat(outbound, "That position is not loaded");
                              }
                          },
                          commands::Action::SummonChain { kind, pos, uuid: summoned, dimension } => {
                              let hard = command_state.lock().unwrap_or_else(|e| e.into_inner()).difficulty == 3;
                              if !summon_chain_in_difficulty(&worlds, summon_chain_world(&player_worlds, uuid, runtime.dimension, dimension), kind, pos, summoned, hard) {
                                  command_state.lock().unwrap_or_else(|e| e.into_inner()).entities.lock().unwrap_or_else(|e| e.into_inner()).forget(summoned);
                                  chat(outbound, "That position is not loaded");
                              }
                          },
                          commands::Action::SummonEntityChain { entity, pos, uuid: summoned, dimension } => {
                              let world = summon_chain_world(&player_worlds, uuid, runtime.dimension, dimension);
                              let hard = command_state.lock().unwrap_or_else(|e| e.into_inner()).difficulty == 3;
                              if !summon_entity_in_difficulty(&worlds, world, entity, pos, ferrite_nbt::Compound::new(), Some(summoned), hard) {
                                  command_state.lock().unwrap_or_else(|e| e.into_inner()).entities.lock().unwrap_or_else(|e| e.into_inner()).forget(summoned);
                                  chat(outbound, "That position is not loaded");
                              }
                          },
                          commands::Action::Enchant { targets, enchantment, level } => { for target in targets { if let Some((_, target_mailbox, _)) = mailboxes.get(&target) { let target_name = names.get(&target).cloned().unwrap_or_default(); target_mailbox.lock().unwrap_or_else(|e| e.into_inner()).push_back(Command::Enchant { target, target_name, enchantment: enchantment.clone(), level, feedback: Some(CommandReply::Player(outbound.clone())) }); } } },
                          other => { runtime.apply(other).await; }
                      }}
                  }},
                  GameMessage::Input{session,uuid,packet:ServerboundPlay::ClientTickEnd | ServerboundPlay::Pong(_)}=>{let _ = (session, uuid);}
                  GameMessage::Input{session,uuid,packet:ServerboundPlay::SetGameRule(pkt)}=>{
                      if mailboxes.get(&uuid).is_some_and(|m| m.0 == session)
                          && permissions.get(&uuid).copied().unwrap_or(0) >= 2
                      {
                          let mut updated = Vec::with_capacity(pkt.entries.len());
                          for (name, value) in &pkt.entries {
                              if apply_game_rule(&game_rules, source.as_ref(), &command_speed, name, Some(value)).is_ok() {
                                  let canon = ferrite_command::gamerule::canonical_name(name);
                                  if let Some(val) = game_rules.lock().ok().and_then(|r| r.get(&canon)) {
                                      updated.push((format!("minecraft:{canon}"), val.text()));
                                  }
                              }
                          }
                          broadcast_game_rule_updates(&online, updated);
                      }
                  }
                  GameMessage::Input{session,uuid,packet:ServerboundPlay::Punch}=>{if let Some((_,m,_))=mailboxes.get(&uuid).filter(|m| m.0 == session){m.lock().unwrap_or_else(|e| e.into_inner()).push_back(Command::Animate{action:0});}}
                  GameMessage::Input{session,uuid,packet:ServerboundPlay::ClientInfo(info)}=>{if let Some((_,m,_))=mailboxes.get(&uuid).filter(|m| m.0 == session){let server_view = server_view_distances.get(&uuid).copied().unwrap_or(10); let next_view = chunk_level::effective_view(Some(i32::from(info.view_distance)), i32::from(server_view)); if let Some(player)=online.get_mut(&uuid){player.view=next_view;} m.lock().unwrap_or_else(|e| e.into_inner()).push_back(Command::SetViewDistance(next_view));}}
                  GameMessage::Input{session,uuid,packet:ServerboundPlay::ChangeGameMode(pkt)}=>{if let Some((_,m,_))=mailboxes.get(&uuid).filter(|m| m.0 == session){let mode = pkt.mode.0; if (0..=3).contains(&mode) && permissions.get(&uuid).copied().unwrap_or(0) >= 2 { let changed = { let more = &mut command_state.lock().unwrap_or_else(|e| e.into_inner()).more; if mode == 3 { more.spectators.insert(uuid) } else { more.spectators.remove(&uuid) } }; if changed { command_state.lock().unwrap_or_else(|e| e.into_inner()).more.waypoints_rev = command_state.lock().unwrap_or_else(|e| e.into_inner()).more.waypoints_rev.wrapping_add(1); } m.lock().unwrap_or_else(|e| e.into_inner()).push_back(Command::SetMode(mode)); worlds.schedule_global(move |g| g.set_mode(uuid, mode)); }}}
                  GameMessage::Input{session,uuid,packet:ServerboundPlay::ChunkBatchReceived(rate)}=>{if mailboxes.get(&uuid).is_some_and(|m| m.0 == session) && rate.is_finite() {
                      if let Some(op) = online.get(&uuid) {
                          let world = player_worlds.get(&uuid).copied().unwrap_or(WorldId::Vanilla(Dimension::Overworld));
                          let chunk = ferrite_region::ChunkPos((op.pos[0].floor() as i32).div_euclid(16), (op.pos[2].floor() as i32).div_euclid(16));
                          worlds.schedule_immediate_at_world_chunk(world, chunk, move |r| {
                              if let Some(p) = r.players.get_mut(&uuid) && p.session == session {
                                  p.rate = rate.clamp(1.0, 64.0);
                                  p.awaiting_batch = false;
                                  p.chunks_tick(&mut r.generator, r.moving_pistons.active());
                              }
                          });
                      } else if let Some((_, m, _)) = mailboxes.get(&uuid).filter(|m| m.0 == session) {
                          m.lock().unwrap_or_else(|e| e.into_inner()).push_back(Command::Input(ServerboundPlay::ChunkBatchReceived(rate)));
                      }
                  }},
                  GameMessage::Input{session,uuid,packet}=>{if let Some((_,m,_))=mailboxes.get(&uuid).filter(|m| m.0 == session){m.lock().unwrap_or_else(|e| e.into_inner()).push_back(Command::Input(packet));}},
                  GameMessage::Left{session,uuid}=>{if in_flight_preloads.contains(&(uuid, session)) { aborted_preloads.insert((uuid, session)); continue; } preloaded_joins.remove(&(uuid, session)); if matches!(pending.get(&uuid), Some(GameMessage::Joined { session: id, .. }) if *id == session) { pending.remove(&uuid); }
                    // The region forgets the rides after saving the player; with no region to ask, do it now.
                    if let Some((_,m,_))=mailboxes.get(&uuid).filter(|m| m.0 == session){m.lock().unwrap_or_else(|e| e.into_inner()).push_back(Command::Leave);} else { ride::forget(uuid); }},
                  GameMessage::CreateRuntimeWorld{name,dimension,spawn,seed,complete}=>{
                      let result = (|| -> Result<(Uuid, String, [i32; 3], i64, String), String> {
                          let dimension = Dimension::from_key(&dimension).ok_or_else(|| format!("unknown world dimension {dimension}"))?;
                          let root = world_path.ok_or_else(|| "runtime worlds require a persistent world directory".to_owned())?;
                          let overworld = dimensions.source(Dimension::Overworld);
                          let descriptor = runtime_world_catalog
                              .open_persistent(&name, root, overworld.registry(), overworld.terrain(), RuntimeWorldRequest { dimension, spawn, seed })
                              .map_err(|error| error.to_string())?;
                          let id = descriptor.id;
                          let ctx = make_runtime_ctx(&descriptor, &shared_tree);
                          if !worlds.insert_runtime_scheduler(id, ctx) {
                              let _ = runtime_world_catalog.unload(id);
                              return Err("runtime scheduler already exists for this world UUID".to_owned());
                          }
                          // Entities saved by an earlier session load with the world, not when a
                          // player first walks into their chunk. The world keeps one hold per such
                          // chunk (dropped again on unload); players' holds stack on top of it.
                          if let Some(storage) = world_storage_root(entity_world.as_deref(), WorldId::Runtime(id), &runtime_world_catalog) {
                              let saved = entity_save::saved_chunks(&storage).into_iter().map(|(x, z)| ChunkPos(x, z));
                              add_holds(&worlds, &mut holds, Some(storage.clone()), WorldId::Runtime(id), saved);
                              // A runtime world has its own dimension root, so its raids resume even
                              // when a vanilla dimension with the same rules is already loaded.
                              for raid in raid::load_raids(&storage) {
                                  let chunk = ChunkPos(
                                      raid.center[0].div_euclid(16),
                                      raid.center[2].div_euclid(16),
                                  );
                                  worlds.schedule_at_world_chunk(WorldId::Runtime(id), chunk, move |region| {
                                      region.raids.add(raid);
                                  });
                              }
                              for spawner in trial_spawner::load_spawners(&storage) {
                                  let pos = spawner.pos();
                                  let chunk = ChunkPos(pos[0].div_euclid(16), pos[2].div_euclid(16));
                                  worlds.schedule_at_world_chunk(WorldId::Runtime(id), chunk, move |region| {
                                      region.trial_spawners.add(spawner);
                                  });
                              }
                          }
                          Ok((
                              id,
                              descriptor.name,
                              descriptor.spawn,
                              descriptor.seed,
                              descriptor.dimension.key().to_owned(),
                          ))
                      })();
                      let _ = complete.send(result);
                  },
                  GameMessage::UnloadRuntimeWorld{id,save,complete}=>{
                      let players_inside = player_worlds.values().any(|world| *world == WorldId::Runtime(id));
                      let result = runtime_persist::unload_runtime_world(&mut worlds, &mut runtime_world_catalog, id, save, players_inside, |descriptor| make_runtime_ctx(descriptor, &shared_tree), )
                          .await
                          .map_err(|error| format!("{error:#}"));
                      if matches!(result, Ok(true)) {
                          holds.retain(|(world, _), _| *world != WorldId::Runtime(id));
                      }
                      let _ = complete.send(result);
                  },
                  GameMessage::Console{command,complete}=>{
                      let capture = console_capture.take_for(&command);
                      let say = |text: &str| { tracing::info!("{text}"); if let Some(capture) = &capture { capture.push(text); } };
                      let (actions, mut received) = mpsc::unbounded_channel();
                      let command_source = commands::Source { permission: 4, origin: [0.0; 3], yaw: 0.0, pitch: 0.0, uuid: None, name: None, anchor: ferrite_command::EntityAnchor::Feet, dimension: Dimension::Overworld, world: source.clone(), admin: admin.clone(), state: command_state.clone(), actions, tree: Some(Arc::clone(&command_tree)), function_depth: 0 };
                      if entity_index::reads_entity_slots(&command) { let entities = command_state.lock().unwrap_or_else(|e| e.into_inner()).entities.clone(); entity_index::publish_player_slots(&entities, mailboxes.iter().map(|(player, entry)| (*player, &entry.1)), entity_index::PLAYER_SLOT_WAIT); }
                      let result = match command_tree.execute(command.trim().trim_start_matches('/'), command_source) {
                          Ok(v) => Ok(v),
                          Err(error) => {
                              if let Some(plugins) = settings.plugins.clone() {
                                  let line = command.trim().to_owned();
                                  tokio::task::spawn_blocking(move || match plugins.run_plugin_command(
                                      crate::game::plugin_types::CommandSender::Console,
                                      &line,
                                  ) {
                                      Ok(res) if res.handled => {
                                          for message in res.messages {
                                              tracing::info!(
                                                  "{}",
                                                  plugin_message_text(&message.content)
                                              );
                                          }
                                          let _ = complete.send(Ok(false));
                                      }
                                      Ok(_) => {
                                          let _ = complete.send(Err(error.to_string()));
                                      }
                                      Err(err) => {
                                          let _ = complete.send(Err(err.to_string()));
                                      }
                                  });
                                  command_state.lock().unwrap_or_else(|e| e.into_inner()).entities.lock().unwrap_or_else(|e| e.into_inner()).clear_player_slots();
                                  continue;
                              } else {
                                  Err(error.to_string())
                              }
                          }
                      };
                      command_state.lock().unwrap_or_else(|e| e.into_inner()).entities.lock().unwrap_or_else(|e| e.into_inner()).clear_player_slots();
                      let mut stop = false;
                      let mut runtime = CommandRuntime {
                          reply: Reply { outbound: None, capture: capture.as_ref() },
                          source_uuid: None,
                          source_name: "Server".to_owned(),
                          origin: [0.0; 3],
                          state: &command_state,
                          online: &mut online,
                          permissions: &mut permissions,
                          admin: &mut admin,
                          whitelist: &mut whitelist_enabled,
                          saving: &mut saving_enabled,
                          mailboxes: &mailboxes,
                          positions: &positions,
                          profiler: &profiler,
                          source: &source,
                          events: &event_tx,
                          stop: &stop_tx,
                          signals: &signal_tx,
                          worlds: &worlds,
                          dimensions: &dimensions,
                          dimension: Dimension::Overworld,
                          world_id: WorldId::Vanilla(Dimension::Overworld),
                          catalog: &runtime_world_catalog,
                          tracking: &tracking,
                          batch_chunk_holders: &batch_chunk_holders,
                          command_tree: &command_tree,
                          parser_registry: &parser_registry,
                          state_provider: settings.state_provider.as_ref(),
                      };
                      while let Ok(action) = received.try_recv() { match action {
                          commands::Action::DefaultGameMode(mode) => tracing::info!(mode, "default game mode changed"),
                          action @ (commands::Action::Difficulty(_)
                          | commands::Action::TimeSet(_)
                          | commands::Action::TimeAdd(_)
                          | commands::Action::Weather { .. }) => {
                              broadcast_world_state_action(&action, &command_state, runtime.online);
                          }
                          commands::Action::Feedback(feedback) => say(&feedback.text),
                          commands::Action::Broadcast(feedback) => { let text = feedback.text; worlds.schedule_global(move |g| g.broadcast_text(&text)); },
                          commands::Action::GameRule(name, value) => match apply_game_rule(&game_rules, source.as_ref(), &command_speed, &name, value.as_deref()) {
                              Ok(message) => {
                                  say(&message);
                                  if value.is_some() {
                                      let canon = ferrite_command::gamerule::canonical_name(&name);
                                      if let Some(val) = game_rules.lock().ok().and_then(|r| r.get(&canon)) {
                                          broadcast_game_rule_updates(runtime.online, vec![(format!("minecraft:{canon}"), val.text())]);
                                      }
                                  }
                              }
                              Err(error) => { tracing::warn!("{error}"); if let Some(capture) = &capture { capture.push(&error); } }
                          },
                          commands::Action::Stop => stop = true,
                          commands::Action::Tps => for line in profiler.tps_lines_plain() { say(&line); },
                          commands::Action::Mspt => for line in profiler.mspt_lines_plain() { say(&line); },
                          commands::Action::Pregen { radius, start, count, dimension } => {
                              let msg = match (start, count) {
                                  (Some((x, z)), Some(total)) => spawn_pregen_area(Arc::clone(&dimensions), x, z, total, dimension),
                                  _ => spawn_pregen_job(Arc::clone(&dimensions), radius, dimension),
                              };
                              say(&msg);
                          },
                          commands::Action::ProfileStart => if let Err(error) = profiler.start_profile() { tracing::warn!(%error, "profile start failed"); } else { tracing::info!("profiling started; run profile stop to dump the slowest systems"); },
                          commands::Action::ProfileStop => match profiler.stop_profile() {
                              Ok(report) => for line in report.lines() { tracing::info!("{line}"); },
                              Err(error) => tracing::warn!(%error, "profile stop failed"),
                          },
                          commands::Action::ProfileExport => match profiler.stop_profile() {
                              Ok(report) => {
                                  let html = ferrite_profiler::flamegraph::render_flamegraph_html(&report.lines().join("\n"), "Ferrite-MC Live Profile Flamegraph");
                                  let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                                  let path = format!("profile-flamegraph-{ts}.html");
                                  match std::fs::write(&path, html) {
                                      Ok(()) => tracing::info!(path = %path, "exported interactive HTML flamegraph"),
                                      Err(error) => tracing::warn!(%error, "failed to write flamegraph HTML"),
                                  }
                              }
                              Err(error) => tracing::warn!(%error, "profile export failed (run /profile start first)"),
                          },
                          commands::Action::Backup { label } => {
                              let world_dir = entity_world.clone().unwrap_or_else(|| std::path::PathBuf::from("world"));
                              let backup_root = std::path::PathBuf::from("backups");
                              tracing::info!(?label, "starting non-blocking live world backup");
                              tokio::task::spawn_blocking(move || {
                                  match backup::run_backup(&world_dir, &backup_root, label.as_deref(), 10) {
                                      Ok(sum) => tracing::info!(
                                          dest = %sum.destination.display(),
                                          files = sum.files_copied,
                                          bytes = sum.total_bytes,
                                          pruned = sum.pruned_old,
                                          "live world backup completed"
                                      ),
                                      Err(error) => tracing::warn!(%error, "live world backup failed"),
                                  }
                              });
                          },
                          commands::Action::Plugin { name, args } => {
                              // Off the loop, as for players: the command may wait on this loop.
                              if let Some(plugins) = settings.plugins.clone() {
                                  let line = plugin_command_line(&name, &args);
                                  tokio::task::spawn_blocking(move || match plugins.run_plugin_command(crate::game::plugin_types::CommandSender::Console, &line) {
                                      Ok(result) => for message in result.messages { tracing::info!("{}", plugin_message_text(&message.content)); },
                                      Err(error) => tracing::warn!(%error, "plugin command failed"),
                                  });
                              }
                          },
                          commands::Action::GameMode { mode, targets } => {
                              // Console commands change the shared player state inside the command
                              // handler, but the client only learns about it from SetMode / GameEvent.
                              // Dropping the action here left the server and the client disagreeing.
                              let mode_name = match mode {
                                  1 => "CREATIVE",
                                  2 => "ADVENTURE",
                                  3 => "SPECTATOR",
                                  _ => "SURVIVAL",
                              };
                              for target in targets {
                                  {
                                      let more = &mut command_state.lock().unwrap_or_else(|e| e.into_inner()).more;
                                      let changed = if mode == 3 {
                                          more.spectators.insert(target)
                                      } else {
                                          more.spectators.remove(&target)
                                      };
                                      if changed {
                                          more.waypoints_rev = more.waypoints_rev.wrapping_add(1);
                                      }
                                  }
                                  if let Some(provider) = &settings.state_provider {
                                      provider.update_player_game_mode(target, mode_name);
                                  }
                                  if let Some((_, target_mailbox, _)) = mailboxes.get(&target) {
                                      target_mailbox.lock().unwrap_or_else(|e| e.into_inner()).push_back(Command::SetMode(mode));
                                  }
                                  worlds.schedule_global(move |g| g.set_mode(target, mode));
                              }
                          }
                          commands::Action::PlayerFeedback { uuid: target, feedback } => {
                              if let Some((_, _, target_outbound)) = mailboxes.get(&target) {
                                  emit(target_outbound, &SystemChat { content: feedback.to_plain_text(), overlay: false });
                              }
                          }
                          commands::Action::Clear { targets, item, max_count } => { for target in targets { if let Some((_, target_mailbox, _)) = mailboxes.get(&target) { let target_name = names.get(&target).cloned().unwrap_or_default(); target_mailbox.lock().unwrap_or_else(|e| e.into_inner()).push_back(Command::Clear { target, target_name, item, max_count, feedback: Some(CommandReply::console(capture.as_ref())) }); } } },
                          commands::Action::Give { targets, item, count, item_name, components } => { for target in targets { if let Some((_, target_mailbox, _)) = mailboxes.get(&target) { let target_name = names.get(&target).cloned().unwrap_or_default(); target_mailbox.lock().unwrap_or_else(|e| e.into_inner()).push_back(Command::Give { target, target_name, item, count, item_name: item_name.clone(), components: components.clone(), feedback: Some(CommandReply::console(capture.as_ref())) }); } } },
                          commands::Action::Experience { operation, targets, amount, unit } => { for target in targets { if let Some((_, target_mailbox, _)) = mailboxes.get(&target) { let target_name = names.get(&target).cloned().unwrap_or_default(); target_mailbox.lock().unwrap_or_else(|e| e.into_inner()).push_back(Command::Experience { target, target_name, operation, amount, unit, feedback: Some(CommandReply::console(capture.as_ref())) }); } } },
                          commands::Action::SummonCrystal { pos, dimension } => {
                              let chunk = ferrite_region::ChunkPos((pos[0].floor() as i32) >> 4, (pos[2].floor() as i32) >> 4);
                              if worlds.owner(dimension, chunk).is_some() {
                                  worlds.schedule_at_chunk(dimension, chunk, move |region| { region.summon_end_crystal(pos); });
                              } else {
                                  tracing::warn!("summon end crystal target chunk is not loaded");
                              }
                          }
                          commands::Action::Summon { kind, pos, no_ai } => {
                              let chunk = ferrite_region::ChunkPos((pos[0].floor() as i32) >> 4, (pos[2].floor() as i32) >> 4);
                              if worlds.owner(runtime.dimension, chunk).is_some() {
                                  let hard = command_state.lock().unwrap_or_else(|e| e.into_inner()).difficulty == 3;
                                  worlds.schedule_at_chunk(runtime.dimension, chunk, move |region| { region.summon_with_difficulty(kind, pos, no_ai, hard); });
                                  say(&format!("Summoned new {}", kind.display_name()));
                              } else {
                                  tracing::warn!("summon target chunk is not loaded");
                              }
                          },
                          commands::Action::SummonEntity { entity, pos, dimension, nbt } => {
                              let label = summon_display_name(&entity);
                              let hard = command_state.lock().unwrap_or_else(|e| e.into_inner()).difficulty == 3;
                              if summon_entity_in_difficulty(&worlds, WorldId::Vanilla(dimension), entity, pos, nbt, None, hard) {
                                  say(&format!("Summoned new {label}"));
                              } else {
                                  tracing::warn!("summon target chunk is not loaded");
                              }
                          },
                          commands::Action::SummonChain { kind, pos, uuid: summoned, dimension } => {
                              let hard = command_state.lock().unwrap_or_else(|e| e.into_inner()).difficulty == 3;
                              if !summon_chain_in_difficulty(&worlds, WorldId::Vanilla(dimension), kind, pos, summoned, hard) {
                                  command_state.lock().unwrap_or_else(|e| e.into_inner()).entities.lock().unwrap_or_else(|e| e.into_inner()).forget(summoned);
                                  tracing::warn!("summon target chunk is not loaded");
                              }
                          },
                          commands::Action::SummonEntityChain { entity, pos, uuid: summoned, dimension } => {
                              let hard = command_state.lock().unwrap_or_else(|e| e.into_inner()).difficulty == 3;
                              if !summon_entity_in_difficulty(&worlds, WorldId::Vanilla(dimension), entity, pos, ferrite_nbt::Compound::new(), Some(summoned), hard) {
                                  command_state.lock().unwrap_or_else(|e| e.into_inner()).entities.lock().unwrap_or_else(|e| e.into_inner()).forget(summoned);
                                  tracing::warn!("summon target chunk is not loaded");
                              }
                          },
                          commands::Action::Enchant { targets, enchantment, level } => { for target in targets { if let Some((_, target_mailbox, _)) = mailboxes.get(&target) { let target_name = names.get(&target).cloned().unwrap_or_default(); target_mailbox.lock().unwrap_or_else(|e| e.into_inner()).push_back(Command::Enchant { target, target_name, enchantment: enchantment.clone(), level, feedback: Some(CommandReply::console(capture.as_ref())) }); } } },
                          other => { if runtime.apply(other).await { stop = true; } }
                      }}
                      let _ = complete.send(result.map(|_| stop));
                  },
                  GameMessage::Shutdown{complete}=>{let _=stop_tx.send(true);if let Some(world) = &entity_world { let clock = command_state.lock().unwrap_or_else(|e| e.into_inner()).world_clock(); if let Err(error) = anvil::write_clock(world, &clock) { tracing::error!(%error, "could not save world time and weather"); } let level = command_state.lock().unwrap_or_else(|e| e.into_inner()).difficulty; if let Err(error) = anvil::write_difficulty(world, level) { tracing::error!(%error, "could not save difficulty"); }
                         if let Err(error) = command_save::save_spawn_and_state(world, &command_state.lock().unwrap_or_else(|e| e.into_inner())) { tracing::error!(%error, "could not save command state"); } }let (ack_tx,ack_rx)=oneshot::channel();worlds.schedule_global(move |g|{g.shutdown();let _=ack_tx.send(());});let _=ack_rx.await;let mut stopped = worlds.shutdown(); for shutdown in stopped.values_mut() { for region in &mut shutdown.regions { for player in region.players.values_mut() { player.save_on_exit(); } } } while let Ok(signal) = signals.try_recv() { if let Signal::Transfer { mut player, .. } | Signal::ChangeDimension { mut player, .. } = signal { player.save_on_exit(); } }let mut result = runtime_persist::persist_shutdown(stopped, entity_world.as_deref(), &dimensions, &runtime_world_catalog).await; if let Some(source) = &source && !Arc::ptr_eq(source, dimensions.source(Dimension::Overworld)) && let Err(error) = source.flush_all().await { let error = format!("failed to save world chunks during shutdown: {error:#}"); result = Err(match result { Err(previous) => format!("{previous}; {error}"), Ok(()) => error }); }
                    if let Some(lists) = &admin { flush_admin(lists); }
                    let _=complete.send(result);break;}
                 }},
                 _tick = clock.tick() => {
                     locator_ticks = locator_ticks.wrapping_add(1);
                     let _timer = CoordinatorTimer::new(2);
                             let mut laps = Laps(std::time::Instant::now());
                     let _head = CoordinatorTimer::new(3);
                     let advance_time = game_rules.lock().unwrap_or_else(|e| e.into_inner()).get_bool("advance_time").unwrap_or(true);
                     let advance_weather = game_rules.lock().unwrap_or_else(|e| e.into_inner()).get_bool("advance_weather").unwrap_or(true);
                     let (tick_control, due, idle, weather_events, time_pkt) = {
                         let mut game = command_state.lock().unwrap_or_else(|e| e.into_inner());
                         let tick_control = game.more.tick.clone();
                         let target_rate = tick_control.effective_rate();
                         if (target_rate - applied_rate).abs() > f32::EPSILON {
                             applied_rate = target_rate;
                             let period = std::time::Duration::from_secs_f64(1.0 / f64::from(target_rate));
                             worlds.set_period(period);
                             clock = tokio::time::interval(period);
                             clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                         }
                         let runs = tick_control.begin_game_tick();
                         game.advance_weather = advance_weather;
                         let due = if runs { game.tick(advance_time) } else { Vec::new() };
                         for uuid in active_players.drain() {
                             game.touch(uuid);
                         }
                         let idle = game.take_idle_players();
                         let refresh = game.game_time % 100 == 0;
                         let weather_events = game.weather_events(refresh);
                         let time_pkt = if game.game_time % 20 == 0 && !online.is_empty() {
                             Some(set_time_packet(&game))
                         } else {
                             None
                         };
                         (tick_control, due, idle, weather_events, time_pkt)
                     };
                     if let Some((tps, mspt)) = tick_control.take_sprint_report() {
                         let text = commands::Feedback::new("commands.tick.sprint.report", vec![format!("{tps:.0}"), format!("{mspt:.2}")]).text;
                         for player in online.values() { chat(&player.outbound, &text); }
                     }
        laps.lap("head");
                     if lighting_pool_enabled {
                         for dimension in Dimension::ALL {
                             dimensions.source(dimension).kick_pending_relight(lighting_workers);
                         }
                     }
                     drop(_head);
                     for (event, value) in weather_events {
                         let bytes = game::packet(&GameEvent { event, value });
                         for player in online.values() { let _ = player.outbound.send(bytes.clone()); }
                     }
                     if let Some(pkt) = time_pkt {
                         let bytes = game::packet(&pkt);
                         for player in online.values() { let _ = player.outbound.send(bytes.clone()); }
                     }
        laps.lap("game_tick");
                     {
                         let _t = CoordinatorTimer::new(4);
                         let locator_disabled = !game_rules
                             .lock()
                             .unwrap_or_else(|e| e.into_inner())
                             .get_bool("locator_bar")
                             .unwrap_or(true);
                         let (locator_dirty, wp_rev) = {
                             let hidden = waypoints::HEAD_HIDDEN.lock().unwrap_or_else(|e| e.into_inner());
                             let game = command_state.lock().unwrap_or_else(|e| e.into_inner());
                             let wp_rev = game.more.waypoints_rev;
                             let dirty = match &last_locator_state {
                                 Some((sp, wp, prev_hidden, had_extra, prev_disabled)) => {
                                     *sp != online_spatial_rev
                                         || *wp != wp_rev
                                         || *prev_hidden != *hidden
                                         || *had_extra
                                         || *prev_disabled != locator_disabled
                                 }
                                 None => !online.is_empty(),
                             };
                             (dirty, wp_rev)
                         };
                         if locator_dirty
                             && locator_ticks.is_multiple_of(waypoints::update_interval(online.len()))
                         {
                             let hidden = waypoints::HEAD_HIDDEN.lock().unwrap_or_else(|e| e.into_inner()).clone();
                             let (styles, spectators, ranges, extra) = {
                                 let game = command_state.lock().unwrap_or_else(|e| e.into_inner());
                                 let index = game.entities.lock().unwrap_or_else(|e| e.into_inner());
                                 (
                                     game.more.waypoints.clone(),
                                     game.more.spectators.clone(),
                                     online
                                         .keys()
                                         .map(|uuid| (*uuid, waypoints::player_ranges(&game.more.attributes, *uuid, hidden.contains(uuid))))
                                         .collect::<HashMap<_, _>>(),
                                     waypoints::non_player_transmitters(&game.more.attributes, &index, |uuid| online.contains_key(uuid)),
                                 )
                             };
                             let had_extra = !extra.is_empty();
                             let locator_online: HashMap<Uuid, commands::OnlinePlayer> = online
                                  .iter()
                                  .map(|(&uuid, p)| {
                                      (
                                          uuid,
                                          commands::OnlinePlayer {
                                              name: String::new(),
                                              entity: p.entity,
                                              outbound: p.outbound.clone(),
                                              pos: p.pos,
                                              yaw: p.yaw,
                                              pitch: p.pitch,
                                              dimension: p.dimension,
                                              view: p.view,
                                          },
                                      )
                                  })
                                  .collect();
                              locator.submit((locator_online, styles, spectators, ranges, extra, locator_disabled));
                             last_locator_state = Some((online_spatial_rev, wp_rev, hidden, had_extra, locator_disabled));
                         }
                     }
        laps.lap("locator");
                     {
                         let _t = CoordinatorTimer::new(5);
                         let adv_rev = command_state.lock().unwrap_or_else(|e| e.into_inner()).more.advancements_rev;
                         if last_adv_state != Some((online_membership_rev, adv_rev)) && (!online.is_empty() || last_adv_state.is_some()) {
                             let owned = command_state.lock().unwrap_or_else(|e| e.into_inner()).more.advancements.clone();
                             advancement_worker.submit((online.clone(), owned));
                             last_adv_state = Some((online_membership_rev, adv_rev));
                         }
                         let announce_advancements = game_rules
                             .lock()
                             .unwrap_or_else(|e| e.into_inner())
                             .get_bool("show_advancement_messages")
                             .unwrap_or(true);
                         while let Ok((who, id)) = completed_rx.try_recv() {
                             let reward_recipes = recipe_unlock::reward_recipes(&id);
                             if !reward_recipes.is_empty() {
                                 let mut game = command_state.lock().unwrap_or_else(|e| e.into_inner());
                                 let entry = game.more.recipes.entry(who).or_default();
                                 let before = entry.len();
                                 entry.extend(reward_recipes);
                                 if entry.len() != before {
                                     game.more.recipes_rev = game.more.recipes_rev.wrapping_add(1);
                                 }
                             }
                             let points = recipe_unlock::reward_experience(&id);
                             if points > 0 && let Some((_, mailbox, _)) = mailboxes.get(&who) { mailbox.lock().unwrap_or_else(|e| e.into_inner()).push_back(Command::Experience { target: who, target_name: online.get(&who).map(|p| p.name.clone()).unwrap_or_default(), operation: commands::XpOperation::Add, amount: points, unit: commands::XpUnit::Points, feedback: None }); }
                             let Some(name) = online.get(&who).map(|p| p.name.clone()) else { continue };
                             // Loot and function rewards run as console commands aimed at the player.
                             for command in recipe_unlock::reward_commands(&id, &name) { let (complete, _unused) = oneshot::channel(); let _ = event_tx.send(GameMessage::Console { command, complete }); }
                             if announce_advancements && let Some(comp) = advancement_packets::announcement_component(&name, &id) { let pkt = game::packet(&SystemChat { content: comp, overlay: false }); for player in online.values() { let _ = player.outbound.send(pkt.clone()); } }
                         }
                     }
        laps.lap("recipes");
                     {
                         let kills = if recipe_unlock::ready() { std::mem::take(&mut *recipe_unlock::KILLS.lock().unwrap_or_else(|e| e.into_inner())) } else { Vec::new() };
                         if !kills.is_empty() {
                             let mut game = command_state.lock().unwrap_or_else(|e| e.into_inner());
                             let mut changed = false;
                             for (who, kind) in kills {
                                 let entry = game.more.advancements.entry(who).or_default();
                                 let before = entry.len();
                                 entry.extend(recipe_unlock::criteria_for_kill(kind));
                                 changed |= entry.len() != before;
                             }
                             if changed { game.more.advancements_rev = game.more.advancements_rev.wrapping_add(1); }
                         }
                     }
                     {
                         let bred = if recipe_unlock::ready() { std::mem::take(&mut *recipe_unlock::BRED.lock().unwrap_or_else(|e| e.into_inner())) } else { Vec::new() };
                         if !bred.is_empty() {
                             let mut game = command_state.lock().unwrap_or_else(|e| e.into_inner());
                             let mut changed = false;
                             for (who, child) in bred {
                                 let entry = game.more.advancements.entry(who).or_default();
                                 let before = entry.len();
                                 entry.extend(recipe_unlock::criteria_for_bred(child));
                                 changed |= entry.len() != before;
                             }
                             if changed { game.more.advancements_rev = game.more.advancements_rev.wrapping_add(1); }
                         }
                     }
                     {
                         let tamed = if recipe_unlock::ready() { std::mem::take(&mut *recipe_unlock::TAMED.lock().unwrap_or_else(|e| e.into_inner())) } else { Vec::new() };
                         if !tamed.is_empty() {
                             let mut game = command_state.lock().unwrap_or_else(|e| e.into_inner());
                             let mut changed = false;
                             for (who, kind, variant) in tamed {
                                 let entry = game.more.advancements.entry(who).or_default();
                                 let before = entry.len();
                                 entry.extend(recipe_unlock::criteria_for_tamed(kind, variant));
                                 changed |= entry.len() != before;
                             }
                             if changed { game.more.advancements_rev = game.more.advancements_rev.wrapping_add(1); }
                         }
                     }
                     {
                         let used = if recipe_unlock::ready() { std::mem::take(&mut *recipe_unlock::USED_ON_BLOCK.lock().unwrap_or_else(|e| e.into_inner())) } else { Vec::new() };
                         if !used.is_empty() {
                             let mut game = command_state.lock().unwrap_or_else(|e| e.into_inner());
                             let mut changed = false;
                             for record in used {
                                 let entry = game.more.advancements.entry(record.player).or_default();
                                 let before = entry.len();
                                 entry.extend(recipe_unlock::criteria_for_used(&record));
                                 changed |= entry.len() != before;
                             }
                             if changed { game.more.advancements_rev = game.more.advancements_rev.wrapping_add(1); }
                         }
                     }
                     {
                         let eaten = if recipe_unlock::ready() { std::mem::take(&mut *recipe_unlock::CONSUMED.lock().unwrap_or_else(|e| e.into_inner())) } else { Vec::new() };
                         if !eaten.is_empty() {
                             let mut game = command_state.lock().unwrap_or_else(|e| e.into_inner());
                             let mut changed = false;
                             for (who, item) in eaten {
                                 let entry = game.more.advancements.entry(who).or_default();
                                 let before = entry.len();
                                 entry.extend(recipe_unlock::criteria_for_consumed(item));
                                 changed |= entry.len() != before;
                             }
                             if changed { game.more.advancements_rev = game.more.advancements_rev.wrapping_add(1); }
                         }
                     }
                     {
                         let events = if recipe_unlock::ready() { std::mem::take(&mut *recipe_unlock::EVENTS.lock().unwrap_or_else(|e| e.into_inner())) } else { Vec::new() };
                         if !events.is_empty() {
                             let mut game = command_state.lock().unwrap_or_else(|e| e.into_inner());
                             let mut changed = false;
                             for (who, event) in events {
                                 let entry = game.more.advancements.entry(who).or_default();
                                 let before = entry.len();
                                 entry.extend(recipe_unlock::criteria_for_event(&event));
                                 changed |= entry.len() != before;
                             }
                             if changed { game.more.advancements_rev = game.more.advancements_rev.wrapping_add(1); }
                         }
                         let placed = if recipe_unlock::ready() { std::mem::take(&mut *recipe_unlock::PLACED.lock().unwrap_or_else(|e| e.into_inner())) } else { Vec::new() };
                         if !placed.is_empty() {
                             let mut game = command_state.lock().unwrap_or_else(|e| e.into_inner());
                             let mut changed = false;
                             for record in placed {
                                 let entry = game.more.advancements.entry(record.player).or_default();
                                 let before = entry.len();
                                 entry.extend(recipe_unlock::criteria_for_placed(&record));
                                 changed |= entry.len() != before;
                             }
                             if changed { game.more.advancements_rev = game.more.advancements_rev.wrapping_add(1); }
                         }
                     }
                     {
                         let biomes = if recipe_unlock::ready() { std::mem::take(&mut *recipe_unlock::BIOMES.lock().unwrap_or_else(|e| e.into_inner())) } else { Vec::new() };
                         if !biomes.is_empty() {
                             let mut game = command_state.lock().unwrap_or_else(|e| e.into_inner());
                             let mut changed = false;
                             for (who, biome) in biomes {
                                 let entry = game.more.advancements.entry(who).or_default();
                                 let before = entry.len();
                                 entry.extend(recipe_unlock::criteria_for_biome(&biome));
                                 changed |= entry.len() != before;
                             }
                             if changed { game.more.advancements_rev = game.more.advancements_rev.wrapping_add(1); }
                         }
                     }
                     {
                         let blocks = if recipe_unlock::ready() { std::mem::take(&mut *recipe_unlock::BLOCKS.lock().unwrap_or_else(|e| e.into_inner())) } else { Vec::new() };
                         if !blocks.is_empty() {
                             let mut game = command_state.lock().unwrap_or_else(|e| e.into_inner());
                             let mut changed = false;
                             for record in blocks {
                                 let entry = game.more.advancements.entry(record.player).or_default();
                                 let before = entry.len();
                                 entry.extend(recipe_unlock::criteria_for_block(&record));
                                 changed |= entry.len() != before;
                             }
                             if changed { game.more.advancements_rev = game.more.advancements_rev.wrapping_add(1); }
                         }
                     }
                     {
                         let crafted = if recipe_unlock::ready() { std::mem::take(&mut *recipe_unlock::CRAFTED.lock().unwrap_or_else(|e| e.into_inner())) } else { Vec::new() };
                         if !crafted.is_empty() {
                             let mut game = command_state.lock().unwrap_or_else(|e| e.into_inner());
                             let mut changed = false;
                             for (who, recipe) in crafted {
                                 let entry = game.more.advancements.entry(who).or_default();
                                 let before = entry.len();
                                 entry.extend(recipe_unlock::criteria_for_crafted(&recipe));
                                 changed |= entry.len() != before;
                             }
                             if changed { game.more.advancements_rev = game.more.advancements_rev.wrapping_add(1); }
                         }
                     }
        laps.lap("drains");
                     let _scan = CoordinatorTimer::new(7);
                     scan_tick = scan_tick.wrapping_add(1);
                     if scan_tick.is_multiple_of(20) && recipe_unlock::ready() {
                         for (_, mailbox, _) in mailboxes.values() { mailbox.lock().unwrap_or_else(|e| e.into_inner()).push_back(Command::ScanInventory); }
                         let held = recipe_unlock::HELD.lock().unwrap_or_else(|e| e.into_inner()).clone();
                         let mut game = command_state.lock().unwrap_or_else(|e| e.into_inner());
                         let tick_criteria = recipe_unlock::criteria_for_tick();
                         let effects = recipe_unlock::EFFECTS.lock().unwrap_or_else(|e| e.into_inner()).clone();
                         let mut adv_changed = false;
                         let mut rec_changed = false;
                         for uuid in online.keys() {
                             if let Some(items) = held.get(uuid).filter(|items| last_held.get(uuid) != Some(*items)) {
                                 last_held.insert(*uuid, items.clone());
                                 let recipes_entry = game.more.recipes.entry(*uuid).or_default();
                                 let rec_before = recipes_entry.len();
                                 recipe_unlock::apply(items, recipes_entry);
                                 rec_changed |= recipes_entry.len() != rec_before;
                                 let adv_entry = game.more.advancements.entry(*uuid).or_default();
                                 let adv_before = adv_entry.len();
                                 adv_entry.extend(recipe_unlock::criteria_for(items));
                                 adv_changed |= adv_entry.len() != adv_before;
                             }
                             if let Some(active) = effects.get(uuid).filter(|active| !active.is_empty()) {
                                 let adv_entry = game.more.advancements.entry(*uuid).or_default();
                                 let adv_before = adv_entry.len();
                                 adv_entry.extend(recipe_unlock::criteria_for_effects(active));
                                 adv_changed |= adv_entry.len() != adv_before;
                             }
                             if !tick_criteria.is_empty() {
                                 let adv_entry = game.more.advancements.entry(*uuid).or_default();
                                 let adv_before = adv_entry.len();
                                 adv_entry.extend(tick_criteria.iter().cloned());
                                 adv_changed |= adv_entry.len() != adv_before;
                             }
                         }
                         if adv_changed { game.more.advancements_rev = game.more.advancements_rev.wrapping_add(1); }
                         if rec_changed { game.more.recipes_rev = game.more.recipes_rev.wrapping_add(1); }
                     }
        laps.lap("advancement");
                     {
                         let _t = CoordinatorTimer::new(6);
                         // `Player#discoverRecipe`/`undiscoverRecipe` changes reach the book here,
                         // where the per-player recipe set lives.
                         let discovery = recipe_packets::take_discovery();
                         let submit = {
                             let mut game = command_state.lock().unwrap_or_else(|e| e.into_inner());
                             if !discovery.is_empty() {
                                 let mut changed = false;
                                 for (who, id, discover) in discovery {
                                     let recipes = game.more.recipes.entry(who).or_default();
                                     changed |= if discover { recipes.insert(id) } else { recipes.remove(&id) };
                                 }
                                 if changed {
                                     game.more.recipes_rev = game.more.recipes_rev.wrapping_add(1);
                                 }
                             }
                             let rec_rev = game.more.recipes_rev;
                             if last_rec_state != Some((online_membership_rev, rec_rev))
                                 && (!online.is_empty() || last_rec_state.is_some())
                             {
                                 last_rec_state = Some((online_membership_rev, rec_rev));
                                 Some((
                                     if game.more.recipes.is_empty() {
                                         Default::default()
                                     } else {
                                         game.more.recipes.clone()
                                     },
                                     if game.more.recipe_settings.is_empty() {
                                         Default::default()
                                     } else {
                                         game.more.recipe_settings.clone()
                                     },
                                 ))
                             } else {
                                 None
                             }
                         };
                         if let Some((owned, recipe_settings)) = submit {
                             recipe_worker.submit((online.clone(), owned, recipe_settings));
                         }
                     }
        laps.lap("scan");
                     drop(_scan);
                     let _ride = CoordinatorTimer::new(8);
                     let ride_steps = {
                         // Plan forgets rides for entities this world does not know, so in
                         // tests it must not run while another test is using the shared table.
                         #[cfg(test)]
                         let _turn = ride::test_turn();
                         ride::plan(&command_state.lock().unwrap_or_else(|e| e.into_inner()))
                     };
                     for step in ride_steps {
                         match step {
                             ride::Step::Move { rider, rider_is_player, rider_pos, rider_rot, dimension, to } => {
                                 if rider_is_player {
                                     if let Some((_, mailbox, _)) = mailboxes.get(&rider) {
                                         mailbox.lock().unwrap_or_else(|e| e.into_inner()).push_back(Command::Teleport { pos: to, yaw: None, pitch: None });
                                     }
                                 } else {
                                     let chunk = ChunkPos((rider_pos[0].floor() as i32) >> 4, (rider_pos[2].floor() as i32) >> 4);
                                     if worlds.owner(dimension, chunk).is_some() {
                                         worlds.schedule_at_chunk(dimension, chunk, move |region| { region.teleport_entity(rider, to, rider_rot.0, rider_rot.1); });
                                     }
                                 }
                             }
                             ride::Step::Detach { vehicle } => {
                                 let packet = ride::passengers_packet(&command_state.lock().unwrap_or_else(|e| e.into_inner()), &online, vehicle);
                                 if let Some(bytes) = packet {
                                     for player in online.values() { let _ = player.outbound.send(Outbound::Packet(bytes.clone().into())); }
                                 }
                             }
                         }
                     }
        laps.lap("ride");
                     drop(_ride);
                     let _rest = CoordinatorTimer::new(9);
                     if let Some(plugins) = &settings.plugins {
                         if let Err(error) = plugins.tick() {
                             tracing::warn!(%error, "plugin tick failed");
                         }
                         // Paper's / Folia's region scheduler: run each due task on the thread owning its chunk.
                         for task in plugins.take_region_tasks() {
                             let target = if task.world == crate::game::plugin_types::default_world_id().to_string() {
                                 WorldId::Vanilla(Dimension::Overworld)
                             } else if let Some(dimension) = Dimension::from_key(&task.world) {
                                 WorldId::Vanilla(dimension)
                             } else if let Ok(uuid) = Uuid::parse_str(&task.world) {
                                 WorldId::Runtime(uuid)
                             } else {
                                 tracing::debug!(world = %task.world, "plugin region task for an unknown world");
                                 continue;
                             };
                             if !worlds.schedulers.contains_key(&target) {
                                 tracing::debug!(world = %task.world, "plugin region task for an unloaded world");
                                 continue;
                             }
                             let chunk = ChunkPos(task.chunk_x, task.chunk_z);
                             let plugins = Arc::clone(plugins);
                             worlds.schedule_at_world_chunk(target, chunk, move |_| {
                                 if let Err(error) = plugins.run_region_task(task) {
                                     tracing::warn!(%error, "plugin region task failed");
                                 }
                             });
                         }
                         // Paper's entity scheduler: the only entities plugins hold are players, whose
                         // mailbox is drained by whichever region owns them, hand-offs included.
                         for task in plugins.take_entity_tasks() {
                             route_entity_task(task, &mailboxes);
                         }
                     }
                     for uuid in idle { if let Some((_, _, outbound)) = mailboxes.get(&uuid) { let _ = outbound.send(Outbound::Disconnect(commands::Feedback::new("multiplayer.disconnect.idling", vec![]).text)); } }
                     for function in due {
                         let (complete, _unused) = oneshot::channel();
                         let _ = event_tx.send(GameMessage::Console {
                             command: format!("function {function}"),
                             complete,
                         });
                     }

                     // Vanilla runs `minecraft:load` once at startup and `minecraft:tick` every
                     // tick. Both go through the console command path so their actions
                     // (setblock, say, ...) are applied like any other command.
                     let tags: &[&str] = if load_ran {
                         &[functions::TICK_TAG]
                     } else {
                         load_ran = true;
                         &[functions::LOAD_TAG, functions::TICK_TAG]
                     };
                     for tag in tags {
                         let known = command_state
                             .lock()
                             .unwrap()
                             .functions
                             .tag(tag)
                             .is_some_and(|functions| !functions.is_empty());
                         if !known {
                             continue;
                         }
                         let (complete, _unused) = oneshot::channel();
                         let _ = event_tx.send(GameMessage::Console {
                             command: format!("function #{tag}"),
                             complete,
                         });
                    }
                 }
                 _=autosave.tick(), if saving_enabled => {
                     if let Some(world) = &entity_world {
                         let clock = command_state.lock().unwrap_or_else(|e| e.into_inner()).world_clock();
                         if let Err(error) = anvil::write_clock(world, &clock) {
                             tracing::error!(%error, "could not save world time and weather");
                         }
                         let level = command_state.lock().unwrap_or_else(|e| e.into_inner()).difficulty;
                         if let Err(error) = anvil::write_difficulty(world, level) {
                             tracing::error!(%error, "could not save difficulty");
                         }
                         if let Err(error) = command_save::save_spawn_and_state(world, &command_state.lock().unwrap_or_else(|e| e.into_inner())) {
                             tracing::error!(%error, "could not save command state");
                         }
                     }
                     let mut flushed = std::collections::BTreeSet::new();
                     for dim in Dimension::ALL {
                         let dim_source = dimensions.source(dim);
                         if flushed.insert(Arc::as_ptr(dim_source) as usize)
                             && let Err(error) = dim_source.flush_all().await
                         {
                             tracing::error!(%error, dimension = ?dim, "autosave failed");
                         }
                     }
                     if let Some(source) = &source
                         && flushed.insert(Arc::as_ptr(source) as usize)
                         && let Err(error) = source.flush_all().await
                     {
                         tracing::error!(%error, "autosave failed");
                     }
                     if let Some(lists) = &admin {
                         let lists = Arc::clone(lists);
                         tokio::spawn(async move {
                             let _ = tokio::task::spawn_blocking(move || flush_admin(&lists)).await;
                         });
                     }
                     if entity_world.is_some() || settings.playerdata.is_some() {
                         let held: Vec<_> = holds.keys().copied().collect();
                         let mut player_save_regions = HashSet::new();
                         for (world, chunk) in held {
                             let save_players = worlds
                                 .owner_world(world, chunk)
                                 .is_some_and(|owner| player_save_regions.insert((world, owner)));
                             let signals = signal_tx.clone();
                             worlds.schedule_at_world_chunk(world, chunk, move |region| {
                                 if save_players {
                                     for player in region.players.values() {
                                         player.save_player_data();
                                     }
                                 }
                                 let entities = region.snapshot_chunk_entities(chunk);
                                 let _ = signals.send(Signal::SaveEntities {
                                     world,
                                     chunk,
                                     entities,
                                 });
                             });
                         }
                     }
                 },
                 command = async { match plugin_commands.as_mut() { Some(commands) => commands.recv().await, None => std::future::pending().await } }, if plugin_commands.is_some() => {
                     match command {
                         // Chat attribution lives on the global region, so display names go there.
                         Some(crate::game::plugin_types::PlayerCommand::DisplayName { player, component_json }) => {
                             let name = component_json.as_deref().map(json_text);
                             worlds.schedule_global(move |g| g.set_display_name(player, name));
                         }
                         // A plugin-made chat command is the player's own: it takes the same path as one
                         // typed in the chat box, so it runs with the permission that player has.
                         Some(crate::game::plugin_types::PlayerCommand::Chat { player, message }) => {
                            if let Some((session, _, _)) = mailboxes.get(&player) {
                                let _ = event_tx.send(GameMessage::Input { session: *session, uuid: player, packet: ServerboundPlay::ChatCommand(ServerboundChatCommand { command: message }) });
                            }
                        }
                         Some(crate::game::plugin_types::PlayerCommand::UpdateCommands { player }) => {
                            if let (Some(registry), Some(op)) = (&parser_registry, online.get(&player)) {
                                let (actions, _) = mpsc::unbounded_channel();
                                let permission = *permissions.get(&player).unwrap_or(&0);
                                let source_for = commands::Source { permission, origin: op.pos, yaw: op.yaw, pitch: op.pitch, uuid: Some(player), name: Some(op.name.clone()), anchor: ferrite_command::EntityAnchor::Feet, dimension: op.dimension, world: source.clone(), admin: admin.clone(), state: command_state.clone(), actions, tree: Some(Arc::clone(&command_tree)), function_depth: 0 };
                                if let Ok(tree) = command_tree.serialize_commands(&source_for, registry) {
                                    let mut packet = Vec::new();
                                    VarInt(16).encode(&mut packet);
                                    packet.extend(tree.body);
                                    let _ = op.outbound.send(Outbound::Packet(packet.into()));
                                }
                            }
                        }
                         Some(crate::game::plugin_types::PlayerCommand::SpawnEntity { world, owner, center, kind, block, velocity, uuid }) => {
                            let target = if world == crate::game::plugin_types::default_world_id() { WorldId::Vanilla(Dimension::Overworld) } else { WorldId::Runtime(world) };
                            let chunk = ChunkPos((center[0].floor() as i32) >> 4, (center[2].floor() as i32) >> 4);
                            if worlds.owner_world(target, chunk).is_some() {
                                worlds.schedule_at_world_chunk(target, chunk, move |r| { r.plugin_spawn(center, &kind, block.as_deref(), velocity, uuid, owner); });
                            }
                        }
                         Some(crate::game::plugin_types::PlayerCommand::SetBlock { world, position, material }) => {
                            if let (Some((target, _, source)), Some(state)) = (travel_target(world, &dimensions, &runtime_world_catalog), ferrite_data::blocks::default_state(&material)) {
                                match source.set_block(position[0], position[1], position[2], u32::from(state)) {
                                    Ok(()) => {
                                        let update = ferrite_net::game::packet(&ferrite_protocol::packets::play::BlockUpdate {
                                            location: ferrite_protocol::types::BlockPos::new(position[0], position[1], position[2]).pack(),
                                            block_state: ferrite_protocol::VarInt(i32::from(state)),
                                        });
                                        region::broadcast_tracked_chunk(&tracking.lock().unwrap_or_else(|e| e.into_inner()), target, (position[0].div_euclid(16), position[2].div_euclid(16)), &update);
                                    }
                                    Err(error) => tracing::warn!(?position, %error, "plugin block write into a runtime world failed"),
                                }
                            }
                        }
                         Some(crate::game::plugin_types::PlayerCommand::SpawnSnapshot { world, snbt, uuid, pos, yaw }) => {
                            let target = if world == crate::game::plugin_types::default_world_id() { WorldId::Vanilla(Dimension::Overworld) } else { WorldId::Runtime(world) };
                            let chunk = ChunkPos((pos[0].floor() as i32) >> 4, (pos[2].floor() as i32) >> 4);
                            if worlds.owner_world(target, chunk).is_some() {
                                worlds.schedule_at_world_chunk(target, chunk, move |r| { r.plugin_spawn_snapshot(&snbt, uuid, pos, yaw); });
                            }
                        }
                         Some(crate::game::plugin_types::PlayerCommand::EntityOp { .. }) => {}
                         Some(crate::game::plugin_types::PlayerCommand::DropItem { center, item, amount, natural, uuid }) => {
                            let chunk = ChunkPos((center[0].floor() as i32) >> 4, (center[2].floor() as i32) >> 4);
                            if worlds.owner(Dimension::Overworld, chunk).is_some() {
                                worlds.schedule_at_chunk(Dimension::Overworld, chunk, move |r| r.drop_item(center, &item, amount, natural, uuid));
                            }
                        }
                         Some(crate::game::plugin_types::PlayerCommand::Explosion { world, center, power, fire, breaks }) => {
                            let target = if world == crate::game::plugin_types::default_world_id() { WorldId::Vanilla(Dimension::Overworld) } else { WorldId::Runtime(world) };
                            let chunk = ChunkPos((center[0].floor() as i32) >> 4, (center[2].floor() as i32) >> 4);
                            if worlds.owner_world(target, chunk).is_some() {
                                worlds.schedule_at_world_chunk(target, chunk, move |r| r.queued_explosions.push((center, power, fire, breaks)));
                            }
                        }
                         Some(crate::game::plugin_types::PlayerCommand::RideChanged { vehicle }) => {
                            let packet = ride::passengers_packet(&command_state.lock().unwrap_or_else(|e| e.into_inner()), &online, vehicle);
                            if let Some(bytes) = packet {
                                for player in online.values() { let _ = player.outbound.send(Outbound::Packet(bytes.clone().into())); }
                            }
                        }
                         Some(crate::game::plugin_types::PlayerCommand::Lightning { center }) => {
                            worlds.schedule_global(move |g| g.plugin_lightning(center));
                        }
                         Some(crate::game::plugin_types::PlayerCommand::Visibility { viewer, target, hidden }) => {
                            worlds.schedule_global(move |g| g.set_hidden(viewer, target, hidden));
                        }
                         Some(crate::game::plugin_types::PlayerCommand::SetWorldTime { time }) => {
                            let pkt = {
                                let mut game = command_state.lock().unwrap_or_else(|e| e.into_inner());
                                game.clock_time = time.max(0);
                                set_time_packet(&game)
                            };
                            let bytes = game::packet(&pkt);
                            for player in online.values() {
                                let _ = player.outbound.send(bytes.clone());
                            }
                        }
                         Some(crate::game::plugin_types::PlayerCommand::SetWorldWeather { rain, thunder, duration }) => {
                            let events = {
                                let mut game = command_state.lock().unwrap_or_else(|e| e.into_inner());
                                game.weather = if thunder {
                                    commands::Weather::Thunder
                                } else if rain {
                                    commands::Weather::Rain
                                } else {
                                    commands::Weather::Clear
                                };
                                let dur = duration.max(1);
                                game.weather_duration = dur;
                                game.rain_duration = if rain || thunder { dur } else { 0 };
                                game.thunder_duration = if thunder { dur } else { 0 };
                                game.weather_events(true)
                            };
                            for (event, value) in events {
                                let bytes = game::packet(&GameEvent { event, value });
                                for player in online.values() {
                                    let _ = player.outbound.send(bytes.clone());
                                }
                            }
                        }
                         Some(crate::game::plugin_types::PlayerCommand::Broadcast { message }) => {
                            let bytes = game::packet(&SystemChat {
                                content: ferrite_protocol::types::PlainText(message),
                                overlay: false,
                            });
                            for player in online.values() {
                                let _ = player.outbound.send(bytes.clone());
                            }
                        }
                        Some(command) => route_plugin_command(command, &mailboxes, &mut permissions, &|world| travel_target(world, &dimensions, &runtime_world_catalog), &command_state, settings.state_provider.as_deref()),
                         None => plugin_commands = None,
                     }
                 },
                }
    }
}
/// A resolved travel destination: the world identity, its dimension rules and its chunk source.
type TravelTarget = (WorldId, Dimension, Arc<anvil::AnvilChunkSource>);

/// Resolves a plugin world UUID to a world that is currently loaded: the default world is the
/// vanilla overworld, anything else must be a live runtime world.
fn travel_target(
    world: Uuid,
    dimensions: &DimensionRegistry,
    catalog: &RuntimeWorldCatalog,
) -> Option<TravelTarget> {
    if world == crate::game::plugin_types::default_world_id() {
        return Some((
            WorldId::Vanilla(Dimension::Overworld),
            Dimension::Overworld,
            dimensions.source(Dimension::Overworld).clone(),
        ));
    }
    let descriptor = catalog.get(world)?;
    Some((
        WorldId::Runtime(world),
        descriptor.dimension,
        Arc::clone(&descriptor.source),
    ))
}

fn route_plugin_command(
    command: crate::game::plugin_types::PlayerCommand,
    mailboxes: &fx::FxMap<Uuid, (u64, Mailbox, OutboundSender)>,
    permissions: &mut HashMap<Uuid, u8>,
    travel: &dyn Fn(Uuid) -> Option<TravelTarget>,
    state: &Arc<Mutex<commands::GameState>>,
    state_provider: Option<&crate::plugin_host::WorldStateProvider>,
) {
    use crate::game::plugin_types::PlayerCommand;
    match command {
        PlayerCommand::SetInventorySlot { player, slot, item } => {
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox
                    .lock()
                    .unwrap()
                    .push_back(Command::SetInventorySlot { slot, item });
            }
        }
        PlayerCommand::MapData {
            player,
            id,
            scale,
            locked,
            colors,
            decorations,
        } => {
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(Command::MapData {
                        id,
                        scale,
                        locked,
                        colors,
                        decorations,
                    });
            }
        }
        PlayerCommand::OpenBook {
            player,
            title,
            author,
            pages,
        } => {
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(Command::OpenBook {
                        title,
                        author,
                        pages,
                    });
            }
        }
        PlayerCommand::RefreshChunk { x, z } => {
            for (_, mailbox, _) in mailboxes.values() {
                mailbox
                    .lock()
                    .unwrap()
                    .push_back(Command::RefreshChunk { x, z });
            }
        }
        PlayerCommand::ItemUse {
            player,
            action,
            hand,
        } => {
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox
                    .lock()
                    .unwrap()
                    .push_back(Command::ItemUse { action, hand });
            }
        }
        PlayerCommand::ItemMeta {
            player,
            slot,
            name,
            lore,
            enchants,
            unbreakable,
            model,
            repair,
            flags,
            custom_data,
            book,
            extra,
        } => {
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(Command::ItemMeta {
                        slot,
                        name,
                        lore,
                        enchants,
                        unbreakable,
                        model,
                        repair,
                        flags,
                        custom_data,
                        book,
                        extra,
                    });
            }
        }
        PlayerCommand::ItemMapId { player, slot, id } => {
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox
                    .lock()
                    .unwrap()
                    .push_back(Command::ItemMapId { slot, id });
            }
        }
        PlayerCommand::ItemDamage {
            player,
            slot,
            damage,
        } => {
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox
                    .lock()
                    .unwrap()
                    .push_back(Command::ItemDamage { slot, damage });
            }
        }
        PlayerCommand::Sleep {
            player,
            position,
            force,
            ticket: _,
        } => {
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox
                    .lock()
                    .unwrap()
                    .push_back(Command::PluginSleep { position, force });
            }
        }
        PlayerCommand::RiptideAttack {
            player,
            ticks,
            damage,
        } => {
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox
                    .lock()
                    .unwrap()
                    .push_back(Command::RiptideAttack { ticks, damage });
            }
        }
        PlayerCommand::Teleport { player, location } => {
            if let Some((_, mailbox, _)) = mailboxes.get(&player)
                && let Some((world, dimension, source)) = travel(location.world)
            {
                if let Some(provider) = state_provider {
                    provider.update_player_location(
                        player,
                        Some(dimension.key()),
                        [location.x, location.y, location.z],
                        location.yaw,
                        location.pitch,
                    );
                }
                mailbox
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(Command::ChangeWorld {
                        world,
                        dimension,
                        source,
                        pos: [location.x, location.y, location.z],
                        yaw: location.yaw,
                        pitch: location.pitch,
                    });
            }
        }
        PlayerCommand::Respawn { player } => {
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(Command::Respawn);
            }
        }
        PlayerCommand::BreakBlock {
            player,
            position,
            ticket: _,
        } => {
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox
                    .lock()
                    .unwrap()
                    .push_back(Command::PluginBreakBlock { position });
            }
        }
        PlayerCommand::SetGameMode { player, mode } => {
            let (mode, mode_name) = match mode {
                crate::game::plugin_types::GameMode::Survival => (0, "SURVIVAL"),
                crate::game::plugin_types::GameMode::Creative => (1, "CREATIVE"),
                crate::game::plugin_types::GameMode::Adventure => (2, "ADVENTURE"),
                crate::game::plugin_types::GameMode::Spectator => (3, "SPECTATOR"),
            };
            if mode == 3 {
                state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .more
                    .spectators
                    .insert(player);
            } else {
                state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .more
                    .spectators
                    .remove(&player);
            }
            if let Some(provider) = state_provider {
                provider.update_player_game_mode(player, mode_name);
            }
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(Command::SetMode(mode));
            }
        }
        PlayerCommand::Abilities {
            player,
            allow_flight,
            flying,
            invulnerable,
            fly_speed,
            walk_speed,
        } => {
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox.lock().unwrap_or_else(|e| e.into_inner()).push_back(
                    Command::PluginAbilities {
                        allow_flight,
                        flying,
                        invulnerable,
                        fly_speed,
                        walk_speed,
                    },
                );
            }
        }
        PlayerCommand::GameEvent {
            player,
            event,
            value,
        } => {
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox
                    .lock()
                    .unwrap()
                    .push_back(Command::PluginGameEvent { event, value });
            }
        }
        PlayerCommand::OpenInventory {
            player,
            title,
            rows,
            shulker,
            items,
        } => {
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox
                    .lock()
                    .unwrap()
                    .push_back(Command::PluginOpenInventory {
                        title,
                        rows,
                        shulker,
                        items,
                    });
            }
        }
        PlayerCommand::Shoulder { player, left, op } => {
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox
                    .lock()
                    .unwrap()
                    .push_back(Command::PluginShoulder { left, op });
            }
        }
        PlayerCommand::Packet { player, packet } => {
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox
                    .lock()
                    .unwrap()
                    .push_back(Command::PluginPacket(packet));
            }
        }
        PlayerCommand::Survival {
            player,
            stat,
            value,
        } => {
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox
                    .lock()
                    .unwrap()
                    .push_back(Command::PluginSurvival { stat, value });
            }
        }
        PlayerCommand::Cooldown {
            player,
            group,
            ticks,
        } => {
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox
                    .lock()
                    .unwrap()
                    .push_back(Command::PluginCooldown { group, ticks });
            }
        }
        PlayerCommand::EntityData {
            player,
            flags,
            silent,
            no_gravity,
            freeze_ticks,
        } => {
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox
                    .lock()
                    .unwrap()
                    .push_back(Command::PluginEntityData {
                        flags,
                        silent,
                        no_gravity,
                        freeze_ticks,
                    });
            }
        }
        PlayerCommand::Velocity { player, velocity } => {
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox
                    .lock()
                    .unwrap()
                    .push_back(Command::PluginVelocity { velocity });
            }
        }
        PlayerCommand::FireworkBoost {
            player,
            flight,
            explosions,
            entity,
        } => {
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox
                    .lock()
                    .unwrap()
                    .push_back(Command::PluginFireworkBoost {
                        flight,
                        explosions,
                        entity,
                    });
            }
        }
        PlayerCommand::CastBobber { player, entity } => {
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox
                    .lock()
                    .unwrap()
                    .push_back(Command::PluginCastBobber { entity });
            }
        }
        PlayerCommand::PlayerData { player, load } => {
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(if load {
                        Command::PluginLoadData
                    } else {
                        Command::PluginSaveData
                    });
            }
        }
        PlayerCommand::OpenStation { player, station } => {
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox
                    .lock()
                    .unwrap()
                    .push_back(Command::PluginOpenStation { station });
            }
        }
        PlayerCommand::CloseInventory { player } => {
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox
                    .lock()
                    .unwrap()
                    .push_back(Command::PluginCloseInventory);
            }
        }
        PlayerCommand::Damage { player, amount } => {
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox
                    .lock()
                    .unwrap()
                    .push_back(Command::PluginDamage { amount });
            }
        }
        PlayerCommand::VisualExperienceCurrentLevel { player, progress } => {
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox
                    .lock()
                    .unwrap()
                    .push_back(Command::PluginVisualExperience {
                        progress,
                        level: None,
                    });
            }
        }
        PlayerCommand::VisualExperience {
            player,
            progress,
            level,
        } => {
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox
                    .lock()
                    .unwrap()
                    .push_back(Command::PluginVisualExperience {
                        progress,
                        level: Some(level),
                    });
            }
        }
        PlayerCommand::CustomChatCompletions {
            player,
            action,
            entries,
        } => {
            if let Some((_, _, outbound)) = mailboxes.get(&player) {
                emit(
                    outbound,
                    &CustomChatCompletions {
                        action: VarInt(action),
                        entries,
                    },
                );
            }
        }
        PlayerCommand::OpenVirtualSign {
            player,
            position,
            front,
        } => {
            if let Some((_, _, outbound)) = mailboxes.get(&player) {
                emit(
                    outbound,
                    &OpenSignEditor {
                        location: position,
                        is_front_text: front,
                    },
                );
            }
        }
        PlayerCommand::VisualBlockDamage {
            player,
            position,
            source,
            progress,
        } => {
            if let Some((_, _, outbound)) = mailboxes.get(&player) {
                emit(
                    outbound,
                    &BlockDestruction {
                        entity_id: VarInt(source),
                        position,
                        progress,
                    },
                );
            }
        }
        PlayerCommand::VisualHealth {
            player,
            health,
            food,
            saturation,
        } => {
            if let Some((_, _, outbound)) = mailboxes.get(&player) {
                emit(
                    outbound,
                    &SetHealth {
                        health,
                        food: VarInt(food),
                        saturation,
                    },
                );
            }
        }
        PlayerCommand::SetHealth { player, health } => {
            if let Some(provider) = state_provider {
                provider.update_player_health(player, health as f32);
            }
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(Command::SetHealth {
                        health: health as f32,
                    });
            }
        }
        PlayerCommand::SetFood { player, food } => {
            if let Some(provider) = state_provider {
                provider.update_player_food(player, food.into());
            }
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(Command::SetFood { food });
            }
        }
        PlayerCommand::SetExperience {
            player,
            level,
            progress,
            total,
        } => {
            if let Some((_, mailbox, _)) = mailboxes.get(&player) {
                mailbox.lock().unwrap_or_else(|e| e.into_inner()).push_back(
                    Command::SetExperience {
                        level,
                        progress,
                        total,
                    },
                );
            }
        }
        PlayerCommand::SetOperator { player, operator } => {
            permissions.insert(player, if operator { 4 } else { 0 });
        }
        PlayerCommand::Message { player, content } => {
            if let Some((_, _, outbound)) = mailboxes.get(&player) {
                chat(outbound, &plugin_message_text(&content));
            }
        }
        PlayerCommand::Title {
            player,
            title,
            subtitle,
            fade_in,
            stay,
            fade_out,
        } => {
            if let Some((_, _, outbound)) = mailboxes.get(&player) {
                for packet in plugin_title_packets(title, subtitle, fade_in, stay, fade_out) {
                    packet.send_to(outbound);
                }
            }
        }
        PlayerCommand::Kick {
            player,
            component_json,
        } => {
            if let Some((_, _, outbound)) = mailboxes.get(&player) {
                let _ = outbound.send(Outbound::Disconnect(plugin_kick_reason(
                    component_json.as_deref(),
                )));
            }
        }
        PlayerCommand::PlaySound {
            player,
            world,
            sound,
            category,
            x,
            y,
            z,
            volume,
            pitch,
            seed,
        } => {
            let Some((_, _, outbound)) = mailboxes.get(&player) else {
                return;
            };
            if world != crate::game::plugin_types::default_world_id() {
                tracing::debug!(%world, "plugin sound for a world the server does not own");
                return;
            }
            match plugin_sound_packet(&sound, category, [x, y, z], volume, pitch, seed) {
                Some(packet) => packet.send_to(outbound),
                None => tracing::debug!(%sound, "plugin sound is not in the sound registry"),
            }
        }
        PlayerCommand::ActionBar {
            player,
            component_json,
        } => {
            if let Some((_, _, outbound)) = mailboxes.get(&player) {
                commands_extras::PlayerPacket::ActionBar(SetActionBarText {
                    text: ferrite_protocol::types::PlainText(json_text(&component_json)),
                })
                .send_to(outbound);
            }
        }
        PlayerCommand::ClearTitle { player, reset } => {
            if let Some((_, _, outbound)) = mailboxes.get(&player) {
                commands_extras::PlayerPacket::ClearTitles(ClearTitles { reset }).send_to(outbound);
            }
        }
        PlayerCommand::ListHeaderFooter {
            player,
            header_json,
            footer_json,
        } => {
            if let Some((_, _, outbound)) = mailboxes.get(&player) {
                let _ = outbound.send(ferrite_net::game::packet(
                    &ferrite_protocol::packets::play::TabList {
                        header: ferrite_protocol::types::PlainText(json_text(&header_json)),
                        footer: ferrite_protocol::types::PlainText(json_text(&footer_json)),
                    },
                ));
            }
        }
        PlayerCommand::Visibility { .. }
        | PlayerCommand::SetWorldTime { .. }
        | PlayerCommand::SetWorldWeather { .. }
        | PlayerCommand::Broadcast { .. } => {}
        PlayerCommand::Explosion { .. }
        | PlayerCommand::Lightning { .. }
        | PlayerCommand::RideChanged { .. }
        | PlayerCommand::UpdateCommands { .. }
        | PlayerCommand::Chat { .. }
        | PlayerCommand::EntityOp { .. }
        | PlayerCommand::DropItem { .. }
        | PlayerCommand::SpawnEntity { .. }
        | PlayerCommand::SetBlock { .. }
        | PlayerCommand::SpawnSnapshot { .. } => {}
        PlayerCommand::DisplayName { .. } => {
            tracing::debug!("plugin display name reached the player router")
        }
    }
}
/// Queues a Paper entity-scheduler task on the mailbox of the player it belongs to.
fn route_entity_task(
    task: crate::game::plugin_types::EntityTask,
    mailboxes: &fx::FxMap<Uuid, (u64, Mailbox, OutboundSender)>,
) {
    let mailbox = Uuid::parse_str(&task.entity)
        .ok()
        .and_then(|id| mailboxes.get(&id));
    match mailbox {
        Some((_, mailbox, _)) => mailbox
            .lock()
            .unwrap()
            .push_back(Command::PluginEntityTask(task)),
        None => tracing::debug!(entity = %task.entity, "plugin entity task for an absent entity"),
    }
}
/// Paper `CraftPlayer#sendTitle`: the timings always go out, then whichever texts are set.
fn plugin_title_packets(
    title: Option<String>,
    subtitle: Option<String>,
    fade_in: i32,
    stay: i32,
    fade_out: i32,
) -> Vec<commands_extras::PlayerPacket> {
    use commands_extras::PlayerPacket;
    use ferrite_protocol::types::PlainText;
    let mut packets = vec![PlayerPacket::TitleTimes(SetTitlesAnimation {
        fade_in,
        stay,
        fade_out,
    })];
    if let Some(text) = title {
        packets.push(PlayerPacket::Title(SetTitleText {
            text: PlainText(text),
        }));
    }
    if let Some(text) = subtitle {
        packets.push(PlayerPacket::Subtitle(SetSubtitleText {
            text: PlainText(text),
        }));
    }
    packets
}
/// Paper falls back to `multiplayer.disconnect.kicked` when a plugin kicks without a reason.
fn plugin_kick_reason(component_json: Option<&str>) -> String {
    component_json.map_or_else(|| "Kicked by an operator".to_owned(), json_text)
}
/// Bukkit's `SoundCategory` declares the same constants in the same order as vanilla's
/// `SoundSource`, so the ordinal is the protocol id.
fn plugin_sound_packet(
    sound: &str,
    category: crate::game::plugin_types::SoundCategory,
    [x, y, z]: [f64; 3],
    volume: f32,
    pitch: f32,
    seed: Option<i64>,
) -> Option<commands_extras::PlayerPacket> {
    use crate::game::plugin_types::SoundCategory;
    let id = commands_extras::sound_id(sound).ok()?;
    let source = match category {
        SoundCategory::Master => 0,
        SoundCategory::Music => 1,
        SoundCategory::Records => 2,
        SoundCategory::Weather => 3,
        SoundCategory::Blocks => 4,
        SoundCategory::Hostile => 5,
        SoundCategory::Neutral => 6,
        SoundCategory::Players => 7,
        SoundCategory::Ambient => 8,
        SoundCategory::Voice => 9,
        SoundCategory::Ui => 10,
    };
    Some(commands_extras::PlayerPacket::Sound(SoundEffect {
        sound: commands_extras::sound_holder(id),
        source: VarInt(source),
        x: (x * 8.0) as i32,
        y: (y * 8.0) as i32,
        z: (z * 8.0) as i32,
        volume,
        pitch,
        seed: seed.unwrap_or_else(|| {
            use std::hash::BuildHasher;
            std::collections::hash_map::RandomState::new().hash_one(()) as i64
        }),
    }))
}
fn defer_release(
    worlds: &Worlds,
    signals: &mpsc::UnboundedSender<Signal>,
    world: WorldId,
    chunk: ChunkPos,
    flush: bool,
) {
    let signals = signals.clone();
    let transient = worlds.transient_entities.clone();
    let persistent = worlds.persistent_entities;
    let tracking = worlds.tracking.clone();
    if !worlds.schedulers.contains_key(&world) {
        return;
    }
    worlds.schedule_at_world_chunk(world, chunk, move |region| {
        release_chunk_entities(
            region, &signals, &transient, &tracking, world, chunk, persistent,
        );
        let _ = signals.send(Signal::FinishRelease {
            world,
            chunk,
            flush,
        });
    });
}
fn release_chunk_entities(
    region: &mut Region,
    signals: &mpsc::UnboundedSender<Signal>,
    transient: &Option<TransientEntities>,
    tracking: &region::Tracking,
    world: WorldId,
    chunk: ChunkPos,
    persistent: bool,
) {
    region.release_chunk(chunk);
    // Entities leave the store before the chunk data is flushed, so a reload reads exactly
    // what was held when the last viewer left.
    if !region.has_chunk_hold(chunk) {
        let mut entities = region.take_chunk_entities(chunk);
        for entity in &mut entities {
            let packet = game::packet(&ferrite_protocol::packets::play::RemoveEntities {
                ids: vec![VarInt(entity.data.id)],
            });
            for (uuid, _) in entity.data.tracker.viewers() {
                if let Some((_, _, outbound)) = tracking
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(&uuid)
                {
                    let _ = outbound.send(packet.clone());
                }
            }
            entity.data.tracker = Default::default();
        }
        let entities = Arc::new(entities);
        if let Some(transient) = transient {
            transient
                .lock()
                .unwrap()
                .insert((world, chunk), entities.clone());
        }
        if persistent {
            let _ = signals.send(Signal::SaveCachedEntities {
                world,
                chunk,
                entities,
            });
        }
    }
}
fn defer_release_many(
    worlds: &Worlds,
    signals: &mpsc::UnboundedSender<Signal>,
    world: WorldId,
    chunks: Vec<ChunkPos>,
    flush: bool,
) {
    if chunks.is_empty() {
        return;
    }
    if chunks.len() == 1 {
        defer_release(worlds, signals, world, chunks[0], flush);
        return;
    }

    // Regions release independently. This per-batch barrier collects their completed chunks
    // without waiting on a region thread, so the world loop can remove all holders together.
    let remaining = Arc::new(AtomicUsize::new(chunks.len()));
    let completed = Arc::new(Mutex::new(Vec::with_capacity(chunks.len())));
    let transient = worlds.transient_entities.clone();
    let persistent = worlds.persistent_entities;
    let tracking = worlds.tracking.clone();
    let tasks = chunks.into_iter().map(|chunk| {
        let signals = signals.clone();
        let remaining = remaining.clone();
        let completed = completed.clone();
        let transient = transient.clone();
        let tracking = tracking.clone();
        let task: ferrite_region::RegionTask<Region> = Box::new(move |region| {
            release_chunk_entities(
                region, &signals, &transient, &tracking, world, chunk, persistent,
            );
            let last = {
                let mut finished = completed.lock().unwrap_or_else(|e| e.into_inner());
                finished.push(chunk);
                remaining.fetch_sub(1, Ordering::AcqRel) == 1
            };
            if last {
                let chunks =
                    std::mem::take(&mut *completed.lock().unwrap_or_else(|e| e.into_inner()));
                let _ = signals.send(Signal::FinishReleaseBatch {
                    world,
                    chunks,
                    flush,
                });
            }
        });
        (chunk, task)
    });
    worlds.schedule_at_chunks(world, tasks);
}
/// Waits without blocking the coordinator until all `chunks` have settled in `world`'s region
/// scheduler (either held on their owning regions when `expect_held` is true, or removed from
/// the scheduler when `expect_held` is false).
fn sync_holds_with_regions(
    worlds: &Worlds,
    signal_tx: &mpsc::UnboundedSender<Signal>,
    world: WorldId,
    chunks: Vec<ChunkPos>,
    expect_held: bool,
    complete: oneshot::Sender<()>,
) {
    let Some(scheduler) = worlds.schedulers.get(&world) else {
        let _ = complete.send(());
        return;
    };
    let pending: Vec<ChunkPos> = chunks
        .into_iter()
        .filter(|&chunk| scheduler.holder_count(chunk) > 0)
        .collect();
    if pending.is_empty() {
        let _ = complete.send(());
        return;
    }
    let remaining = Arc::new(AtomicUsize::new(pending.len()));
    let state = Arc::new(Mutex::new(Some((
        (!expect_held).then(|| pending.clone()),
        complete,
    ))));
    let signal_tx = signal_tx.clone();
    let tasks = pending.into_iter().map(|chunk| {
        let remaining = Arc::clone(&remaining);
        let state = Arc::clone(&state);
        let signal_tx = signal_tx.clone();
        let task: ferrite_region::RegionTask<Region> = Box::new(move |_| {
            if remaining.fetch_sub(1, Ordering::AcqRel) == 1
                && let Some((recheck, complete)) =
                    state.lock().unwrap_or_else(|e| e.into_inner()).take()
            {
                if let Some(chunks) = recheck {
                    let _ = signal_tx.send(Signal::SyncHolds {
                        world,
                        chunks,
                        expect_held: false,
                        complete,
                    });
                } else {
                    let _ = complete.send(());
                }
            }
        });
        (chunk, task)
    });
    scheduler.schedule_at_chunks(tasks);
}
/// Sends a shield-blocked melee recoil to the region that owns the attacking mob.
fn route_mob_knockback(
    worlds: &Worlds,
    world: WorldId,
    attacker: Uuid,
    at: [f64; 3],
    source: [f64; 3],
) {
    if !worlds.schedulers.contains_key(&world) {
        return;
    }
    let chunk = ChunkPos((at[0].floor() as i32) >> 4, (at[2].floor() as i32) >> 4);
    worlds.schedule_at_world_chunk(world, chunk, move |region| {
        region.knock_back_by_uuid(
            attacker,
            ferrite_math::Vec3::new(source[0], source[1], source[2]),
        );
    });
}
/// Alerts nearby idle adult piglins in neighbouring regions when a player opens or breaks a
/// `#minecraft:guarded_by_piglins` block near a region boundary.
#[allow(clippy::too_many_arguments)]
fn route_piglin_guard_alert(
    worlds: &Worlds,
    dimensions: &DimensionRegistry,
    catalog: &RuntimeWorldCatalog,
    world: WorldId,
    player: Uuid,
    pos: [f64; 3],
    require_los: bool,
    chunks: Vec<ChunkPos>,
) {
    if !worlds.schedulers.contains_key(&world) {
        return;
    }
    let scheduler = worlds.scheduler_world(world);
    let source = world_source(dimensions, catalog, world);
    let mut seen = HashSet::new();
    for chunk in chunks {
        if let Some(owner) = scheduler.owner(chunk)
            && seen.insert(owner)
        {
            let source = source.clone();
            scheduler.schedule_at_chunk(chunk, move |region| {
                region.anger_nearby_piglins(source.as_deref(), player, pos, require_los);
            });
        }
    }
}
/// Hands an entity to the region owning `to`. A chunk nobody holds parks the entity in the
/// scheduler until a region takes that chunk.
fn hand_off(
    scheduler: &Scheduler<Region, GlobalRegion>,
    to: ChunkPos,
    entity: Box<ferrite_entity::EntityRecord>,
) {
    scheduler.schedule_at_chunk(to, move |r| {
        r.entities.insert(*entity);
    });
}
/// Where command feedback goes: a player's chat, or the console log.
struct Reply<'a> {
    outbound: Option<&'a OutboundSender>,
    /// The console/RCON feedback sink: the text is logged and handed back to the caller.
    capture: Option<&'a Arc<ConsoleCapture>>,
}

impl Reply<'_> {
    fn key(&self, key: &str, args: &[&str]) {
        self.text(&feedback::render(key, args));
    }

    fn text(&self, text: &str) {
        match self.outbound {
            Some(outbound) => chat(outbound, text),
            None => {
                tracing::info!("{text}");
                if let Some(capture) = self.capture {
                    capture.push(text);
                }
            }
        }
    }
}

/// Applies command actions against the live game loop state.
struct CommandRuntime<'a> {
    reply: Reply<'a>,
    source_uuid: Option<Uuid>,
    source_name: String,
    origin: [f64; 3],
    state: &'a Arc<Mutex<commands::GameState>>,
    online: &'a mut HashMap<Uuid, commands::OnlinePlayer>,
    permissions: &'a mut HashMap<Uuid, u8>,
    admin: &'a mut Option<Arc<AdminLists>>,
    whitelist: &'a mut bool,
    saving: &'a mut bool,
    mailboxes: &'a fx::FxMap<Uuid, (u64, Mailbox, OutboundSender)>,
    positions: &'a Arc<Mutex<HashMap<Uuid, [f64; 3]>>>,
    profiler: &'a Arc<profile::Profiler>,
    source: &'a Option<Arc<anvil::AnvilChunkSource>>,
    events: &'a mpsc::UnboundedSender<GameMessage>,
    stop: &'a tokio::sync::watch::Sender<bool>,
    signals: &'a mpsc::UnboundedSender<Signal>,
    worlds: &'a Worlds,
    dimensions: &'a Arc<DimensionRegistry>,
    /// The dimension the command source acts in.
    dimension: Dimension,
    /// Active world id (supports `WorldId::Runtime` default context when executing commands inside a runtime world).
    world_id: WorldId,
    /// Runtime worlds, so `/clone from|to <key>` can name them.
    catalog: &'a RuntimeWorldCatalog,
    tracking: &'a region::Tracking,
    batch_chunk_holders: &'a AtomicBool,
    command_tree: &'a Arc<ferrite_command::CommandDispatcher<commands::Source>>,
    parser_registry: &'a Option<ferrite_command::ParserRegistry>,
    state_provider: Option<&'a Arc<crate::plugin_host::WorldStateProvider>>,
}

fn flush_admin(admin: &AdminLists) {
    if let Err(error) = admin.flush() {
        tracing::error!(%error, "failed to save admin lists");
    }
}

fn valid_teleport(pos: [f64; 3]) -> bool {
    pos.iter()
        .all(|value| value.is_finite() && value.abs() <= 30_000_000.0)
}

/// The closest survival damage kind for a `minecraft:damage_type` key.
fn damage_kind(key: &str) -> survival::DamageKind {
    use survival::DamageKind as K;
    let bare = key.trim_start_matches("minecraft:");
    match bare {
        "fall" | "ender_pearl" | "stalagmite" => K::Fall,
        "drown" => K::Drown,
        "lava" => K::Lava,
        "on_fire"
        | "in_fire"
        | "campfire"
        | "hot_floor"
        | "sulfur_cube_hot"
        | "fireball"
        | "unattributed_fireball" => K::Fire,
        "out_of_world" => K::Void,
        "starve" => K::Starve,
        "magic" | "indirect_magic" | "dragon_breath" | "sonic_boom" => K::Magic,
        "wither" => K::Wither,
        "explosion" | "player_explosion" | "bad_respawn_point" => K::Explosion,
        "mob_attack" | "mob_attack_no_aggro" => K::Mob,
        "arrow" | "trident" | "mob_projectile" | "spit" | "wind_charge" | "thrown"
        | "wither_skull" => K::Arrow,
        "generic_kill" => K::GenericKill,
        _ if ferrite_data::tags::contains("damage_type", "is_fire", bare) => K::Fire,
        _ if ferrite_data::tags::contains("damage_type", "is_fall", bare) => K::Fall,
        _ if ferrite_data::tags::contains("damage_type", "is_drowning", bare) => K::Drown,
        _ if ferrite_data::tags::contains("damage_type", "is_explosion", bare) => K::Explosion,
        _ if ferrite_data::tags::contains("damage_type", "is_projectile", bare) => K::Arrow,
        _ if ferrite_data::tags::contains("damage_type", "bypasses_armor", bare) => K::Magic,
        _ => K::Generic,
    }
}

fn look_angles(from: [f64; 3], to: [f64; 3]) -> (f32, f32) {
    let dx = to[0] - from[0];
    let dy = to[1] - from[1];
    let dz = to[2] - from[2];
    let horizontal = (dx * dx + dz * dz).sqrt();
    let yaw = if dx == 0.0 && dz == 0.0 {
        0.0
    } else {
        dz.atan2(dx).to_degrees() - 90.0
    };
    (
        wrap_yaw(yaw as f32),
        (-(dy.atan2(horizontal))).to_degrees() as f32,
    )
}

fn wrap_yaw(yaw: f32) -> f32 {
    let mut wrapped = (yaw + 180.0) % 360.0;
    if wrapped < 0.0 {
        wrapped += 360.0;
    }
    wrapped - 180.0
}

impl CommandRuntime<'_> {
    fn profiles(
        &self,
        target: &ferrite_command::arguments::EntityTarget,
    ) -> Result<Vec<commands::ResolvedPlayer>, &'static str> {
        // A selector only ever names online players, with every option applied.
        if matches!(
            target,
            ferrite_command::arguments::EntityTarget::Selector { .. }
        ) {
            return self.targets(target).map_err(|_| "argument.player.unknown");
        }
        commands::resolve_profiles(
            target,
            self.online,
            self.admin.as_deref(),
            self.source_uuid,
            self.origin,
        )
    }

    fn targets(
        &self,
        target: &ferrite_command::arguments::EntityTarget,
    ) -> Result<Vec<commands::ResolvedPlayer>, &'static str> {
        if !matches!(
            target,
            ferrite_command::arguments::EntityTarget::Selector { .. }
        ) {
            return commands::resolve_online(target, self.online, self.source_uuid, self.origin);
        }
        // `resolve_online` knows no `tag`, `team` or `scores`: `/op @a[tag=x]` would have
        // opped everyone, so selectors go through the full engine.
        let selected = {
            let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            commands::resolve_players(&state, target, self.source_uuid, self.origin)
        }
        .map_err(|_| "argument.entity.notfound.player")?;
        Ok(selected
            .into_iter()
            .filter_map(|uuid| {
                self.online
                    .get(&uuid)
                    .map(|player| commands::ResolvedPlayer {
                        uuid,
                        name: player.name.clone(),
                    })
            })
            .collect())
    }

    fn teleport_player(&mut self, uuid: Uuid, pos: [f64; 3], yaw: f32, pitch: f32) {
        if let Some(player) = self.online.get_mut(&uuid) {
            player.pos = pos;
            player.yaw = yaw;
            player.pitch = pitch;
        }
        self.positions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(uuid, pos);
        if let Some((_, mailbox, _)) = self.mailboxes.get(&uuid) {
            mailbox
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(Command::Teleport {
                    pos,
                    yaw: Some(yaw),
                    pitch: Some(pitch),
                });
        }
    }

    fn run_ride(
        &self,
        target: &ferrite_command::arguments::EntityTarget,
        vehicle: Option<&ferrite_command::arguments::EntityTarget>,
    ) {
        let first = |target| match self.selection(target) {
            Ok(list) => list.into_iter().next().ok_or(()),
            Err(error) => {
                self.reply.text(&error.to_string());
                Err(())
            }
        };
        let Ok(rider) = first(target) else {
            return;
        };
        let Some(vehicle) = vehicle else {
            match ride::dismount(rider.uuid) {
                Some(old) => {
                    self.broadcast_passengers(old);
                    let vehicle_name = self
                        .online
                        .get(&old)
                        .map(|p| p.name.clone())
                        .or_else(|| {
                            let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                            let entities = state.entities.lock().unwrap_or_else(|e| e.into_inner());
                            entities.get(old).map(|e| e.type_name().to_owned())
                        })
                        .unwrap_or_default();
                    self.reply.key(
                        "commands.ride.dismount.success",
                        &[&rider.name, &vehicle_name],
                    );
                }
                None => self.reply.key("commands.ride.not_riding", &[&rider.name]),
            }
            return;
        };
        let Ok(vehicle) = first(vehicle) else {
            return;
        };
        if let Some(current) = ride::vehicle_of(rider.uuid) {
            let _ = current;
            self.reply.key(
                "commands.ride.already_riding",
                &[&rider.name, &vehicle.name],
            );
            return;
        }
        let vehicle_kind = ride::kind_of(
            &self.state.lock().unwrap_or_else(|e| e.into_inner()),
            vehicle.uuid,
        );
        match ride::mount_in(rider.uuid, vehicle.uuid, vehicle.player, vehicle_kind) {
            Ok(()) => {
                self.broadcast_passengers(vehicle.uuid);
                // The `started_riding` advancement is about the rider; the vehicle and passenger
                // kinds come from the same snapshot the command selected them from.
                if rider.player {
                    let passengers = {
                        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                        let index = state.entities.lock().unwrap_or_else(|e| e.into_inner());
                        ride::passengers_of(vehicle.uuid)
                            .into_iter()
                            .filter_map(|uuid| {
                                if self.online.contains_key(&uuid) {
                                    Some("minecraft:player".to_owned())
                                } else {
                                    index.get(uuid).map(|entity| entity.type_name().to_owned())
                                }
                            })
                            .collect()
                    };
                    recipe_unlock::push_event(
                        rider.uuid,
                        recipe_unlock::Event::StartedRiding {
                            vehicle: vehicle_kind.unwrap_or_default().to_owned(),
                            passengers,
                        },
                    );
                }
                self.reply
                    .key("commands.ride.mount.success", &[&rider.name, &vehicle.name]);
            }
            Err(ride::MountError::CannotRidePlayer) => self
                .reply
                .key("commands.ride.mount.failure.cant_ride_players", &[]),
            Err(ride::MountError::Loop) => self.reply.key("commands.ride.mount.failure.loop", &[]),
            Err(_) => self.reply.key(
                "commands.ride.mount.failure.generic",
                &[&rider.name, &vehicle.name],
            ),
        }
    }

    /// Tells every online player who sits on `vehicle` now.
    fn broadcast_passengers(&self, vehicle: Uuid) {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(bytes) = ride::passengers_packet(&state, &*self.online, vehicle) {
            for player in self.online.values() {
                let _ = player.outbound.send(Outbound::Packet(bytes.clone().into()));
            }
        }
    }

    fn selection(
        &self,
        target: &ferrite_command::arguments::EntityTarget,
    ) -> Result<Vec<selectors::SelectedEntity>, ferrite_command::CommandError> {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        selectors::resolve_selection(&state, target, self.source_uuid, self.origin)
    }

    /// Applies one teleport to players (through their mailbox) and region entities (through
    /// the region that owns them, so the hand-off still moves the entity between regions).
    fn teleport_selection(
        &mut self,
        targets: &[selectors::SelectedEntity],
        pos: [f64; 3],
        yaw: f32,
        pitch: f32,
        dimension: Dimension,
    ) {
        for target in targets {
            if target.player {
                // `/execute in <dimension> run tp` moves the player across dimensions through
                // the region that owns it, which sends `Respawn` and re-adds its tracking.
                let current = self.online.get(&target.uuid).map(|player| player.dimension);
                if current.is_some_and(|current| current != dimension) {
                    if let Some((_, mailbox, _)) = self.mailboxes.get(&target.uuid) {
                        mailbox.lock().unwrap_or_else(|e| e.into_inner()).push_back(
                            Command::ChangeDimension {
                                dimension,
                                pos,
                                yaw,
                                pitch,
                            },
                        );
                    }
                    continue;
                }
                self.teleport_player(target.uuid, pos, yaw, pitch);
            } else {
                // `/rotate` and `/tp` may target an entity in another dimension. Keep the
                // entity in its own world instead of scheduling the mutation on the command
                // source's world (where its chunk is unowned).
                let world = match self.world_id {
                    WorldId::Vanilla(source) if source == dimension => self.world_id,
                    _ => WorldId::Vanilla(dimension),
                };
                self.teleport_entity(world, target.uuid, target.pos, pos, yaw, pitch);
            }
        }
    }

    fn teleport_entity(
        &self,
        world: WorldId,
        uuid: Uuid,
        from: [f64; 3],
        pos: [f64; 3],
        yaw: f32,
        pitch: f32,
    ) {
        let chunk = ChunkPos((from[0].floor() as i32) >> 4, (from[2].floor() as i32) >> 4);
        if self.worlds.owner_world(world, chunk).is_some() {
            self.worlds
                .schedule_at_world_chunk(world, chunk, move |region| {
                    region.teleport_entity(uuid, pos, yaw, pitch);
                });
        }
    }

    /// Hurts a non-player entity on the region that owns it.
    #[allow(clippy::too_many_arguments)]
    fn damage_entity(
        &self,
        uuid: Uuid,
        from: [f64; 3],
        amount: f32,
        origin: Option<[f64; 3]>,
        aggro: Option<Uuid>,
        credit: Option<Uuid>,
        bypass_armor: bool,
        dimension: Dimension,
    ) {
        let from = self
            .state
            .lock()
            .unwrap()
            .entities
            .lock()
            .unwrap()
            .get(uuid)
            .map_or(from, |entity| entity.pos);
        let chunk = ChunkPos((from[0].floor() as i32) >> 4, (from[2].floor() as i32) >> 4);
        // The target's world, which is not the sender's for a console `/damage` on an end mob.
        let world = match self.world_id {
            WorldId::Vanilla(source) if source != dimension => WorldId::Vanilla(dimension),
            world => world,
        };
        if self.worlds.owner_world(world, chunk).is_some() {
            self.worlds
                .schedule_at_world_chunk(world, chunk, move |region| {
                    region.damage_entity_with(uuid, amount, origin, aggro, credit, bypass_armor);
                });
        }
    }

    fn kill_entity(&self, uuid: Uuid, from: [f64; 3], dimension: Dimension) {
        let from = self
            .state
            .lock()
            .unwrap()
            .entities
            .lock()
            .unwrap()
            .get(uuid)
            .map_or(from, |entity| entity.pos);
        let chunk = ChunkPos((from[0].floor() as i32) >> 4, (from[2].floor() as i32) >> 4);
        if self.worlds.owner(dimension, chunk).is_some() {
            self.worlds
                .schedule_at_chunk(dimension, chunk, move |region| {
                    region.kill_entity(uuid);
                });
        }
    }

    /// `/attribute`: applies one operation to the single target's attribute.
    fn run_attribute(
        &self,
        targets: &[selectors::SelectedEntity],
        attribute: &str,
        op: commands::AttributeOp,
    ) {
        use commands::AttributeOp;
        if targets.is_empty() {
            self.reply.key("argument.entity.notfound.entity", &[]);
            return;
        }
        let [target] = targets else {
            self.reply.key("argument.entity.toomany", &[]);
            return;
        };
        let path = attribute.strip_prefix("minecraft:").unwrap_or(attribute);
        let Some(limits) = attributes::limits_for(target, path) else {
            self.reply.key(
                "commands.attribute.failed.no_attribute",
                &[&target.name, attribute],
            );
            return;
        };
        let key = (target.uuid, path.to_owned());
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let stored = state.more.attributes.entry(key.clone()).or_default();
        let number = |value: f64| format!("{value}");
        let name = target.name.as_str();
        match op {
            AttributeOp::GetValue { scale } => {
                let value = stored.value(limits, limits.default);
                self.reply.key(
                    "commands.attribute.value.get.success",
                    &[attribute, name, &number(value)],
                );
                let _ = scale;
            }
            AttributeOp::GetBase { scale } => {
                let value = stored.base.unwrap_or(limits.default);
                self.reply.key(
                    "commands.attribute.base_value.get.success",
                    &[attribute, name, &number(value * scale)],
                );
            }
            AttributeOp::SetBase(value) => {
                stored.base = Some(value.clamp(limits.min, limits.max));
                self.reply.key(
                    "commands.attribute.base_value.set.success",
                    &[attribute, name, &number(value)],
                );
            }
            AttributeOp::ResetBase => {
                stored.base = None;
                self.reply.key(
                    "commands.attribute.base_value.reset.success",
                    &[attribute, name, &number(limits.default)],
                );
            }
            AttributeOp::AddModifier {
                id,
                amount,
                operation,
            } => {
                if stored.modifiers.contains_key(&id) {
                    self.reply.key(
                        "commands.attribute.failed.modifier_already_present",
                        &[name, attribute, &id],
                    );
                } else {
                    stored.modifiers.insert(id.clone(), (amount, operation));
                    self.reply.key(
                        "commands.attribute.modifier.add.success",
                        &[&id, attribute, name],
                    );
                }
            }
            AttributeOp::RemoveModifier { id } => {
                if stored.modifiers.remove(&id).is_some() {
                    self.reply.key(
                        "commands.attribute.modifier.remove.success",
                        &[&id, attribute, name],
                    );
                } else {
                    self.reply.key(
                        "commands.attribute.failed.no_modifier",
                        &[name, attribute, &id],
                    );
                }
            }
            AttributeOp::GetModifier { id, scale } => match stored.modifiers.get(&id) {
                Some((amount, _)) => self.reply.key(
                    "commands.attribute.modifier.value.get.success",
                    &[&id, attribute, name, &number(amount * scale)],
                ),
                None => self.reply.key(
                    "commands.attribute.failed.no_modifier",
                    &[name, attribute, &id],
                ),
            },
        }
        // The one attribute the simulation reads for players besides attack damage and speed.
        let max_health =
            (path == "max_health" && target.player).then(|| stored.value(limits, limits.default));
        if stored.base.is_none() && stored.modifiers.is_empty() {
            state.more.attributes.remove(&key);
        }
        if path == "waypoint_transmit_range" || path == "waypoint_receive_range" {
            state.more.waypoints_rev = state.more.waypoints_rev.wrapping_add(1);
        }
        drop(state);
        if let Some(value) = max_health
            && let Some((_, mailbox, _)) = self.mailboxes.get(&target.uuid)
        {
            mailbox
                .lock()
                .unwrap()
                .push_back(Command::SetMaxHealth(value as f32));
        }
    }

    /// `/clone ... from <dimension>` / `to <dimension>` with two different dimensions: the read
    /// runs on the region owning the source corner in the source dimension, then hands the
    /// snapshot to the loop (`Signal::CrossClone`), which writes it on the destination
    /// dimension's region. Returns whether the command was a cross-dimension clone.
    fn cross_dimension_clone(
        &self,
        command: &commands_world::WorldCommand,
        origin: &commands_world::Origin,
    ) -> bool {
        let commands_world::WorldCommand::Clone {
            begin,
            end,
            destination,
            mode,
            options,
        } = command
        else {
            return false;
        };
        let here = self.world_id;
        let (source_world, target_world) = match (
            clone_world(&options.source_dimension, here, self.catalog),
            clone_world(&options.target_dimension, here, self.catalog),
        ) {
            (Ok(source), Ok(target)) => (source, target),
            (Err(error), _) | (_, Err(error)) => {
                self.reply.text(&error);
                return true;
            }
        };
        if source_world == here && target_world == here {
            return false;
        }
        let (begin, end, destination) = (
            commands_world::resolve(begin, origin),
            commands_world::resolve(end, origin),
            commands_world::resolve(destination, origin),
        );
        if let Err(error) = commands_world::validate_clone(
            begin,
            end,
            destination,
            options,
            ferrite_command::limits::max_block_modifications() as u128,
        ) {
            self.reply.text(&error);
            return true;
        }
        let source_chunk = ChunkPos(
            begin[0].min(end[0]).div_euclid(16),
            begin[2].min(end[2]).div_euclid(16),
        );
        let target_chunk = ChunkPos(destination[0].div_euclid(16), destination[2].div_euclid(16));
        if self
            .worlds
            .owner_world(source_world, source_chunk)
            .is_none()
            || self
                .worlds
                .owner_world(target_world, target_chunk)
                .is_none()
        {
            self.reply.text("Chunk not loaded");
            return true;
        }
        let Some(source) = world_source(self.dimensions, self.catalog, source_world) else {
            self.reply.text("Chunk not loaded");
            return true;
        };
        let (mode, options) = (*mode, options.clone());
        let signals = self.signals.clone();
        let reply = self.reply.outbound.cloned();
        self.worlds
            .schedule_at_world_chunk(source_world, source_chunk, move |_region| {
                let read = commands_world::clone_read_with_limit(
                    begin,
                    end,
                    mode,
                    &options,
                    &*source,
                    ferrite_command::limits::max_block_modifications() as u128,
                );
                let _ = signals.send(region::Signal::CrossClone(Box::new(
                    commands_world::CrossClone {
                        read,
                        destination,
                        source_world,
                        target_world,
                        mover: options.mover,
                        reply,
                    },
                )));
            });
        true
    }

    fn teleport_feedback(
        &self,
        targets: &[selectors::SelectedEntity],
        pos: [f64; 3],
        entity: Option<&str>,
    ) {
        if let Some(entity) = entity {
            if targets.len() == 1 {
                self.reply.key(
                    "commands.teleport.success.entity.single",
                    &[&targets[0].name, entity],
                );
            } else {
                let count = targets.len().to_string();
                self.reply.key(
                    "commands.teleport.success.entity.multiple",
                    &[&count, entity],
                );
            }
            return;
        }
        let x = ferrite_command::error::java_double(pos[0]);
        let y = ferrite_command::error::java_double(pos[1]);
        let z = ferrite_command::error::java_double(pos[2]);
        if targets.len() == 1 {
            self.reply.key(
                "commands.teleport.success.location.single",
                &[&targets[0].name, &x, &y, &z],
            );
        } else {
            let count = targets.len().to_string();
            self.reply.key(
                "commands.teleport.success.location.multiple",
                &[&count, &x, &y, &z],
            );
        }
    }

    fn sync_player_permission(&mut self, uuid: Uuid, level: u8) {
        if self.online.contains_key(&uuid) {
            self.permissions.insert(uuid, level);
        }
        if let Some((_, mailbox, _)) = self.mailboxes.get(&uuid) {
            mailbox
                .lock()
                .unwrap()
                .push_back(Command::SetPermission(level));
        }
        if let Some(provider) = self.state_provider {
            provider.set_player_op(uuid, level >= 2);
        }
        if let Some(op) = self.online.get(&uuid) {
            emit(
                &op.outbound,
                &ferrite_protocol::packets::play::EntityEvent {
                    entity_id: op.entity,
                    status: 24 + level.min(4),
                },
            );
            if let Some(registry) = self.parser_registry {
                let (actions, _) = mpsc::unbounded_channel();
                let source_for = commands::Source {
                    permission: level,
                    origin: op.pos,
                    yaw: op.yaw,
                    pitch: op.pitch,
                    uuid: Some(uuid),
                    name: Some(op.name.clone()),
                    anchor: ferrite_command::EntityAnchor::Feet,
                    dimension: op.dimension,
                    world: self.source.clone(),
                    admin: self.admin.clone(),
                    state: self.state.clone(),
                    actions,
                    tree: Some(Arc::clone(self.command_tree)),
                    function_depth: 0,
                };
                if let Ok(tree) = self.command_tree.serialize_commands(&source_for, registry) {
                    let mut packet = Vec::with_capacity(tree.body.len() + 2);
                    VarInt(16).encode(&mut packet);
                    packet.extend(tree.body);
                    let _ = op.outbound.send(Outbound::Packet(packet.into()));
                }
            }
        }
    }

    async fn apply(&mut self, action: commands::Action) -> bool {
        use commands::{Action, TeleportDestination};
        match action {
            Action::GameMode { .. }
            | Action::DefaultGameMode(_)
            | Action::Difficulty(_)
            | Action::TimeSet(_)
            | Action::TimeAdd(_)
            | Action::Weather { .. }
            | Action::Feedback(_)
            | Action::PlayerFeedback { .. }
            | Action::Broadcast(_)
            | Action::Clear { .. }
            | Action::Give { .. }
            | Action::Experience { .. }
            | Action::Summon { .. }
            | Action::SummonEntity { .. }
            | Action::SummonChain { .. }
            | Action::SummonEntityChain { .. }
            | Action::SummonCrystal { .. }
            | Action::GameRule(..)
            | Action::Enchant { .. } => false,
            // Plugin commands run in the dispatch loops, which own the plugin hooks.
            Action::Plugin { .. } => false,
            Action::World(command) => {
                let origin = commands_world::Origin {
                    pos: self.origin,
                    yaw: 0.0,
                    pitch: 0.0,
                };
                if self.cross_dimension_clone(&command, &origin) {
                    return false;
                }
                let chunk = commands_world::command_chunk(&command, &origin);
                if self.worlds.owner_world(self.world_id, chunk).is_some() {
                    if let Some(source) = world_source(self.dimensions, self.catalog, self.world_id)
                        .or_else(|| self.source.clone())
                    {
                        let tracking = Arc::clone(self.tracking);
                        // `/place template` entities spawn in the region that owns the chunk
                        // each one stands in, after the blocks are written.
                        let spawns = commands_world::template_spawns(&command, &origin);
                        let strict = command.is_strict();
                        // The player path wakes fluids through `change_block`'s signal and
                        // queues neighbour updates; the console does the same from the region.
                        let signals = self.signals.clone();
                        let dimension = self.dimension;
                        let capture = self.reply.capture.cloned();
                        if let Some(capture) = &capture {
                            capture.begin();
                        }
                        self.worlds
                            .schedule_at_world_chunk(self.world_id, chunk, move |region| {
                                let message = match commands_world::apply_world_result(
                                    &command, &origin, &*source, &tracking,
                                ) {
                                    Ok(outcome) => {
                                        for change in &outcome.changes {
                                            let at = ferrite_protocol::types::BlockPos::unpack(
                                                change.location,
                                            );
                                            let _ = signals.send(Signal::FluidChange {
                                                dimension,
                                                x: at.x,
                                                y: at.y,
                                                z: at.z,
                                            });
                                        }
                                        if !strict {
                                            region.queue_command_updates(&outcome.changes);
                                        }
                                        outcome.message
                                    }
                                    Err(message) => message,
                                };
                                tracing::info!("{message}");
                                if let Some(capture) = &capture {
                                    capture.push(&message);
                                    capture.finish();
                                }
                            });
                        for (at, record) in spawns {
                            let at =
                                ChunkPos((at[0].floor() as i32) >> 4, (at[2].floor() as i32) >> 4);
                            if self.worlds.owner_world(self.world_id, at).is_some() {
                                self.worlds.schedule_at_world_chunk(
                                    self.world_id,
                                    at,
                                    move |region| {
                                        region.add_entities(vec![record]);
                                    },
                                );
                            }
                        }
                    }
                } else if let Some(source) = self.source {
                    match commands_world::execute_with_limit(
                        &command,
                        &origin,
                        &**source,
                        ferrite_command::limits::max_block_modifications() as u128,
                    ) {
                        Ok(outcome) => self.reply.text(&outcome.message),
                        Err(error) => self.reply.text(&error),
                    }
                }
                false
            }
            Action::Data(command) => {
                match commands_data::apply_block(self.source.as_deref(), &command) {
                    Ok(feedback) => self.reply.text(&feedback.text),
                    Err(message) => self.reply.text(&message),
                }
                false
            }
            Action::Reload => {
                let world = self
                    .source
                    .as_ref()
                    .and_then(|source| source.path())
                    .map(std::path::Path::to_path_buf);
                match functions::reload(world.as_deref(), self.state) {
                    Ok(()) => self.reply.key("commands.reload.success", &[]),
                    Err(error) => self.reply.key("commands.reload.failure", &[&error]),
                }
                false
            }
            Action::DatapackList(kind) => {
                let world = self.source.as_ref().and_then(|source| source.path());
                for (key, args) in functions::datapack_list(world, kind) {
                    let args: Vec<&str> = args.iter().map(String::as_str).collect();
                    self.reply.key(key, &args);
                }
                false
            }
            Action::DatapackSet {
                pack,
                enable,
                placement,
            } => {
                let Some(world) = self
                    .source
                    .as_ref()
                    .and_then(|source| source.path())
                    .map(std::path::Path::to_path_buf)
                else {
                    self.reply.key("commands.datapack.unknown", &[&pack]);
                    return false;
                };
                let (key, args) = match functions::datapack_set(&world, &pack, enable, &placement) {
                    Ok(done) => match functions::reload(Some(&world), self.state) {
                        Ok(()) => done,
                        Err(error) => ("commands.reload.failure", vec![error]),
                    },
                    Err(failed) => failed,
                };
                let args: Vec<&str> = args.iter().map(String::as_str).collect();
                self.reply.key(key, &args);
                false
            }
            Action::DatapackCreate { id, description } => {
                let (key, args) = match self.source.as_ref().and_then(|source| source.path()) {
                    Some(world) => functions::datapack_create(world, &id, &description),
                    None => ("commands.datapack.create.io_failure", vec![id]),
                };
                let args: Vec<&str> = args.iter().map(String::as_str).collect();
                self.reply.key(key, &args);
                false
            }
            Action::Teleport {
                targets,
                destination,
                dimension,
            } => {
                let targets = match self.selection(&targets) {
                    Ok(targets) => targets,
                    Err(error) => {
                        self.reply.text(&error.to_string());
                        return false;
                    }
                };
                match destination {
                    TeleportDestination::Entity(destination) => {
                        let destination = match self.selection(&destination) {
                            Ok(mut entities) if entities.len() == 1 => entities.remove(0),
                            Ok(_) => {
                                self.reply.key("argument.entity.notfound.player", &[]);
                                return false;
                            }
                            Err(error) => {
                                self.reply.text(&error.to_string());
                                return false;
                            }
                        };
                        if !valid_teleport(destination.pos) {
                            self.reply.key("commands.teleport.invalidPosition", &[]);
                            return false;
                        }
                        self.teleport_selection(
                            &targets,
                            destination.pos,
                            destination.yaw,
                            destination.pitch,
                            dimension,
                        );
                        self.teleport_feedback(&targets, destination.pos, Some(&destination.name));
                    }
                    TeleportDestination::Location { pos, yaw, pitch } => {
                        if !valid_teleport(pos) {
                            self.reply.key("commands.teleport.invalidPosition", &[]);
                            return false;
                        }
                        for target in &targets {
                            self.teleport_selection(
                                std::slice::from_ref(target),
                                pos,
                                yaw.unwrap_or(target.yaw),
                                pitch.unwrap_or(target.pitch),
                                dimension,
                            );
                        }
                        self.teleport_feedback(&targets, pos, None);
                    }
                    TeleportDestination::FacingLocation { pos, target } => {
                        if !valid_teleport(pos) {
                            self.reply.key("commands.teleport.invalidPosition", &[]);
                            return false;
                        }
                        let (yaw, pitch) = look_angles([pos[0], pos[1] + 1.62, pos[2]], target);
                        self.teleport_selection(&targets, pos, yaw, pitch, dimension);
                        self.teleport_feedback(&targets, pos, None);
                    }
                    TeleportDestination::FacingEntity {
                        pos,
                        entity,
                        anchor,
                    } => {
                        if !valid_teleport(pos) {
                            self.reply.key("commands.teleport.invalidPosition", &[]);
                            return false;
                        }
                        let facing = match self.selection(&entity) {
                            Ok(mut entities) if entities.len() == 1 => entities.remove(0),
                            Ok(_) => {
                                self.reply.key("argument.entity.notfound.player", &[]);
                                return false;
                            }
                            Err(error) => {
                                self.reply.text(&error.to_string());
                                return false;
                            }
                        };
                        let point = [
                            facing.pos[0],
                            facing.pos[1] + anchor.offset(),
                            facing.pos[2],
                        ];
                        let (yaw, pitch) = look_angles([pos[0], pos[1] + 1.62, pos[2]], point);
                        self.teleport_selection(&targets, pos, yaw, pitch, dimension);
                        self.teleport_feedback(&targets, pos, None);
                    }
                }
                false
            }
            Action::Message { targets, text } => {
                let targets = match self.targets(&targets) {
                    Ok(targets) => targets,
                    Err(key) => {
                        self.reply.key(key, &[]);
                        return false;
                    }
                };
                for target in &targets {
                    if let Some(player) = self.online.get(&target.uuid) {
                        chat(
                            &player.outbound,
                            &feedback::render(
                                "commands.message.display.incoming",
                                &[&self.source_name, &text],
                            ),
                        );
                    }
                }
                let names = targets
                    .iter()
                    .map(|player| player.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                if self.source_uuid.is_some() {
                    self.reply
                        .key("commands.message.display.outgoing", &[&names, &text]);
                } else {
                    self.reply.text(&feedback::render(
                        "commands.message.display.outgoing",
                        &[&names, &text],
                    ));
                }
                false
            }
            Action::Damage {
                targets,
                amount,
                damage_type,
                at,
                by,
                cause,
            } => {
                let targets = match self.selection(&targets) {
                    Ok(targets) => targets,
                    Err(error) => {
                        self.reply.text(&error.to_string());
                        return false;
                    }
                };
                // `by` is the direct entity (knockback comes from it); `from` names the causing
                // entity behind it, which defaults to `by` (`new DamageSource(type, by[, cause])`).
                let direct = by.and_then(|by| {
                    self.selection(&by)
                        .ok()
                        .and_then(|found| found.into_iter().next())
                });
                let causing = cause
                    .and_then(|cause| {
                        self.selection(&cause)
                            .ok()
                            .and_then(|found| found.into_iter().next())
                    })
                    .or_else(|| direct.clone());
                let origin = at.or_else(|| direct.as_ref().map(|a| a.pos));
                // A causing player gets the kill credit and the mob's anger.
                let credit = causing.as_ref().filter(|a| a.player).map(|a| a.uuid);
                let kind = damage_kind(&damage_type);
                let props = damage_source::props(&damage_type);
                let party = |entity: &selectors::SelectedEntity| damage_source::Party {
                    name: entity.name.clone(),
                    living: entity.kind.is_none_or(|kind| {
                        ferrite_data::entity_props::get(kind).category != "misc"
                    }),
                    player: entity.player,
                    named_weapon: if entity.player {
                        commands_loot::held_weapon_name(entity.uuid)
                    } else {
                        None
                    },
                };
                let source = damage_source::Source::new(
                    &damage_type,
                    direct.as_ref().map(party),
                    causing.as_ref().map(party),
                );
                let (difficulty, game_modes) = {
                    let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                    (
                        state.difficulty,
                        state
                            .players
                            .iter()
                            .map(|p| (p.uuid, p.game_mode))
                            .collect::<std::collections::HashMap<_, _>>(),
                    )
                };
                let bypasses_invulnerability = ferrite_data::tags::contains(
                    "damage_type",
                    "bypasses_invulnerability",
                    &damage_type,
                );
                let bypasses_armor =
                    ferrite_data::tags::contains("damage_type", "bypasses_armor", &damage_type)
                        || kind.bypasses_armor();
                let no_knockback =
                    ferrite_data::tags::contains("damage_type", "no_knockback", &damage_type);
                let no_anger =
                    ferrite_data::tags::contains("damage_type", "no_anger", &damage_type);
                let knockback_origin = if no_knockback { None } else { origin };
                let aggro = if no_anger { None } else { credit };
                let exhaustion = props.as_ref().map_or(0.1, |p| p.exhaustion);
                let mut hurt = 0;
                for target in &targets {
                    if target.player {
                        // `Player.hurtServer`: creative and spectator players are invulnerable
                        // except to `bypasses_invulnerability`, and the damage scales with the
                        // difficulty when the type says so.
                        let mode = game_modes.get(&target.uuid).copied().unwrap_or(0);
                        if matches!(mode, 1 | 3) && !bypasses_invulnerability {
                            continue;
                        }
                        let applied = match &props {
                            Some(props) if source.scales_with_difficulty(props) => {
                                damage_source::scale_for_difficulty(amount, difficulty)
                            }
                            _ => amount,
                        };
                        if applied <= 0.0 {
                            continue;
                        }
                        if let Some((_, mailbox, _)) = self.mailboxes.get(&target.uuid) {
                            let killer = causing.as_ref().map(|a| a.name.as_str());
                            let block = self
                                .dimensions
                                .source(target.dimension)
                                .block(
                                    target.pos[0].floor() as i32,
                                    target.pos[1].floor() as i32,
                                    target.pos[2].floor() as i32,
                                )
                                .and_then(|state| u16::try_from(state).ok())
                                .and_then(ferrite_data::blocks::state)
                                .map(|(name, _)| name);
                            let source =
                                source
                                    .clone()
                                    .with_fall(damage_source::FallInfo::from_snapshot(
                                        0.0, applied, block,
                                    ));
                            let component = props.as_ref().map(|props| {
                                damage_source::death_message_component(
                                    props,
                                    &target.name,
                                    &source,
                                    killer,
                                )
                            });
                            let command = match component {
                                Some(death_component) => Command::DamageFrom {
                                    kind,
                                    amount: applied,
                                    exhaustion,
                                    death_component,
                                },
                                None => Command::Damage(kind, applied),
                            };
                            mailbox
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .push_back(command);
                            hurt += 1;
                            self.reply.key(
                                "commands.damage.success",
                                &[&ferrite_command::error::java_float(amount), &target.name],
                            );
                        }
                    } else {
                        self.damage_entity(
                            target.uuid,
                            target.pos,
                            amount,
                            knockback_origin,
                            aggro,
                            credit,
                            bypasses_armor,
                            target.dimension,
                        );
                        hurt += 1;
                        self.reply.key(
                            "commands.damage.success",
                            &[&ferrite_command::error::java_float(amount), &target.name],
                        );
                    }
                }
                if hurt == 0 {
                    self.reply.key("commands.damage.invulnerable", &[]);
                }
                false
            }
            Action::Spread {
                targets,
                center,
                spread,
                range,
                respect_teams,
                max_height,
            } => {
                let targets = match self.selection(&targets) {
                    Ok(targets) if !targets.is_empty() => targets,
                    Ok(_) => {
                        self.reply.key("argument.entity.notfound.entity", &[]);
                        return false;
                    }
                    Err(error) => {
                        self.reply.text(&error.to_string());
                        return false;
                    }
                };
                // Units that share one destination: each entity alone, or a whole team.
                let mut units: Vec<Vec<usize>> = Vec::new();
                {
                    let game = self.state.lock().unwrap_or_else(|e| e.into_inner());
                    let mut teams: std::collections::BTreeMap<String, Vec<usize>> =
                        std::collections::BTreeMap::new();
                    for (index, target) in targets.iter().enumerate() {
                        let team = respect_teams
                            .then(|| {
                                game.players
                                    .iter()
                                    .find(|player| player.uuid == target.uuid)
                                    .and_then(|player| player.team.clone())
                            })
                            .flatten();
                        match team {
                            Some(team) => teams.entry(team).or_default().push(index),
                            None => units.push(vec![index]),
                        }
                    }
                    units.extend(teams.into_values());
                }
                let seed = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0x9E37_79B9, |d| d.as_nanos() as u64)
                    | 1;
                let by_team = respect_teams && units.iter().any(|unit| unit.len() > 1);
                let center_text = [format!("{}", center.0), format!("{}", center.1)];
                let Some(points) =
                    commands_more::spread_points(units.len(), center, spread, range, seed)
                else {
                    let key = if by_team {
                        "commands.spreadplayers.failed.teams"
                    } else {
                        "commands.spreadplayers.failed.entities"
                    };
                    self.reply.key(
                        key,
                        &[
                            &units.len().to_string(),
                            &center_text[0],
                            &center_text[1],
                            &format!("{spread}"),
                        ],
                    );
                    return false;
                };
                for (unit, (x, z)) in units.iter().zip(&points) {
                    let (bx, bz) = (x.floor() as i32, z.floor() as i32);
                    let surface = self
                        .source
                        .as_ref()
                        .and_then(|world| world.spawn_height(bx, bz))
                        .unwrap_or(self.origin[1] as i32);
                    let y = max_height.map_or(surface, |limit| surface.min(limit));
                    let pos = [f64::from(bx) + 0.5, f64::from(y), f64::from(bz) + 0.5];
                    for &index in unit {
                        let target = &targets[index];
                        self.teleport_selection(
                            std::slice::from_ref(target),
                            pos,
                            target.yaw,
                            target.pitch,
                            self.dimension,
                        );
                    }
                }
                let mut total = 0.0;
                for (i, a) in points.iter().enumerate() {
                    total += points
                        .iter()
                        .enumerate()
                        .filter(|(j, _)| *j != i)
                        .map(|(_, b)| (a.0 - b.0).hypot(a.1 - b.1))
                        .fold(f64::MAX, f64::min)
                        .min(1.0e9);
                }
                let average = if points.len() > 1 {
                    total / points.len() as f64
                } else {
                    0.0
                };
                self.reply.key(
                    if by_team {
                        "commands.spreadplayers.success.teams"
                    } else {
                        "commands.spreadplayers.success.entities"
                    },
                    &[
                        &units.len().to_string(),
                        &center_text[0],
                        &center_text[1],
                        &format!("{average:.2}"),
                    ],
                );
                false
            }
            Action::ForceLoad {
                dimension,
                add,
                remove,
            } => {
                let batched = self.batch_chunk_holders.load(Ordering::Relaxed);
                let add: Vec<_> = add.into_iter().map(|(x, z)| ChunkPos(x, z)).collect();
                let remove: Vec<_> = remove.into_iter().map(|(x, z)| ChunkPos(x, z)).collect();
                if batched {
                    if !add.is_empty() {
                        let _ = self.signals.send(Signal::HoldBatch {
                            world: WorldId::Vanilla(dimension),
                            chunks: add,
                            add: true,
                        });
                    }
                    if !remove.is_empty() {
                        let _ = self.signals.send(Signal::HoldBatch {
                            world: WorldId::Vanilla(dimension),
                            chunks: remove,
                            add: false,
                        });
                    }
                } else {
                    for chunk in add {
                        let _ = self.signals.send(Signal::Hold {
                            world: WorldId::Vanilla(dimension),
                            chunk,
                            add: true,
                        });
                    }
                    for chunk in remove {
                        let _ = self.signals.send(Signal::Hold {
                            world: WorldId::Vanilla(dimension),
                            chunk,
                            add: false,
                        });
                    }
                }
                false
            }
            Action::Rotate { targets, to } => {
                let targets = match self.selection(&targets) {
                    Ok(targets) => targets,
                    Err(error) => {
                        self.reply.text(&error.to_string());
                        return false;
                    }
                };
                let facing = match &to {
                    commands::RotateTo::FacingEntity { entity, anchor } => {
                        match self.selection(entity) {
                            Ok(mut entities) if entities.len() == 1 => {
                                let found = entities.remove(0);
                                Some([found.pos[0], found.pos[1] + anchor.offset(), found.pos[2]])
                            }
                            Ok(_) => {
                                self.reply.key("argument.entity.notfound.entity", &[]);
                                return false;
                            }
                            Err(error) => {
                                self.reply.text(&error.to_string());
                                return false;
                            }
                        }
                    }
                    commands::RotateTo::FacingLocation(point) => Some(*point),
                    commands::RotateTo::Angles(_) => None,
                };
                for target in &targets {
                    let (yaw, pitch) = match (&to, facing) {
                        (commands::RotateTo::Angles(angles), _) => {
                            ferrite_command::arguments::coords::resolve_rotation(
                                *angles,
                                target.yaw,
                                target.pitch,
                            )
                        }
                        (_, Some(point)) => {
                            look_angles([target.pos[0], target.pos[1] + 1.62, target.pos[2]], point)
                        }
                        _ => (target.yaw, target.pitch),
                    };
                    self.teleport_selection(
                        std::slice::from_ref(target),
                        target.pos,
                        yaw,
                        pitch,
                        target.dimension,
                    );
                }
                if let Some(first) = targets.first() {
                    self.reply.key("commands.rotate.success", &[&first.name]);
                }
                false
            }
            Action::Spectate { viewer, target } => {
                let mode = self
                    .state
                    .lock()
                    .unwrap()
                    .players
                    .iter()
                    .find(|p| p.uuid == viewer)
                    .map(|p| p.game_mode);
                let Some(online) = self.online.get(&viewer) else {
                    return false;
                };
                if mode != Some(3) {
                    self.reply
                        .key("commands.spectate.not_spectator", &[&online.name]);
                    return false;
                }
                let Some(target) = target else {
                    let _ = online.outbound.send(ferrite_net::game::packet(
                        &ferrite_protocol::packets::play::SetCamera {
                            entity: VarInt(online.entity),
                        },
                    ));
                    ride::unfollow(viewer);
                    self.reply.key("commands.spectate.success.stopped", &[]);
                    return false;
                };
                let found = match self.selection(&target) {
                    Ok(mut found) if found.len() == 1 => found.remove(0),
                    Ok(_) => {
                        self.reply.key("argument.entity.toomany", &[]);
                        return false;
                    }
                    Err(error) => {
                        self.reply.text(&error.to_string());
                        return false;
                    }
                };
                if found.uuid == viewer {
                    self.reply.key("commands.spectate.self", &[]);
                    return false;
                }
                let id = match self.online.get(&found.uuid) {
                    Some(other) => other.entity,
                    None => match self
                        .state
                        .lock()
                        .unwrap()
                        .entities
                        .lock()
                        .unwrap()
                        .get(found.uuid)
                    {
                        Some(entity) => entity.network_id,
                        None => {
                            self.reply
                                .key("commands.spectate.cannot_spectate", &[&found.name]);
                            return false;
                        }
                    },
                };
                let _ = online.outbound.send(ferrite_net::game::packet(
                    &ferrite_protocol::packets::play::SetCamera { entity: VarInt(id) },
                ));
                ride::follow(viewer, found.uuid);
                self.reply
                    .key("commands.spectate.success.started", &[&found.name]);
                false
            }
            Action::Attribute {
                targets,
                attribute,
                op,
            } => {
                let targets = match self.selection(&targets) {
                    Ok(targets) => targets,
                    Err(error) => {
                        self.reply.text(&error.to_string());
                        return false;
                    }
                };
                self.run_attribute(&targets, &attribute, op);
                false
            }
            Action::ResendChunks { dimension, chunks } => {
                if let Some(source) = self.source.clone() {
                    let tracking = self.tracking.lock().unwrap_or_else(|e| e.into_inner());
                    for (x, z) in chunks {
                        if let Some(Ok(frame)) = source.get_frame(x, z, 0) {
                            let packet = Outbound::SharedFrame(frame);
                            region::broadcast_tracked_chunk(&tracking, dimension, (x, z), &packet);
                        }
                    }
                }
                false
            }
            Action::Slots {
                mode,
                target,
                slots,
                source,
            } => {
                self.run_slots(mode, target, slots, source);
                false
            }
            Action::ModifySlots {
                target,
                slots,
                modifier,
            } => {
                self.run_modify(target, slots, &modifier);
                false
            }
            Action::Ride { target, vehicle } => {
                self.run_ride(&target, vehicle.as_ref());
                false
            }
            Action::DropItems { pos, stacks, table } => {
                let chunk = ChunkPos((pos[0].floor() as i32) >> 4, (pos[2].floor() as i32) >> 4);
                if self.worlds.owner_world(self.world_id, chunk).is_none() {
                    self.reply.key("argument.pos.unloaded", &[]);
                    return false;
                }
                let (key, args) = commands_loot::success_feedback(&stacks, table.as_deref());
                self.worlds
                    .schedule_at_world_chunk(self.world_id, chunk, move |region| {
                        for stack in stacks {
                            if let (Some(name), Ok(amount)) =
                                (stack.name(), u8::try_from(stack.count))
                            {
                                region.drop_item(pos, name, amount, true, Uuid::new_v4());
                            }
                        }
                    });
                let args: Vec<&str> = args.iter().map(String::as_str).collect();
                self.reply.key(key, &args);
                false
            }
            Action::LootGive {
                targets,
                stacks,
                table,
            } => {
                let mut tracked = Vec::new();
                for target in &targets {
                    let Some((_, mailbox, _)) = self.mailboxes.get(target) else {
                        continue;
                    };
                    tracked.extend(stacks.iter().cloned());
                    for stack in &stacks {
                        let components = stack
                            .components
                            .added()
                            .filter_map(|(id, component)| Some((id, component.to_nbt().ok()?)))
                            .collect();
                        mailbox.lock().unwrap_or_else(|e| e.into_inner()).push_back(
                            Command::Give {
                                target: *target,
                                target_name: String::new(),
                                item: stack.item,
                                count: stack.count,
                                item_name: String::new(),
                                components,
                                feedback: None,
                            },
                        );
                    }
                }
                let (key, args) = commands_loot::success_feedback(&tracked, table.as_deref());
                let args: Vec<&str> = args.iter().map(String::as_str).collect();
                self.reply.key(key, &args);
                false
            }
            Action::Swing { targets, off_hand } => {
                let targets = match self.selection(&targets) {
                    Ok(targets) => targets,
                    Err(error) => {
                        self.reply.text(&error.to_string());
                        return false;
                    }
                };
                if let Some(target) = targets.iter().find(|target| {
                    !target.player
                        && target.kind.is_some_and(|kind| {
                            ferrite_data::entity_props::get(kind).attributes.is_empty()
                        })
                }) {
                    self.reply
                        .key("commands.swing.failed.notliving", &[&target.name]);
                    return false;
                }
                let action = if off_hand { 3 } else { 0 };
                for target in &targets {
                    if target.player {
                        if let Some((_, mailbox, _)) = self.mailboxes.get(&target.uuid) {
                            mailbox
                                .lock()
                                .unwrap()
                                .push_back(Command::Animate { action });
                        }
                    } else {
                        let uuid = target.uuid;
                        let chunk = ChunkPos(
                            (target.pos[0].floor() as i32) >> 4,
                            (target.pos[2].floor() as i32) >> 4,
                        );
                        if self.worlds.owner_world(self.world_id, chunk).is_some() {
                            self.worlds.schedule_at_world_chunk(
                                self.world_id,
                                chunk,
                                move |region| {
                                    region.swing_entity(uuid, action);
                                },
                            );
                        }
                    }
                }
                match targets.as_slice() {
                    [] => {}
                    [only] => self
                        .reply
                        .key("commands.swing.success.single", &[&only.name]),
                    many => {
                        let count = many.len().to_string();
                        self.reply.key("commands.swing.success.multiple", &[&count]);
                    }
                }
                false
            }
            Action::Kill { targets, .. } => {
                let targets = match self.selection(&targets) {
                    Ok(targets) => targets,
                    Err(error) => {
                        self.reply.text(&error.to_string());
                        return false;
                    }
                };
                for target in &targets {
                    if target.player {
                        // `/kill` deals `genericKill` damage on the region owning the player.
                        if let Some((_, mailbox, _)) = self.mailboxes.get(&target.uuid) {
                            mailbox
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .push_back(Command::Kill);
                        }
                    } else {
                        // The target's dimension: the console is always "in" the overworld.
                        self.kill_entity(target.uuid, target.pos, target.dimension);
                    }
                }
                if targets.len() == 1 {
                    self.reply
                        .key("commands.kill.success.single", &[&targets[0].name]);
                } else {
                    let count = targets.len().to_string();
                    self.reply.key("commands.kill.success.multiple", &[&count]);
                }
                false
            }
            Action::SetWorldSpawn { pos } => {
                self.dimensions.set_spawn(Dimension::Overworld, pos);
                false
            }
            Action::SetSpawnPoint {
                targets,
                dimension,
                pos,
            } => {
                for target in targets {
                    if let Some((_, mailbox, _)) = self.mailboxes.get(&target) {
                        mailbox
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push_back(Command::SetRespawn { dimension, pos });
                    }
                }
                false
            }
            Action::EntityTag {
                uuid,
                pos,
                dimension,
                name,
                add,
            } => {
                let chunk = ChunkPos((pos[0].floor() as i32) >> 4, (pos[2].floor() as i32) >> 4);
                if self.worlds.owner(dimension, chunk).is_some() {
                    self.worlds
                        .schedule_at_chunk(dimension, chunk, move |region| {
                            entity_save::set_entity_tag(&mut region.entities, uuid, &name, add);
                        });
                }
                false
            }
            Action::EntityNbt {
                uuid,
                pos,
                dimension,
                nbt,
            } => {
                let from = self
                    .state
                    .lock()
                    .unwrap()
                    .entities
                    .lock()
                    .unwrap()
                    .get(uuid)
                    .map_or(pos, |entity| entity.pos);
                let chunk = ChunkPos((from[0].floor() as i32) >> 4, (from[2].floor() as i32) >> 4);
                if self.worlds.owner(dimension, chunk).is_some() {
                    self.worlds
                        .schedule_at_chunk(dimension, chunk, move |region| {
                            entity_save::apply_entity_nbt(&mut region.entities, uuid, &nbt);
                        });
                }
                false
            }
            Action::Op { targets } => {
                let Some(lists) = self.admin.clone() else {
                    self.reply.text("Administration lists are unavailable");
                    return false;
                };
                let players = match self.profiles(&targets) {
                    Ok(players) => players,
                    Err(key) => {
                        self.reply.key(key, &[]);
                        return false;
                    }
                };
                let mut changed = false;
                for player in players {
                    if lists.ops.level_of(player.uuid).is_some() {
                        self.reply.key("commands.op.failed", &[]);
                        continue;
                    }
                    lists.ops.add_op(player.uuid, &player.name, 4, false);
                    self.sync_player_permission(player.uuid, 4);
                    self.reply.key("commands.op.success", &[&player.name]);
                    changed = true;
                }
                if changed {
                    flush_admin(&lists);
                }
                false
            }
            Action::Deop { targets } => {
                let Some(lists) = self.admin.clone() else {
                    self.reply.text("Administration lists are unavailable");
                    return false;
                };
                let players = match self.profiles(&targets) {
                    Ok(players) => players,
                    Err(key) => {
                        self.reply.key(key, &[]);
                        return false;
                    }
                };
                let mut changed = false;
                for player in players {
                    if !lists.ops.remove_op(player.uuid) {
                        self.reply.key("commands.deop.failed", &[]);
                        continue;
                    }
                    self.sync_player_permission(player.uuid, 0);
                    self.reply.key("commands.deop.success", &[&player.name]);
                    changed = true;
                }
                if changed {
                    flush_admin(&lists);
                }
                false
            }
            Action::WhitelistAdd { targets } => {
                let Some(lists) = self.admin.clone() else {
                    self.reply.text("Administration lists are unavailable");
                    return false;
                };
                let players = match self.profiles(&targets) {
                    Ok(players) => players,
                    Err(key) => {
                        self.reply.key(key, &[]);
                        return false;
                    }
                };
                let mut changed = false;
                for player in players {
                    if lists.whitelist.contains(player.uuid) {
                        self.reply.key("commands.whitelist.add.failed", &[]);
                        continue;
                    }
                    lists.whitelist.add(player.uuid, &player.name);
                    self.reply
                        .key("commands.whitelist.add.success", &[&player.name]);
                    changed = true;
                }
                if changed {
                    flush_admin(&lists);
                }
                false
            }
            Action::WhitelistRemove { targets } => {
                let Some(lists) = self.admin.clone() else {
                    self.reply.text("Administration lists are unavailable");
                    return false;
                };
                let players = match self.profiles(&targets) {
                    Ok(players) => players,
                    Err(key) => {
                        let removed = match &targets {
                            ferrite_command::arguments::EntityTarget::Name(name)
                                if lists.whitelist.remove_name(name) =>
                            {
                                self.reply.key("commands.whitelist.remove.success", &[name]);
                                true
                            }
                            _ => false,
                        };
                        if removed {
                            flush_admin(&lists);
                        } else {
                            self.reply.key(key, &[]);
                        }
                        return false;
                    }
                };
                let mut changed = false;
                for player in players {
                    if lists.whitelist.remove(player.uuid) {
                        self.reply
                            .key("commands.whitelist.remove.success", &[&player.name]);
                        changed = true;
                    } else {
                        self.reply.key("commands.whitelist.remove.failed", &[]);
                    }
                }
                if changed {
                    flush_admin(&lists);
                }
                false
            }
            Action::WhitelistList => {
                let Some(lists) = self.admin.clone() else {
                    self.reply.text("Administration lists are unavailable");
                    return false;
                };
                let names = lists.whitelist.names();
                if names.is_empty() {
                    self.reply.key("commands.whitelist.none", &[]);
                } else {
                    let count = names.len().to_string();
                    let joined = names.join(", ");
                    self.reply
                        .key("commands.whitelist.list", &[&count, &joined]);
                }
                false
            }
            Action::WhitelistOn => {
                if *self.whitelist {
                    self.reply.key("commands.whitelist.alreadyOn", &[]);
                } else {
                    *self.whitelist = true;
                    self.reply.key("commands.whitelist.enabled", &[]);
                }
                false
            }
            Action::WhitelistOff => {
                if !*self.whitelist {
                    self.reply.key("commands.whitelist.alreadyOff", &[]);
                } else {
                    *self.whitelist = false;
                    self.reply.key("commands.whitelist.disabled", &[]);
                }
                false
            }
            Action::WhitelistReload => {
                let Some(dir) = self.admin.as_ref().map(|lists| lists.dir().to_path_buf()) else {
                    self.reply.text("Administration lists are unavailable");
                    return false;
                };
                match AdminLists::load(&dir) {
                    Ok(lists) => {
                        *self.admin = Some(Arc::new(lists));
                        self.reply.key("commands.whitelist.reloaded", &[]);
                    }
                    Err(error) => self
                        .reply
                        .text(&format!("Failed to reload the whitelist: {error}")),
                }
                false
            }
            Action::Ban { targets, reason } => {
                let Some(lists) = self.admin.clone() else {
                    self.reply.text("Administration lists are unavailable");
                    return false;
                };
                let players = match self.profiles(&targets) {
                    Ok(players) => players,
                    Err(key) => {
                        self.reply.key(key, &[]);
                        return false;
                    }
                };
                let mut changed = false;
                for player in players {
                    if lists.bans.is_banned(player.uuid) {
                        self.reply.key("commands.ban.failed", &[]);
                        continue;
                    }
                    lists
                        .bans
                        .ban(player.uuid, &player.name, &reason, &self.source_name, None);
                    if let Some(online) = self.online.get(&player.uuid) {
                        let _ = online.outbound.send(Outbound::Disconnect(reason.clone()));
                    }
                    self.reply
                        .key("commands.ban.success", &[&player.name, &reason]);
                    changed = true;
                }
                if changed {
                    flush_admin(&lists);
                }
                false
            }
            Action::BanIp { target, reason } => {
                let Some(lists) = self.admin.clone() else {
                    self.reply.text("Administration lists are unavailable");
                    return false;
                };
                let Some(ip) = commands::parse_ip(&target) else {
                    self.reply.key("commands.banip.invalid", &[]);
                    return false;
                };
                if lists.bans.is_ip_banned(&ip.to_string()) {
                    self.reply.key("commands.banip.failed", &[]);
                    return false;
                }
                lists
                    .bans
                    .ban_ip(&ip.to_string(), &reason, &self.source_name, None);
                flush_admin(&lists);
                self.reply
                    .key("commands.banip.success", &[&ip.to_string(), &reason]);
                false
            }
            Action::Pardon { targets } => {
                let Some(lists) = self.admin.clone() else {
                    self.reply.text("Administration lists are unavailable");
                    return false;
                };
                let players = match self.profiles(&targets) {
                    Ok(players) => players,
                    Err(key) => {
                        let name = match &targets {
                            ferrite_command::arguments::EntityTarget::Name(name) => Some(name),
                            _ => None,
                        };
                        let removed = name.and_then(|name| {
                            lists
                                .bans
                                .player_bans()
                                .into_iter()
                                .find(|ban| ban.name.eq_ignore_ascii_case(name))
                        });
                        if let Some(ban) = removed {
                            lists.bans.unban(ban.uuid);
                            flush_admin(&lists);
                            self.reply.key("commands.pardon.success", &[name.unwrap()]);
                        } else {
                            self.reply.key(key, &[]);
                        }
                        return false;
                    }
                };
                let mut changed = false;
                for player in players {
                    if lists.bans.unban(player.uuid) {
                        self.reply.key("commands.pardon.success", &[&player.name]);
                        changed = true;
                    } else {
                        self.reply.key("commands.pardon.failed", &[]);
                    }
                }
                if changed {
                    flush_admin(&lists);
                }
                false
            }
            Action::PardonIp { target } => {
                let Some(lists) = self.admin.clone() else {
                    self.reply.text("Administration lists are unavailable");
                    return false;
                };
                let Some(ip) = commands::parse_ip(&target) else {
                    self.reply.key("commands.pardonip.invalid", &[]);
                    return false;
                };
                if lists.bans.unban_ip(&ip.to_string()) {
                    flush_admin(&lists);
                    self.reply
                        .key("commands.pardonip.success", &[&ip.to_string()]);
                } else {
                    self.reply.key("commands.pardonip.failed", &[]);
                }
                false
            }
            Action::BanList { ips } => {
                let Some(lists) = self.admin.clone() else {
                    self.reply.text("Administration lists are unavailable");
                    return false;
                };
                if ips {
                    let bans = lists.bans.ip_bans();
                    if bans.is_empty() {
                        self.reply.key("commands.banlist.none", &[]);
                    } else {
                        let count = bans.len().to_string();
                        self.reply.key("commands.banlist.list", &[&count]);
                        for ban in bans {
                            self.reply.key(
                                "commands.banlist.entry",
                                &[&ban.ip, &ban.source, &ban.reason],
                            );
                        }
                    }
                } else {
                    let bans = lists.bans.player_bans();
                    if bans.is_empty() {
                        self.reply.key("commands.banlist.none", &[]);
                    } else {
                        let count = bans.len().to_string();
                        self.reply.key("commands.banlist.list", &[&count]);
                        for ban in bans {
                            self.reply.key(
                                "commands.banlist.entry",
                                &[&ban.name, &ban.source, &ban.reason],
                            );
                        }
                    }
                }
                false
            }
            Action::Kick { targets, reason } => {
                let players = match self.targets(&targets) {
                    Ok(players) => players,
                    Err(key) => {
                        self.reply.key(key, &[]);
                        return false;
                    }
                };
                for player in players {
                    if let Some(online) = self.online.get(&player.uuid) {
                        let _ = online.outbound.send(Outbound::Disconnect(reason.clone()));
                    }
                    self.reply
                        .key("commands.kick.success", &[&player.name, &reason]);
                }
                false
            }
            Action::Stop => {
                self.reply.key("commands.stop.stopping", &[]);
                let _ = self.stop.send(true);
                let (complete, _) = oneshot::channel();
                let _ = self.events.send(GameMessage::Shutdown { complete });
                true
            }
            Action::SaveAll { flush: _ } => {
                self.reply.key("commands.save.saving", &[]);
                let result = if let Some(source) = self.source {
                    source.flush_all().await
                } else {
                    Ok(())
                };
                match result {
                    Ok(()) => self.reply.key("commands.save.success", &[]),
                    Err(error) => {
                        tracing::error!(%error, "save-all failed");
                        self.reply.key("commands.save.failed", &[]);
                    }
                }
                false
            }
            Action::SaveOn => {
                if *self.saving {
                    self.reply.key("commands.save.alreadyOn", &[]);
                } else {
                    *self.saving = true;
                    self.reply.key("commands.save.enabled", &[]);
                }
                false
            }
            Action::SaveOff => {
                if !*self.saving {
                    self.reply.key("commands.save.alreadyOff", &[]);
                } else {
                    *self.saving = false;
                    self.reply.key("commands.save.disabled", &[]);
                }
                false
            }
            Action::Tps => {
                let lines = if self.reply.outbound.is_some() {
                    self.profiler.tps_lines()
                } else {
                    self.profiler.tps_lines_plain()
                };
                for line in lines {
                    self.reply.text(&line);
                }
                false
            }
            Action::Pregen {
                radius,
                start,
                count,
                dimension,
            } => {
                let msg = match (start, count) {
                    (Some((x, z)), Some(total)) => {
                        spawn_pregen_area(self.dimensions.clone(), x, z, total, dimension)
                    }
                    _ => spawn_pregen_job(self.dimensions.clone(), radius, dimension),
                };
                self.reply.text(&msg);
                false
            }
            Action::Mspt => {
                let lines = if self.reply.outbound.is_some() {
                    self.profiler.mspt_lines()
                } else {
                    self.profiler.mspt_lines_plain()
                };
                for line in lines {
                    self.reply.text(&line);
                }
                false
            }
            Action::ProfileStart => {
                match self.profiler.start_profile() {
                    Ok(()) => self
                        .reply
                        .text("Profiling started; run /profile stop to dump the slowest systems"),
                    Err(error) => self.reply.text(&format!("Cannot start profiling: {error}")),
                }
                false
            }
            Action::ProfileExport => {
                match self.profiler.stop_profile() {
                    Ok(report) => {
                        let html = ferrite_profiler::flamegraph::render_flamegraph_html(
                            &report.lines().join("\n"),
                            "Ferrite-MC Live Profile Flamegraph",
                        );
                        let ts = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map_or(0, |d| d.as_secs());
                        let path = format!("profile-flamegraph-{ts}.html");
                        match std::fs::write(&path, html) {
                            Ok(()) => self
                                .reply
                                .text(&format!("Exported HTML flamegraph to {path}")),
                            Err(error) => self
                                .reply
                                .text(&format!("Failed to write flamegraph: {error}")),
                        }
                    }
                    Err(error) => self.reply.text(&format!("profile export failed: {error}")),
                }
                false
            }
            Action::Backup { label } => {
                let world_dir = std::path::PathBuf::from("world");
                let backup_root = std::path::PathBuf::from("backups");
                self.reply
                    .text("Started non-blocking live world backup in backups/...");
                tokio::task::spawn_blocking(move || {
                    match backup::run_backup(&world_dir, &backup_root, label.as_deref(), 10) {
                        Ok(sum) => tracing::info!(
                            dest = %sum.destination.display(),
                            files = sum.files_copied,
                            bytes = sum.total_bytes,
                            pruned = sum.pruned_old,
                            "live world backup completed"
                        ),
                        Err(error) => tracing::warn!(%error, "live world backup failed"),
                    }
                });
                false
            }
            Action::ProfileStop => {
                match self.profiler.stop_profile() {
                    Ok(report) => {
                        for line in report.lines() {
                            self.reply.text(&line);
                        }
                    }
                    Err(error) => self.reply.text(&format!("Cannot stop profiling: {error}")),
                }
                false
            }
            Action::Packets { targets, packet } => {
                if targets.is_empty() {
                    for player in self.online.values() {
                        packet.send_to(&player.outbound);
                    }
                } else {
                    for target in &targets {
                        if let Some(player) = self.online.get(target) {
                            packet.send_to(&player.outbound);
                        }
                    }
                }
                false
            }
            Action::Effect {
                targets,
                effect,
                amplifier,
                duration,
                hide_particles,
            } => {
                // The client packet keeps command order; the region owns the ticking store.
                for target in targets {
                    if let Some(player) = self.online.get(&target) {
                        let _ = player
                            .outbound
                            .send(ferrite_net::game::packet(&UpdateMobEffect {
                                entity_id: VarInt(player.entity),
                                effect: VarInt(effect),
                                amplifier: VarInt(amplifier),
                                duration: VarInt(duration),
                                // ambient | show particles | show icon, like a normal potion
                                // effect; `hideParticles` clears the particle bit.
                                flags: if hide_particles { 0b100 } else { 0b110 },
                            }));
                    }
                    if let Some((_, mailbox, _)) = self.mailboxes.get(&target) {
                        mailbox.lock().unwrap_or_else(|e| e.into_inner()).push_back(
                            Command::ApplyEffect {
                                effect,
                                amplifier,
                                duration,
                                notify: false,
                            },
                        );
                    }
                }
                false
            }
            Action::RemoveEffect { targets, effect } => {
                for target in targets {
                    if let Some(player) = self.online.get(&target) {
                        let _ = player
                            .outbound
                            .send(ferrite_net::game::packet(&RemoveMobEffect {
                                entity_id: VarInt(player.entity),
                                effect: VarInt(effect),
                            }));
                    }
                    if let Some((_, mailbox, _)) = self.mailboxes.get(&target) {
                        mailbox.lock().unwrap_or_else(|e| e.into_inner()).push_back(
                            Command::RemoveEffect {
                                effect: Some(effect),
                                notify: false,
                            },
                        );
                    }
                }
                false
            }
        }
    }
}
fn release_hold(
    worlds: &Worlds,
    holds: &mut HashMap<(WorldId, ChunkPos), usize>,
    signals: &mpsc::UnboundedSender<Signal>,
    world: WorldId,
    chunk: ChunkPos,
) {
    release_holds(worlds, holds, signals, world, [chunk]);
}
fn release_holds(
    worlds: &Worlds,
    holds: &mut HashMap<(WorldId, ChunkPos), usize>,
    signals: &mpsc::UnboundedSender<Signal>,
    world: WorldId,
    chunks: impl IntoIterator<Item = ChunkPos>,
) {
    let mut released = Vec::new();
    for chunk in chunks {
        let Some(count) = holds.get_mut(&(world, chunk)) else {
            continue;
        };
        *count -= 1;
        if *count > 0 {
            // Another player still views the chunk, so its region hold stays: dropping it here
            // would unload the chunk and remove every mob for the remaining viewers.
            continue;
        }
        holds.remove(&(world, chunk));
        released.push(chunk);
    }
    defer_release_many(worlds, signals, world, released, true);
}
fn add_holds(
    worlds: &Worlds,
    holds: &mut HashMap<(WorldId, ChunkPos), usize>,
    entity_root: Option<std::path::PathBuf>,
    world: WorldId,
    chunks: impl IntoIterator<Item = ChunkPos>,
) {
    let chunks: Vec<_> = chunks
        .into_iter()
        .filter(|&chunk| {
            let count = holds.entry((world, chunk)).or_default();
            *count += 1;
            *count == 1
        })
        .collect();
    if chunks.is_empty() {
        return;
    }
    if !worlds.schedulers.contains_key(&world) {
        // The world was unloaded while the signal was queued: drop the holds just recorded.
        for chunk in &chunks {
            holds.remove(&(world, *chunk));
        }
        return;
    }
    worlds.add_chunks(world, chunks.iter().copied());
    let tasks = chunks.into_iter().map(|chunk| {
        let dir = entity_root.clone();
        let transient = worlds.transient_entities.clone();
        let task: ferrite_region::RegionTask<Region> = Box::new(move |region| {
            region.hold_chunk(chunk);
            let cached = transient.and_then(|transient| {
                transient
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&(world, chunk))
            });
            if let Some(entities) = cached {
                region.add_entities(
                    Arc::try_unwrap(entities).unwrap_or_else(|cached| (*cached).clone()),
                );
            } else if let Some(dir) = dir {
                region.add_entities(entity_save::load(&dir, (chunk.0, chunk.1)));
            }
        });
        (chunk, task)
    });
    worlds.schedule_at_chunks(world, tasks);
}
/// Where a world keeps its entity sidecars: a vanilla dimension under the main world root, a
/// runtime world under its own directory.
fn world_storage_root(
    base: Option<&std::path::Path>,
    world: WorldId,
    catalog: &RuntimeWorldCatalog,
) -> Option<std::path::PathBuf> {
    match world {
        WorldId::Vanilla(dimension) => base.map(|base| dimension.storage_root(base)),
        WorldId::Runtime(id) => {
            let descriptor = catalog.get(id)?;
            Some(descriptor.dimension.storage_root(descriptor.source.path()?))
        }
    }
}
/// The chunk source behind a world identity, if that world is still loaded.
/// The world a `/clone` `from`/`to` argument names: a vanilla dimension, a runtime world by its
/// resource key, or `here` when the argument is absent. Vanilla's `DimensionArgument` message
/// (`argument.dimension.invalid`: "Unknown dimension '%s'") answers anything else.
fn clone_world(
    named: &Option<String>,
    here: WorldId,
    catalog: &RuntimeWorldCatalog,
) -> Result<WorldId, String> {
    let Some(key) = named else { return Ok(here) };
    Dimension::from_key(key)
        .map(WorldId::Vanilla)
        .or_else(|| {
            catalog
                .by_key(key)
                .map(|descriptor| WorldId::Runtime(descriptor.id))
        })
        .ok_or_else(|| format!("Unknown dimension '{key}'"))
}

fn world_source(
    dimensions: &DimensionRegistry,
    catalog: &RuntimeWorldCatalog,
    world: WorldId,
) -> Option<Arc<anvil::AnvilChunkSource>> {
    match world {
        WorldId::Vanilla(dimension) => Some(dimensions.source(dimension).clone()),
        WorldId::Runtime(id) => catalog
            .get(id)
            .map(|descriptor| Arc::clone(&descriptor.source)),
    }
}
#[cfg(test)]
mod clone_world_tests {
    use super::*;

    #[test]
    fn clone_worlds_resolve_vanilla_keys_and_reject_unknown_ones_with_vanillas_message() {
        let catalog = RuntimeWorldCatalog::default();
        let here = WorldId::Vanilla(Dimension::Overworld);
        let name = |key: &str| Some(key.to_owned());
        assert_eq!(clone_world(&None, here, &catalog), Ok(here));
        assert_eq!(
            clone_world(&name("minecraft:the_nether"), here, &catalog),
            Ok(WorldId::Vanilla(Dimension::Nether))
        );
        assert_eq!(
            clone_world(&name("ferrite:missing"), here, &catalog),
            Err("Unknown dimension 'ferrite:missing'".to_owned())
        );
    }
}

#[cfg(test)]
mod integration;

/// The fixture world is generated locally (`python tools/make_fixture_world.py`) and gitignored,
/// so CI has no copy: every test that reads it skips instead of failing.
#[cfg(test)]
fn fixture_version_root() -> Option<std::path::PathBuf> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3");
    let level = root.join("fixture-world/world/level.dat");
    if !level.exists() {
        eprintln!("SKIP fixture-world test: {} absent", level.display());
        return None;
    }
    Some(root)
}

#[cfg(test)]
mod anvil_tests {
    #[test]
    fn fixture_chunk_encodes_stored_lighting() {
        let Some(root) = super::fixture_version_root() else {
            return;
        };
        let registry = ferrite_world::RuntimeRegistry::load(root.join("generated")).unwrap();
        let path = root.join("fixture-world/world");
        let packet = super::anvil::read_chunk(&path, &registry, 0, 0)
            .unwrap()
            .unwrap();
        assert!(!packet.is_empty());
    }
}

#[test]
fn fixture_spawn_comes_from_level_dat() {
    let Some(root) = fixture_version_root() else {
        return;
    };
    assert_eq!(
        anvil::read_spawn(&root.join("fixture-world/world")).unwrap(),
        [0, 80, 112]
    );
}

#[tokio::test]
async fn modified_chunk_is_written_on_flush() {
    let Some(root) = fixture_version_root() else {
        return;
    };
    let fixture = root.join("fixture-world/world/dimensions/minecraft/overworld/region/r.0.0.mca");
    let temp = std::env::temp_dir().join(format!("ferrite-save-{}", uuid::Uuid::new_v4()));
    let dir = temp.join("dimensions/minecraft/overworld/region");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(fixture, dir.join("r.0.0.mca")).unwrap();
    let registry = ferrite_world::RuntimeRegistry::load(root.join("generated")).unwrap();
    let region = ferrite_world::RegionFile::open(dir.join("r.0.0.mca"), 0, 0).unwrap();
    let data = region.read_chunk(0, 7).unwrap().unwrap();
    let (_, tag) = ferrite_nbt::binary::read_named(&data).unwrap();
    let mut chunk = ferrite_world::chunk_from_nbt(&tag, -64, 384, &registry).unwrap();
    use ferrite_world::BlockStateRegistry;
    let air = registry
        .block_id("minecraft:air", &std::collections::BTreeMap::new())
        .unwrap();
    let stone = registry
        .block_id("minecraft:stone", &std::collections::BTreeMap::new())
        .unwrap();
    let value = if chunk.block(0, 68, 0) == Some(air) {
        stone
    } else {
        air
    };
    chunk.set_block(0, 68, 0, value, &registry).unwrap();
    let source = anvil::AnvilChunkSource::new(temp.clone(), registry);
    let mut light = ferrite_world::LightData {
        sky: vec![ferrite_world::LightSection::Unknown; 26],
        block: vec![ferrite_world::LightSection::Unknown; 26],
    };
    light.block[9] = ferrite_world::LightSection::Data(std::sync::Arc::new([0x11; 2048]));
    source.mark_modified(0, 7, chunk, &light).unwrap();
    let world = World::start_with(Some(source), [0, 68, 112]);
    world.shutdown().await.unwrap();
    let data = region.read_chunk(0, 7).unwrap().unwrap();
    let (_, tag) = ferrite_nbt::binary::read_named(&data).unwrap();
    let ferrite_nbt::Tag::Compound(ref root_tag) = tag else {
        panic!("chunk root")
    };
    let Some(ferrite_nbt::Tag::List(ferrite_nbt::List::Compound(sections))) =
        root_tag.get("sections")
    else {
        panic!("sections")
    };
    let section = sections
        .iter()
        .find(|s| s.get("Y") == Some(&ferrite_nbt::Tag::Byte(4)))
        .unwrap();
    assert_eq!(
        section.get("BlockLight"),
        Some(&ferrite_nbt::Tag::ByteArray(vec![0x11; 2048]))
    );
    let registry = ferrite_world::RuntimeRegistry::load(root.join("generated")).unwrap();
    let chunk = ferrite_world::chunk_from_nbt(&tag, -64, 384, &registry).unwrap();
    assert_eq!(chunk.block(0, 68, 0), Some(value));
    std::fs::remove_dir_all(temp).unwrap();
}
#[test]
fn operator_permissions_require_the_configured_uuid() {
    let settings = WorldSettings {
        gamemode: 1,
        max_players: 20,
        ops: vec![Operator {
            uuid: Uuid::from_u128(10),
            level: 3,
        }],
        plugins: None,
        ..Default::default()
    };
    assert_eq!(settings.permission(Uuid::from_u128(11)), 0);
    assert_eq!(settings.permission(Uuid::from_u128(10)), 3);
}

#[tokio::test]
async fn memory_chunk_block_mutation_is_visible() {
    let source = anvil::AnvilChunkSource::new_memory();
    while source.get(0, 0, 0).is_none() {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    let before = source.block(0, 64, 0).unwrap();
    assert_ne!(before, 0);
    source.set_block(0, 64, 0, 0).unwrap();
    assert_eq!(source.block(0, 64, 0), Some(0));
}

#[tokio::test]
async fn gamerules_persist_across_world_restart() {
    let dir = tempfile::tempdir().unwrap();
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
    let source = anvil::AnvilChunkSource::new(
        dir.path().to_path_buf(),
        ferrite_world::RuntimeRegistry::load(root).unwrap(),
    );
    let world = World::start_with(Some(source.clone()), [0, 65, 0]);
    world
        .console_command("gamerule random_tick_speed 0".into())
        .await
        .unwrap();
    world
        .console_command("gamerule spawn_mobs false".into())
        .await
        .unwrap();
    world.shutdown().await.unwrap();
    assert!(dir.path().join("data/minecraft/game_rules.dat").exists());
    let reloaded = World::start_with(Some(source), [0, 65, 0]);
    assert_eq!(reloaded.random_tick_speed.load(Ordering::Relaxed), 0);
    assert_eq!(
        reloaded
            .game_rules
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get("spawn_mobs"),
        Some(ferrite_command::gamerule::RuleValue::Boolean(false))
    );
    reloaded.shutdown().await.unwrap();
}

#[tokio::test]
async fn forceload_batches_and_unbatched_modes_both_settle_region_holds() {
    let chunks: Vec<ChunkPos> = (0..4)
        .flat_map(|x| (0..4).map(move |z| ChunkPos(x, z)))
        .collect();
    for batched in [true, false] {
        let world = World::start();
        world.set_batch_chunk_holders(batched);
        world
            .console_command("forceload add 0 0 63 63".into())
            .await
            .unwrap();
        world
            .sync_chunk_holds(Dimension::Overworld, chunks.clone(), true)
            .await
            .unwrap();
        assert!(
            world
                .console_command("summon minecraft:pig 8 65 8".into())
                .await
                .is_ok()
        );
        assert!(
            world
                .console_command("forceload query 0 0".into())
                .await
                .is_ok()
        );
        world
            .console_command("forceload remove all".into())
            .await
            .unwrap();
        world
            .sync_chunk_holds(Dimension::Overworld, chunks.clone(), false)
            .await
            .unwrap();
        assert!(
            world
                .console_command("forceload query 0 0".into())
                .await
                .is_err()
        );
        world.shutdown().await.unwrap();
    }
}

#[tokio::test]
async fn console_command_output_returns_vanilla_feedback_text() {
    let world = World::start();
    let (stop, list) = world.console_command_output("list".into()).await.unwrap();
    assert!(!stop);
    assert_eq!(list, "There are 0 of a max of 20 players online: ");
    let (_, time) = world
        .console_command_output("/time query time".into())
        .await
        .unwrap();
    assert!(
        time.starts_with("Clock minecraft:overworld is at "),
        "{time}"
    );
    assert!(!time.contains('\u{a7}'));
    let error = world
        .console_command_output("definitelynotacommand".into())
        .await
        .unwrap_err();
    assert!(!error.is_empty());
    assert!(!error.contains('\u{a7}'));
    let (stop, _) = world.console_command_output("stop".into()).await.unwrap();
    assert!(stop);
    world.shutdown().await.unwrap();
}

#[test]
fn console_capture_strips_formatting_codes() {
    let capture = ConsoleCapture::default();
    capture.push("\u{a7}cRed \u{a7}rplain");
    capture.push("second");
    assert_eq!(
        capture.take(),
        vec!["Red plain".to_owned(), "second".to_owned()]
    );
}

/// A console `/setblock` must reach the same fluid scheduling as the player path: water placed
/// over air flows on its own, and the command's feedback comes back as text.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn console_setblock_water_schedules_fluid_ticks_and_reports() {
    let source = anvil::AnvilChunkSource::new_memory();
    let world = World::start_with(Some(source.clone()), [0, 65, 0]);
    world
        .console_command("forceload add 0 0 0 0".into())
        .await
        .unwrap();
    loop {
        if let Some(result) = source.get(0, 0, 0) {
            result.unwrap();
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    world
        .sync_chunk_holds(Dimension::Overworld, vec![ChunkPos(0, 0)], true)
        .await
        .unwrap();
    let (_, text) = world
        .console_command_output("setblock 8 80 8 minecraft:water".into())
        .await
        .unwrap();
    assert_eq!(text, "Changed the block at 8, 80, 8");
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while source.block(8, 79, 8).unwrap_or(0) == 0 {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("water placed by the console flows down");
    world.shutdown().await.unwrap();
}

/// RCON over a real TCP socket reaches the same console pipeline: replies carry the command
/// feedback and a console `/setblock` of water wakes the fluid.
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn rcon_round_trip_returns_feedback_and_runs_side_effects() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    async fn send(stream: &mut tokio::net::TcpStream, id: i32, kind: i32, body: &str) {
        let mut buf = Vec::new();
        buf.extend_from_slice(&((body.len() + 10) as i32).to_le_bytes());
        buf.extend_from_slice(&id.to_le_bytes());
        buf.extend_from_slice(&kind.to_le_bytes());
        buf.extend_from_slice(body.as_bytes());
        buf.extend_from_slice(&[0, 0]);
        stream.write_all(&buf).await.unwrap();
    }
    async fn receive(stream: &mut tokio::net::TcpStream) -> (i32, i32, String) {
        let mut len = [0u8; 4];
        stream.read_exact(&mut len).await.unwrap();
        let mut payload = vec![0u8; i32::from_le_bytes(len) as usize];
        stream.read_exact(&mut payload).await.unwrap();
        let id = i32::from_le_bytes(payload[0..4].try_into().unwrap());
        let kind = i32::from_le_bytes(payload[4..8].try_into().unwrap());
        let end = payload.len() - 2;
        (
            id,
            kind,
            String::from_utf8(payload[8..end].to_vec()).unwrap(),
        )
    }
    let source = anvil::AnvilChunkSource::new_memory();
    let world = Arc::new(World::start_with(Some(source.clone()), [0, 65, 0]));
    world
        .console_command("forceload add 0 0 0 0".into())
        .await
        .unwrap();
    loop {
        if let Some(result) = source.get(0, 0, 0) {
            result.unwrap();
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    world
        .sync_chunk_holds(Dimension::Overworld, vec![ChunkPos(0, 0)], true)
        .await
        .unwrap();
    let port = {
        let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        probe.local_addr().unwrap().port()
    };
    let runtime = tokio::runtime::Handle::current();
    let handler_world = Arc::clone(&world);
    let handler: crate::rcon::RconCommandHandler = Arc::new(move |command: String| {
        match runtime.block_on(handler_world.console_command_output(command)) {
            Ok((_, text)) => text,
            Err(error) => error,
        }
    });
    let server = crate::rcon::spawn_rcon_server(
        crate::rcon::RconConfig {
            bind_address: format!("127.0.0.1:{port}"),
            password: "secret".into(),
        },
        handler,
    )
    .await
    .unwrap();
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    send(&mut stream, 7, 3, "secret").await;
    assert_eq!(receive(&mut stream).await, (7, 2, String::new()));
    send(&mut stream, 8, 2, "list").await;
    assert_eq!(
        receive(&mut stream).await,
        (
            8,
            0,
            "There are 0 of a max of 20 players online: ".to_owned()
        )
    );
    send(&mut stream, 9, 2, "time query time").await;
    let (id, kind, clock) = receive(&mut stream).await;
    assert_eq!((id, kind), (9, 0));
    assert!(
        clock.starts_with("Clock minecraft:overworld is at "),
        "{clock}"
    );
    send(&mut stream, 10, 2, "time query daytime").await;
    let (id, _, failure) = receive(&mut stream).await;
    assert_eq!(id, 10);
    assert_eq!(
        failure,
        "Unknown element 'minecraft:daytime' of type 'minecraft:timeline'"
    );
    send(&mut stream, 11, 2, "setblock 8 80 8 minecraft:water").await;
    assert_eq!(
        receive(&mut stream).await,
        (11, 0, "Changed the block at 8, 80, 8".to_owned())
    );
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while source.block(8, 79, 8).unwrap_or(0) == 0 {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("water placed over RCON flows down");
    server.abort();
    drop(stream);
    assert!(world.console_command("stop".into()).await.unwrap());
}

#[tokio::test]
async fn max_players_rejects_excess_players_while_allowing_reconnect() {
    let world = World::start();
    let make_join = |session: u64, uuid: Uuid, name: &str| {
        let (outbound, rx) = ferrite_net::game::OutboundSender::channel(64 * 1024);
        let msg = ferrite_net::game::GameMessage::Joined {
            session,
            uuid,
            name: name.to_owned(),
            properties: Vec::new(),
            address: None,
            dimension_type: 0,
            biome: 0,
            view_distance: 4,
            online_mode: false,
            secure_chat: false,
            chat_type: 0,
            chat_visibility: 0,
            max_players: 1,
            outbound,
        };
        (msg, rx)
    };

    let u1 = Uuid::from_u128(101);
    let u2 = Uuid::from_u128(102);

    let (m1, mut rx1) = make_join(1, u1, "Alice");
    world.sender.send(m1).unwrap();
    let first = tokio::time::timeout(std::time::Duration::from_secs(2), rx1.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(!matches!(first, ferrite_net::game::Outbound::Disconnect(_)));

    let (m2, mut rx2) = make_join(2, u2, "Bob");
    world.sender.send(m2).unwrap();
    let second = tokio::time::timeout(std::time::Duration::from_secs(2), rx2.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(
        second,
        ferrite_net::game::Outbound::Disconnect(ref msg) if msg == "The server is full!"
    ));

    // Same UUID reconnect still replaces the existing session rather than tripping max_players.
    let (m1_rejoin, mut rx1_rejoin) = make_join(3, u1, "Alice");
    world.sender.send(m1_rejoin).unwrap();
    let rejoined = tokio::time::timeout(std::time::Duration::from_secs(2), rx1_rejoin.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(!matches!(
        rejoined,
        ferrite_net::game::Outbound::Disconnect(_)
    ));

    world.shutdown().await.unwrap();
}

#[test]
fn fallback_place_tree_builds_oak_and_respects_solid_obstructions() {
    let origin = [8, 64, 8];
    let context = generator::TreeContext {
        min: [4, 63, 4],
        size: [9, 12, 9],
        blocks: vec![0; 9 * 12 * 9],
    };
    let placed = fallback_place_tree("minecraft:oak", origin, false, &context);
    assert!(
        placed.blocks.len() >= 25,
        "expected trunk + canopy blocks, got {}",
        placed.blocks.len()
    );
    let oak_log = ferrite_data::blocks::default_state("minecraft:oak_log").unwrap();
    let oak_leaves = ferrite_data::blocks::default_state("minecraft:oak_leaves").unwrap();
    assert!(
        placed
            .blocks
            .iter()
            .any(|&(p, s)| p == origin && s == oak_log)
    );
    assert!(placed.blocks.iter().any(|&(_, s)| s == oak_leaves));

    // Solid stone directly above the sapling blocks tree growth.
    let mut blocked = context;
    let stone = u32::from(ferrite_data::blocks::default_state("minecraft:stone").unwrap());
    let (ux, uy, uz) = (4usize, 2usize, 4usize); // origin + (0, 1, 0)
    blocked.blocks[(uy * blocked.size[2] + uz) * blocked.size[0] + ux] = stone;
    let obstructed = fallback_place_tree("minecraft:oak", origin, false, &blocked);
    assert!(obstructed.blocks.is_empty());
}
