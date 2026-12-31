// SPDX-License-Identifier: AGPL-3.0-or-later
//! Quest NPCs (beach-quests note, sections 2 and 3). The quest givers of the start beach
//! (Aelstrom, Urda, Grace) are actors of the client's level data: the server never cards them.
//! The client picks what an NPC offers from the player's achievements; the server answers a talk
//! (interaction kind 63) and takes the accept of a quest (3772) and the turn-in of a finished one
//! (794).

use bevy_ecs::entity::Entity;
use nw_common::logging::PLAY_TARGET;
use nw_formats::objectstream::lowercase_crc32;
use nw_messages::{
    ConversationClientMsg, GameModeSchedulerRefreshedMsg, InteractionRequest, ServerMessage,
};

use super::{Player, SimWorld, gather_answer, send_now};
use crate::player_content::requirement_met;

/// The status of an accepted talk.
const TALK_ACCEPTED: u8 = 1;
/// The name a talk's answer carries: retail `@01_Reese` for Aelstrom and `@7507_Swap` for Urda
/// (Inferred: the client takes the NPC from its own level data and does not read it, so one name
/// serves every NPC).
const TALK_NAME: &[u8] = b"@01_Reese";
/// The mark before an NPC id in a talk request's name (`@12_JeongIseul`).
pub(super) const NPC_NAME_MARK: char = '@';

impl SimWorld {
    /// Player `number` (`entity`) talks to an NPC that the request names `name` (`@` and the
    /// NPC's talk name: `@12_JeongIseul`, `@9807_Aventus`) at `now_ms`: the talk is accepted at
    /// once (3743 kind 63 status 1), and it is a talk with each NPC of that talk name for the
    /// player's quests (`TaskConversationState`; a name no NPC row has counts as the id). The
    /// client opens the conversation from its own data and ends it with its cancel (2473);
    /// retail sends no 3746.
    pub(super) fn talk(
        &mut self,
        entity: Entity,
        number: u64,
        request: InteractionRequest,
        name: &[u8],
        now_ms: u64,
    ) {
        let Some(player) = self.world.get::<Player>(entity) else {
            return;
        };
        tracing::debug!(player = number, target = ?request.target, "talk");
        let answer = gather_answer(number, request, TALK_ACCEPTED, TALK_NAME);
        send_now(&mut self.combat_messages, &player.connection, &[answer]);
        let name = String::from_utf8_lossy(name);
        let name = name
            .trim_start_matches(NPC_NAME_MARK)
            .trim_end_matches('\0');
        if name.is_empty() {
            return;
        }
        let npcs = self.content.npc_talk_names.npcs(name).to_vec();
        if npcs.is_empty() {
            self.quest_event(number, crate::objectives::Event::Talked(name), now_ms);
        }
        for npc in &npcs {
            self.quest_event(number, crate::objectives::Event::Talked(npc), now_ms);
        }
        self.update_quest_tracker(number);
        self.turn_in_by_talk(entity, number, &npcs);
    }

    /// Player `number` (`entity`) talked to one of `npcs`: a finished quest that ends there and
    /// whose client offers no turn-in ([`crate::objectives::ObjectiveRun::repeats_a_container`])
    /// is turned in by the talk. Local fix.
    fn turn_in_by_talk(&mut self, entity: Entity, number: u64, npcs: &[String]) {
        let ready: Vec<u32> = self
            .quests_of_player(number)
            .iter()
            .filter(|quest| {
                quest.run.finished()
                    && quest.run.repeats_a_container()
                    && quest
                        .def
                        .turn_in
                        .as_deref()
                        .is_some_and(|end| npcs.iter().any(|npc| npc.eq_ignore_ascii_case(end)))
            })
            .map(|quest| lowercase_crc32(&quest.def.id))
            .collect();
        for objective in ready {
            tracing::info!(target: PLAY_TARGET, player = number, objective, "turn-in by talk");
            self.turn_in(entity, number, objective);
        }
    }

    /// Player `number` (`entity`) accepts the quest whose lowercase id has the CRC-32
    /// `objective` at `now_ms`: it starts when an NPC would offer it, that is when the player
    /// has the achievements of its `RequiredAchievementID` (the archetype variants of a quest
    /// differ only there).
    pub(super) fn accept_objective(
        &mut self,
        entity: Entity,
        number: u64,
        objective: u32,
        now_ms: u64,
    ) {
        let Some(def) = self.content.quests.quest_by_crc(objective) else {
            tracing::debug!(player = number, objective, "accept of an unknown quest");
            return;
        };
        let rules = &self.achievement_rules;
        let offered = self.world.get::<Player>(entity).is_some_and(|player| {
            def.requirement.as_deref().is_none_or(|requirement| {
                requirement_met(requirement, |id| player.flow.has_achievement(rules, id))
            })
        });
        if !offered {
            tracing::debug!(player = number, quest = %def.id, "accept of a quest not offered");
            return;
        }
        match self.accept_quest(number, &def.id, None, now_ms) {
            Ok(()) => tracing::info!(
                target: PLAY_TARGET,
                player = number,
                quest = %def.id,
                "quest accepted"
            ),
            Err(refusal) => {
                tracing::debug!(player = number, quest = %def.id, %refusal, "accept refused");
            }
        }
    }

    /// Player `number` (`entity`) turns in the quest whose lowercase id has the CRC-32
    /// `objective`: when it is one of the player's running quests and its tasks are done, the tracker
    /// shows it completed, the player gets its rewards and gives back the items it brought, and
    /// its game mode schedule is refreshed (6426; retail 2026-09-18: 27 ms after each 794). The
    /// client asks only at the quest's NPC (`NpcDestinationId`); the 794 names no NPC, only the
    /// objective. Whether retail checks the NPC or its distance is Unknown: no capture holds a
    /// refused 794, and the NPC's place (world file `npcData`) and the reach of its interact
    /// volume (the master NPC slice's 3 m cylinder, which slice variants may override with
    /// `InteractOverride_Radius`) are not checked against a retail turn-in yet.
    pub(super) fn turn_in(&mut self, entity: Entity, number: u64, objective: u32) {
        let Some(quest) = self
            .quests_of_player(number)
            .iter()
            .find(|quest| lowercase_crc32(&quest.def.id) == objective)
        else {
            tracing::debug!(player = number, objective, "turn-in of a quest not active");
            return;
        };
        if !quest.run.finished() {
            tracing::debug!(player = number, quest = %quest.def.id, "turn-in before its end");
            return;
        }
        let tasks = quest.run.progress();
        let id = quest.def.id.clone();
        if let Some(mut player) = self.world.get_mut::<Player>(entity) {
            if let Some(journal) = player.quest.as_mut() {
                journal.update(&id, tasks, true);
            }
            let refreshed = ServerMessage::GameModeSchedulerRefreshed(
                GameModeSchedulerRefreshedMsg::to(number),
            );
            send_now(&mut self.combat_messages, &player.connection, &[refreshed]);
        }
        self.complete_quest(number, &id);
    }
}

impl SimWorld {
    /// A conversation call of the player of `connection` at `now_ms` (conversation-notify note,
    /// section 1). Retail answers neither: a picked topic (3158) changes nothing, and each
    /// topic the client names as finished (5397) completes a `TaskConversationTopic` of that id
    /// in the player's quests or tutorial.
    pub fn conversation_call(
        &mut self,
        connection: &nw_bus::ConnectionRef,
        call: ConversationClientMsg,
        now_ms: u64,
    ) {
        let ConversationClientMsg::FinishedTopics { topics, .. } = call else {
            return;
        };
        let Some(number) = self
            .by_connection
            .get(connection)
            .and_then(|entity| self.world.get::<Player>(*entity))
            .map(|player| player.number)
        else {
            return;
        };
        for topic in topics {
            let event = crate::objectives::Event::TopicFinished(topic);
            match self.tutorials.get_mut(&number) {
                Some(run) => {
                    let orders = run.event(event, &mut self.mobs, now_ms);
                    self.carry_out(number, orders, now_ms);
                }
                None => self.quest_event(number, event, now_ms),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use nw_content::Tables;
    use nw_content::npc_talk_names::NpcTalkNames;
    use nw_content::table::Table;

    use super::super::tests::{NOW, beach_world, connection};
    use super::*;
    use crate::objectives::{Event, TaskBook, TaskRow};
    use crate::player_content::{ObjectiveRow, PlayerContent, QuestBook};

    const PLAYER: u64 = 1;
    /// Two quests of one step, both ended at the same NPC: the first holds its last container
    /// twice, as `99E_MSQ_10_ToCaerDun` does.
    const TWICE: &str = "q_twice";
    const ONCE: &str = "q_once";
    const END: &str = "Test_Yash_p3";
    const TALK_NAME: &str = "@Test_Yash";
    const OTHER_NAME: &str = "@Test_Sun";

    fn world() -> SimWorld {
        let task = |id: &str, kind: &str, sub: &[&str]| TaskRow {
            task_id: id.to_owned(),
            kind: kind.to_owned(),
            sub_tasks: sub.iter().map(|&sub| sub.to_owned()).collect(),
            ..TaskRow::default()
        };
        let quest = |id: &str, root: &str| ObjectiveRow {
            id: id.to_owned(),
            root: root.to_owned(),
            turn_in: Some(END.to_owned()),
            ..ObjectiveRow::default()
        };
        let npc = |id: &str, name: &str| {
            serde_json::from_value(serde_json::json!({
                "npc_id": id, "generic_name": name, "conversation_state_id": {}
            }))
            .expect("npc row")
        };
        let tables = Tables {
            npc_data: vec![Table {
                source_path: String::new(),
                unique_id: "NPCs".to_owned(),
                rows: vec![
                    npc("Test_Yash_p1", TALK_NAME),
                    npc(END, TALK_NAME),
                    npc("Test_Sun_p17", OTHER_NAME),
                ],
            }],
            ..Tables::default()
        };
        let consecutive = "ConsecutiveTaskContainer";
        let mut world = beach_world();
        world.content = Arc::new(PlayerContent {
            quests: QuestBook::build(
                [quest(TWICE, "t_twice"), quest(ONCE, "t_once")],
                TaskBook::new(vec![
                    task("t_twice", consecutive, &["t_cave", "t_end"]),
                    task("t_cave", consecutive, &["t_end"]),
                    task("t_end", consecutive, &["t_topic"]),
                    task("t_once", consecutive, &["t_topic"]),
                    task("t_topic", "TaskConversationTopic", &[]),
                ]),
            ),
            npc_talk_names: NpcTalkNames::from_tables(&tables),
            ..(*world.content).clone()
        });
        for quest in [TWICE, ONCE] {
            world.start_quest(PLAYER, quest, NOW).expect("start");
        }
        world
    }

    fn talk(world: &mut SimWorld, name: &str) {
        let entity = world.by_connection[&connection(1)];
        let request = InteractionRequest {
            target: [0x27; nw_messages::wire::RAW_ID_LEN],
            target_entity: 0x1234,
            interaction: 1,
            kind: super::super::TALK_KIND,
            gatherable: None,
        };
        world.talk(entity, PLAYER, request, name.as_bytes(), NOW);
    }

    fn running(world: &SimWorld) -> Vec<&str> {
        world
            .quests_of_player(PLAYER)
            .iter()
            .map(|quest| quest.def.id.as_str())
            .collect()
    }

    #[test]
    fn a_talk_at_its_end_turns_in_a_quest_that_holds_a_container_twice() {
        let mut world = world();
        talk(&mut world, TALK_NAME);
        assert_eq!(running(&world), [TWICE, ONCE], "nothing is done yet");
        let topic = lowercase_crc32("t_topic");
        // Its step stands twice in the first quest, one after the other.
        for _ in 0..2 {
            world.quest_event(PLAYER, Event::TopicFinished(topic), NOW);
        }
        assert!(
            world
                .quests_of_player(PLAYER)
                .iter()
                .all(|quest| quest.run.finished())
        );
        talk(&mut world, OTHER_NAME);
        assert_eq!(running(&world), [TWICE, ONCE], "another NPC");
        talk(&mut world, TALK_NAME);
        assert_eq!(running(&world), [ONCE], "the other waits for its client");
        let entity = world.by_connection[&connection(1)];
        let done = &world
            .world
            .get::<Player>(entity)
            .expect("player")
            .done_quests;
        assert!(done.iter().any(|quest| quest == TWICE));
        // A late turn-in of its client changes nothing.
        world.turn_in(entity, PLAYER, lowercase_crc32(TWICE));
        assert_eq!(running(&world), [ONCE]);
    }
}
