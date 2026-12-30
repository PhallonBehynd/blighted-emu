// SPDX-License-Identifier: AGPL-3.0-or-later
//! The nests: totem mobs that keep enemies of their own standing around them.
//!
//! **Observed** (game paks, build 25810808, the `AI_Spawner` entity of each nest's slice,
//! `recovered/make-nests.py`): an area spawner that spawns when it is enabled, keeps its
//! population (`m_liveCount` alive, `m_minRespawnRange` seconds to the next one) at the three
//! entities `sp01` to `sp03`, and has all its `m_destroySpawnsOn...` flags off: the enemies that
//! live stay when the nest dies. The withered nest starts it 1.5 s after it stands. **Inferred**:
//! the other nests wait as long, and an enemy whose variant names no level has its nest's.
//!
//! The nests inside a dungeon's encounters are encounter mobs; they do the same here.

use nw_content::mob_prefabs::ASSET_ID_LEN;
use nw_formats::objectstream::lowercase_crc32;
use nw_sim_core::Position;
use nw_world::records::VitalsSpawn;

use super::{Mobs, mob_entity};

/// The time from the first look at a standing nest to its first enemies.
const FIRST_WAIT_MS: u64 = 1_500;
/// The time between two looks at the nests.
const LOOK_MS: u64 = 250;
/// The spawn places of a nest.
const PLACES: usize = 3;

/// What a nest keeps around it.
struct NestKind {
    /// The nest's vitals row.
    nest: &'static str,
    /// Its enemy's vitals row and category.
    enemy: &'static str,
    category: &'static str,
    /// Its enemy's level; `None`: the nest's.
    level: Option<u32>,
    /// The creature slice its enemy shows.
    slice: [u8; ASSET_ID_LEN],
    /// How many it keeps alive.
    alive: usize,
    /// The time from an enemy's death to the next one.
    respawn_ms: u64,
    /// Its spawn places, metres from the nest.
    places: [[f32; 3]; PLACES],
}

/// `slices/characters/disabledgatherablevariants/desert_scorpion_small_nogatherable`.
const SMALL_SCORPION: [u8; ASSET_ID_LEN] = [
    0x13, 0x75, 0xd0, 0xbb, 0xa4, 0xbc, 0x51, 0xe6, 0x92, 0x30, 0xb9, 0x9e, 0x6f, 0x62, 0xe3, 0x1c,
];

const NESTS: [NestKind; 6] = [
    // `slices/characters/totems/totem_withered_nest`: Amrine.
    NestKind {
        nest: "Totem_Withered_Nest_DG_Windsward_00",
        enemy: "Risen_Whole_Body_DG_Windsward_00_Minion",
        category: "Risen_Whole_Body_DG_Windsward_00",
        level: None,
        // `slices/characters/risen`, the look of `Risen_Whole_Body_DG_Windsward_00`.
        slice: [
            0x49, 0x7a, 0x00, 0x37, 0x65, 0x3a, 0x53, 0xcc, 0x9b, 0x26, 0x77, 0xb2, 0xda, 0x93,
            0x2a, 0xde,
        ],
        alive: 3,
        respawn_ms: 5_000,
        places: [
            [0.017, 2.0, 0.1],
            [2.018, -0.44, 0.1],
            [-0.996, -1.417, 0.1],
        ],
    },
    // `slices/characters/totems/totem_dryad_nest_01`: the Garden of Genesis.
    NestKind {
        nest: "Totem_Dryad_Nest_DG_Edengrove_00",
        enemy: "Swamp_Fiend_DG_Edengrove_00_Minion",
        category: "Swamp_Fiend_DG_Edengrove_00_Minion",
        level: None,
        slice: [
            0xa8, 0xc7, 0xc5, 0x32, 0xc3, 0x0d, 0x53, 0x40, 0x8c, 0xd8, 0x87, 0xa5, 0xb5, 0x8a,
            0xdb, 0x1d,
        ],
        alive: 3,
        respawn_ms: 5_000,
        places: [
            [-0.458, 3.926, 0.175],
            [2.468, 2.557, -0.003],
            [-3.543, 1.488, 0.184],
        ],
    },
    // `slices/dungeon/firstlight/dungeon_firstlight_01_nest_chameleon`: the only slice that
    // uses this vitals row in a script.
    NestKind {
        nest: "Totem_Withered_Nest_25_ELITE",
        enemy: "FL_DG_FirstLight_01_Chameleon",
        category: "FL_DG_FirstLight_01_Chameleon",
        level: Some(68),
        slice: [
            0xc3, 0xd0, 0xd7, 0x4a, 0xe4, 0x25, 0x5f, 0x5a, 0x95, 0x6f, 0x6b, 0x2c, 0x36, 0xe3,
            0x5d, 0x16,
        ],
        alive: 2,
        respawn_ms: 5_000,
        places: [
            [0.391, 5.337, -0.205],
            [1.025, -4.879, 0.113],
            [-3.892, -2.401, 0.515],
        ],
    },
    // `slices/pois/brimstone/totem_scorpion_nest_sm`.
    NestKind {
        nest: "Totem_Scorpion_Nest_ELITE",
        enemy: "Desert_Scorpion_Small",
        category: "Desert_Small_Scorpion_16BS12",
        level: None,
        slice: SMALL_SCORPION,
        alive: 1,
        respawn_ms: 5_000,
        places: [[0.0; 3]; PLACES],
    },
    // `slices/pois/brimstone/totem_scorpion_nest_sm_elitehunt_ordealscorpioegg`.
    NestKind {
        nest: "Totem_Scorpion_Nest_Scorpio_ELITE",
        enemy: "Desert_Scorpion_Small",
        category: "Desert_Small_Scorpion_16BS12",
        level: None,
        slice: SMALL_SCORPION,
        alive: 1,
        respawn_ms: 5_000,
        places: [[0.0; 3]; PLACES],
    },
    // `slices/worldevents/universal/gimmicks/totems/totem_rat_nest`.
    NestKind {
        nest: "Totem_Rat_Nest_ELITE",
        enemy: "Rat_PlagueRat_Baby_17DW06_10205",
        category: "Rat_PlagueRat_17DW06_10205",
        level: Some(65),
        slice: [
            0x5b, 0x77, 0x90, 0x9e, 0x35, 0x3f, 0x57, 0x74, 0xa6, 0xe3, 0x0e, 0x38, 0xdd, 0x8a,
            0x43, 0xc9,
        ],
        alive: 3,
        respawn_ms: 9_000,
        places: [
            [0.806, -0.136, 0.476],
            [-1.421, 0.375, 0.307],
            [0.827, -2.231, 0.307],
        ],
    },
];

/// The creature slice of each nest's enemy, by its vitals id: some have no look of their own (the
/// minion of the withered nest).
pub fn looks() -> impl Iterator<Item = (u32, [u8; ASSET_ID_LEN])> {
    NESTS
        .iter()
        .map(|kind| (lowercase_crc32(kind.enemy), kind.slice))
}

/// The enemies of one standing nest.
#[derive(Debug, Clone, Default, PartialEq)]
struct Nest {
    /// The enemy of each spawn place.
    standing: [Option<u64>; PLACES],
    /// When each missing enemy comes.
    due_ms: Vec<u64>,
}

/// The nests that stand near players, by spawn index.
#[derive(Debug, Clone, Default)]
pub(super) struct Nests {
    nests: std::collections::BTreeMap<u32, Nest>,
    looked_ms: u64,
}

impl Mobs {
    /// The nests at `now_ms`: each living, awake nest is kept at its count of living enemies
    /// (module text). A dead nest is forgotten; its living enemies stay. A sleeping one keeps its
    /// count: the user, 2026-12-28 (Amrine), found eight enemies at a nest that keeps three,
    /// because each time it woke it sent three more beside those that still stood.
    pub(super) fn tick_nests(&mut self, now_ms: u64) {
        if now_ms < self.nests.looked_ms.saturating_add(LOOK_MS) {
            return;
        }
        self.nests.looked_ms = now_ms;
        let standing: Vec<(u32, &'static NestKind, Position, u32)> = self
            .awake_mobs()
            .filter(|(_, mob)| mob.dead_since_ms.is_none() && !mob.health.is_dead())
            .filter_map(|(index, mob)| {
                let spawn = self.spawn_of(index)?;
                let kind = NESTS
                    .iter()
                    .find(|kind| lowercase_crc32(kind.nest) == spawn.vitals_id)?;
                Some((index, kind, mob.position, spawn.level))
            })
            .collect();
        let mut nests = std::mem::take(&mut self.nests.nests);
        nests.retain(|index, _| self.is_alive(*index));
        for (index, kind, at, level) in standing {
            let nest = nests.entry(index).or_insert_with(|| Nest {
                due_ms: vec![now_ms.saturating_add(FIRST_WAIT_MS); kind.alive],
                ..Nest::default()
            });
            for place in &mut nest.standing {
                let gone =
                    place.is_some_and(|enemy| self.health(enemy).is_none_or(|left| left == 0));
                if gone {
                    *place = None;
                    nest.due_ms.push(now_ms.saturating_add(kind.respawn_ms));
                }
            }
            let waiting = nest.due_ms.len();
            nest.due_ms.retain(|due_ms| now_ms < *due_ms);
            // Whatever brought them, no more than its count stand around it.
            let there = self
                .summoned
                .iter()
                .filter(|(enemy, brought)| {
                    brought.owner == mob_entity(index) && self.is_alive(**enemy)
                })
                .count();
            let room = kind.alive.saturating_sub(there);
            for _ in (nest.due_ms.len()..waiting).take(room) {
                let Some(free) = nest.standing.iter().position(Option::is_none) else {
                    break;
                };
                nest.standing[free] =
                    self.spawn_nestling(index, kind, at, kind.places[free], level, now_ms);
                if nest.standing[free].is_none() {
                    tracing::warn!(nest = kind.nest, enemy = kind.enemy, "no enemy of a nest");
                }
            }
        }
        self.nests.nests = nests;
    }

    /// Spawns an enemy of a nest of `kind` and `level` that stands at `at`, `offset` from it.
    fn spawn_nestling(
        &mut self,
        nest: u32,
        kind: &NestKind,
        at: Position,
        offset: [f32; 3],
        level: u32,
        now_ms: u64,
    ) -> Option<u64> {
        let spawn = VitalsSpawn {
            vitals_id: lowercase_crc32(kind.enemy),
            category_id: lowercase_crc32(kind.category),
            level: kind.level.unwrap_or(level),
            position: [at.x + offset[0], at.y + offset[1], at.z + offset[2]],
            ..VitalsSpawn::default()
        };
        let enemy = self.bring_one(mob_entity(nest), spawn, (kind.slice, None), now_ms)?;
        tracing::debug!(nest = kind.nest, enemy, "a nest's enemy");
        Some(enemy)
    }
}
