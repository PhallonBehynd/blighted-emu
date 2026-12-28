// SPDX-License-Identifier: AGPL-3.0-or-later
//! The combo points of the daggers.
//!
//! A light or heavy hit gives a point, the last hit of the light chain two (the ability rows
//! `Core_Dagger_Combo`, `Core_Dagger_Combo_Two_Stacks`); they are the stacks of the effect
//! [`COMBO_POINT`] ([`nw_content::passive_abilities`]). Client text of `Ability_Dagger_Flurry`,
//! `_DoubleStab` and `_Ambush`: "Activating this ability consumes all available combo points. Do
//! 5% more base damage per combo point consumed." Those points become the stacks of
//! [`COMBO_USED`], which the skills' rows count (damage, critical hit, root, cooldown).

use bevy_ecs::entity::Entity;
use nw_content::passive_abilities::{COMBO_POINT, COMBO_USED, EffectMatch, FULL_COMBO};
use nw_formats::objectstream::lowercase_crc32;
use nw_messages::player_components::{
    POINTS_ACCUMULATOR_COMPONENT, POINTS_ACCUMULATOR_TYPE_INDEX, combo_points_body,
};
use nw_messages::{BundleMember, MemberState};

use super::gear::Gear;
use super::{Player, SimWorld};

/// The weapon tag of the daggers, the only weapon with combo points.
const DAGGER_TAG: &str = "Dagger";
/// Nanoseconds in a millisecond.
const NS_PER_MS: u64 = 1_000_000;

/// The combo points as the client shows them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct ComboShown {
    points: u32,
    /// The most points; 0 without daggers in the hand, which hides the meter.
    max: u32,
    /// When they run out (server ms); 0 without points.
    ends_ms: u64,
}

impl ComboShown {
    /// The own player's state of these points.
    fn member(self) -> BundleMember {
        // At most six points.
        #[allow(clippy::cast_precision_loss, reason = "at most six points")]
        let points = self.points as f32;
        BundleMember {
            component: POINTS_ACCUMULATOR_COMPONENT,
            state: MemberState::Recorded {
                class: POINTS_ACCUMULATOR_TYPE_INDEX,
                body: combo_points_body(points, self.max, self.ends_ms.saturating_mul(NS_PER_MS)),
            },
        }
    }
}

/// The daggers' Flurry ("Frenzied Slashes") and what its upgrades leave as it ends. Client texts:
/// "Gain 20% move speed after Frenzied Slashes ends" and "If you hit a target with Frenzied
/// Slashes 5 or more times, your next ability within 10s does 25% more base damage". Observed (the
/// client's program): the skill's script adds [`HASTE`] and turns [`HITS_BONUS`], which its fifth
/// hit gives, into [`NEXT_BONUS`] as it ends.
const FLURRY: &str = "Ability_Dagger_Flurry";
const HASTE_UPGRADE: &str = "Upgrade_Dagger_Flurry_1";
const HASTE: &str = "Status_Dagger_Flurry_Haste";
const HITS_BONUS: &str = "Status_Dagger_Flurry_Hits_Bonus";
const NEXT_BONUS: &str = "Status_Dagger_Flurry_Next_Ability_Bonus";
/// The skills whose rows the bonus counts for; Stealth deals no damage and keeps it (Inferred).
const BOOSTED: [&str; 5] = [
    FLURRY,
    "Ability_Dagger_DoubleStab",
    "Ability_Dagger_Ambush",
    "Ability_Dagger_Throw",
    "Ability_Dagger_DashSlice",
];

/// The Flurry of a player and the skill that takes its bonus.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct FlurryRun {
    /// It plays.
    on: bool,
    /// The skill (CRC-32 of the lowercase id) that has the bonus until it ends.
    boosted: Option<u32>,
}

/// The skills that use up every point.
const FINISHERS: [&str; 3] = [
    "Ability_Dagger_Flurry",
    "Ability_Dagger_DoubleStab",
    "Ability_Dagger_Ambush",
];

/// Whether the ability of CRC-32 `ability` uses up every combo point.
fn is_finisher(ability: u32) -> bool {
    FINISHERS.iter().any(|id| lowercase_crc32(id) == ability)
}

impl SimWorld {
    /// Shows each player their combo points when they changed, and takes them from a player who
    /// put the daggers away.
    pub(super) fn tick_combo_points(&mut self) {
        let content = std::sync::Arc::clone(&self.content);
        let rules = &content.status_effects;
        let point = lowercase_crc32(COMBO_POINT);
        let matched = EffectMatch::Ids(vec![COMBO_POINT.to_owned()]);
        let data = &self.combat.data;
        let mut players = self.world.query::<&mut Player>();
        for mut player in players.iter_mut(&mut self.world) {
            let daggers = player
                .gear
                .as_ref()
                .and_then(Gear::main_weapon)
                .and_then(|(item, _)| nw_sim_core::cage_sources::weapon_tags(data, item))
                .is_some_and(|tags| tags.iter().any(|tag| tag.eq_ignore_ascii_case(DAGGER_TAG)));
            let points = player.status_effects.stacks_of(rules, &matched, None);
            let shown = if daggers {
                ComboShown {
                    points: points.min(FULL_COMBO),
                    max: FULL_COMBO,
                    ends_ms: player.status_effects.ends_ms_of(point).unwrap_or_default(),
                }
            } else {
                if points > 0 {
                    player.status_effects.remove(point);
                }
                ComboShown::default()
            };
            if player.abilities.combo_shown != shown {
                player.abilities.combo_shown = shown;
                player.extra_members.push(shown.member());
            }
        }
    }

    /// The use (`starts`) or the end of `ability` (CRC-32 of the lowercase id) by player
    /// `entity`, for its Flurry: the skill that follows it by a transition ends it too.
    pub(super) fn flurry_event(&mut self, entity: Entity, (starts, ability): (bool, u32)) {
        let content = std::sync::Arc::clone(&self.content);
        let rules = &content.status_effects;
        let server_ms = self.server_ms;
        let Some(mut player) = self.world.get_mut::<Player>(entity) else {
            return;
        };
        let player = &mut *player;
        let is_flurry = ability == lowercase_crc32(FLURRY);
        let run = player.abilities.flurry;
        if run.on && (is_flurry != starts) {
            player.abilities.flurry.on = false;
            let hastens = super::abilities::held_abilities(
                (
                    &player.masteries,
                    player.gear.as_ref(),
                    &player.attributes,
                    &player.status_effects,
                ),
                &content,
            )
            .iter()
            .any(|held| held.eq_ignore_ascii_case(HASTE_UPGRADE));
            let number = player.number;
            let effects = &mut player.status_effects;
            if hastens {
                effects.add_by_id(rules, HASTE, 1.0, number, server_ms);
            }
            if effects.holds(lowercase_crc32(HITS_BONUS)) {
                effects.remove(lowercase_crc32(HITS_BONUS));
                effects.add_by_id(rules, NEXT_BONUS, 1.0, number, server_ms);
            }
        }
        if starts {
            if run.boosted.is_some_and(|boosted| boosted != ability) {
                player.status_effects.remove(lowercase_crc32(NEXT_BONUS));
                player.abilities.flurry.boosted = None;
            }
            if player.status_effects.holds(lowercase_crc32(NEXT_BONUS))
                && BOOSTED.iter().any(|id| lowercase_crc32(id) == ability)
            {
                player.abilities.flurry.boosted = Some(ability);
            }
            if is_flurry {
                player.abilities.flurry.on = true;
                player.status_effects.remove(lowercase_crc32(HITS_BONUS));
            }
        } else if run.boosted == Some(ability) {
            player.status_effects.remove(lowercase_crc32(NEXT_BONUS));
            player.abilities.flurry.boosted = None;
        }
    }

    /// Player `entity` performs `ability` (CRC-32 of the lowercase id): a finisher takes its
    /// combo points and holds them as used while it strikes.
    pub(super) fn use_combo_points(&mut self, entity: Entity, ability: u32) {
        if !is_finisher(ability) {
            return;
        }
        let content = std::sync::Arc::clone(&self.content);
        let rules = &content.status_effects;
        let server_ms = self.server_ms;
        let Some(mut player) = self.world.get_mut::<Player>(entity) else {
            return;
        };
        let number = player.number;
        let points = player.status_effects.stacks_of(
            rules,
            &EffectMatch::Ids(vec![COMBO_POINT.to_owned()]),
            None,
        );
        // The points an earlier finisher used do not count for this one.
        player.status_effects.remove(lowercase_crc32(COMBO_USED));
        player.status_effects.remove(lowercase_crc32(COMBO_POINT));
        for _ in 0..points {
            player
                .status_effects
                .add_by_id(rules, COMBO_USED, 1.0, number, server_ms);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_three_finishers_use_up_the_points() {
        for (id, uses) in [
            ("ability_dagger_flurry", true),
            ("Ability_Dagger_DoubleStab", true),
            ("Ability_Dagger_Ambush", true),
            ("Ability_Dagger_Throw", false),
            ("Ability_Dagger_DashSlice", false),
            ("Ability_Dagger_Stealth", false),
        ] {
            assert_eq!(is_finisher(lowercase_crc32(id)), uses, "{id}");
        }
    }

    /// With the real tables: what each dagger skill, upgrade and passive does to a hit is what
    /// its client text says, by combo point where the text says so.
    #[cfg(feature = "local-data")]
    #[test]
    fn the_dagger_perks_give_what_their_texts_promise() {
        use super::super::passives::tests::dagger_hit;
        use nw_content::passive_abilities::Trigger::{Crit, Hit, HitBehind};
        let near = |value: f64, wanted: f64, what: &str| {
            assert!(
                (value - wanted).abs() < 1e-6,
                "{what}: {value}, not {wanted}"
            );
        };
        // "Do 5% more base damage per combo point consumed."
        for (skill, row) in [
            ("Ability_Dagger_Flurry", "Dagger_Flurry"),
            ("Ability_Dagger_DoubleStab", "Dagger_DoubleStab"),
            ("Ability_Dagger_Ambush", "Dagger_Ambush"),
        ] {
            for points in 0..=6_u32 {
                let hit = dagger_hit(&[skill], row, &[Hit], &[(COMBO_USED, points)], &[]);
                near(hit.mods.damage_share, 0.05 * f64::from(points), skill);
            }
        }
        let used = |points| [(COMBO_USED, points)];
        // "Full combo bonus: This attack has 100% critical hit chance."
        let stab = "Ability_Dagger_DoubleStab";
        let row = "Dagger_DoubleStab";
        near(
            dagger_hit(&[stab], row, &[Hit], &used(6), &[])
                .mods
                .crit_chance,
            1.0,
            "full",
        );
        near(
            dagger_hit(&[stab], row, &[Hit], &used(5), &[])
                .mods
                .crit_chance,
            0.0,
            "5",
        );
        // Big Finish: "Gain 5% more base damage per combo point consumed."
        let big = [stab, "Upgrade_Dagger_DoubleStab_1"];
        near(
            dagger_hit(&big, row, &[Hit], &used(6), &[])
                .mods
                .damage_share,
            0.6,
            "Big Finish",
        );
        // What a hit puts on the enemy, and on the player.
        let other = |held: &[&str], row: &str, own: &[(&str, u32)], theirs: &[(&str, u32)]| {
            dagger_hit(held, row, &[Hit], own, theirs).other
        };
        let holds = |list: &[String], id: &str| list.iter().any(|held| held == id);
        let flurry = "Ability_Dagger_Flurry";
        let venom = "Status_Dagger_Poison";
        assert!(holds(
            &other(&[flurry], "Dagger_Flurry", &used(6), &[]),
            venom
        ));
        assert!(!holds(
            &other(&[flurry], "Dagger_Flurry", &used(5), &[]),
            venom
        ));
        // "If you hit a target with Frenzied Slashes 5 or more times".
        let five = [flurry, "Upgrade_Dagger_Flurry_2"];
        for before in 0..=4_u32 {
            let received = [("Status_Dagger_Flurry_Hits_Received", before)];
            let hit = dagger_hit(&five, "Dagger_Flurry", &[Hit], &[], &received);
            assert_eq!(
                holds(&hit.own, HITS_BONUS),
                before == 4,
                "hit {}",
                before + 1
            );
        }
        for (_, row) in [
            (0, "Dagger_Ambush"),
            (0, "Dagger_DoubleStab"),
            (0, "Dagger_Throw"),
        ] {
            let hit = dagger_hit(&five, row, &[Hit], &[(NEXT_BONUS, 1)], &[]);
            near(hit.mods.damage_share, 0.25, row);
        }
        let weaken = "Status_Upgrade_Dagger_DoubleNeckStab_Weaken";
        assert!(holds(
            &other(&[stab, "Upgrade_Dagger_DoubleStab_2"], row, &[], &[]),
            weaken
        ));
        // Ambush roots from behind, after stealth and at a full combo; its last upgrade roots
        // with the slow after it instead, never both.
        let ambush = "Ability_Dagger_Ambush";
        let last = "Upgrade_Dagger_Ambush_3";
        let root = "Status_Dagger_Ambush_Root";
        let slow_root = "Status_Dagger_Ambush_Root_WithSlow";
        let after = ("Status_Dagger_After_Stealth", 1);
        for (own, triggers, roots) in [
            (vec![], vec![Hit], false),
            (vec![(COMBO_USED, 5)], vec![Hit], false),
            (vec![(COMBO_USED, 6)], vec![Hit], true),
            (vec![after], vec![Hit], true),
            (vec![], vec![Hit, HitBehind], true),
        ] {
            for (held, id, never) in [
                (vec![ambush], root, slow_root),
                (vec![ambush, last], slow_root, root),
            ] {
                let put = dagger_hit(&held, "Dagger_Ambush", &triggers, &own, &[]).other;
                assert_eq!(
                    holds(&put, id),
                    roots,
                    "{held:?} {own:?} {triggers:?}: {put:?}"
                );
                assert!(!holds(&put, never), "{held:?} {own:?}: {put:?}");
            }
        }
        // The points: one for a light or heavy hit, two for the last of the chain, one more for
        // a heavy with Sleight of Hand; none for a skill.
        let points = |held: &[&str], row: &str| {
            dagger_hit(held, row, &[Hit], &[], &[])
                .own
                .iter()
                .filter(|id| *id == COMBO_POINT)
                .count()
        };
        assert_eq!(points(&[], "Dagger_Primary"), 1);
        assert_eq!(points(&[], "Dagger_Primary_Finish"), 2);
        assert_eq!(points(&[], "Dagger_Heavy"), 1);
        assert_eq!(points(&["Passive_Dagger_HeavyCombo"], "Dagger_Heavy"), 2);
        assert_eq!(points(&["Passive_Dagger_HeavyCombo"], "Dagger_Primary"), 1);
        assert_eq!(points(&[flurry], "Dagger_Flurry"), 0);
        // Gritty Combo: stamina at a full combo, grit without one.
        let gritty = ["Passive_Dagger_StamRegenGrit", flurry];
        let stamina = "Status_Dagger_Passive_Stamina";
        let grit = "Status_Dagger_Passive_Grit_BasicAttacks";
        for (own, full) in [
            (used(6), true),
            ([(COMBO_POINT, 6)], true),
            (used(4), false),
        ] {
            let got = dagger_hit(&gritty, "Dagger_Flurry", &[Hit], &own, &[]).own;
            assert_eq!(
                (holds(&got, stamina), holds(&got, grit)),
                (full, !full),
                "{own:?}"
            );
        }
        // The passives that change a hit.
        let share = |held: &str, row: &str, theirs: &[(&str, u32)]| {
            dagger_hit(&[held], row, &[Hit], &[], theirs)
                .mods
                .damage_share
        };
        let light = "Dagger_Primary";
        near(
            share("Passive_Dagger_BonusDMGtoPoisoned", light, &[(venom, 1)]),
            0.1,
            "venom",
        );
        near(
            share("Passive_Dagger_BonusDMGtoPoisoned", light, &[]),
            0.0,
            "no venom",
        );
        near(
            share("Passive_Dagger_Sluggish", light, &[]),
            0.2,
            "Maiming Initiation",
        );
        near(
            share(
                "Passive_Dagger_Sluggish",
                light,
                &[("Status_Dagger_WasHit", 1)],
            ),
            0.0,
            "hit before",
        );
        near(
            share(
                "Ultimate_Dagger_TreeB",
                light,
                &[("Status_Dagger_Throw_Slow", 1)],
            ),
            0.2,
            "slowed",
        );
        near(
            share("Ultimate_Dagger_TreeB", light, &[(slow_root, 1)]),
            0.2,
            "rooted",
        );
        near(share("Ultimate_Dagger_TreeB", light, &[]), 0.0, "free");
        near(
            dagger_hit(&["Passive_Dagger_CritChanceBonus"], light, &[Hit], &[], &[])
                .mods
                .crit_chance,
            0.1,
            "Daring Strikes",
        );
        let on_crit = |held: &str| dagger_hit(&[held], light, &[Hit, Crit], &[], &[]);
        assert!(holds(&on_crit("Ultimate_Dagger_TreeA").other, venom));
        assert!(holds(
            &on_crit("Passive_Dagger_CritMoveSpeed").own,
            "Status_Dagger_Crit_Haste"
        ));
        for (held, row, own, theirs) in [
            (
                "Passive_Dagger_HeavyEmpower",
                "Dagger_Heavy",
                "Status_Dagger_Passive_HeavyAttack_Empower",
                "",
            ),
            (
                "Passive_Dagger_HeavyExhaust",
                "Dagger_Heavy",
                "",
                "Status_Dagger_Exhaust",
            ),
            (
                "Passive_Dagger_CombatStartEmpower",
                light,
                "Status_Dagger_CombatStartEmpower",
                "",
            ),
            (
                "Upgrade_Dagger_Ambush_1",
                "Dagger_Ambush",
                "",
                "Status_Dagger_Ambush_Disease",
            ),
            ("Upgrade_Dagger_Throw_3", "Dagger_Throw", "", venom),
        ] {
            let hit = dagger_hit(&[held], row, &[Hit], &[], &[]);
            assert!(
                own.is_empty() || holds(&hit.own, own),
                "{held}: {:?}",
                hit.own
            );
            assert!(
                theirs.is_empty() || holds(&hit.other, theirs),
                "{held}: {:?}",
                hit.other
            );
        }
        let behind = dagger_hit(
            &["Passive_Dagger_BackHitRegen"],
            light,
            &[Hit, HitBehind],
            &[],
            &[],
        );
        assert!(holds(&behind.own, "Status_Dagger_BackStabRegen"));
        let throw = dagger_hit(
            &["Ability_Dagger_Throw"],
            "Dagger_Throw",
            &[Hit, HitBehind],
            &[],
            &[],
        );
        assert!(holds(&throw.other, "Status_Dagger_Throw_Slow"));
    }
}
