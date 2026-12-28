// SPDX-License-Identifier: AGPL-3.0-or-later
//! The closed gates of the open world's forts: five per fort (one large, two medium, two small),
//! each with an enter prompt, that let a player flagged for PvP in and everyone out.
//!
//! **The slices** (Observed, client files of build 25810808): each `siege_fort_<name>` slice
//! holds two spawners per gate, `<Frnt|Side|Back>Gate_DESTRUCT` for the war gate
//! (`siege_fortgate_<l|m|s>_t1`) and `<...>Gate_FCP` for the gate of the faction control point
//! (`siege_fortgate_<l|m|s>_t1_fcp_1`), at one place. No level object shows either: the server
//! spawns them by a card. The control point gate has two prompts, one per side: on local +y
//! `TeleportToOtherSideOfDoor`, on local -y `TeleportIfPVPAndFactionSet`. Local +y looks into
//! the fort at all 65 gates (checked against the middle of each fort's five gates). The client's
//! texts say the same: "You must be flagged for PVP to enter" (`ui_factioncontrol_reminder_map`).
//!
//! **The places**: the level's collision keeps each spawned slice with its place and its solids
//! ([`SliceSolids::placed`]), so no table names them. Their places and facings are those of the
//! war gates in the 12 forts of the war table (within 1 mm); Dunwood is in the collision only.
//!
//! **The states** are Inferred: no capture shows a control point gate up close. They are the
//! first states of a war gate (Observed, [`super::siege_structures`], **The gates**) on the
//! component numbers of the control point slice, owned by nobody with a gate's permission rule.
//! Nothing here hurts a gate: it stays whole and closed.
//!
//! **The pass** (user rule 2026-12-26: "all the forts to have doors that anyone can enter if they
//! are flagged pvp"): from outside only with the PvP flag, from inside always, so that nobody is
//! shut in. It lands as every door pass does ([`nw_world::door_frames`]). Both prompts are kind
//! 67 (Inferred for the PvP one: the client has no other interaction for a door).

use bevy_ecs::entity::Entity;
use nw_messages::position::Rotation;
use nw_messages::{
    BundleMember, ClaimOwner, DYNAMIC_SLICE_SUB_ID, MemberState, OwnershipState,
    PositionInTheWorldReplicatedState, WorldPosition,
};
use nw_sim_core::Position;
use nw_world::collision::Body as Solid;
use nw_world::door_frames::DoorFrame;

use crate::asset_solids::SliceSolids;

use super::crafting::dynamic_ref;
use super::siege_structures::GATE_PERMISSION_RULE;
use super::town_props::spawned_station;
use super::turrets::turret_ownership;
use super::{Player, SimWorld};

/// Names the ids this server makes for fort gates.
const FORT_GATE_NAMESPACE: u64 = 0x666f_7274_6761_7465;
/// The position component of every gate slice.
const POSITION_COMPONENT: u64 = 5;
/// What a player outside without the PvP flag reads.
const FLAG_NEEDED: &str = "This gate opens only for players flagged for PvP.";

/// One size of the control point gates.
struct GateKind {
    /// Its slice asset.
    asset: [u8; 16],
    /// Its ownership component.
    ownership: u64,
    /// Its first states (module doc) without its card, place and ownership, as bundle members.
    states: &'static [&'static str],
}

/// The three sizes, tier 1, as the fort slices name them (`recovered/make-fort-gate-states.py`).
const KINDS: [GateKind; 3] = [
    // siege_fortgate_l_t1_fcp_1
    GateKind {
        asset: [
            0x9e, 0xad, 0x79, 0x07, 0x82, 0xf1, 0x51, 0x86, 0x9f, 0xde, 0x64, 0x8a, 0xb5, 0xf7,
            0x88, 0x92,
        ],
        ownership: 14,
        states: &[
            "010f01ff488ca00000000000000b9790c0aee250f80000000000000000ff00488ca00000003f800000530000328038de016500",
            "02b81701030000000020",
            "03ba1801070500000102010b5369656765537570706c79573a918000000000009600ffffffff00000033000000000000",
            "048c42080200010100",
            "0683310103000000",
            "078b22010100",
            "0983310103000000",
            "0a83310103000000",
            "0b83310103000000",
            "0c83310103000000",
            "119a24010101",
            "129a24010101",
        ],
    },
    // siege_fortgate_m_t1_fcp_1
    GateKind {
        asset: [
            0xb5, 0xae, 0xb4, 0x74, 0x63, 0x97, 0x55, 0x5e, 0xa8, 0xee, 0x00, 0xd9, 0x77, 0xb3,
            0x97, 0xa8,
        ],
        ownership: 11,
        states: &[
            "010f01ff4844e00000000000000b9790c0aee250f80000000000000000ff004844e00000003f800000530000328038de011380",
            "02b81701030000000020",
            "03ba1801070500000102010b5369656765537570706c79573a918000000000006900ffffffff00000033000000000000",
            "048c42080200010100",
            "0783310103000000",
            "0883310103000000",
            "0983310103000000",
            "0a8b22010100",
            "0d83310103000000",
            "0e83310103000000",
            "0f9a24010101",
            "109a24010101",
        ],
    },
    // siege_fortgate_s_t1_fcp_1
    GateKind {
        asset: [
            0x2e, 0x6b, 0x01, 0xc7, 0xe2, 0x33, 0x5c, 0xc5, 0xbc, 0x83, 0x07, 0xeb, 0xac, 0x64,
            0x81, 0xcc,
        ],
        ownership: 12,
        states: &[
            "010f01ff480ca00000000000000b9790c0aee250f80000000000000000ff00480ca00000003f800000530000328038de013280",
            "02b81701030000000020",
            "03ba1801070500000102010b5369656765537570706c79573a918000000000004b00ffffffff00000033000000000000",
            "048c42080200010100",
            "068b22010100",
            "0883310103000000",
            "0983310103000000",
            "0a83310103000000",
            "0d83310103000000",
            "0e83310103000000",
            "0f9a24010101",
            "109a24010101",
        ],
    },
];

/// One gate of the level: its kind, where its slice stands and its solids there.
struct PlacedGate<'a> {
    kind: &'static GateKind,
    origin: [f32; 3],
    /// Its turn about the up axis, radians.
    yaw: f32,
    solids: &'a [Solid],
}

/// The gates of the level `solids` came from: none but in the open world. A gate's facing is its
/// door's, whose solid is the slice's first and turns with the gate.
fn placed(solids: &SliceSolids) -> impl Iterator<Item = PlacedGate<'_>> {
    KINDS.iter().flat_map(|kind| {
        solids
            .placed(kind.asset, DYNAMIC_SLICE_SUB_ID)
            .filter_map(move |(origin, solids)| {
                let door = solids.first()?.place;
                Some(PlacedGate {
                    kind,
                    origin,
                    yaw: door[1][0].atan2(door[0][0]),
                    solids,
                })
            })
    })
}

/// The solids of every gate, where the level places them.
pub(super) fn solids(slices: &SliceSolids) -> Vec<Solid> {
    placed(slices)
        .flat_map(|gate| gate.solids.iter().copied())
        .collect()
}

/// The fort gates a sim shows: each one's `GdeRef` and frame. `None` before the first tick.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct FortGates {
    shown: Option<Vec<([u8; nw_messages::RAW_ID_LEN], DoorFrame)>>,
}

/// What the prompt of a fort gate does for a player.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum FortGatePass {
    /// It passes the gate of this frame.
    Pass(DoorFrame),
    /// It stands outside and is not flagged for PvP.
    NotFlagged,
}

impl SimWorld {
    /// Spawns the fort gates once (module doc). Only the open world's sim calls it
    /// ([`Self::tick_town_stations`]).
    pub(super) fn show_fort_gates(&mut self) {
        if self.fort_gates.shown.is_some() {
            return;
        }
        let content = std::sync::Arc::clone(&self.content);
        let mut shown = Vec::new();
        for (index, gate) in placed(&content.slice_solids).enumerate() {
            let gde_ref = dynamic_ref(FORT_GATE_NAMESPACE, index);
            let Some(members) = members(&gate) else {
                tracing::warn!(index, "fort gate state does not read");
                continue;
            };
            let Some(station) = spawned_station(
                gde_ref,
                gate.kind.asset,
                members.iter().map(Vec::as_slice),
                String::new(),
                Vec::new(),
            ) else {
                tracing::warn!(index, "fort gate member does not read");
                continue;
            };
            self.stations.place_camp(|_| station);
            shown.push((gde_ref, DoorFrame::of_turn(gate.origin, gate.yaw)));
        }
        if !shown.is_empty() {
            tracing::info!(gates = shown.len(), "fort gates");
        }
        self.fort_gates.shown = Some(shown);
    }

    /// What the prompt of the fort gate `target` does for a player at `from` that is flagged for
    /// PvP or not (`flagged`); `None` when `target` is no fort gate.
    fn fort_gate_pass(
        &self,
        target: &[u8; nw_messages::RAW_ID_LEN],
        from: Position,
        flagged: bool,
    ) -> Option<FortGatePass> {
        let (_, frame) = self
            .fort_gates
            .shown
            .as_ref()?
            .iter()
            .find(|(gde_ref, _)| gde_ref == target)?;
        Some(if flagged || frame.ahead_m(from) >= 0.0 {
            FortGatePass::Pass(*frame)
        } else {
            FortGatePass::NotFlagged
        })
    }

    /// The pass of player `entity` through the fort gate `target` ([`FortGatePass`]); a player
    /// that may not pass reads why.
    pub(super) fn use_fort_gate(
        &mut self,
        entity: Entity,
        target: &[u8; nw_messages::RAW_ID_LEN],
    ) -> Option<FortGatePass> {
        let from = self.world.get::<super::Body>(entity)?.motion.position();
        let (number, character, flagged) = self
            .world
            .get::<Player>(entity)
            .map(|player| (player.number, player.character, player.pvp_flagged))?;
        let pass = self.fort_gate_pass(target, from, flagged)?;
        if pass == FortGatePass::NotFlagged {
            tracing::info!(player = number, ?from, "fort gate: not flagged for PvP");
            self.queue_system_lines(vec![character], vec![FLAG_NEEDED.to_owned()]);
        }
        Some(pass)
    }
}

/// The bytes the hex digits `digits` name.
fn bytes_of(digits: &str) -> Option<Vec<u8>> {
    const HEX: u32 = 16;
    (0..digits.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(digits.get(at..at + 2)?, HEX).ok())
        .collect()
}

/// The states of `gate` after its card, each as the bytes of one bundle member.
fn members(gate: &PlacedGate<'_>) -> Option<Vec<Vec<u8>>> {
    let [x, y, z] = gate.origin;
    let (sin, cos) = (gate.yaw / 2.0).sin_cos();
    let place = BundleMember {
        component: POSITION_COMPONENT,
        state: MemberState::Position(PositionInTheWorldReplicatedState {
            position: Some(WorldPosition::from_metres(x, y, z)?),
            rotation: Some(Rotation::of_quaternion([0.0, 0.0, sin, cos])),
            ..PositionInTheWorldReplicatedState::default()
        }),
    };
    let ownership = BundleMember {
        component: gate.kind.ownership,
        state: MemberState::Ownership(OwnershipState {
            permission_rule: Some(GATE_PERMISSION_RULE),
            ..turret_ownership(&ClaimOwner::NONE)
        }),
    };
    let mut all: Vec<Vec<u8>> = gate
        .kind
        .states
        .iter()
        .map(|state| bytes_of(state))
        .collect::<Option<_>>()?;
    all.push(place.encode().ok()?);
    all.push(ownership.encode().ok()?);
    Some(all)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use nw_world::collision::{DeferredSlice, Geometry, IDENTITY_AFFINE, LevelCollision};
    use nw_world::collision_index::CollisionIndex;

    use super::*;
    use crate::player_content::PlayerContent;
    use crate::world::tests::{join, world_with_spawns};

    /// The middle of the test fort's gate.
    const GATE: [f32; 3] = [500.0, 600.0, 50.0];
    /// Its facing: local +y, the inside, looks west (-x).
    const YAW: f32 = std::f32::consts::FRAC_PI_2;

    /// A level with one large gate: a wall 8 m wide, 0.5 m thick and 9 m high.
    fn level() -> LevelCollision {
        let (sin, cos) = YAW.sin_cos();
        let mut place = IDENTITY_AFFINE;
        place[0] = [cos, -sin, 0.0, GATE[0]];
        place[1] = [sin, cos, 0.0, GATE[1]];
        place[2][3] = GATE[2] + 4.5;
        LevelCollision {
            geometries: vec![Geometry::Box {
                half_extents: [4.0, 0.25, 4.5],
            }],
            deferred: vec![DeferredSlice {
                slice: KINDS[0].asset,
                sub_id: DYNAMIC_SLICE_SUB_ID,
                origin: GATE,
                bodies: vec![Solid { geometry: 0, place }],
                healthy: Vec::new(),
                depleted: Vec::new(),
            }],
            ..LevelCollision::default()
        }
    }

    fn world_with_a_gate() -> SimWorld {
        let collision = level();
        let index = Arc::new(CollisionIndex::new(collision.clone()));
        let mut world = world_with_spawns(Vec::new());
        world.content = Arc::new(PlayerContent {
            slice_solids: SliceSolids::of(&collision, &index),
            ..PlayerContent::default()
        });
        join(&mut world, 1, 0.0);
        world.tick_town_stations();
        world
    }

    fn at(x: f32) -> Position {
        Position {
            x,
            y: GATE[1] + 1.0,
            z: GATE[2],
        }
    }

    #[test]
    fn a_fort_gate_lets_flagged_players_in_and_everyone_out() {
        let world = world_with_a_gate();
        let shown = world.fort_gates.shown.as_ref().expect("shown");
        assert_eq!(shown.len(), 1);
        let (gate, frame) = shown[0];
        let (outside, inside) = (at(GATE[0] + 1.5), at(GATE[0] - 1.5));
        assert_eq!(
            world.fort_gate_pass(&gate, outside, false),
            Some(FortGatePass::NotFlagged)
        );
        for (from, flagged) in [(outside, true), (inside, false), (inside, true)] {
            assert_eq!(
                world.fort_gate_pass(&gate, from, flagged),
                Some(FortGatePass::Pass(frame))
            );
        }
        let landed = frame.other_side(outside);
        assert!((landed.x - (GATE[0] - 3.0)).abs() < 1e-3, "{landed:?}");
        assert!((landed.y - outside.y).abs() < 1e-3, "{landed:?}");
        assert_eq!(world.fort_gate_pass(&[9; 16], outside, true), None);
    }

    /// The whole way of a press: refused outside without the flag, moved in with it, and out again
    /// without it.
    #[test]
    fn a_press_at_the_gate_moves_only_a_player_that_may_pass() {
        use nw_messages::client_input::InteractionRequest;

        use crate::world::travel::kind;
        const NOW: u64 = 5_000;
        let mut world = world_with_a_gate();
        let entity = world.player_by_number(1).expect("player");
        let (gate, _) = world.fort_gates.shown.as_ref().expect("shown")[0];
        let limits = world.settings.limits;
        if let Some(mut body) = world.world.get_mut::<super::super::Body>(entity) {
            body.motion = nw_sim_core::Motion::new(at(GATE[0] + 1.5), NOW, &limits);
        }
        let request = InteractionRequest {
            target: gate,
            target_entity: 1,
            interaction: 1,
            kind: kind::DOOR,
            gatherable: None,
        };
        let mut press = |flagged: bool, now_ms: u64| {
            if let Some(mut player) = world.world.get_mut::<Player>(entity) {
                player.pvp_flagged = flagged;
            }
            assert!(world.travel_interaction(entity, 1, request, b"@gate", now_ms));
            let body = world.world.get::<super::super::Body>(entity).expect("body");
            body.motion.position().x - GATE[0]
        };
        assert!((press(false, NOW + 1_000) - 1.5).abs() < 0.01, "shut");
        assert!((press(true, NOW + 2_000) + 3.0).abs() < 0.01, "in");
        assert!((press(false, NOW + 3_000) - 3.0).abs() < 0.01, "out");
    }

    #[test]
    fn a_fort_gate_stands_at_its_place_and_blocks_the_way() {
        let mut world = world_with_a_gate();
        let near: Vec<u64> = world.stations.numbers_near(at(GATE[0]), 10.0).collect();
        assert_eq!(near.len(), 1, "one gate");
        let members = world.stations.members(near[0]).expect("members");
        assert_eq!(
            members.len(),
            KINDS[0].states.len() + 3,
            "card, place, owner"
        );
        world.tick_town_stations();
        assert_eq!(world.stations.numbers_near(at(GATE[0]), 10.0).count(), 1);
        let entity = world.player_by_number(1).expect("player");
        let solids = world
            .world
            .get::<Player>(entity)
            .and_then(|player| player.solids.clone())
            .expect("the gate's solids");
        assert!(solids.floor_at(GATE[0], GATE[1], GATE[2] + 9.5).is_some());
    }

    #[test]
    fn every_kind_s_states_read() {
        for kind in &KINDS {
            let gate = PlacedGate {
                kind,
                origin: GATE,
                yaw: YAW,
                solids: &[],
            };
            let bytes = members(&gate).expect("states");
            for member in &bytes {
                let (_, rest) = BundleMember::read_from(member).expect("a member");
                assert_eq!(rest, member.len(), "read to its end");
            }
        }
    }

    /// Every fort of the game has its five gates, and each opens towards the fort's middle.
    #[test]
    #[cfg_attr(
        not(feature = "local-data"),
        ignore = "needs the open world's collision file"
    )]
    fn all_thirteen_forts_have_five_gates_that_look_inside() {
        const FORTS: usize = 13;
        /// Farther than any two gates of one fort, nearer than two forts.
        const ONE_FORT_M: f32 = 150.0;
        let layout = nw_content::layout::repo_layout();
        let collision = LevelCollision::load(&layout, nw_content::layout::OPEN_WORLD_LEVEL)
            .expect("the open world's collision file");
        let index = Arc::new(CollisionIndex::new(LevelCollision::default()));
        let solids = SliceSolids::of(&collision, &index);
        let gates: Vec<PlacedGate<'_>> = placed(&solids).collect();
        assert_eq!(gates.len(), FORTS * 5);
        let place = |gate: &PlacedGate<'_>| {
            let [x, y, z] = gate.origin;
            Position { x, y, z }
        };
        for gate in &gates {
            let fort: Vec<Position> = gates
                .iter()
                .map(place)
                .filter(|other| other.horizontal_distance(place(gate)) < ONE_FORT_M)
                .collect();
            assert_eq!(fort.len(), 5, "{:?}", gate.origin);
            let share = 1.0 / fort.len() as f32;
            let middle = Position {
                x: fort.iter().map(|at| at.x).sum::<f32>() * share,
                y: fort.iter().map(|at| at.y).sum::<f32>() * share,
                z: gate.origin[2],
            };
            let ahead = DoorFrame::of_turn(gate.origin, gate.yaw).ahead_m(middle);
            assert!(ahead > 20.0, "{:?} looks out: {ahead}", gate.origin);
        }
    }
}
