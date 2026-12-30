// SPDX-License-Identifier: AGPL-3.0-or-later
//! The arcane wells of the Starstone Barrows (`DungeonEverfall00_ArcaneStatusEffect`): the level
//! script sends the guards of the obelisk key only once a player took a well's protection. a
//! player, 2026-12-29: the player walked by the wells, no use of one ever reached the server
//! (none in six days), and the key's chest stayed locked. So standing beside a well uses it; the
//! prompt still works.

use nw_formats::objectstream::lowercase_crc32;

use super::{Body, Player, SimWorld};

/// The gatherable of a well.
const WELL: &str = "DungeonEverfall00_ArcaneStatusEffect";
/// The effect it gives, `AddedStatusEffect` of [`WELL`].
const PROTECTION: &str = "Dungeon_ArcaneBarrierProtection";
/// A player this near a well stands beside it, m (our choice).
const BESIDE_M: f32 = 4.0;
/// How long a player stands there until the well is used, ms (our choice).
const STAND_MS: u64 = 1_500;

impl SimWorld {
    /// Uses each arcane well that a player without its protection stood beside for [`STAND_MS`].
    pub(super) fn tick_well_waits(&mut self, now_ms: u64) {
        let wells = match &self.dungeon_gates {
            Some(gates) => gates.usable_of(WELL),
            None => return,
        };
        let protection = lowercase_crc32(PROTECTION);
        let mut query = self.world.query::<(&Player, &Body)>();
        let beside: Vec<(u64, u64)> = query
            .iter(&self.world)
            .filter(|(player, _)| !player.status_effects.holds(protection))
            .flat_map(|(player, body)| {
                let at = body.motion.position();
                let number = player.number;
                wells
                    .iter()
                    .filter(move |(_, well)| {
                        at.horizontal_distance(*well) <= BESIDE_M
                            && (at.z - well.z).abs() <= BESIDE_M
                    })
                    .map(move |(well, _)| (number, *well))
            })
            .collect();
        self.well_waits.retain(|key, _| beside.contains(key));
        for (number, well) in beside {
            let since = *self.well_waits.entry((number, well)).or_insert(now_ms);
            if now_ms.saturating_sub(since) < STAND_MS {
                continue;
            }
            self.well_waits.remove(&(number, well));
            tracing::info!(
                player = number,
                "an arcane well used: the player stood beside it"
            );
            self.gate_switch_used(well, number, false);
            self.gate_switch_used(well, number, true);
            self.gathered_effects(number, WELL);
        }
    }
}
