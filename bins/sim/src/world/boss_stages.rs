// SPDX-License-Identifier: AGPL-3.0-or-later
//! The stages of the bosses that change them by their health: the `Reaction` of their action
//! list takes them from the tag `Phase1` to `Phase2` at one share of their health and to
//! `Phase3` at a second one (`IfDamaged`, `IfHealthPercentage LessThanOrEqual`), and their trees
//! wait for those tags. The content tool keeps no number of a health test, so none of them left
//! its first stage: a bot killed Isabella of the Dynasty Shipyard in one go, no tiger came and
//! her encounter never ended (test server 2026-12-27 21:44 UTC, as a player's run of 17:11 UTC).
//!
//! The shares ([`STAGES`]) are those of the lists in the game's paks, read on 2026-12-27.
//!
//! Isabella holds `AI_Isabella_Dynasty_MinHealth_80` and `_60` from her slice's start: no hit
//! takes her below 80 % in her first stage, nor below 60 % after it; then she leaves and her
//! tigers fight on.

//!
//! **Marks.** A boss that changes its stage walks to a tagged point of its room: an object
//! without a body, which the encounter spawns or holds. The sim spawned none ("encounter spawn
//! of no mob"), so the tree's step failed: Zhou Taiying fought on at 66 %, took hits, called
//! nobody and died (test server 2026-12-27 21:47 UTC). [`MARKS`] holds their places.

use nw_sim_core::Position;

use super::SimWorld;

/// The stage tags, in the two spellings of the lists.
const TAGS: [[&str; 3]; 2] = [
    ["Phase1", "Phase2", "Phase3"],
    ["Phase_1", "Phase_2", "Phase_3"],
];
/// A share this little above a stage's counts as it: a floor is a whole number of points.
const SHARE_ROUNDING: f64 = 0.000_1;

/// The health shares at which the boss of an action list (the end of its path) goes to its
/// second and its third stage.
struct Stages {
    list: &'static str,
    second: f64,
    third: Option<f64>,
    /// Whether a hit stops at the share of the stage it brings, and at the last one for good.
    floors: bool,
}

const fn stages(list: &'static str, second: f64, third: Option<f64>) -> Stages {
    Stages {
        list,
        second,
        third,
        floors: false,
    }
}

const STAGES: [Stages; 18] = [
    Stages {
        list: "/isabella/isabella_reaction.actionlist",
        second: 0.8,
        third: Some(0.6),
        floors: true,
    },
    stages("/isabella_lair_phase0_reaction.actionlist", 0.8, None),
    stages("/isabella_lair_phase1_reaction.actionlist", 0.5, None),
    stages("/isabella_phase2_reaction.actionlist", 0.7, Some(0.4)),
    stages(
        "/winged_isabella_worldboss_reaction.actionlist",
        0.7,
        Some(0.4),
    ),
    stages("/lotusscarab_reaction.actionlist", 0.8, Some(0.4)),
    stages("/lotusscarab_worldboss_reaction.actionlist", 0.7, Some(0.4)),
    stages(
        "/catacombs_dryadsiren_boss_reaction.actionlist",
        0.8,
        Some(0.4),
    ),
    stages(
        "/catacombs_flamekeeper_boss_reaction.actionlist",
        0.6667,
        Some(0.3334),
    ),
    stages("/catacombs_icegolem_reaction.actionlist", 0.8, Some(0.4)),
    stages(
        "/catacombs_nagacorrupted_boss_reaction.actionlist",
        0.7,
        Some(0.4),
    ),
    stages(
        "/catacombs_soulharvester_boss_reaction.actionlist",
        0.66,
        Some(0.33),
    ),
    stages("/dryadsiren_reaction.actionlist", 0.8, Some(0.4)),
    stages("/hercyne_broodmother_boss.actionlist", 0.8, Some(0.4)),
    stages(
        "/evil_knights_firechampion_reaction.actionlist",
        0.8,
        Some(0.6),
    ),
    stages(
        "/legiongeneralcrassusboss_reaction.actionlist",
        0.7,
        Some(0.4),
    ),
    stages(
        "/sandelemental_questboss_reaction.actionlist",
        0.66,
        Some(0.33),
    ),
    stages(
        "/ancientguardian_iceguardianboss_boss.actionlist",
        0.8,
        Some(0.4),
    ),
];
/// Morgaine's list, with the stages of her fight.
const MORGAINE: Stages = stages("/upyr_morgaine_reaction.actionlist", 0.911, Some(0.51));

/// The wards of the bosses: the end of the action list, the tag a boss has from the action that
/// puts the ward on to the one that takes it off, and the ward (`ModifyStatusEffects`, which the
/// content tool leaves out). Zhou Taiying absorbs every hit from `Phase_2_Intro` to
/// `Phase_2_Outro` ("Warded!").
const WARDS: [(&str, &str, &str); 1] = [(
    "/empress_combat.actionlist",
    "Phase2",
    "AI_Empress_DamageReduction",
)];

/// The tagged points of the levels: game mode, tag and place, from the encounters' spawns
/// (Isabella's) and the encounter's slice (Zhou Taiying's).
const MARKS: [(&str, &str, [f32; 3]); 5] = [
    (
        "DungeonEbonscale00",
        "Stage2_Transition_Mark",
        [4748.8647, 4230.2695, 45.480_1],
    ),
    (
        "DungeonEbonscale00",
        "Stage2_Transition_Target",
        [4727.3174, 4233.462, 45.480_1],
    ),
    (
        "DungeonEbonscale00",
        "Stage3_Transition_Mark",
        [4735.19, 4255.7485, 45.480_1],
    ),
    (
        "DungeonEbonscale00",
        "Stage3_Transition_Target",
        [4733.261, 4253.4507, 45.480_1],
    ),
    (
        "DungeonEbonscale00",
        "Center",
        [4854.6987, 4364.3438, 83.747_4],
    ),
];

/// The stages of the boss whose action lists are `lists`.
fn stages_of<'a>(lists: impl Iterator<Item = &'a str>) -> Option<&'static Stages> {
    lists
        .filter_map(|list| {
            STAGES
                .iter()
                .chain([&MORGAINE])
                .find(|stages| list.ends_with(stages.list))
        })
        .next()
}

/// The stage (0 to 2) after stage `stage` of a boss of `stages` at `share` of its health;
/// `None` while it stays in it.
fn next_stage(stages: &Stages, stage: usize, share: f64) -> Option<usize> {
    let end = match stage {
        0 => Some(stages.second),
        1 => stages.third,
        _ => None,
    }?;
    (share <= end + SHARE_ROUNDING).then_some(stage + 1)
}

/// The share of its health that no hit takes a boss of `stages` below in stage `stage`.
fn floor_of(stages: &Stages, stage: usize) -> Option<f64> {
    if !stages.floors {
        return None;
    }
    match stage {
        0 => Some(stages.second),
        _ => stages.third,
    }
}

impl SimWorld {
    /// The stages of mob `mob` and the spelling and number of the stage it is in; `None` for a
    /// mob without such stages, or one whose fight a script of ours runs.
    fn boss_stage(
        &mut self,
        mob: u64,
    ) -> Option<(&'static Stages, &'static [&'static str; 3], usize)> {
        if self.boss_fights.scripted(mob) {
            return None;
        }
        let mind = self.mobs.tree_mut(mob)?;
        let archetype = mind.archetype();
        let tags = mind.tags().to_vec();
        let ai = self.mobs.ai();
        let data = ai.data();
        // The newest one: a list that takes the old tag off late holds two for a moment.
        let (spelling, stage) = TAGS.iter().find_map(|spelling| {
            let stage = spelling
                .iter()
                .rposition(|name| tags.iter().any(|tag| ai.name(*tag) == *name))?;
            Some((spelling, stage))
        })?;
        let grid = data.grids.get(ai.arch(archetype)?.grid? as usize)?;
        let stages = stages_of(
            grid.actions
                .iter()
                .filter_map(|(_, action)| data.cage_actions.get(*action as usize))
                .map(|cage| ai.name(cage.list)),
        )?;
        Some((stages, spelling, stage))
    }

    /// What mob `target` of health `current` of `max` takes of a hit of `amount`: down to the
    /// floor of its stage at most (module text). Its stage is looked at in this tick.
    pub(super) fn stage_hit(
        &mut self,
        target: u64,
        (current, max): (u32, u32),
        amount: u32,
    ) -> u32 {
        let Some((stages, _, stage)) = self.boss_stage(target) else {
            return amount;
        };
        self.boss_stage_hits.insert(target);
        // The hit's own reaction would take her to the next stage: its health test is lost.
        let kept: Vec<_> = TAGS
            .iter()
            .flatten()
            .filter_map(|name| self.mobs.ai().data().name_id(name))
            .collect();
        if let Some(mind) = self.mobs.tree_mut(target) {
            mind.keep_tags(&kept);
        }
        floor_of(stages, stage).map_or(amount, |share| {
            // A share of a health of a few million, at least 1.
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a share"
            )]
            let floor = (f64::from(max) * share).ceil() as u32;
            amount.min(current.saturating_sub(floor))
        })
    }

    /// The bosses hit since the last call go to the stage their health says, one stage a tick.
    pub(super) fn tick_boss_stages(&mut self, now_ms: u64) {
        let mode = self.instance_run.as_ref().map(|run| run.game_mode());
        if self.marks_of.as_deref() != mode {
            self.marks_of = mode.map(str::to_owned);
            let marks: Vec<(&str, Position)> = MARKS
                .iter()
                .filter(|(of, ..)| Some(*of) == self.marks_of.as_deref())
                .map(|(_, tag, [x, y, z])| {
                    (
                        *tag,
                        Position {
                            x: *x,
                            y: *y,
                            z: *z,
                        },
                    )
                })
                .collect();
            self.mobs.set_marks(&marks);
        }
        self.ward_bosses();
        for boss in std::mem::take(&mut self.boss_stage_hits) {
            let share = self.health_share(boss);
            if share <= 0.0 {
                continue;
            }
            let Some((stages, spelling, stage)) = self.boss_stage(boss) else {
                continue;
            };
            let Some(next) = next_stage(stages, stage, share) else {
                continue;
            };
            let data = self.mobs.ai().data();
            let id = |name: &str| data.name_id(name);
            let Some(tags) = id(spelling[stage]).zip(id(spelling[next])) else {
                continue;
            };
            tracing::info!(boss, stage = next + 1, share, "boss stage");
            self.mobs.change_tag(boss, tags, now_ms);
            self.boss_stage_hits.insert(boss);
        }
    }

    /// An encounter's boss of [`WARDS`] holds its ward while it has the ward's tag.
    fn ward_bosses(&mut self) {
        let bosses: Vec<u64> = self.boss_phases.keys().copied().collect();
        for boss in bosses {
            let Some((archetype, tags)) = self
                .mobs
                .tree_mut(boss)
                .map(|mind| (mind.archetype(), mind.tags().to_vec()))
            else {
                continue;
            };
            let ai = self.mobs.ai();
            let data = ai.data();
            let ward = ai
                .arch(archetype)
                .and_then(|arch| data.grids.get(arch.grid? as usize))
                .and_then(|grid| {
                    grid.actions
                        .iter()
                        .filter_map(|(_, action)| data.cage_actions.get(*action as usize))
                        .find_map(|cage| {
                            let list = ai.name(cage.list);
                            WARDS.iter().find(|(end, ..)| list.ends_with(end))
                        })
                });
            let Some((_, tag, effect)) = ward else {
                continue;
            };
            let on = tags.iter().any(|own| ai.name(*own) == *tag);
            if on == self.warded.contains(&boss) {
                continue;
            }
            if on {
                self.warded.insert(boss);
            } else {
                self.warded.remove(&boss);
            }
            tracing::info!(boss, effect, on, "boss ward");
            self.put_mob_effect(boss, effect, on);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ISABELLA: &str =
        "sharedassets/springboardentitites/characters/isabella/isabella_reaction.actionlist";

    #[test]
    fn a_boss_goes_from_stage_to_stage_at_its_health_shares() {
        let stages = stages_of(["other.actionlist", ISABELLA].into_iter()).expect("hers");
        assert_eq!(next_stage(stages, 0, 0.81), None);
        assert_eq!(next_stage(stages, 0, 0.8), Some(1));
        assert_eq!(next_stage(stages, 1, 0.7), None);
        assert_eq!(next_stage(stages, 1, 0.6), Some(2));
        assert_eq!(next_stage(stages, 2, 0.1), None, "her last stage");
        assert!(stages_of(["isabella_global.actionlist"].into_iter()).is_none());
    }

    #[test]
    fn isabella_keeps_the_health_of_her_floors_and_other_bosses_have_none() {
        let isabella = stages_of([ISABELLA].into_iter()).expect("hers");
        assert_eq!(floor_of(isabella, 0), Some(0.8));
        assert_eq!(floor_of(isabella, 1), Some(0.6));
        assert_eq!(floor_of(isabella, 2), Some(0.6), "she leaves alive");
        assert_eq!(floor_of(&MORGAINE, 0), None);
    }
}
