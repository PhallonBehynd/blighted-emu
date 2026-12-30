// SPDX-License-Identifier: AGPL-3.0-or-later
//! A trial's boss that falls before the step that counts it: `99B_MSQ_10_cleansefort` counts the
//! kill of Brother Umberto only once his heartgem is placed and smashed, and here he can be fought
//! before. Live 2026-12-27 23:01:22 UTC: one sword skill killed him 60 ms before the steps at the
//! gem ended, the step `Kill_1_Umberto` then waited for a boss that was gone, and the trial could
//! not be finished. Our choice: an instance sim keeps such a kill until a step of one kill in a
//! game mode waits for it. What retail does is Unknown (its boss may come only after the gem).

use super::SimWorld;
use crate::objectives::Event;

/// A kill of player `number` in the running instance that no step counted.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct EarlyKill {
    number: u64,
    vitals_id: String,
    categories: Vec<String>,
    spawn_categories: Vec<u32>,
}

impl SimWorld {
    /// Keeps `event` of player `number` when it is a kill in an instance that no step counts.
    pub(super) fn note_early_kill(&mut self, number: u64, event: Event<'_>) {
        let Event::Killed {
            vitals_id,
            categories,
            spawn_categories,
        } = event
        else {
            return;
        };
        let counted = self.quests.get(&number).is_some_and(|quests| {
            quests.iter().any(|quest| {
                quest
                    .run
                    .awaits_kill(vitals_id, categories, spawn_categories, false)
            })
        });
        let kill = EarlyKill {
            number,
            vitals_id: vitals_id.to_owned(),
            categories: categories.to_vec(),
            spawn_categories: spawn_categories.to_vec(),
        };
        if self.instance_sim && !counted && !self.early_kills.contains(&kill) {
            self.early_kills.push(kill);
        }
    }

    /// Counts each kept kill for the step that waits for it by now.
    pub(super) fn credit_early_kills(&mut self, now_ms: u64) {
        let quests = &self.quests;
        let (due, kept) = std::mem::take(&mut self.early_kills)
            .into_iter()
            .partition(|kill| {
                quests.get(&kill.number).is_some_and(|quests| {
                    quests.iter().any(|quest| {
                        quest.run.awaits_kill(
                            &kill.vitals_id,
                            &kill.categories,
                            &kill.spawn_categories,
                            true,
                        )
                    })
                })
            });
        self.early_kills = kept;
        let due: Vec<EarlyKill> = due;
        for kill in due {
            tracing::info!(player = kill.number, enemy = %kill.vitals_id, "an earlier kill of this run counts");
            self.quest_event(
                kill.number,
                Event::Killed {
                    vitals_id: &kill.vitals_id,
                    categories: &kill.categories,
                    spawn_categories: &kill.spawn_categories,
                },
                now_ms,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{admit_at, world_with_spawns};
    use super::*;
    use crate::objectives::{TaskBook, TaskRow};
    use crate::player_content::{ObjectiveRow, PlayerContent, QuestBook};

    const PLAYER: u64 = 1;
    const NOW: u64 = 1_000;
    const TRIAL: &str = "QuestTrial";
    const BOSS: Event<'static> = Event::Killed {
        vitals_id: "Trial_Boss",
        categories: &[],
        spawn_categories: &[],
    };

    /// A player whose quest waits for the game event `gem` and then for `count` kills of the
    /// boss in the trial, on an instance sim or not.
    fn trial(instance_sim: bool, count: i64) -> SimWorld {
        let task = |id: &str, kind: &str| TaskRow {
            task_id: id.to_owned(),
            kind: kind.to_owned(),
            ..TaskRow::default()
        };
        let mut world = world_with_spawns(Vec::new());
        world
            .admit(&admit_at(PLAYER, 10.0, true), NOW, NOW)
            .expect("admit");
        world.content = std::sync::Arc::new(PlayerContent {
            quests: QuestBook::build(
                [ObjectiveRow {
                    id: "q".to_owned(),
                    root: "root".to_owned(),
                    ..ObjectiveRow::default()
                }],
                TaskBook::new(vec![
                    TaskRow {
                        sub_tasks: vec!["gem".to_owned(), "boss".to_owned()],
                        ..task("root", "ConsecutiveTaskContainer")
                    },
                    TaskRow {
                        kill_enemy_type: Some("gem".to_owned()),
                        target_qty: Some(1),
                        ..task("gem", "TaskGameEvent")
                    },
                    TaskRow {
                        kill_enemy_type: Some("Trial_Boss".to_owned()),
                        target_qty: Some(count),
                        game_mode_id: Some(TRIAL.to_owned()),
                        ..task("boss", "TaskKillContribution")
                    },
                ]),
            ),
            ..(*world.content).clone()
        });
        world.start_quest(PLAYER, "q", NOW).expect("start");
        world.instance_sim = instance_sim;
        world.quest_event(PLAYER, Event::GameModeEntered(TRIAL), NOW);
        world
    }

    fn boss_counted(world: &SimWorld) -> bool {
        // The quest ends with its boss, so it is done or gone.
        world
            .quests_of_player(PLAYER)
            .first()
            .is_none_or(|quest| quest.run.is_done("boss"))
    }

    #[test]
    fn a_boss_killed_before_its_step_counts_once_the_step_waits() {
        let mut world = trial(true, 1);
        world.quest_event(PLAYER, BOSS, NOW);
        world.credit_early_kills(NOW);
        assert!(!boss_counted(&world), "the gem's step comes first");
        world.quest_event(PLAYER, Event::GameEvent("gem"), NOW);
        assert!(!boss_counted(&world));
        world.credit_early_kills(NOW);
        assert!(boss_counted(&world));
        assert!(world.early_kills.is_empty(), "it counts once");
    }

    /// a player, 2026-12-29: a new login inside `DungeonAmrine` left the resumed quest without
    /// its game mode, and the last kill was not counted.
    #[test]
    fn a_quest_resumed_by_a_login_inside_the_instance_counts_its_kills() {
        let mut world = trial(true, 1);
        world.quest_event(PLAYER, Event::GameEvent("gem"), NOW);
        let saved = world
            .departures()
            .pop()
            .and_then(|departure| departure.quests);
        let mut admit = admit_at(PLAYER, 10.0, true);
        world.leave(&admit.connection).expect("left");
        admit.quests = saved.expect("quests");
        world.instance_run = Some(super::super::instances::InstanceRun::of_mode(
            TRIAL,
            vec![admit.character],
        ));
        world.admit(&admit, NOW, NOW).expect("admit");
        assert!(!boss_counted(&world));
        world.quest_event(PLAYER, BOSS, NOW);
        assert!(boss_counted(&world));
    }

    #[test]
    fn an_early_kill_counts_only_in_an_instance_and_for_a_step_of_one_kill() {
        for (instance_sim, count) in [(false, 1), (true, 2)] {
            let mut world = trial(instance_sim, count);
            world.quest_event(PLAYER, BOSS, NOW);
            world.quest_event(PLAYER, Event::GameEvent("gem"), NOW);
            world.credit_early_kills(NOW);
            assert!(!boss_counted(&world), "{instance_sim} {count}");
        }
    }
}
