// SPDX-License-Identifier: AGPL-3.0-or-later
//! The six dagger skills as actions of the player's grid.
//!
//! The action lists hold only placeholders for them (`Ability_Dagger_Ability1`): the client runs
//! them from its compiled script, and the data has their fragments and the transitions between
//! them, on named conditions (`CanAttack_Dagger_*`) that no list defines. Observed (build
//! 25810808): the compiled bodies of the six conditions (`0x141e50080` Flurry, `0x141e4fdc0`
//! DoubleStab, `0x141e4fa50` DashSlice, `0x141e4f790` Ambush, `0x141e50600` Throw,
//! `0x141e50340` Stealth) test, in this order, the skill's key, its cooldown and the same gates
//! as the rapier's skills. Two test the combo points as well:
//!
//! - Throw, while `Ability_Dagger_Throw`, `_Alt` or `_3` plays: 3 points, 2 with
//!   `Upgrade_Dagger_Throw_1`;
//! - DashSlice, while `Ability_Dagger_DashSlice` plays: the effect `Status_Dagger_DashSlice_Hit`
//!   and 3 points, 2 with `Upgrade_Dagger_DashSlice_2` (`0x14214f9b0`).
//!
//! The repeat pays those points as its fragment starts, and the cooldown of these two skills
//! starts when the chain ends without a repeat (their sequences' exits), not at the first use.
//! So each skill here is the rapier's `Ability_Rapier_Flurry` action with its own ability and
//! fragments, and these differences.

use nw_formats::mannequin::{
    Condition, CooldownStart, StateActivity, StateCase, StatusEffectChange, StatusTest, TimeTest,
    ValueCompare,
};

use crate::passive_abilities::COMBO_POINT;
use crate::player_abilities::{AbilityList, FragmentRow, FragmentTransition, TransitionTo};
use crate::player_cage::{CageList, PlayerCage};

/// The action the skills are made from.
const TEMPLATE: &str = "Ability_Rapier_Flurry";
/// The item class of the daggers.
const DAGGER: &str = "Dagger";
/// What the names of the skills' conditions begin with; the skill's name follows.
const CONDITION_PREFIX: &str = "CanAttack_Dagger_";
/// What the skills' ids begin with.
const ABILITY_PREFIX: &str = "Ability_Dagger_";
/// The effect of a dash that hit.
const DASH_HIT: &str = "Status_Dagger_DashSlice_Hit";
const STEALTH: &str = "Ability_Dagger_Stealth";
/// How long its use holds the player, ms (Observed: the client's script gives it a clip of
/// 0.133 s).
const STEALTH_USE_MS: i32 = 133;
const DASH: &str = "Ability_Dagger_DashSlice";
const DASH_START: &str = "Ability_Dagger_DashSlice_Start";
const THROW: &str = "Ability_Dagger_Throw";
/// The combo points a repeat costs, and with its upgrade.
const REPEAT_COST: i32 = 3;
const UPGRADED_COST: i32 = 2;

/// An action of a skill.
struct Skill {
    ability: &'static str,
    /// The action, by the fragment it plays first.
    fragment: &'static str,
    /// Its key starts it; else only a step from another fragment does.
    by_key: bool,
    /// Its `Cooldowns_Player` time, ms.
    cooldown_ms: u64,
    /// The fragments a repeat plays and the upgrade that makes them cheaper.
    repeat: Option<(&'static [&'static str], &'static str)>,
}

const THROW_REPEATS: &[&str] = &[
    "Ability_Dagger_Throw_Alt",
    "Ability_Dagger_Throw_3",
    "Ability_Dagger_Throw_4",
];
const THROW_UPGRADE: &str = "Upgrade_Dagger_Throw_1";
const DASH_UPGRADE: &str = "Upgrade_Dagger_DashSlice_2";

const fn plain(ability: &'static str, cooldown_ms: u64) -> Skill {
    Skill {
        ability,
        fragment: ability,
        by_key: true,
        cooldown_ms,
        repeat: None,
    }
}

const SKILLS: [Skill; 7] = [
    plain("Ability_Dagger_Flurry", 15_000),
    plain("Ability_Dagger_DoubleStab", 30_000),
    plain("Ability_Dagger_Ambush", 20_000),
    plain("Ability_Dagger_Stealth", 30_000),
    Skill {
        repeat: Some((THROW_REPEATS, THROW_UPGRADE)),
        ..plain(THROW, 15_000)
    },
    Skill {
        fragment: DASH_START,
        repeat: Some((&[DASH_START], DASH_UPGRADE)),
        ..plain(DASH, 15_000)
    },
    // The attack chain steps into the slice itself, without its start.
    Skill {
        by_key: false,
        repeat: Some((&[DASH_START], DASH_UPGRADE)),
        ..plain(DASH, 15_000)
    },
];

fn effect(id: &str, stack: Option<(ValueCompare, i32)>) -> Condition {
    Condition::StatusEffect(StatusTest {
        effect: Some(id.to_owned()),
        category: None,
        stack,
        owned_only: false,
        predicted: false,
    })
}

fn playing(fragment: &str) -> Condition {
    Condition::FragmentPlaying {
        fragment: Some(fragment.to_owned()),
        time: None,
    }
}

/// The points cover a repeat whose cheaper upgrade is `upgrade`.
fn can_pay(upgrade: &str) -> Condition {
    let points = |count| effect(COMBO_POINT, Some((ValueCompare::AtLeast, count)));
    Condition::Any(vec![
        points(REPEAT_COST),
        Condition::All(vec![
            Condition::AbilityActive(upgrade.to_owned()),
            points(UPGRADED_COST),
        ]),
    ])
}

fn activity(condition: Condition, change: StatusEffectChange) -> StateActivity {
    StateActivity {
        condition,
        resets: false,
        cases: Vec::new(),
        default: Some(StateCase::StatusEffects(change)),
    }
}

/// The activities that take the points of a repeat as `fragment` starts while `when` holds.
fn payments(fragment: &str, when: Option<Condition>, upgrade: &str) -> Vec<StateActivity> {
    (0..REPEAT_COST)
        .map(|point| {
            let mut tests = vec![playing(fragment)];
            tests.extend(when.clone());
            if point >= UPGRADED_COST {
                tests.push(Condition::Not(Box::new(Condition::AbilityActive(
                    upgrade.to_owned(),
                ))));
            }
            activity(
                Condition::All(tests),
                StatusEffectChange {
                    remove_on_enter: vec![COMBO_POINT.to_owned()],
                    one_stack: true,
                    ..StatusEffectChange::default()
                },
            )
        })
        .collect()
}

/// `value` with `ability` in place of the template's and daggers in place of the rapier.
fn renamed<T: serde::Serialize + serde::de::DeserializeOwned>(
    value: &T,
    ability: &str,
) -> Option<T> {
    let text = serde_json::to_string(value).ok()?;
    // The skill starts with daggers in the hand, not with a rapier.
    let text = text
        .replace(TEMPLATE, ability)
        .replace("\"Rapier\"", "\"Dagger\"");
    serde_json::from_str(&text).ok()
}

/// The condition of a step to the rapier's skill in `lists`: its key, no cooldown, the gates.
fn template_step(lists: &[CageList]) -> Option<Condition> {
    lists
        .iter()
        .flat_map(|list| &list.list.fragments)
        .flat_map(|row| &row.transitions)
        .find(|step| {
            matches!(&step.to, TransitionTo::Action(action) if action == TEMPLATE)
                && step.condition.is_some()
        })?
        .condition
        .clone()
}

/// The skill a transition's condition names.
fn skill_of(step: &FragmentTransition) -> Option<String> {
    let Some(Condition::External(name)) = &step.condition else {
        return None;
    };
    Some(format!(
        "{ABILITY_PREFIX}{}",
        name.strip_prefix(CONDITION_PREFIX)?
    ))
}

/// Puts the skills into `cage`; without the rapier's skill or the daggers' list nothing changes.
pub fn add(cage: &mut PlayerCage) {
    let Some(step) = template_step(&cage.lists) else {
        return;
    };
    let Some((source, place)) = cage.lists.iter().enumerate().find_map(|(source, list)| {
        let named = |action: &crate::player_abilities::ListAction| action.name == TEMPLATE;
        list.list
            .actions
            .iter()
            .position(named)
            .map(|place| (source, place))
    }) else {
        return;
    };
    let template = cage.lists[source].list.actions[place].clone();
    let engine = cage.lists[source]
        .engine
        .get(place)
        .cloned()
        .unwrap_or_default();
    let aliased = cage.lists[source]
        .aliased
        .iter()
        .find(|entry| entry.name == TEMPLATE)
        .cloned();
    let groups = cage.lists[source].list.tag_groups.clone();
    let is_dagger = |list: &AbilityList| list.weapon_classes.iter().any(|class| class == DAGGER);
    let Some(target) = cage
        .lists
        .iter()
        .position(|list| is_dagger(&list.list) && list.list.weapon_classes.len() == 1)
    else {
        return;
    };
    // The transitions between the fragments: to another skill its action, to the same one the
    // paid repeat.
    let mut rows = Vec::new();
    for list in &mut cage.lists {
        for row in &mut list.list.fragments {
            for transition in &mut row.transitions {
                let Some(ability) = skill_of(transition) else {
                    continue;
                };
                let Some(ready) = renamed(&step, &ability) else {
                    continue;
                };
                let repeat = SKILLS
                    .iter()
                    .find(|skill| skill.ability == ability)
                    .and_then(|skill| skill.repeat)
                    .filter(|_| row.name.starts_with(ability.as_str()));
                transition.condition = Some(if let Some((_, upgrade)) = repeat {
                    let mut tests = vec![ready, can_pay(upgrade)];
                    if ability == DASH {
                        tests.push(effect(DASH_HIT, None));
                    }
                    Condition::All(tests)
                } else {
                    if let TransitionTo::Fragment(fragment) = &transition.to {
                        transition.to = TransitionTo::Action(fragment.clone());
                    }
                    ready
                });
            }
        }
        let of_a_skill = |row: &FragmentRow| {
            SKILLS
                .iter()
                .any(|skill| row.name.starts_with(skill.ability))
        };
        rows.extend(
            list.list
                .fragments
                .iter()
                .filter(|row| of_a_skill(row))
                .cloned(),
        );
    }
    let list = &mut cage.lists[target];
    list.list.fragments.extend(rows);
    for group in groups {
        if !list.list.tag_groups.contains(&group) {
            list.list.tag_groups.push(group);
        }
    }
    for skill in &SKILLS {
        let Some(mut action) = renamed(&template, skill.ability) else {
            continue;
        };
        action.name = skill.fragment.to_owned();
        action.fragment = skill.fragment.to_owned();
        if !skill.by_key {
            action.activation = None;
        }
        if skill.ability == STEALTH {
            // The use is short, its fragment four seconds long. The cooldown is endless while
            // the state lasts; the state starts the real one as it ends.
            action.deactivation = Some(Condition::FragmentPlaying {
                fragment: Some(STEALTH.to_owned()),
                time: Some(TimeTest {
                    compare: ValueCompare::AtLeast,
                    ms: STEALTH_USE_MS,
                }),
            });
            for cooldown in action
                .ability
                .iter_mut()
                .flat_map(|use_| &mut use_.cooldowns)
            {
                cooldown.condition = Condition::True;
                cooldown.indefinite = true;
                cooldown.on_enter = CooldownStart::Enable;
                cooldown.on_exit = CooldownStart::NoEffect;
            }
        }
        if let Some((fragments, upgrade)) = skill.repeat {
            // The cooldown waits for the end of the chain.
            for cooldown in action
                .ability
                .iter_mut()
                .flat_map(|use_| &mut use_.cooldowns)
            {
                cooldown.condition = Condition::True;
                cooldown.on_enter = CooldownStart::NoEffect;
                cooldown.on_exit = CooldownStart::Enable;
            }
            // The first dash starts with the same fragment as its repeats: only a repeat finds
            // the hit of the dash before it.
            let when = (skill.ability == DASH).then(|| effect(DASH_HIT, None));
            for fragment in fragments {
                action
                    .state_activities
                    .extend(payments(fragment, when.clone(), upgrade));
            }
            if skill.ability == DASH {
                let forget = StatusEffectChange {
                    remove_on_enter: vec![DASH_HIT.to_owned()],
                    ..StatusEffectChange::default()
                };
                action
                    .state_activities
                    .push(activity(playing(DASH), forget.clone()));
                action.state_activities.push(activity(
                    Condition::True,
                    StatusEffectChange {
                        remove_on_enter: Vec::new(),
                        remove_on_exit: forget.remove_on_enter,
                        ..StatusEffectChange::default()
                    },
                ));
            }
        }
        if let Some(mut entry) = aliased.clone() {
            entry.name.clone_from(&action.name);
            list.aliased.push(entry);
        }
        list.engine
            .resize_with(list.list.actions.len(), Default::default);
        list.engine.push(engine.clone());
        list.list.actions.push(action);
        list.list
            .cooldowns_ms
            .insert(skill.ability.to_owned(), skill.cooldown_ms);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With the real tables: each skill has its action, no step waits for an unknown condition,
    /// and only Throw and DashSlice step from their own fragments.
    #[test]
    #[ignore = "needs the build 25810808 content in NW_CONTENT_DIR"]
    fn the_real_grid_holds_the_six_skills() {
        let cage = PlayerCage::load(&crate::layout::repo_layout()).expect("player cage");
        let list = cage
            .lists
            .iter()
            .find(|list| list.list.weapon_classes == [DAGGER])
            .expect("the daggers' list");
        assert_eq!(list.engine.len(), list.list.actions.len());
        for skill in &SKILLS {
            let action = list
                .list
                .actions
                .iter()
                .find(|action| action.name == skill.fragment)
                .expect("the skill's action");
            let used = action.ability.as_ref().expect("an ability");
            assert_eq!(used.performs, [skill.ability]);
            assert_eq!(used.needs_ready, [skill.ability]);
            assert_eq!(
                action.activation.is_some(),
                skill.by_key,
                "{}",
                skill.fragment
            );
            assert!(
                list.list.fragment(skill.fragment).is_some(),
                "{}",
                skill.fragment
            );
            assert!(
                !serde_json::to_string(action)
                    .expect("json")
                    .contains(TEMPLATE)
            );
        }
        let mut repeats = Vec::new();
        for row in cage.lists.iter().flat_map(|list| &list.list.fragments) {
            for step in &row.transitions {
                assert_eq!(skill_of(step), None, "{}", row.name);
                if let TransitionTo::Fragment(to) = &step.to
                    && to.starts_with(ABILITY_PREFIX)
                {
                    repeats.push((row.name.clone(), to.clone()));
                }
            }
        }
        repeats.sort();
        repeats.dedup();
        let wanted = [
            (DASH, DASH_START),
            (DASH_START, DASH),
            (THROW, THROW_REPEATS[0]),
            (THROW_REPEATS[1], THROW_REPEATS[2]),
            (THROW_REPEATS[0], THROW_REPEATS[1]),
        ]
        .map(|(from, to)| (from.to_owned(), to.to_owned()));
        assert_eq!(repeats, wanted);
    }
}
