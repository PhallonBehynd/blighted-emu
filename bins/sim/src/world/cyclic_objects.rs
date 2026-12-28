// SPDX-License-Identifier: AGPL-3.0-or-later
//! The level objects that turn through states (`Master_Cyclic_Gatherable_Instanced`: the puzzle
//! stones of `06A_MSQ_18_ReturnSiriusJewel`, the staff rituals, the cart of
//! `99D_MSQ_01_RescueWarden`) as network entities, and each player's own states of them.
//!
//! Bug, live 2026-12-25 00:12 to 01:15 UTC: a player put the jewel of the Sirius shrine in, the
//! steps of both stones were active, and the client offered neither stone: no interaction request
//! of them ever came. The server sent nothing about the stones.
//!
//! Observed (build 25810808): the object's slice has the slayer script component
//! `{3D939617-3F24-41DC-A05F-2F298E8F4CB8}` at replica index 2, as the gate capitals that retail
//! carded with a `SlayerScriptReplicatedState` ([`super::level_doors`]); its script is
//! `CyclicGatherable`, with a spawner per state (`Gatherable_0` to `Gatherable_4`). Inferred: the
//! client starts that script, and so the gatherable of the state, once the object is carded.
//! Inferred: the client reads the player's own state of the script from the loot tracker's
//! `m_slayerScriptDataMap` ([`nw_messages::loot::ScriptState`]).

use nw_messages::entity_ids::gde_ref_of;
use nw_messages::loot::ScriptState;
use nw_messages::{
    BundleMember, FullList, GdeMetadataReplicatedState, LOOT_TRACKER_COMPONENT, LootTrackerState,
    MemberState,
};
use nw_sim_core::Position;

use super::crafting::{CARD_COMPONENT, Station, Stations};
use super::encounter_roots::recorded;
use super::level_doors::{RETAIL_SLAYER_BODY, SLAYER_SCRIPT_TYPE_INDEX};
use super::{Player, SimWorld};
use crate::player_content::CyclicObject;
use crate::server::SERVER_EPOCH_UNIX_MS;

/// The replica index of the slayer script component in the object's slice (Observed).
const SCRIPT_COMPONENT: u64 = 2;
/// How long a turned state holds for the client: the quest state is the server's, so the client
/// must not forget it before the player goes on.
const STATE_HOLDS_MS: u64 = 24 * 60 * 60 * 1000;
const NS_PER_MS: u64 = 1_000_000;
/// A player this near a stone stands beside it, m (our choice: the stones of one puzzle stand
/// 1.5 to 10 m apart, and a selector is 1 m wide).
const BESIDE_M: f32 = 3.0;
/// How long a player stands beside a stone that its quest waits for until the stone counts as
/// turned, ms (our choice; see [`SimWorld::tick_stone_waits`]).
const STAND_MS: u64 = 5_000;

/// The level entity of `object`: its card and its script's first state.
fn station(object: &CyclicObject) -> Station {
    let gde_ref = gde_ref_of(object.capital);
    let [x, y, z] = object.position;
    Station {
        gde_ref,
        position: Position { x, y, z },
        station_type: String::new(),
        name: Vec::new(),
        members: vec![
            BundleMember {
                component: CARD_COMPONENT,
                state: MemberState::GdeMetadata(GdeMetadataReplicatedState {
                    asset: None,
                    gde_ref: Some(gde_ref),
                }),
            },
            recorded(
                SCRIPT_COMPONENT,
                SLAYER_SCRIPT_TYPE_INDEX,
                RETAIL_SLAYER_BODY.to_vec(),
            ),
        ],
    }
}

/// Adds `objects` to `stations`; an object that is already one of its level entities keeps that
/// one.
pub(super) fn add_to(stations: &mut Stations, objects: &[CyclicObject]) {
    for object in objects {
        if stations.number_of(&gde_ref_of(object.capital)).is_none() {
            stations.add_level_entity(station(object));
        }
    }
}

impl SimWorld {
    /// Turns each stone that a quest waits for when its player has stood beside it for
    /// [`STAND_MS`]. A stand-in for the prompt that the client does not offer at these objects
    /// (live 2026-12-25 at the Sirius shrine: the steps ran, no request came), so that
    /// `06A_MSQ_18`, `09A_M13`, `09A_M14`, `1624_0303`, `99D_MSQ_01` and `99D_MSQ_05` do not hold
    /// a player for good. A turn by the prompt still counts at once.
    pub(super) fn tick_stone_waits(&mut self, now_ms: u64) {
        if self.content.cyclic_objects.is_empty() {
            return;
        }
        let content = std::sync::Arc::clone(&self.content);
        let mut query = self.world.query::<(&Player, &super::Body)>();
        let beside: Vec<(u64, &CyclicObject)> = query
            .iter(&self.world)
            .flat_map(|(player, body)| {
                let at = body.motion.position();
                let number = player.number;
                content
                    .cyclic_objects
                    .iter()
                    .filter(move |object| {
                        let [x, y, z] = object.position;
                        at.horizontal_distance(Position { x, y, z }) <= BESIDE_M
                            && (at.z - z).abs() <= BESIDE_M
                    })
                    .map(move |object| (number, object))
            })
            .collect();
        self.stone_waits.retain(|key, _| {
            beside
                .iter()
                .any(|(number, object)| *key == (*number, object.capital))
        });
        for (number, object) in beside {
            let Some((cyclic, state)) = self
                .waiting_cyclics(number)
                .into_iter()
                .find(|(cyclic, _)| cyclic.eq_ignore_ascii_case(&object.cyclic))
            else {
                self.stone_waits.remove(&(number, object.capital));
                continue;
            };
            let since = *self
                .stone_waits
                .entry((number, object.capital))
                .or_insert(now_ms);
            if now_ms.saturating_sub(since) < STAND_MS {
                continue;
            }
            self.stone_waits.remove(&(number, object.capital));
            tracing::info!(
                player = number,
                cyclic,
                state,
                "a stone turned: the player stood beside it"
            );
            self.quest_event(
                number,
                crate::objectives::Event::CyclicGathered {
                    cyclic: &cyclic,
                    state,
                },
                now_ms,
            );
        }
    }

    /// Player `number`'s client gets the state of every cyclic object the player has turned:
    /// at its spawn, and after each turn.
    pub(super) fn send_cyclic_states(&mut self, number: u64) {
        let until_ms = SERVER_EPOCH_UNIX_MS + self.server_ms + STATE_HOLDS_MS;
        let Some(mut player) = self
            .player_by_number(number)
            .and_then(|entity| self.world.get_mut::<Player>(entity))
        else {
            return;
        };
        let states: Vec<ScriptState> = self
            .content
            .cyclic_objects
            .iter()
            .filter_map(|object| {
                let turns = player.cyclic_turns.get(&object.cyclic)?;
                Some(ScriptState {
                    object: gde_ref_of(object.capital),
                    state: u8::try_from(turns % object.states.max(1)).ok()?,
                    until_ns: until_ms.saturating_mul(NS_PER_MS),
                })
            })
            .collect();
        if states.is_empty() {
            return;
        }
        player.list_version += 1;
        let version = player.list_version;
        player.extra_members.push(BundleMember {
            component: LOOT_TRACKER_COMPONENT,
            state: MemberState::LootTracker(LootTrackerState {
                scripts: Some(FullList {
                    version: Some(version),
                    elements: states,
                }),
                ..LootTrackerState::default()
            }),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The client shows no prompt at these stones: standing beside one for five seconds turns it,
    /// only while its step waits, and walking off starts the time again.
    #[test]
    fn a_player_who_stands_beside_a_waited_stone_turns_it() {
        use crate::objectives::{TaskBook, TaskRow};
        use crate::player_content::{ObjectiveRow, QuestBook};
        const STONE: &str = "Cyclic_1624_AncientSelectorA";
        const PLAYER: u64 = 1;
        const NOW: u64 = 1_000;
        let place = |x: f32| {
            let mut world = super::super::tests::world_with_spawns(Vec::new());
            world
                .admit(&super::super::tests::admit_at(PLAYER, x, true), NOW, NOW)
                .expect("admit");
            let entity = world.player_by_number(PLAYER).expect("player");
            let at = world
                .world
                .get::<super::super::Body>(entity)
                .expect("body")
                .motion
                .position();
            let mut content = (*world.content).clone();
            content.cyclic_objects = vec![CyclicObject {
                capital: 7,
                position: [at.x + 1.0, at.y, at.z],
                cyclic: STONE.to_lowercase(),
                states: 4,
            }];
            let task = |id: &str, kind: &str| TaskRow {
                task_id: id.to_owned(),
                kind: kind.to_owned(),
                ..TaskRow::default()
            };
            content.quests = QuestBook::build(
                [ObjectiveRow {
                    id: "q".to_owned(),
                    root: "turn".to_owned(),
                    ..ObjectiveRow::default()
                }],
                TaskBook::new(vec![TaskRow {
                    item_name: Some(STONE.to_owned()),
                    item_drop_probability: Some(2),
                    ..task("turn", "TaskGatherCyclicState")
                }]),
            );
            world.content = std::sync::Arc::new(content);
            world
        };
        let mut world = place(0.0);
        world.tick_stone_waits(NOW);
        assert!(world.stone_waits.is_empty(), "no step waits");
        world.start_quest(PLAYER, "q", NOW).expect("start");
        assert_eq!(world.waiting_cyclics(PLAYER), [(STONE.to_owned(), 2)]);
        world.tick_stone_waits(NOW);
        world.tick_stone_waits(NOW + STAND_MS - 1);
        assert_eq!(world.waiting_cyclics(PLAYER).len(), 1, "not yet");
        world.tick_stone_waits(NOW + STAND_MS);
        assert!(world.waiting_cyclics(PLAYER).is_empty(), "turned");
        assert!(world.stone_waits.is_empty());
    }

    #[test]
    fn a_stone_is_carded_with_its_script_and_a_turned_one_has_its_state() {
        // The Sirius stone 1 of build 25810808.
        const STONE: &str = "cyclic_06a_msq_puzzle2_stone1";
        const PLAYER: u64 = 1;
        let stone = CyclicObject {
            capital: 0x180b_7731_ca19_b1ab,
            position: [9796.031, 3202.2456, 134.8833],
            cyclic: STONE.to_owned(),
            states: 4,
        };
        let carded = station(&stone);
        assert_eq!(carded.gde_ref, gde_ref_of(stone.capital));
        assert_eq!(
            carded
                .members
                .iter()
                .map(|member| member.component)
                .collect::<Vec<_>>(),
            [CARD_COMPONENT, SCRIPT_COMPONENT]
        );
        const NOW: u64 = 1_000;
        let mut world = super::super::tests::world_with_spawns(Vec::new());
        world
            .admit(&super::super::tests::admit_at(PLAYER, 0.0, true), NOW, NOW)
            .expect("admit");
        let entity = world.player_by_number(PLAYER).expect("player");
        let mut content = (*world.content).clone();
        content.cyclic_objects = vec![stone.clone()];
        world.content = std::sync::Arc::new(content);
        let scripts = |world: &SimWorld| {
            world
                .world
                .get::<Player>(entity)
                .expect("player")
                .extra_members
                .iter()
                .rev()
                .find_map(|member| match &member.state {
                    MemberState::LootTracker(LootTrackerState {
                        scripts: Some(scripts),
                        ..
                    }) => Some(scripts.elements.clone()),
                    _ => None,
                })
        };
        world.send_cyclic_states(PLAYER);
        assert_eq!(
            scripts(&world),
            None,
            "a stone nobody turned is in its first state"
        );
        world
            .world
            .get_mut::<Player>(entity)
            .expect("player")
            .cyclic_turns
            .insert(STONE.to_owned(), 5);
        world.send_cyclic_states(PLAYER);
        let sent = scripts(&world).expect("sent");
        assert_eq!(
            (sent[0].object, sent[0].state),
            (carded.gde_ref, 1),
            "5 turns of 4 states"
        );
    }
}
