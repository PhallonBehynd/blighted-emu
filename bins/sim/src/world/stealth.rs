// SPDX-License-Identifier: AGPL-3.0-or-later
//! The daggers' Stealth.
//!
//! Client text of `Ability_Dagger_Stealth`: "Enter a state of Stealth that makes it harder for
//! enemies to see you", 30 s when used out of combat and 6 s in combat; "Attacking enemies from
//! stealth applies surprised status to your targets". Observed (the client's program): the
//! state script holds [`OUT_OF_COMBAT`] or [`IN_COMBAT`] while the state lasts and an endless
//! cooldown with it; as the state ends it takes them off, adds [`AFTER`] (1 s or two hits, which
//! the skill's hit rows ask for) and starts the ability's own cooldown.
//!
//! Inferred: the player's next attack or skill ends the state, a hit taken does not, and an
//! enemy that fights the player already goes on. The state's walk speeds are the client's.

use bevy_ecs::entity::Entity;
use nw_formats::objectstream::lowercase_crc32;

use super::{Player, SimWorld};

pub(super) const STEALTH: &str = "Ability_Dagger_Stealth";
const OUT_OF_COMBAT: &str = "Status_Dagger_Stealth_OOC";
const IN_COMBAT: &str = "Status_Dagger_Stealth_InCombat";
const AFTER: &str = "Status_Dagger_After_Stealth";
/// The state's effects join within this time after its press, ms.
const SETTLE_MS: u64 = 200;

impl Player {
    /// Whether the player is in Stealth.
    pub(super) fn in_stealth(&self) -> bool {
        [OUT_OF_COMBAT, IN_COMBAT]
            .iter()
            .any(|id| self.status_effects.holds(lowercase_crc32(id)))
    }
}

impl SimWorld {
    /// Player `entity` performs `ability` (CRC-32 of the lowercase id): Stealth begins with it,
    /// any other skill ends it.
    pub(super) fn stealth_performed(&mut self, entity: Entity, ability: u32, now_ms: u64) {
        let content = std::sync::Arc::clone(&self.content);
        let server_ms = self.server_ms;
        let Some(mut player) = self.world.get_mut::<Player>(entity) else {
            return;
        };
        if ability == lowercase_crc32(STEALTH) {
            let effect = if player.combat.in_combat() {
                IN_COMBAT
            } else {
                OUT_OF_COMBAT
            };
            let number = player.number;
            player.status_effects.add_by_id(
                &content.status_effects,
                effect,
                1.0,
                number,
                server_ms,
            );
        } else if player.in_stealth() {
            self.end_stealth(entity, now_ms);
        }
    }

    /// Ends the Stealth of each player whose time ran out or who attacked since it began.
    pub(super) fn tick_stealth(&mut self, now_ms: u64) {
        let server_ms = self.server_ms;
        let ability = lowercase_crc32(STEALTH);
        let mut over = Vec::new();
        let mut players = self.world.query::<(Entity, &Player)>();
        for (entity, player) in players.iter(&self.world) {
            let Some(age_ms) = player.abilities.endless_age_ms(ability, server_ms) else {
                continue;
            };
            let began_ms = now_ms.saturating_sub(age_ms);
            if (age_ms > SETTLE_MS && !player.in_stealth()) || player.attack_started_ms() > began_ms
            {
                over.push(entity);
            }
        }
        for entity in over {
            self.end_stealth(entity, now_ms);
        }
    }

    fn end_stealth(&mut self, entity: Entity, now_ms: u64) {
        let content = std::sync::Arc::clone(&self.content);
        let server_ms = self.server_ms;
        let table_ms = self.cage_runner.cooldown_ms(STEALTH).unwrap_or_default();
        let of_weapon = self.cage_runner.weapon_cooldown(STEALTH);
        let Some(mut player) = self.world.get_mut::<Player>(entity) else {
            return;
        };
        for id in [OUT_OF_COMBAT, IN_COMBAT] {
            player.status_effects.remove(lowercase_crc32(id));
        }
        let number = player.number;
        player
            .status_effects
            .add_by_id(&content.status_effects, AFTER, 1.0, number, server_ms);
        player
            .abilities
            .end_endless(STEALTH, (table_ms, of_weapon), (now_ms, server_ms));
    }
}
