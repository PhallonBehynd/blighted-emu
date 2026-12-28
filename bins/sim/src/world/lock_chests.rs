// SPDX-License-Identifier: AGPL-3.0-or-later
//! The lids of the open world's locked loot chests (local add-on).
//!
//! 339 chests of the open world (`Master_LootLock`) name a second object in `LootLockSlice`: the
//! coffin, or the chest with its lock, that a player sees and opens first. The server never sent
//! it, so the chests could be looted but not seen (user video, 2026-12-27). Each one is now an
//! object of its own at the chest's place, from the table [`TABLE_FILE`] of the content folder.
//!
//! The table is read out of the game's own files, so it is not in this repository: without it no
//! lid is placed. One line per chest, 19 cells split by tabs, in the order [`Row::of`] reads:
//! the chest's id (hex), its place (x, y, z), its rotation (4 numbers), its scale, the asset id of
//! the `LootLockSlice` (hex), the loot's gatherable, the lid's gatherable, the component slots of
//! position, gatherable and interact, and the slot and length of the opening and shutting timeline.
//!
//! - **Tombs** (`16BS_LegionStoneTomb`): two steps. The chest's own gather node is locked
//!   ([`Nodes::lock`]) until a player opened the lid; [`SHUT_AGAIN_MS`] after that the lid shuts
//!   and the node locks again.
//! - **Every other kind** (ancient glyph, tarot, beast glyph, buried treasure): user rule
//!   2026-12-27, nobody needs a glyph, a tarot card or a beast sigil and anyone may loot. They
//!   stand open from the start and their chest is never locked.
//!
//! Inferred: the look of an opened object is the depleted gatherable state with the open
//! timeline at its end, as for the gates ([`super::gates`]); no retail capture of one.
//!
//! [`Nodes::lock`]: super::gathering::Nodes::lock

use std::sync::OnceLock;

use nw_formats::objectstream::lowercase_crc32;
use nw_messages::timeline_state::TimelineState;
use nw_messages::{
    BundleMember, InteractState, MemberState, PositionInTheWorldReplicatedState, RAW_ID_LEN,
    Rotation, Scale, WorldPosition,
};
use nw_sim_core::Position;

use super::SimWorld;
use super::crafting::{Station, dynamic_ref};
use super::encounter_roots::card;
use super::gates::{gatherable_member, seconds_ms, timeline_member};

const TABLE_FILE: &str = "lock_chests.tsv";
/// The columns of a line of [`TABLE_FILE`].
const COLUMNS: usize = 19;
/// The first step that a player does by hand: a tomb's.
const TOMB: &str = "16BS_LegionStoneTomb";
/// The gatherable states of a shut and of an opened lid.
const SHUT: u8 = 4;
const OPENED: u8 = 8;
/// How long after its opening a lid shuts (the tombs' `MinRespawnRate` = `MaxRespawnRate`).
const SHUT_AGAIN_MS: u64 = 360_000;
/// The chest's gather point is this near to the chest, m.
const ON_POINT_M: f32 = 1.0;
/// The namespace of the lids' ids.
const LID_NAMESPACE: u64 = 0x6c6f_636b_6c69_6473;

/// One chest of the table.
#[derive(Debug, Clone, PartialEq)]
struct Row {
    /// The id of its chest.
    chest: [u8; RAW_ID_LEN],
    at: [f32; 3],
    turn: [f32; 4],
    scale: f32,
    /// The slice of its lid.
    asset: [u8; 16],
    /// The gatherable of the chest's loot and of the lid.
    loot: String,
    step: String,
    position_slot: u64,
    gatherable_slot: u64,
    interact_slot: u64,
    /// The slot and the length of its opening and of its shutting timeline.
    opening: (u64, f32),
    shutting: (u64, f32),
}

impl Row {
    fn of(line: &str) -> Option<Self> {
        let cells: Vec<&str> = line.split('\t').collect();
        if cells.len() != COLUMNS {
            return None;
        }
        let number = |index: usize| cells[index].parse::<f32>().ok();
        let slot = |index: usize| cells[index].parse::<u64>().ok();
        let mut chest = [0; RAW_ID_LEN];
        chest[..8].copy_from_slice(&bytes(cells[0])?);
        Some(Self {
            chest,
            at: [number(1)?, number(2)?, number(3)?],
            turn: [number(4)?, number(5)?, number(6)?, number(7)?],
            scale: number(8)?,
            asset: bytes(cells[9])?.try_into().ok()?,
            loot: cells[10].to_owned(),
            step: cells[11].to_owned(),
            position_slot: slot(12)?,
            gatherable_slot: slot(13)?,
            interact_slot: slot(14)?,
            opening: (slot(15)?, number(16)?),
            shutting: (slot(17)?, number(18)?),
        })
    }

    fn position(&self) -> Position {
        let [x, y, z] = self.at;
        Position { x, y, z }
    }

    /// Whether a player opens it by hand first.
    fn has_first_step(&self) -> bool {
        self.step == TOMB
    }
}

/// The bytes of the hex text `text`.
fn bytes(text: &str) -> Option<Vec<u8>> {
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(text.get(at..at + 2)?, 16).ok())
        .collect()
}

/// The chests of the table.
fn rows() -> &'static [Row] {
    static ROWS: OnceLock<Vec<Row>> = OnceLock::new();
    ROWS.get_or_init(|| {
        let path = nw_content::layout::content_dir().join(TABLE_FILE);
        match std::fs::read_to_string(&path) {
            Ok(table) => table.lines().filter_map(Row::of).collect(),
            Err(error) => {
                tracing::info!(path = %path.display(), %error, "no lids of locked chests");
                Vec::new()
            }
        }
    })
}

/// What a lid does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Shut,
    /// Its opening timeline plays until `until_ms`; the chest stays locked.
    Opening {
        until_ms: u64,
    },
    /// Open until `until_ms`; `None`: for good.
    Open {
        until_ms: Option<u64>,
    },
}

/// A lid that stands in the world.
#[derive(Debug, Clone)]
struct Lid {
    row: &'static Row,
    gde_ref: [u8; RAW_ID_LEN],
    number: u64,
    phase: Phase,
    /// The version of its timelines' lists, one more at each change.
    version: u64,
}

impl Lid {
    /// Its states in its phase; `moves`: its change just now, whose timeline plays.
    fn states(&self, moves: bool) -> Vec<BundleMember> {
        let row = self.row;
        let shut = self.phase == Phase::Shut;
        let (opening, shutting) = match (self.phase, moves) {
            (Phase::Shut, true) => (
                TimelineState::unplayed(self.version),
                TimelineState::start(self.version),
            ),
            (Phase::Shut, false) => (
                TimelineState::unplayed(self.version),
                TimelineState::unplayed(self.version),
            ),
            (Phase::Opening { .. }, true) => (
                TimelineState::start(self.version),
                TimelineState::unplayed(self.version),
            ),
            (Phase::Opening { .. } | Phase::Open { .. }, _) => (
                TimelineState::end(self.version, row.opening.1),
                TimelineState::unplayed(self.version),
            ),
        };
        let mut states = vec![
            gatherable_member(row.gatherable_slot, if shut { SHUT } else { OPENED }),
            BundleMember {
                component: row.interact_slot,
                state: MemberState::Interact(InteractState {
                    enabled: Some(shut),
                    has_interactors: None,
                }),
            },
        ];
        states.extend(timeline_member(row.opening.0, &opening));
        states.extend(timeline_member(row.shutting.0, &shutting));
        states
    }

    /// Its spawn members: its card, its place and its states.
    fn members(&self) -> Vec<BundleMember> {
        let row = self.row;
        let [x, y, z] = row.at;
        let mut members = vec![
            card(row.asset, self.gde_ref),
            BundleMember {
                component: row.position_slot,
                state: MemberState::Position(PositionInTheWorldReplicatedState {
                    position: WorldPosition::from_metres(x, y, z),
                    rotation: Some(Rotation::of_quaternion(row.turn)),
                    scale: ((row.scale - 1.0).abs() > 0.001)
                        .then(|| Scale::per_axis([row.scale; 3])),
                }),
            },
        ];
        members.extend(self.states(false));
        members
    }
}

/// The lids of the open world.
#[derive(Debug, Default)]
pub(super) struct LockChests {
    placed: bool,
    lids: Vec<Lid>,
}

impl SimWorld {
    /// Puts the lids up once, on the sim of the open world: the chests whose gather point its
    /// level has. The chest under a shut lid is locked.
    fn place_lock_chests(&mut self) {
        if self.lock_chests.placed || self.instance_sim {
            return;
        }
        self.lock_chests.placed = true;
        let (mut two_steps, mut own) = (0_usize, 0_usize);
        for (index, row) in rows().iter().enumerate() {
            let near = self.content.gather_points.within(
                lowercase_crc32(&row.loot),
                row.position(),
                ON_POINT_M,
            );
            let Some((point, at)) = near.first().copied() else {
                continue;
            };
            let phase = if row.has_first_step() {
                self.nodes.lock(row.chest, point, at);
                two_steps += 1;
                Phase::Shut
            } else {
                Phase::Open { until_ms: None }
            };
            own += usize::from(self.own_chest_at(at));
            let mut lid = Lid {
                row,
                gde_ref: dynamic_ref(LID_NAMESPACE, index),
                number: 0,
                phase,
                version: 1,
            };
            lid.number = self.stations.place_camp(|_| Station {
                gde_ref: lid.gde_ref,
                position: row.position(),
                station_type: String::new(),
                name: Vec::new(),
                members: lid.members(),
            });
            self.lock_chests.lids.push(lid);
        }
        let placed = self.lock_chests.lids.len();
        if placed > 0 {
            tracing::info!(
                placed,
                two_steps,
                per_player = own,
                table = rows().len(),
                "chest lids"
            );
        }
    }

    /// The slot key of the shut lid whose id is `gde_ref`, within `reach_m` of `position`.
    pub(super) fn lock_chest_at(
        &self,
        gde_ref: &[u8; RAW_ID_LEN],
        position: Position,
        reach_m: f32,
    ) -> Option<u64> {
        self.lock_chests
            .lids
            .iter()
            .find(|lid| lid.gde_ref == *gde_ref)
            .filter(|lid| {
                lid.phase == Phase::Shut
                    && lid.row.position().horizontal_distance(position) <= reach_m
            })
            .map(|lid| lid.number)
    }

    /// A player's gather of the lid of slot key `number` ended at `now_ms`: it opens.
    pub(super) fn lock_chest_opened(&mut self, number: u64, now_ms: u64) {
        if let Some(index) = self
            .lock_chests
            .lids
            .iter()
            .position(|lid| lid.number == number && lid.phase == Phase::Shut)
        {
            let length_ms = seconds_ms(self.lock_chests.lids[index].row.opening.1);
            let until_ms = now_ms.saturating_add(length_ms);
            self.turn_lid(index, Phase::Opening { until_ms });
        }
    }

    /// The lids whose time came: an opened one frees its chest, an old one shuts unless a player
    /// loots its chest at that moment.
    pub(super) fn lock_chests_tick(&mut self, now_ms: u64) {
        self.place_lock_chests();
        for index in 0..self.lock_chests.lids.len() {
            let lid = &self.lock_chests.lids[index];
            let chest = lid.row.chest;
            match lid.phase {
                Phase::Opening { until_ms } if now_ms >= until_ms => {
                    self.nodes.set_locked(&chest, false);
                    self.turn_lid(
                        index,
                        Phase::Open {
                            until_ms: Some(now_ms.saturating_add(SHUT_AGAIN_MS)),
                        },
                    );
                }
                Phase::Open {
                    until_ms: Some(until_ms),
                } if now_ms >= until_ms && !self.nodes.in_use(&chest) => {
                    self.nodes.set_locked(&chest, true);
                    self.turn_lid(index, Phase::Shut);
                }
                _ => {}
            }
        }
    }

    /// Lid `index` goes to `phase`; the players near it see it move.
    fn turn_lid(&mut self, index: usize, phase: Phase) {
        let lid = &mut self.lock_chests.lids[index];
        lid.phase = phase;
        lid.version += 1;
        let (number, members, changed) = (lid.number, lid.members(), lid.states(true));
        tracing::info!(number, ?phase, at = ?lid.row.at, "chest lid");
        self.stations
            .change_camp(number, |own| *own = members, changed);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::placed_points::PlacedPoints;
    use crate::player_content::PlayerContent;
    use crate::world::tests::{NOW, world_with_spawns};

    /// The chest of the user's video in Reekwater, `05WC_ReekwaterUpLevelTomb_1`.
    const CHEST: [u8; 8] = [0x2b, 0x7d, 0x29, 0x1b, 0x31, 0x99, 0x9b, 0xc5];

    fn row_of(chest: [u8; 8]) -> &'static Row {
        rows()
            .iter()
            .find(|row| row.chest[..8] == chest)
            .expect("row")
    }

    fn world_at(row: &Row) -> SimWorld {
        let mut world = world_with_spawns(Vec::new());
        world.content = Arc::new(PlayerContent {
            gather_points: PlacedPoints::of([(lowercase_crc32(&row.loot), row.position())]),
            ..(*world.content).clone()
        });
        world
    }

    #[test]
    #[ignore = "needs lock_chests.tsv in NW_CONTENT_DIR"]
    fn every_line_of_the_table_reads() {
        assert_eq!(rows().len(), 339);
        assert_eq!(
            rows().iter().filter(|row| row.has_first_step()).count(),
            144
        );
        let mut ids: Vec<_> = rows().iter().map(|row| row.chest).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 339, "each chest once");
    }

    /// The user's tomb: locked under a shut lid, free once the lid is open, locked again when it
    /// shuts.
    #[test]
    #[ignore = "needs lock_chests.tsv in NW_CONTENT_DIR"]
    fn a_tomb_opens_in_two_steps_and_shuts_again() {
        let row = row_of(CHEST);
        let mut world = world_at(row);
        world.lock_chests_tick(NOW);
        assert_eq!(world.lock_chests.lids.len(), 1);
        assert!(world.nodes.is_locked(&row.chest));
        let lid = world.lock_chests.lids[0].clone();
        let far = Position {
            x: row.at[0] + 50.0,
            ..row.position()
        };
        assert_eq!(world.lock_chest_at(&lid.gde_ref, far, 5.0), None);
        let number = world
            .lock_chest_at(&lid.gde_ref, row.position(), 5.0)
            .expect("shut lid");

        world.lock_chest_opened(number, NOW);
        assert_eq!(world.lock_chest_at(&lid.gde_ref, row.position(), 5.0), None);
        world.lock_chests_tick(NOW + 3_499);
        assert!(world.nodes.is_locked(&row.chest), "the lid still moves");
        world.lock_chests_tick(NOW + 3_500);
        assert!(!world.nodes.is_locked(&row.chest));

        world.lock_chests_tick(NOW + 3_500 + SHUT_AGAIN_MS - 1);
        assert!(!world.nodes.is_locked(&row.chest));
        world.lock_chests_tick(NOW + 3_500 + SHUT_AGAIN_MS);
        assert!(world.nodes.is_locked(&row.chest));
        assert_eq!(world.lock_chests.lids[0].phase, Phase::Shut);
    }

    /// Nobody needs a glyph, a card or a sigil: these chests stand open and are never locked.
    #[test]
    #[ignore = "needs lock_chests.tsv in NW_CONTENT_DIR"]
    fn a_chest_with_a_key_stands_open_for_anyone() {
        for step in [
            "16BS_AncientGlyphLock_Chest",
            "17DW_ArcanaLock_Chest",
            "09FL_BeastGlyphLock_Chest",
            "10WS_BuriedTreasure",
        ] {
            let row = rows().iter().find(|row| row.step == step).expect(step);
            let mut world = world_at(row);
            world.lock_chests_tick(NOW);
            world.lock_chests_tick(NOW + 10 * SHUT_AGAIN_MS);
            assert_eq!(world.lock_chests.lids.len(), 1, "{step} is seen");
            assert_eq!(
                world.lock_chests.lids[0].phase,
                Phase::Open { until_ms: None }
            );
            assert!(!world.nodes.is_locked(&row.chest), "{step}");
        }
    }
}
