// SPDX-License-Identifier: AGPL-3.0-or-later
//! The mobs that target a player, as its client knows them: 2415 when a mob takes the player as
//! its target, 3916 when it does no more. The client plays its fight music and gives the mobs'
//! sounds priority by them (`musicmanager.lua`), and keeps a mob until its 3916.
//!
//! Observed (24,923 picks and 24,153 drops of 1,015 retail ledgers): every kind of mob sends
//! them, the look target changes with the pick (median 10 ms), and the drop comes at the mob's
//! death, at another target, when the mob gives up, in view or not, and for a dead player with
//! nobody else near when that player comes back (`fallen.py`: 394 of 453 drops).
//! Findings `2026-12-26-target-messages.md`.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use nw_messages::facet::component;
use nw_messages::{
    FacetHeader, SelectedAsTargetMsg, ServerMessage, TargetMsg, UnselectedAsTargetMsg, facet_entity,
};

use super::{Player, SimWorld, Vitals, send_now};

/// How long a mob's card is with a client before the client hears that the mob targets its player:
/// the card goes on another channel and must be there first (own rule, live since 2026-12-25;
/// user, 2026-12-28, on this engine without it: health bars stayed after kills. Inferred: that is
/// the cause).
const CARD_FIRST_MS: u64 = 300;

/// The body of both messages: mob `mob` at player `number`.
fn target_message(number: u64, mob: u64) -> TargetMsg {
    TargetMsg {
        header: FacetHeader::of(component::AI_TARGETABLE, number),
        creature: facet_entity(mob),
    }
}

/// The mobs that a player's client knows as targeting the player, and the card slot of each mob
/// that targets it with the time since when ([`CARD_FIRST_MS`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct TargetedBy(BTreeSet<u64>, BTreeMap<u64, (u16, u64)>);

impl TargetedBy {
    /// The mobs `mobs`, as a handoff carries them.
    pub(super) fn of(mobs: &[u64]) -> Self {
        Self(mobs.iter().copied().collect(), BTreeMap::new())
    }

    /// The mobs, for a handoff.
    pub(super) fn carried(&self) -> Vec<u64> {
        self.0.iter().copied().collect()
    }

    /// Mob `mob` takes player `number` as its target: the pick, when the client does not have it.
    pub(super) fn pick(&mut self, number: u64, mob: u64) -> Option<ServerMessage> {
        self.0.insert(mob).then(|| {
            ServerMessage::SelectedAsTarget(SelectedAsTargetMsg(target_message(number, mob)))
        })
    }

    /// Mob `mob` targets player `number` no more: the drop, when the client has its pick.
    pub(super) fn unpick(&mut self, number: u64, mob: u64) -> Option<ServerMessage> {
        self.0.remove(&mob).then(|| {
            ServerMessage::UnselectedAsTarget(UnselectedAsTargetMsg(target_message(number, mob)))
        })
    }

    /// Those of `mobs` whose card, in its slot of `slots`, is with the client for
    /// [`CARD_FIRST_MS`] at `now_ms`; a card in another slot is a new one.
    fn with_card(
        &mut self,
        mobs: &BTreeSet<u64>,
        slots: &BTreeMap<u64, u16>,
        now_ms: u64,
    ) -> BTreeSet<u64> {
        self.1 = mobs
            .iter()
            .filter_map(|mob| {
                let slot = *slots.get(mob)?;
                let seen = self.1.get(mob).copied().filter(|(old, _)| *old == slot);
                Some((*mob, seen.unwrap_or((slot, now_ms))))
            })
            .collect();
        self.1
            .iter()
            .filter(|(_, (_, since_ms))| now_ms.saturating_sub(*since_ms) >= CARD_FIRST_MS)
            .map(|(mob, _)| *mob)
            .collect()
    }

    /// The drops and picks for player `number`, whom `mobs` target now.
    fn follow(&mut self, number: u64, mobs: &BTreeSet<u64>) -> Vec<ServerMessage> {
        let gone: Vec<u64> = self.0.difference(mobs).copied().collect();
        let new: Vec<u64> = mobs.difference(&self.0).copied().collect();
        let mut messages = Vec::with_capacity(gone.len() + new.len());
        messages.extend(gone.into_iter().filter_map(|mob| self.unpick(number, mob)));
        messages.extend(new.into_iter().filter_map(|mob| self.pick(number, mob)));
        messages
    }
}

impl SimWorld {
    /// Tells each spawned player's client which mobs of this sim, and of its neighbours, took the
    /// player as their target or gave it up since the last tick. The mobs of a tutorial go by
    /// its script ([`super::encounter::Tutorial::picks`]).
    pub(super) fn tick_mob_targets(&mut self, now_ms: u64) {
        let mut targeted: HashMap<u64, BTreeSet<u64>> = HashMap::new();
        let ghosts = self.ghosts.values().flat_map(|ghosts| &ghosts.entities);
        let of_neighbours = ghosts.filter_map(|ghost| {
            let mob = ghost.mob.as_ref().filter(|mob| mob.health > 0)?;
            Some((ghost.entity, mob.target?))
        });
        for (mob, target) in self.mobs.targets().chain(of_neighbours) {
            targeted.entry(target).or_default().insert(mob);
        }
        for (number, tutorial) in &self.tutorials {
            let mobs = targeted.entry(*number).or_default();
            for (mob, picked) in tutorial.picks() {
                if picked {
                    mobs.insert(mob);
                } else {
                    mobs.remove(&mob);
                }
            }
        }
        let nobody = BTreeSet::new();
        let mut players = self.world.query::<(&mut Player, &Vitals)>();
        for (mut player, vitals) in players.iter_mut(&mut self.world) {
            if !vitals.spawned || player.left_ms.is_some() {
                continue;
            }
            let number = player.number;
            let mobs = targeted.get(&number).unwrap_or(&nobody);
            let shown;
            // The tutorial's script sends its own, with the cards it made.
            let mobs = if self.tutorials.contains_key(&number) {
                mobs
            } else {
                let player = &mut *player;
                shown = player
                    .targeted_by
                    .with_card(mobs, player.slots.assigned(), now_ms);
                &shown
            };
            if player.targeted_by.0 == *mobs {
                continue;
            }
            let messages = player.targeted_by.follow(number, mobs);
            send_now(&mut self.combat_messages, &player.connection, &messages);
        }
    }
}

#[cfg(test)]
mod tests {
    use nw_bus::{Ghost, MobGhost, Point};
    use nw_messages::stat_multipliers::PLAIN_STAT_MULTIPLIER;

    use super::super::tests::{
        BORDER_X, CELL_M, NOW, connection, join, messages_to, slot, table, test_spawn, tick,
        world_with_spawns,
    };
    use super::*;
    use crate::mobs::mob_entity;

    const PLAYER: u64 = 1;
    const TICK_MS: u64 = 33;
    /// The card first, then the pick.
    const FIGHT_TICKS: u64 = 20;
    /// More than any test mob has.
    const LETHAL: u32 = 1_000_000;
    /// long enough after a death for a respawn
    const RESPAWN_MS: u64 = 2_000;

    /// The picks (true) and drops (false) that player [`PLAYER`] gets in the tick at `now`.
    fn told(world: &mut SimWorld, now: u64) -> Vec<(bool, TargetMsg)> {
        messages_to(&tick(world, now).messages, PLAYER)
            .into_iter()
            .filter_map(|message| match message {
                ServerMessage::SelectedAsTarget(SelectedAsTargetMsg(target)) => {
                    Some((true, target))
                }
                ServerMessage::UnselectedAsTarget(UnselectedAsTargetMsg(target)) => {
                    Some((false, target))
                }
                _ => None,
            })
            .collect()
    }

    /// What the client gets over `ticks` ticks from `now`.
    fn told_over(world: &mut SimWorld, now: u64, ticks: u64) -> Vec<(bool, TargetMsg)> {
        (0..ticks)
            .flat_map(|step| told(world, now + step * TICK_MS))
            .collect()
    }

    /// A world with a mob and [`PLAYER`] 5 m from it, and what the client got until the fight ran.
    fn fight() -> (SimWorld, Vec<(bool, TargetMsg)>) {
        let x = CELL_M / 2.0;
        let mut world = world_with_spawns(vec![test_spawn(x)]);
        world.set_table(&table(&["sim-a", "sim-b"])).expect("table");
        join(&mut world, PLAYER, x + 5.0);
        let told = told_over(&mut world, NOW, FIGHT_TICKS);
        (world, told)
    }

    #[test]
    fn a_normal_mob_tells_its_pick_once_and_its_drop_at_its_death() {
        let mob = mob_entity(0);
        let (mut world, picked) = fight();
        assert_eq!(world.mobs.target(mob), Some(PLAYER), "it fights the player");
        assert_eq!(picked, [(true, target_message(PLAYER, mob))]);
        let died = NOW + FIGHT_TICKS * TICK_MS;
        world.apply_hit(mob, PLAYER, LETHAL, 0, died);
        assert_eq!(world.mobs.health(mob), Some(0), "it is dead");
        assert_eq!(
            told_over(&mut world, died, 10),
            [(false, target_message(PLAYER, mob))]
        );
    }

    #[test]
    fn a_pick_waits_for_the_card_and_a_new_card_hears_it_again() {
        const MOB: u64 = 7;
        let mobs = BTreeSet::from([MOB]);
        let mut known = TargetedBy::default();
        let mut shown = |slot: Option<u16>, now| {
            let slots = slot.map(|slot| (MOB, slot)).into_iter().collect();
            let mobs = known.with_card(&mobs, &slots, now);
            known.follow(PLAYER, &mobs).len()
        };
        assert_eq!(shown(None, NOW), 0, "no card, no pick");
        assert_eq!(shown(Some(3), NOW), 0, "the card goes first");
        assert_eq!(shown(Some(3), NOW + CARD_FIRST_MS), 1, "the pick");
        assert_eq!(shown(Some(3), NOW + CARD_FIRST_MS + 1), 0, "once");
        assert_eq!(shown(Some(4), NOW + 400), 1, "another card: the drop");
        assert_eq!(shown(Some(4), NOW + 400 + CARD_FIRST_MS), 1, "and the pick");
        assert_eq!(shown(None, NOW + 800), 1, "the card went: the drop");
    }

    #[test]
    fn a_mob_drops_a_dead_player_who_comes_back() {
        const OUT_OF_SIGHT_M: f32 = 200.0;
        let mob = mob_entity(0);
        let (mut world, _) = fight();
        let died = NOW + FIGHT_TICKS * TICK_MS;
        world.apply_hit(PLAYER, mob, LETHAL, 0, died);
        assert_eq!(told_over(&mut world, died, 10), [], "there is nobody else");
        assert_eq!(world.mobs.target(mob), Some(PLAYER));
        world
            .request_respawn(&connection(PLAYER), None, died + RESPAWN_MS)
            .expect("respawn");
        assert_eq!(world.mobs.target(mob), None);
        // it comes back out of the sight of the mob
        world.mobs.get_mut(mob).expect("the mob").position.x += OUT_OF_SIGHT_M;
        let after = told(&mut world, died + RESPAWN_MS);
        assert_eq!(after, [(false, target_message(PLAYER, mob))]);
    }

    /// A mob of the next sim that targets the player tells it too.
    #[test]
    fn a_mob_of_the_next_sim_tells_its_pick_and_its_drop() {
        let mob = mob_entity(3);
        let mut world = world_with_spawns(Vec::new());
        world.set_table(&table(&["sim-a", "sim-b"])).expect("table");
        join(&mut world, PLAYER, BORDER_X - 5.0);
        tick(&mut world, NOW);
        let mut shows = |target, now| {
            let ghost = Ghost {
                entity: mob,
                position: Point {
                    x: BORDER_X + 5.0,
                    y: 10.0,
                    z: 50.0,
                },
                mob: Some(MobGhost {
                    health: 900,
                    max_health: 1000,
                    health_multiplier: PLAIN_STAT_MULTIPLIER,
                    returning: false,
                    vitals_id: 1,
                    category_id: 2,
                    level: 3,
                    asset: None,
                    target,
                }),
                player: None,
            };
            world.set_ghosts(&slot("sim-b").id, vec![ghost], now);
            told(&mut world, now)
        };
        let picked = [(true, target_message(PLAYER, mob))];
        let mut got = Vec::new();
        for step in 1..=FIGHT_TICKS {
            got.extend(shows(Some(PLAYER), NOW + step * TICK_MS));
        }
        assert_eq!(got, picked, "once");
        let dropped = [(false, target_message(PLAYER, mob))];
        assert_eq!(shows(None, NOW + (FIGHT_TICKS + 1) * TICK_MS), dropped);
    }

    #[test]
    fn a_carried_list_goes_on() {
        const STAYS: u64 = 7;
        const GOES: u64 = 8;
        const COMES: u64 = 9;
        let mut before = TargetedBy::default();
        assert!(before.pick(PLAYER, STAYS).is_some());
        assert!(before.pick(PLAYER, STAYS).is_none(), "the client has it");
        assert!(before.pick(PLAYER, GOES).is_some());
        let mut after = TargetedBy::of(&before.carried());
        assert_eq!(after, before);
        let messages = after.follow(PLAYER, &BTreeSet::from([STAYS, COMES]));
        assert_eq!(
            messages,
            [
                ServerMessage::UnselectedAsTarget(UnselectedAsTargetMsg(target_message(
                    PLAYER, GOES
                ))),
                ServerMessage::SelectedAsTarget(SelectedAsTargetMsg(target_message(PLAYER, COMES))),
            ]
        );
        assert_eq!(after.carried(), [STAYS, COMES]);
    }
}
