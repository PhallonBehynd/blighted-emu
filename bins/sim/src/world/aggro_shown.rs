// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: which mobs target which player, as the client shows it.
//!
//! The client learns that a creature picked its player as the target from 2415
//! (`AITargetableComponentClientFacet_OnSelectedAsTarget`) and that it let go from 3916. This
//! server sent them in the tutorial only (live 2026-12-25: a player saw no aggro state on the
//! mobs that hit it). The program's marker data has a flag `IsTargetingPlayer`; Inferred: these
//! two messages are what sets it.

use std::collections::{BTreeMap, BTreeSet};

use nw_messages::facet::component;
use nw_messages::{
    FacetHeader, SelectedAsTargetMsg, ServerMessage, TargetMsg, UnselectedAsTargetMsg, facet_entity,
};

use super::{Player, SimWorld, send_now};

/// How long a mob targets a player whose client shows it before the client hears of it: the
/// mob's card goes on another channel and must be there first.
const CARD_FIRST_MS: u64 = 300;

/// What a player's client knows of one mob that targets it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Shown {
    /// The slot of the mob's card; a new card gets another slot and hears of the target again.
    slot: u16,
    /// Since when the mob targets the player in that slot.
    since_ms: u64,
    /// Whether the client was told.
    told: bool,
}

/// The mobs that target a player, by player number and mob.
#[derive(Debug, Default)]
pub(super) struct AggroShown(BTreeMap<(u64, u64), Shown>);

impl SimWorld {
    /// Tells each client which mobs target its player (2415) and which stopped (3916). The
    /// tutorial's script sends its own.
    pub(super) fn show_aggro(&mut self, now_ms: u64) {
        if self.is_tutorial() {
            return;
        }
        let targets: BTreeSet<(u64, u64)> = self
            .mobs
            .targets()
            .map(|(mob, target)| (target, mob))
            .collect();
        if targets.is_empty() && self.aggro_shown.0.is_empty() {
            return;
        }
        let mut shown = BTreeMap::new();
        let mut query = self.world.query::<&Player>();
        for player in query.iter(&self.world) {
            let number = player.number;
            let of_player = (number, u64::MIN)..=(number, u64::MAX);
            let message = |mob| TargetMsg {
                header: FacetHeader::of(component::AI_TARGETABLE, number),
                creature: facet_entity(mob),
            };
            let assigned = player.slots.assigned();
            let mut messages = Vec::new();
            for key in targets.range(of_player.clone()) {
                let Some(slot) = assigned.get(&key.1).copied() else {
                    continue;
                };
                let mut entry = self
                    .aggro_shown
                    .0
                    .get(key)
                    .copied()
                    .filter(|entry| entry.slot == slot)
                    .unwrap_or(Shown {
                        slot,
                        since_ms: now_ms,
                        told: false,
                    });
                if !entry.told && now_ms.saturating_sub(entry.since_ms) >= CARD_FIRST_MS {
                    entry.told = true;
                    messages.push(ServerMessage::SelectedAsTarget(SelectedAsTargetMsg(
                        message(key.1),
                    )));
                }
                shown.insert(*key, entry);
            }
            let gone = self
                .aggro_shown
                .0
                .range(of_player)
                .filter(|(key, entry)| entry.told && !shown.contains_key(*key))
                .map(|((_, mob), _)| {
                    ServerMessage::UnselectedAsTarget(UnselectedAsTargetMsg(message(*mob)))
                });
            messages.extend(gone);
            send_now(&mut self.combat_messages, &player.connection, &messages);
        }
        self.aggro_shown.0 = shown;
    }
}
