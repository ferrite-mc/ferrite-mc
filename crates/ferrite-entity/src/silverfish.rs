//! Silverfish block behaviors: `Silverfish$SilverfishMergeWithStoneGoal` (a silverfish hides in a
//! neighbouring host block) and `Silverfish$SilverfishWakeUpFriendsGoal` (a hurt silverfish breaks
//! the infested blocks around it). The host/infested pairs follow `InfestedBlock`.

use ferrite_data::blocks;

/// Host block names and their infested counterparts (`InfestedBlock.HOST_TO_INFESTED_BLOCK`).
const PAIRS: [(&str, &str); 7] = [
    ("minecraft:stone", "minecraft:infested_stone"),
    ("minecraft:cobblestone", "minecraft:infested_cobblestone"),
    ("minecraft:stone_bricks", "minecraft:infested_stone_bricks"),
    (
        "minecraft:mossy_stone_bricks",
        "minecraft:infested_mossy_stone_bricks",
    ),
    (
        "minecraft:cracked_stone_bricks",
        "minecraft:infested_cracked_stone_bricks",
    ),
    (
        "minecraft:chiseled_stone_bricks",
        "minecraft:infested_chiseled_stone_bricks",
    ),
    ("minecraft:deepslate", "minecraft:infested_deepslate"),
];

/// Ticks a hurt silverfish waits before it wakes its friends (`lookForFriends = 20`).
pub const WAKE_DELAY_TICKS: u8 = 20;
/// Horizontal reach of the wake-up scan and its vertical reach (`±10` and `±5`).
pub const WAKE_RADIUS: i32 = 10;
pub const WAKE_HEIGHT: i32 = 5;
/// Most blocks one wake-up breaks, so one hurt silverfish cannot lag a region.
pub const WAKE_MAX_BLOCKS: usize = 8;

/// The infested state for a host block (`InfestedBlock.infestedStateByHost`).
pub fn infested_by_host(state: u16) -> Option<u16> {
    let (name, _) = blocks::state(state)?;
    let (_, infested) = PAIRS.iter().find(|(host, _)| *host == name)?;
    blocks::default_state(infested.strip_prefix("minecraft:")?)
}

/// The host state for an infested block (`InfestedBlock.hostStateByInfested`).
pub fn host_by_infested(state: u16) -> Option<u16> {
    let (name, _) = blocks::state(state)?;
    let (host, _) = PAIRS.iter().find(|(_, infested)| *infested == name)?;
    blocks::default_state(host.strip_prefix("minecraft:")?)
}

/// Whether the state is one of the infested blocks.
pub fn is_infested(state: u16) -> bool {
    host_by_infested(state).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_and_infested_states_convert_both_ways() {
        let stone = blocks::default_state("stone").unwrap();
        let infested = infested_by_host(stone).unwrap();
        assert!(is_infested(infested));
        assert_eq!(host_by_infested(infested), Some(stone));
        assert!(infested_by_host(infested).is_none());
        let dirt = blocks::default_state("dirt").unwrap();
        assert!(infested_by_host(dirt).is_none() && !is_infested(dirt));
        for (host, infested) in PAIRS {
            let host = blocks::default_state(host.strip_prefix("minecraft:").unwrap()).unwrap();
            let state = infested_by_host(host).unwrap();
            assert_eq!(
                blocks::state(state).unwrap().0,
                infested_name(host),
                "pair for {host}"
            );
            let _ = infested;
        }
    }

    fn infested_name(host: u16) -> &'static str {
        let (name, _) = blocks::state(host).unwrap();
        PAIRS.iter().find(|(h, _)| *h == name).unwrap().1
    }
}
