// SPDX-License-Identifier: AGPL-3.0-or-later
//! A duel of two players in the arena (our rule, asked for 2026-12-23; retail duels in the open
//! world, [`super::duel`]).
//!
//! - The invited player accepts: both leave their queues, and the director opens an arena match
//!   for the two ([`nw_bus::QueueCall::Duel`]) with no queue, no role pick and no pop.
//! - The match opens: both go in together, each to its own side. The match is the arena's
//!   ([`super::arena_match`]): the first to win three rounds.
//! - No arena opens within [`ARENA_WAIT_MS`]: the duel starts where the players stand, as in
//!   retail, when they are still near each other.
//! - The arena sim tells the winner ([`nw_bus::QueueCall::DuelWon`]) and the director passes it
//!   here, where the region goals live ([`super::region_goals`]).
//! - A duel of groups stays in the open world: the arena match seats one player a team.

use bevy_ecs::entity::Entity;
use nw_bus::{DuelCall, MatchPlace, QueueCall};
use nw_content::instances::InstanceKind;
use uuid::Uuid;

use super::attack::Vitals;
use super::queue::team_spot;
use super::{Player, SimWorld, unix_ns};

/// How long the two wait for their arena: the director waits up to 60 s for a starting sim
/// (`start_wait_ms`), then for the instance to open.
const ARENA_WAIT_MS: u64 = 70_000;
/// How near each other the two must be for the duel to start where they stand, metres.
const FIELD_DUEL_REACH_M: f32 = 50.0;
/// Nanoseconds in a second.
const NS_PER_SECOND: u64 = 1_000_000_000;

/// A duel that waits for its arena.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ArenaDuel {
    /// The inviter and the player it invited.
    players: [Uuid; 2],
    since_ms: u64,
}

impl SimWorld {
    /// Whether player `entity` waits for the arena of a duel.
    fn waits_for_arena(&self, entity: Entity) -> bool {
        self.world.get::<Player>(entity).is_some_and(|player| {
            self.arena_duels
                .iter()
                .any(|duel| duel.players.contains(&player.character))
        })
    }

    /// Player `entity` stands, duels with no one and moves to no instance.
    fn free_for_arena(&self, entity: Entity) -> bool {
        self.world
            .get::<Player>(entity)
            .is_some_and(|player| !player.arena.moves() && !self.duels.dueling(player.number))
            && self
                .world
                .get::<Vitals>(entity)
                .is_some_and(|vitals| !vitals.fallen() && !vitals.health.is_dead())
    }

    /// Whether this sim sends the duels of two to the arena ([`SimWorld::duel_in_arena`]).
    pub(super) fn duels_go_to_arena(&self) -> bool {
        !self.instance_sim
            && !self.settings.closed_queues.holds(InstanceKind::Arena, None)
            && self
                .content
                .instances
                .modes()
                .any(|mode| mode.kind == InstanceKind::Arena)
    }

    /// The duel of `inviter` and `invitee` goes to the arena. `None` when this sim sends no duel
    /// there (an instance, no arena in the content, the arena closed); `Some(false)` when one of
    /// the two may not duel now.
    pub(super) fn duel_in_arena(&mut self, inviter: Entity, invitee: Entity) -> Option<bool> {
        if self.instance_sim || self.settings.closed_queues.holds(InstanceKind::Arena, None) {
            return None;
        }
        let unix_s = unix_ns(self.server_ms) / NS_PER_SECOND;
        let (game_mode, level) = self
            .content
            .instances
            .modes()
            .find(|mode| mode.kind == InstanceKind::Arena)
            .map(|mode| (mode.id.clone(), mode.rotation_map(unix_s).folder.clone()))?;
        let both = [inviter, invitee];
        if inviter == invitee
            || both
                .iter()
                .any(|entity| !self.free_for_arena(*entity) || self.waits_for_arena(*entity))
        {
            return Some(false);
        }
        let mut players = [Uuid::nil(); 2];
        for (slot, entity) in players.iter_mut().zip(both) {
            *slot = self.world.get::<Player>(entity)?.character;
        }
        for entity in both {
            self.leave_queue(entity);
        }
        tracing::info!(%level, "a duel waits for its arena");
        self.queue_calls.push(QueueCall::Duel(DuelCall {
            sim: self.me.id.clone(),
            game_mode,
            level,
            players,
        }));
        self.arena_duels.push(ArenaDuel {
            players,
            since_ms: self.server_ms,
        });
        self.queue_system_lines(
            players.to_vec(),
            vec![
                "Duel accepted! The arena is getting ready. You both go in when it opens; the first to win 3 rounds wins."
                    .to_owned(),
            ],
        );
        Some(true)
    }

    /// Takes the waiting duel of `players` out.
    fn take_arena_duel(&mut self, players: [Uuid; 2]) -> bool {
        let before = self.arena_duels.len();
        self.arena_duels.retain(|duel| duel.players != players);
        before != self.arena_duels.len()
    }

    /// The arena match of the duel of `players` is open at `places`: both go in, or neither when
    /// one of them left, fell or moves elsewhere.
    pub(super) fn arena_duel_ready(
        &mut self,
        players: [Uuid; 2],
        game_mode: &str,
        places: &[MatchPlace; 2],
    ) {
        if !self.take_arena_duel(players) {
            return;
        }
        let content = std::sync::Arc::clone(&self.content);
        let mode = content.instances.by_id(game_mode);
        let mut moves = Vec::new();
        for (character, place) in players.iter().zip(places) {
            let entity = self
                .player_of_character(*character)
                .filter(|entity| self.free_for_arena(*entity));
            let spot = mode
                .and_then(|mode| mode.map_of(&place.level))
                .and_then(|map| team_spot(map, place.team, place.place));
            if let (Some(entity), Some(spot)) = (entity, spot) {
                moves.push((entity, place, spot));
            }
        }
        let Some(mode) = mode.filter(|_| moves.len() == players.len()) else {
            tracing::info!("a duel's arena is open, but one of the two cannot go in");
            self.queue_system_lines(
                players.to_vec(),
                vec!["The duel is off: one of you could not go to the arena.".to_owned()],
            );
            return;
        };
        self.queue_system_lines(
            players.to_vec(),
            vec![
                "The arena is open. When both of you press Ready, the round starts after 5 seconds."
                    .to_owned(),
            ],
        );
        let now_ms = self.last_now_ms;
        for (entity, place, spot) in moves {
            self.mount_fast_travel(entity, now_ms);
            self.enter_duel_match(entity, place, mode.crc, spot, now_ms);
        }
    }

    /// No arena came for the duel of `players`: they duel where they stand when they are still
    /// near each other.
    pub(super) fn arena_duel_failed(&mut self, players: [Uuid; 2]) {
        if !self.take_arena_duel(players) {
            return;
        }
        let entities: Vec<Entity> = players
            .iter()
            .filter_map(|character| self.player_of_character(*character))
            .filter(|entity| self.free_for_arena(*entity))
            .collect();
        let started = match entities[..] {
            [first, second] if self.within(first, second, FIELD_DUEL_REACH_M) => {
                self.start_duel([vec![first], vec![second]])
            }
            _ => false,
        };
        tracing::warn!(
            started,
            "no arena for a duel; it starts where the players stand"
        );
        let line = if started {
            "No arena is free right now, so the duel starts here."
        } else {
            "No arena is free right now. Please try the duel again in a minute."
        };
        self.queue_system_lines(players.to_vec(), vec![line.to_owned()]);
    }

    /// Each tick: the duels whose arena did not come in time.
    pub(super) fn tick_arena_duels(&mut self) {
        let now_ms = self.server_ms;
        let late: Vec<[Uuid; 2]> = self
            .arena_duels
            .iter()
            .filter(|duel| now_ms >= duel.since_ms.saturating_add(ARENA_WAIT_MS))
            .map(|duel| duel.players)
            .collect();
        for players in late {
            self.arena_duel_failed(players);
        }
    }
}

#[cfg(test)]
mod tests {
    use nw_bus::{QueueNews, QueueNewsKind, SimSlot};

    use super::*;
    use crate::world::tests::{join, world_with_spawns};

    const FIRST: u64 = 61;
    const SECOND: u64 = 62;
    /// More damage than any player has health.
    const LETHAL: u32 = 10_000_000;
    /// Between the two, metres.
    const NEAR_M: f32 = 3.0;

    /// The open world with the arena in its catalog and two players near each other.
    fn two() -> (SimWorld, [Entity; 2], [Uuid; 2]) {
        two_at(NEAR_M)
    }

    fn two_at(apart_m: f32) -> (SimWorld, [Entity; 2], [Uuid; 2]) {
        let mut world = world_with_spawns(Vec::new());
        world.content = std::sync::Arc::new(crate::player_content::PlayerContent {
            instances: nw_content::instances::InstanceCatalog::build([
                super::super::arena_match::tests::arena(),
            ]),
            ..crate::player_content::PlayerContent::default()
        });
        join(&mut world, FIRST, 100.0);
        join(&mut world, SECOND, 100.0 + apart_m);
        let entities = [FIRST, SECOND].map(|number| world.player_by_number(number).expect("one"));
        let characters =
            entities.map(|entity| world.world.get::<Player>(entity).expect("one").character);
        (world, entities, characters)
    }

    fn places(call: &DuelCall) -> Box<[MatchPlace; 2]> {
        Box::new([0, 1].map(|team| MatchPlace {
            match_id: Uuid::from_u128(1),
            instance: Uuid::from_u128(2),
            sim: SimSlot {
                id: call.sim.clone(),
                generation: 7,
            },
            phase: 9,
            level: call.level.clone(),
            team,
            place: 0,
        }))
    }

    fn duel_call(world: &mut SimWorld) -> DuelCall {
        let mut calls = world.take_queue_calls();
        assert_eq!(calls.len(), 1, "{calls:?}");
        match calls.remove(0) {
            QueueCall::Duel(call) => call,
            other => panic!("{other:?}"),
        }
    }

    fn news(world: &mut SimWorld, call: &DuelCall, kind: QueueNewsKind) {
        world.queue_news(QueueNews {
            character: call.players[0],
            game_mode: call.game_mode.clone(),
            kind,
        });
    }

    #[test]
    fn an_accepted_duel_takes_both_into_the_arena_together() {
        let (mut world, [first, second], characters) = two();
        assert_eq!(world.duel_in_arena(first, second), Some(true));
        assert!(!world.duels.dueling(FIRST), "no duel out here");
        let call = duel_call(&mut world);
        assert_eq!(
            (call.players, call.game_mode.as_str()),
            (characters, "Arena3v3")
        );
        assert_eq!(
            world.duel_in_arena(second, first),
            Some(false),
            "one arena at a time"
        );
        let places = places(&call);
        let opponent = characters[1];
        news(
            &mut world,
            &call,
            QueueNewsKind::DuelReady { opponent, places },
        );
        for (entity, team) in [(first, 0), (second, 1)] {
            let player = world.world.get::<Player>(entity).expect("one");
            assert!(player.arena.moves());
            assert_eq!(player.arena.seat().map(|seat| seat.team), Some(team));
        }
        assert!(world.arena_duels.is_empty());
    }

    #[test]
    fn with_no_arena_the_duel_starts_where_they_stand() {
        let (mut world, [first, second], characters) = two();
        world.duel_in_arena(first, second);
        let call = duel_call(&mut world);
        let opponent = characters[1];
        news(&mut world, &call, QueueNewsKind::DuelNotOpened { opponent });
        assert!(world.duels.dueling(FIRST) && world.duels.dueling(SECOND));
        // The same when no news comes at all.
        let (mut world, [first, second], _) = two();
        world.duel_in_arena(first, second);
        world.server_ms += ARENA_WAIT_MS - 1;
        world.tick_arena_duels();
        assert!(!world.duels.dueling(FIRST));
        world.server_ms += 1;
        world.tick_arena_duels();
        assert!(world.duels.dueling(FIRST) && world.duels.dueling(SECOND));
        // A late arena takes nobody out of the running duel.
        let call = duel_call(&mut world);
        let places = places(&call);
        let opponent = call.players[1];
        news(
            &mut world,
            &call,
            QueueNewsKind::DuelReady { opponent, places },
        );
        assert!(!world.world.get::<Player>(first).expect("one").arena.moves());
    }

    #[test]
    fn neither_goes_in_when_one_fell_and_a_far_pair_gets_no_duel() {
        let (mut world, [first, second], characters) = two();
        world.duel_in_arena(first, second);
        let call = duel_call(&mut world);
        world
            .world
            .get_mut::<Vitals>(second)
            .expect("vitals")
            .health
            .take(LETHAL);
        let (opponent, places) = (characters[1], places(&call));
        news(
            &mut world,
            &call,
            QueueNewsKind::DuelReady { opponent, places },
        );
        for entity in [first, second] {
            assert!(
                !world
                    .world
                    .get::<Player>(entity)
                    .expect("one")
                    .arena
                    .moves()
            );
        }
        let (mut world, [first, second], characters) = two_at(FIELD_DUEL_REACH_M * 2.0);
        world.duel_in_arena(first, second);
        let call = duel_call(&mut world);
        let opponent = characters[1];
        news(&mut world, &call, QueueNewsKind::DuelNotOpened { opponent });
        assert!(!world.duels.dueling(FIRST));
    }

    /// The user's rule of 2026-12-26: a duel of two is offered and accepted from any distance;
    /// one of groups, a trade, and a duel with the arena closed keep the row's.
    #[test]
    fn a_duel_of_two_is_offered_from_anywhere() {
        use nw_formats::objectstream::lowercase_crc32;
        use nw_messages::generic_invite::{InviteCall, invite_header};

        use crate::invite_rules::{InviteActivity, InviteRules};

        const FAR_M: f32 = 5_000.0;
        const SOLO: u8 = 1;
        const GROUP: u8 = 2;
        /// Whether an invite to `activity` over [`FAR_M`] ends in a duel's arena.
        fn offered(activity: &str, forward: u8, closed: bool) -> bool {
            let (mut world, [first, second], characters) = two_at(FAR_M);
            let row = |name: &str| InviteActivity {
                name: name.to_owned(),
                duration_ms: 10_000,
                max_distance_m: 20.0,
                allow_in_sanctuary: true,
                ..InviteActivity::default()
            };
            world.content = std::sync::Arc::new(crate::player_content::PlayerContent {
                instances: nw_content::instances::InstanceCatalog::build([
                    super::super::arena_match::tests::arena(),
                ]),
                invites: InviteRules::of([row("Duel"), row("Trade")]),
                ..crate::player_content::PlayerContent::default()
            });
            if closed {
                world.settings.closed_queues =
                    crate::config::ClosedQueues::of(&[crate::config::ClosableMode::Arena]);
            }
            world.invite_call(
                first,
                &InviteCall::Send {
                    header: invite_header(FIRST),
                    activity: lowercase_crc32(activity),
                    forward,
                    target: characters[1].hyphenated().to_string().into_bytes(),
                },
            );
            world.invite_call(
                second,
                &InviteCall::Reply {
                    header: invite_header(SECOND),
                    accept: true,
                },
            );
            assert!(!world.duels.dueling(FIRST), "no duel where they stand");
            world.waits_for_arena(first) && world.waits_for_arena(second)
        }
        assert!(offered("Duel", SOLO, false), "a duel of two");
        assert!(!offered("Duel", GROUP, false), "a duel of groups");
        assert!(!offered("Duel", SOLO, true), "the arena closed");
        assert!(!offered("Trade", SOLO, false), "a trade");
    }

    #[test]
    fn a_closed_arena_or_none_leaves_the_duel_in_the_open_world() {
        let (mut world, [first, second], _) = two();
        world.settings.closed_queues =
            crate::config::ClosedQueues::of(&[crate::config::ClosableMode::Arena]);
        assert_eq!(world.duel_in_arena(first, second), None);
        let (mut world, [first, second], _) = two();
        world.content = std::sync::Arc::default();
        assert_eq!(world.duel_in_arena(first, second), None);
        assert!(world.take_queue_calls().is_empty());
    }
}
