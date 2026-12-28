// SPDX-License-Identifier: AGPL-3.0-or-later
//! The teleport pads of the expeditions: a gate of the level script
//! ([`super::gates`], `interactobject_dungeon_reekwater_teleporter`) that takes the player who
//! uses it to another place of the same level.
//!
//! The pad offers its use in the gatherable state Healthy only (its slice's `Healthy` group). Bug
//! before: a gate without a rule is sent Depleted ("open"), so a pad glowed but gave no prompt,
//! and nothing would have moved the player (The Depths, live 2026-12-27 16:33 UTC: the way on
//! from the priest's hall was closed for good).
//!
//! Where a pad leads is in the level scripts, as an entity named for it: Brimstone Sands'
//! `<pad>TargetLocation`, Reekwater's `LocationTeleport<pad>`. The Depths' script has volumes of
//! one metre instead (`AreaR3TP2Exit`, `AreaCoreRoomTP01`, `AreaHallTP02Return`, `AreaR6TP00a`);
//! which pad leads to which of them is Inferred from their names and places. Every pad works
//! from the start, those of the slice that spawns locked too, by the rule of the other gates: a
//! run is never blocked (Inferred).

use bevy_ecs::entity::Entity;
use nw_sim_core::Position;

use super::SimWorld;

/// Where a pad puts the player.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Arrival {
    /// The place.
    pub(super) to: [f32; 3],
    /// The facing there, degrees.
    pub(super) yaw_deg: f32,
}

/// A pad: the file name of its level script, its gate's name and its place of arrival.
type Pad = (&'static str, &'static str, Arrival);

const fn pad(level: &'static str, gate: &'static str, to: [f32; 3], yaw_deg: f32) -> Pad {
    (level, gate, Arrival { to, yaw_deg })
}

const DEPTHS: &str = "restlessshores01dungeon.dynamicslice";
const BRIMSTONE: &str = "brimstonesands00dungeon.dynamicslice";
const REEKWATER: &str = "reekwater00dungeon.dynamicslice";
/// `AreaR6TP00a`: the wing before the last fight of The Depths.
const DEPTHS_LAST_WING: [f32; 3] = [1_169.210_4, 1_144.120_6, 205.875_1];

const PADS: &[Pad] = &[
    // The ambush room (`AreaR3TP2Exit`).
    pad(
        DEPTHS,
        "InteractTeleport_00",
        [708.481_3, 1_160.624_8, 157.479_23],
        -120.0,
    ),
    // The priest's hall to the core room (`AreaCoreRoomTP01`), and back (`AreaHallTP02Return`).
    pad(
        DEPTHS,
        "InteractTeleport_02",
        [1_008.499_6, 1_210.750_4, 201.499_63],
        90.0,
    ),
    pad(
        DEPTHS,
        "InteractTeleportReturn_02",
        [835.499_3, 1_347.750_2, 195.0],
        -170.0,
    ),
    // The core room on to the last wing: the pad under the core, and the one behind it.
    pad(DEPTHS, "InteractTeleport_03", DEPTHS_LAST_WING, 75.0),
    pad(DEPTHS, "InteractTeleport_01", DEPTHS_LAST_WING, 75.0),
    // `<pad>TargetLocation`.
    pad(
        BRIMSTONE,
        "ScarabBossTeleporter",
        [1_116.0, 906.0, 835.0],
        -90.0,
    ),
    pad(
        BRIMSTONE,
        "ScarabBossReturnTeleporter",
        [722.496_6, 1_380.582_2, 902.273_56],
        -90.0,
    ),
    pad(
        BRIMSTONE,
        "CrassusTeleporter",
        [1_295.468, 1_267.235, 907.556],
        0.0,
    ),
    pad(
        BRIMSTONE,
        "CrassusReturnTeleporter",
        [1_296.289_1, 1_058.848_5, 878.592_8],
        -90.0,
    ),
    // `LocationTeleport<pad>`.
    pad(
        REEKWATER,
        "TeleportPadLastWalk",
        [690.336, 680.098, 194.013],
        85.0,
    ),
    pad(
        REEKWATER,
        "TeleportPadTorsoBoss",
        [905.567, 814.492, 198.0],
        -130.0,
    ),
    pad(
        REEKWATER,
        "TeleportPadExit",
        [963.451, 810.499, 198.0],
        -85.0,
    ),
    pad(
        REEKWATER,
        "TeleportPadExitReturn",
        [914.848, 801.31, 198.423],
        95.0,
    ),
];

/// How long after its use a pad moves the player (Observed for the open world's teleporters:
/// 1 s, [`super::travel`]).
const PAD_DELAY_MS: u64 = 1_000;

/// The place of arrival of gate `gate` of the level script `script_slice`, when it is a pad.
pub(super) fn arrival_of(script_slice: &str, gate: &str) -> Option<Arrival> {
    let file = script_slice.rsplit('/').next()?;
    PADS.iter()
        .find(|(level, name, _)| level.eq_ignore_ascii_case(file) && *name == gate)
        .map(|(_, _, arrival)| *arrival)
}

impl SimWorld {
    /// Player `number` (`entity`) used the object of slot key `object` at `now_ms`: a pad takes
    /// it away; anything else does nothing here.
    pub(super) fn pad_used(&mut self, entity: Entity, number: u64, object: u64, now_ms: u64) {
        let Some(arrival) = self
            .dungeon_gates
            .as_ref()
            .and_then(|gates| gates.pad_arrival(object))
        else {
            return;
        };
        let [x, y, z] = arrival.to;
        tracing::info!(player = number, x, y, z, "teleport pad used");
        self.teleport_from_pad(
            entity,
            number,
            Position { x, y, z },
            arrival.yaw_deg.to_radians(),
            (now_ms, now_ms.saturating_add(PAD_DELAY_MS)),
        );
    }
}
