//! Nether fortress piece layout: the bounding boxes of the bridge and castle pieces that a
//! fortress start grows into, so `spawn_overrides` with `bounding_box: piece` can test the
//! piece a position is in instead of the whole structure's bounds.
//!
//! The layout follows the shape of vanilla's `NetherFortressPieces` (a bridge crossing start,
//! bridge pieces that branch into castle corridors, a throne and an entrance, a 112-block reach
//! and per-kind piece limits) with Ferrite's own deterministic random stream.

use std::collections::VecDeque;

/// How far a fortress may reach from its start piece.
const REACH: i32 = 112;
/// The most pieces a fortress grows.
const MAX_PIECES: usize = 40;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    BridgeStraight,
    BridgeCrossing,
    RoomCrossing,
    StairsRoom,
    Throne,
    Entrance,
    BridgeEnd,
    CorridorStraight,
    CorridorCrossing,
    CorridorRight,
    CorridorLeft,
    CorridorStairs,
    CorridorBalcony,
    StalkRoom,
}

impl Kind {
    /// `(width, height, length, y offset)` of the piece's box along its facing.
    fn size(self) -> (i32, i32, i32, i32) {
        match self {
            Self::BridgeStraight => (5, 10, 19, -3),
            Self::BridgeCrossing => (19, 10, 19, -3),
            Self::RoomCrossing => (7, 9, 7, -2),
            Self::StairsRoom => (7, 11, 7, -2),
            Self::Throne => (7, 8, 9, 0),
            Self::Entrance => (13, 14, 13, -5),
            Self::BridgeEnd => (5, 10, 8, -3),
            Self::CorridorStraight | Self::CorridorCrossing => (5, 7, 5, 0),
            Self::CorridorRight | Self::CorridorLeft => (5, 7, 5, 0),
            Self::CorridorStairs => (5, 14, 10, -7),
            Self::CorridorBalcony => (9, 7, 9, 0),
            Self::StalkRoom => (13, 14, 13, -5),
        }
    }
}

/// `(kind, weight, max count)`; a max of 0 is unlimited.
const BRIDGE: &[(Kind, u32, usize)] = &[
    (Kind::BridgeStraight, 30, 0),
    (Kind::BridgeCrossing, 10, 4),
    (Kind::RoomCrossing, 10, 4),
    (Kind::StairsRoom, 10, 3),
    (Kind::Throne, 5, 2),
    (Kind::Entrance, 5, 1),
];
const CASTLE: &[(Kind, u32, usize)] = &[
    (Kind::CorridorStraight, 25, 0),
    (Kind::CorridorCrossing, 15, 5),
    (Kind::CorridorRight, 5, 10),
    (Kind::CorridorLeft, 5, 10),
    (Kind::CorridorStairs, 10, 3),
    (Kind::CorridorBalcony, 7, 2),
    (Kind::StalkRoom, 5, 2),
];

fn mix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

fn next(state: &mut u64, bound: u32) -> u32 {
    *state = mix64(*state);
    ((*state >> 32) as u32) % bound.max(1)
}

/// Horizontal direction as a unit step: 0 north (-z), 1 east, 2 south, 3 west.
const STEP: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];

#[derive(Clone, Copy)]
struct Piece {
    kind: Kind,
    facing: usize,
    bounds: [i32; 6],
}

/// The box of a piece whose entry is `entry` (the middle of its back edge) and that grows along
/// `facing`.
fn make(kind: Kind, entry: [i32; 3], facing: usize) -> Piece {
    let (w, h, l, dy) = kind.size();
    let (fx, fz) = STEP[facing];
    // Lateral axis is the facing rotated clockwise.
    let (rx, rz) = STEP[(facing + 1) % 4];
    let half = w / 2;
    let a = [entry[0] + rx * -half, entry[2] + rz * -half];
    let b = [
        entry[0] + rx * half + fx * (l - 1),
        entry[2] + rz * half + fz * (l - 1),
    ];
    let y0 = entry[1] + dy;
    Piece {
        kind,
        facing,
        bounds: [
            a[0].min(b[0]),
            y0,
            a[1].min(b[1]),
            a[0].max(b[0]),
            y0 + h - 1,
            a[1].max(b[1]),
        ],
    }
}

fn overlaps(a: &[i32; 6], b: &[i32; 6]) -> bool {
    a[0] <= b[3] && a[3] >= b[0] && a[1] <= b[4] && a[4] >= b[1] && a[2] <= b[5] && a[5] >= b[2]
}

/// The entry points of a piece's exits: forward, left and right of its facing, each as the
/// middle of the box edge and the direction it would grow in.
fn exits(piece: &Piece) -> [([i32; 3], usize); 3] {
    let b = piece.bounds;
    let (cx, cz) = ((b[0] + b[3]) / 2, (b[2] + b[5]) / 2);
    let y = b[1] - piece.kind.size().3;
    let edge = |dir: usize| -> [i32; 3] {
        match dir {
            0 => [cx, y, b[2] - 1],
            1 => [b[3] + 1, y, cz],
            2 => [cx, y, b[5] + 1],
            _ => [b[0] - 1, y, cz],
        }
    };
    let f = piece.facing;
    [
        (edge(f), f),
        (edge((f + 3) % 4), (f + 3) % 4),
        (edge((f + 1) % 4), (f + 1) % 4),
    ]
}

/// Which exits a piece kind opens (forward, left, right).
fn opens(kind: Kind) -> [bool; 3] {
    match kind {
        Kind::BridgeStraight | Kind::CorridorStraight | Kind::CorridorStairs => {
            [true, false, false]
        }
        Kind::BridgeCrossing | Kind::RoomCrossing | Kind::CorridorCrossing => [true, true, true],
        Kind::StairsRoom => [false, true, true],
        Kind::Entrance => [true, false, false],
        Kind::CorridorRight => [false, false, true],
        Kind::CorridorLeft => [false, true, false],
        Kind::Throne | Kind::BridgeEnd | Kind::CorridorBalcony | Kind::StalkRoom => [false; 3],
    }
}

/// Whether a piece's exits lead into the castle half of the fortress.
fn castle_exit(kind: Kind) -> bool {
    matches!(kind, Kind::Entrance | Kind::StairsRoom)
        || matches!(
            kind,
            Kind::CorridorStraight
                | Kind::CorridorCrossing
                | Kind::CorridorRight
                | Kind::CorridorLeft
                | Kind::CorridorStairs
        )
}

fn pick(table: &[(Kind, u32, usize)], used: &[(Kind, usize)], rng: &mut u64) -> Option<Kind> {
    let count = |k: Kind| used.iter().find(|(u, _)| *u == k).map_or(0, |(_, n)| *n);
    let open: Vec<_> = table
        .iter()
        .filter(|(k, _, max)| *max == 0 || count(*k) < *max)
        .collect();
    let total: u32 = open.iter().map(|(_, w, _)| *w).sum();
    if total == 0 {
        return None;
    }
    let mut roll = next(rng, total);
    for (kind, weight, _) in open {
        if roll < *weight {
            return Some(*kind);
        }
        roll -= *weight;
    }
    None
}

/// The piece boxes (`[min_x, min_y, min_z, max_x, max_y, max_z]`) of the fortress that starts in
/// chunk `(chunk_x, chunk_z)`; `y_min..=y_max` is the range its start height is drawn from.
pub(super) fn layout(
    seed: u64,
    chunk_x: i32,
    chunk_z: i32,
    y_min: i32,
    y_max: i32,
) -> Vec<[i32; 6]> {
    let mut rng = mix64(seed ^ (chunk_x as u64).wrapping_mul(0x2545_F491) ^ (chunk_z as u64) << 32);
    let origin_y = y_min + next(&mut rng, (y_max - y_min).max(1) as u32) as i32;
    let start_x = chunk_x * 16 + 2;
    let start_z = chunk_z * 16 + 2;
    let facing = next(&mut rng, 4) as usize;
    let start = make(Kind::BridgeCrossing, [start_x, origin_y, start_z], facing);
    let mut pieces = vec![start];
    let mut used: Vec<(Kind, usize)> = vec![(Kind::BridgeCrossing, 1)];
    let mut queue: VecDeque<Piece> = VecDeque::from([start]);
    while let Some(parent) = queue.pop_front() {
        if pieces.len() >= MAX_PIECES {
            break;
        }
        let open = opens(parent.kind);
        for (i, (entry, dir)) in exits(&parent).into_iter().enumerate() {
            if !open[i] || pieces.len() >= MAX_PIECES {
                continue;
            }
            let far = (entry[0] - start_x).abs() > REACH || (entry[2] - start_z).abs() > REACH;
            let table = if castle_exit(parent.kind) {
                CASTLE
            } else {
                BRIDGE
            };
            let kind = if far {
                Kind::BridgeEnd
            } else {
                pick(table, &used, &mut rng).unwrap_or(Kind::BridgeEnd)
            };
            let mut candidate = make(kind, entry, dir);
            if pieces
                .iter()
                .any(|p| overlaps(&p.bounds, &candidate.bounds))
            {
                candidate = make(Kind::BridgeEnd, entry, dir);
                if pieces
                    .iter()
                    .any(|p| overlaps(&p.bounds, &candidate.bounds))
                {
                    continue;
                }
            }
            if candidate.bounds[1] < 10 || candidate.bounds[4] > 120 {
                continue;
            }
            match used.iter_mut().find(|(k, _)| *k == candidate.kind) {
                Some((_, n)) => *n += 1,
                None => used.push((candidate.kind, 1)),
            }
            pieces.push(candidate);
            queue.push_back(candidate);
        }
    }
    pieces.into_iter().map(|p| p.bounds).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fortress_grows_a_connected_set_of_disjoint_pieces_within_reach() {
        let pieces = layout(1234, 10, -7, 48, 70);
        assert!(
            pieces.len() > 3,
            "a fortress is more than its start: {}",
            pieces.len()
        );
        assert!(pieces.len() <= MAX_PIECES);
        for (i, a) in pieces.iter().enumerate() {
            for b in &pieces[i + 1..] {
                assert!(!overlaps(a, b), "{a:?} overlaps {b:?}");
            }
            assert!(a[0] >= 10 * 16 + 2 - REACH - 20 && a[3] <= 10 * 16 + 2 + REACH + 20);
        }
        assert_eq!(layout(1234, 10, -7, 48, 70), pieces, "deterministic");
        assert_ne!(
            layout(99, 10, -7, 48, 70),
            pieces,
            "the seed changes the shape"
        );
    }

    #[test]
    fn a_fortress_covers_far_less_than_its_whole_reach() {
        let pieces = layout(5, 0, 0, 48, 70);
        let covered: i64 = pieces
            .iter()
            .map(|b| i64::from(b[3] - b[0] + 1) * i64::from(b[5] - b[2] + 1))
            .sum();
        let hull = i64::from(2 * REACH) * i64::from(2 * REACH);
        assert!(
            covered < hull / 2,
            "pieces are a sparse tree, not a filled square"
        );
    }
}
