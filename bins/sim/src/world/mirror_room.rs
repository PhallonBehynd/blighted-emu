// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Den of Mirrors, the closed room beside the great hall of Nighthaven.
//!
//! The way in is a rotating bookcase (`dw_rotatingbookcase_settlement_encountercondition`, capital
//! `7dbb16fe-8eef-4c4c-f755-710c32f1313d`) whose event `Enc_DW_Gimmick_Settlement_RotatingBookcase`
//! is in no data we have, so the room could not be entered. Its three mirrors, and the three
//! where they lead (`Interact_Teleporter_17DW_Mirror_*`), are teleporters of the level, but the
//! client hides their prompt from a player without all 24 arcana cards of Nighthaven, some of
//! which cannot be had on this server.
//!
//! Our rule (the user, 2026-12-28): nobody needs the cards. A player who stands still for
//! [`STAND_MS`] beside the bookcase is moved to its other side, and one who stands so before a
//! mirror goes where the mirror leads. A player whom the server has just put at one of these
//! places has to take a step before it counts.
//!
//! Beside the mirror on the south side stands the Moonscale Door. Anyone may leave by it, but its
//! outer side is locked without the quest `17_ZQBS5`, so who stands still there goes back in.

use bevy_ecs::entity::Entity;
use nw_sim_core::Position;

use super::{Body, Player, SimWorld};

/// How long a player stands still at a place until it moves the player, ms (our choice).
const STAND_MS: u64 = 5_000;
/// A player this near a place, or the way from it to its mirror, stands at it, m (our choice: the
/// places of the room are 3 m apart).
const AT_M: f32 = 1.2;
/// A player that moved less than this stands still, m (our choice).
const STILL_M: f32 = 0.3;
/// The step a player takes after the server put it at a place until that counts, m (our choice).
const STEP_M: f32 = 0.5;
/// From the end of the wait to the move, ms: the mirrors' own `m_channelDuration` (3).
const CHANNEL_MS: u64 = 3_000;

/// A place to stand at and where it leads: its yaw is the facing there, radians.
struct Way {
    at: Position,
    /// The mirror or the door before it, x and y: up to 2.5 m from where players arrive.
    front: [f32; 2],
    to: Position,
    yaw_rad: f32,
}

const fn at(x: f32, y: f32, z: f32) -> Position {
    Position { x, y, z }
}

/// Both sides of the bookcase: free ground found by walking on the level's solids.
const HALL: Position = at(4_808.9, 6_825.8, 158.06);
const ROOM: Position = at(4_805.2, 6_825.8, 158.06);
/// Before each mirror: where its counterpart's teleporter puts a player.
const ROOM_NORTH: Position = at(4_802.622, 6_828.742, 158.05);
const ROOM_SOUTH: Position = at(4_802.581, 6_823.684, 158.05);
const ROOM_WEST: Position = at(4_800.94, 6_826.084, 158.05);
const FAR_NORTH: Position = at(3_285.623, 5_601.46, 449.694);
const FAR_SOUTH: Position = at(4_823.083, 6_251.467, 105.517);
const FAR_WEST: Position = at(4_501.095, 6_656.764, 143.914);

/// Both sides of the Moonscale Door: where its two teleporters put a player.
const DOOR_OUTSIDE: Position = at(4_818.705, 6_255.083, 105.59);
const DOOR_INSIDE: Position = at(4_823.592, 6_251.252, 105.684);

const fn way(at: Position, front: [f32; 2], to: Position, yaw_rad: f32) -> Way {
    Way {
        at,
        front,
        to,
        yaw_rad,
    }
}

const WAYS: [Way; 9] = [
    way(HALL, [HALL.x, HALL.y], ROOM, std::f32::consts::FRAC_PI_2),
    way(ROOM, [ROOM.x, ROOM.y], HALL, -std::f32::consts::FRAC_PI_2),
    way(ROOM_NORTH, [4_802.581, 6_829.742], FAR_NORTH, 0.0),
    way(FAR_NORTH, [3_285.575, 5_600.2], ROOM_NORTH, -3.086),
    way(ROOM_SOUTH, [4_802.53, 6_822.566], FAR_SOUTH, -2.3),
    way(FAR_SOUTH, [4_821.707, 6_252.669], ROOM_SOUTH, 0.0),
    way(ROOM_WEST, [4_800.082, 6_826.147], FAR_WEST, -0.158),
    way(FAR_WEST, [4_500.666, 6_654.348], ROOM_WEST, -1.566),
    way(DOOR_OUTSIDE, [4_819.191, 6_255.072], DOOR_INSIDE, -2.2456),
];

impl Way {
    /// Whether a player at `place` stands at it: near the line from its place to its front.
    fn holds(&self, place: Position) -> bool {
        let line = [self.front[0] - self.at.x, self.front[1] - self.at.y];
        let from = [place.x - self.at.x, place.y - self.at.y];
        let length2 = line[0].mul_add(line[0], line[1] * line[1]);
        let share = if length2 > 0.0 {
            (from[0].mul_add(line[0], from[1] * line[1]) / length2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let nearest = Position {
            x: line[0].mul_add(share, self.at.x),
            y: line[1].mul_add(share, self.at.y),
            z: self.at.z,
        };
        near(place, nearest, AT_M)
    }
}

/// A player at one of the [`WAYS`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Waiter {
    /// It stands at `from` since `since_ms`.
    Stands { from: Position, since_ms: u64 },
    /// The server put it at `at`: it has to take a step first.
    Moved { at: Position },
}

fn near(a: Position, b: Position, within_m: f32) -> bool {
    a.horizontal_distance(b) <= within_m && (a.z - b.z).abs() <= AT_M
}

impl SimWorld {
    /// Moves the players that stand still at one of the [`WAYS`] at `now_ms`.
    pub(super) fn tick_mirror_room(&mut self, now_ms: u64) {
        let mut query = self.world.query::<(Entity, &Player, &Body)>();
        let there: Vec<(Entity, u64, bool, Position, &Way)> = query
            .iter(&self.world)
            .filter_map(|(entity, player, body)| {
                let place = body.motion.position();
                let way = WAYS.iter().find(|way| way.holds(place))?;
                let arrives = player.moved || player.teleport_step.is_some();
                Some((entity, player.number, arrives, place, way))
            })
            .collect();
        self.mirror_waits
            .retain(|number, _| there.iter().any(|(_, here, ..)| here == number));
        for (entity, number, arrives, place, way) in there {
            if arrives {
                self.mirror_waits
                    .insert(number, Waiter::Moved { at: place });
                continue;
            }
            let start = Waiter::Stands {
                from: place,
                since_ms: now_ms,
            };
            let wait = self.mirror_waits.entry(number).or_insert(start);
            let (from, since_ms) = match *wait {
                Waiter::Stands { from, since_ms } => (from, since_ms),
                Waiter::Moved { at } => {
                    if !near(at, place, STEP_M) {
                        *wait = start;
                    }
                    continue;
                }
            };
            if !near(from, place, STILL_M) {
                *wait = start;
                continue;
            }
            if now_ms.saturating_sub(since_ms) < STAND_MS {
                continue;
            }
            *wait = Waiter::Moved { at: place };
            tracing::info!(player = number, to = ?way.to, "moved by the Den of Mirrors");
            self.teleport_from_pad(
                entity,
                number,
                way.to,
                way.yaw_rad,
                (now_ms, now_ms.saturating_add(CHANNEL_MS)),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{admit_at, world_with_spawns};
    use super::*;

    const PLAYER: u64 = 1;
    const NOW: u64 = 1_000;

    fn world_at(place: Position) -> (SimWorld, Entity) {
        let mut world = world_with_spawns(Vec::new());
        world
            .admit(&admit_at(PLAYER, 0.0, true), NOW, NOW)
            .expect("admit");
        let entity = world.player_by_number(PLAYER).expect("player");
        put(&mut world, entity, place);
        (world, entity)
    }

    fn put(world: &mut SimWorld, entity: Entity, place: Position) {
        let limits = world.settings.limits;
        let mut body = world.world.get_mut::<Body>(entity).expect("body");
        body.motion = nw_sim_core::Motion::new(place, NOW, &limits);
    }

    fn leaves(world: &SimWorld, entity: Entity) -> bool {
        let player = world.world.get::<Player>(entity).expect("player");
        player.travel.fast_travel_channels()
    }

    /// Five seconds of standing still at a place start the move; one that walks on, or that has
    /// just come by it, stays.
    #[test]
    fn a_player_who_stands_still_at_the_bookcase_or_a_mirror_is_moved() {
        for way in &WAYS {
            let (mut world, entity) = world_at(way.at);
            world.tick_mirror_room(NOW);
            world.tick_mirror_room(NOW + STAND_MS - 1);
            assert!(!leaves(&world, entity), "not yet");
            let aside = Position {
                x: way.at.x + 0.5,
                ..way.at
            };
            put(&mut world, entity, aside);
            world.tick_mirror_room(NOW + STAND_MS);
            assert!(!leaves(&world, entity), "it moved: the time starts again");
            world.tick_mirror_room(NOW + 2 * STAND_MS);
            assert!(leaves(&world, entity));

            let mut player = world.world.get_mut::<Player>(entity).expect("player");
            std::mem::take(&mut player.travel);
            player.moved = true;
            put(&mut world, entity, way.to);
            world.tick_mirror_room(NOW + 3 * STAND_MS);
            let mut player = world.world.get_mut::<Player>(entity).expect("player");
            player.moved = false;
            world.tick_mirror_room(NOW + 4 * STAND_MS);
            world.tick_mirror_room(NOW + 5 * STAND_MS);
            assert!(!leaves(&world, entity), "it just came");

            // it takes a step and stands still again
            let beside = Position {
                x: way.to.x + 0.6,
                ..way.to
            };
            put(&mut world, entity, beside);
            world.tick_mirror_room(NOW + 6 * STAND_MS);
            world.tick_mirror_room(NOW + 7 * STAND_MS);
            assert!(leaves(&world, entity), "it goes back");
        }
    }

    /// A player who stands right at a mirror or a door stands at it, and at no other one.
    #[test]
    fn the_front_of_each_mirror_counts() {
        for way in &WAYS {
            for share in [0.0, 0.5, 1.0_f32] {
                let place = Position {
                    x: (way.front[0] - way.at.x).mul_add(share, way.at.x),
                    y: (way.front[1] - way.at.y).mul_add(share, way.at.y),
                    ..way.at
                };
                let held = WAYS.iter().filter(|other| other.holds(place));
                assert_eq!(held.count(), 1, "{place:?}");
            }
        }
    }

    #[test]
    fn a_player_elsewhere_stays() {
        let (mut world, entity) = world_at(at(4_812.0, 6_825.8, 158.06));
        world.tick_mirror_room(NOW);
        world.tick_mirror_room(NOW + 2 * STAND_MS);
        assert!(!leaves(&world, entity));
        assert!(world.mirror_waits.is_empty());
    }

    /// Each way leads to a place that leads back.
    #[test]
    fn the_ways_go_in_pairs() {
        for way in &WAYS {
            // the Moonscale Door lets everyone out by its own prompt
            assert!(
                way.at == DOOR_OUTSIDE && WAYS.iter().any(|back| back.holds(way.to))
                    || WAYS
                        .iter()
                        .any(|back| back.at == way.to && back.to == way.at)
            );
        }
    }
}
