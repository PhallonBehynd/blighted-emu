// SPDX-License-Identifier: AGPL-3.0-or-later
//! The season boosts, PhallonWorld's own (user 2026-12-31): the season track ends at level 100, but
//! its experience goes on counting, and every further [`XP_PER_BOOST`] is one small boost the
//! player chooses: combat, gathering, crafting or luck, at most [`MOST_PICKS`] of each.
//!
//! - combat: 0.1 % more damage against every enemy family ([`COMBAT_EFFECT`], as the trophies);
//! - gathering: 0.1 % luck of mining, logging, harvesting and skinning (never of fishing);
//! - crafting: 0.1 % more chance of an extra item;
//! - luck: 0.05 % luck of every loot roll but fishing (as a veteran level).
//!
//! The launcher's changed scripts show the cards and the totals. They read them from
//! progressions the game's tables have for house bonuses that were never made ([`Shown`], as
//! [`super::veteran::SHOWN_LEVEL`]), and send a choice as a marked "hide the skin of a slot"
//! request ([`picked`]).

use bevy_ecs::entity::Entity;
use nw_content::character_points::GATHER_SPEED_BONUS;
use nw_content::progression::Progression;
use nw_content::status_effects::{StatusEffectRule, StatusEffectRules};

use super::progression::Masteries;
use super::veteran::COMBAT_EFFECT;
use super::{Player, SimWorld};

/// The entry of the masteries that counts the season experience over the last level.
pub(super) const PAST_EXPERIENCE: &str = "PhallonWorld_SeasonPast";
/// The entry of the masteries that counts the boosts the player was told of.
pub(super) const TOLD: &str = "PhallonWorld_BoostTold";
/// The entries of the masteries that count the choices, by [`Boost`].
pub(super) const PICKS: [&str; 4] = [
    "PhallonWorld_BoostCombat",
    "PhallonWorld_BoostGathering",
    "PhallonWorld_BoostCrafting",
    "PhallonWorld_BoostLuck",
];

/// The season experience of one boost: a level of the track.
const XP_PER_BOOST: u32 = 2_750;
/// The most choices of one kind.
const MOST_PICKS: u32 = 50;
/// The share of [`COMBAT_EFFECT`] one choice gives: 0.1 % of its 5 %.
const COMBAT_POTENCY: f64 = 0.02;
/// The luck one gathering choice gives (100 are 1 %).
const GATHER_LUCK: u32 = 10;
/// The luck one luck choice gives.
const LUCK: u32 = 5;
/// The chance of an extra item one crafting choice gives.
const CRAFT_CHANCE: f64 = 0.001;

/// The gathering tradeskills with a boost.
const GATHERING: [&str; 4] = ["Mining", "Logging", "Harvesting", "Skinning"];
/// The tradeskills that can make an extra item.
const EXTRA_ITEM: [&str; 6] = [
    "Smelting",
    "Woodworking",
    "Leatherworking",
    "Weaving",
    "Stonecutting",
    "Cooking",
];
/// The tradeskills that make gear.
const GEAR: [&str; 5] = [
    "Weaponsmithing",
    "Armoring",
    "Jewelcrafting",
    "Engineering",
    "Arcana",
];
const FISHING: &str = "Fishing";

/// From here on the slot number of a "hide the skin of a slot" request is a chosen boost: this,
/// plus four times the choices made so far, plus the [`Boost`]. The choices so far make a
/// request that comes twice count once. It is above every number of
/// [`super::charms::taken_out`], and 24-bit numbers hold it exactly.
const PICK: u32 = 1 << 23;

/// The kinds of boost, in the order of the cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Boost {
    Combat,
    Gathering,
    Crafting,
    Luck,
}

impl Boost {
    const ALL: [Self; 4] = [Self::Combat, Self::Gathering, Self::Crafting, Self::Luck];

    /// The entry of the masteries that counts it.
    fn entry(self) -> &'static str {
        PICKS[self as usize]
    }

    fn picks(self, masteries: &Masteries) -> u32 {
        masteries.kept_count(self.entry()).min(MOST_PICKS)
    }

    /// The chat line after choice `picks` of it.
    fn line(self, picks: u32) -> String {
        let (what, each) = match self {
            Self::Combat => ("combat: damage against all enemies", 0.1),
            Self::Gathering => (
                "gathering: luck while mining, logging, harvesting and skinning",
                0.1,
            ),
            Self::Crafting => ("crafting: chance of an extra item", 0.1),
            Self::Luck => ("luck: better loot everywhere", 0.05),
        };
        let total = f64::from(picks) * each;
        format!("Season boost, {what} +{each}%. Your season boosts give you {total:.2}% of it now.")
    }
}

/// The boost a "hide the skin of a slot" request of slot `slot` chooses, and the choices its
/// sender had made before; `None` for another request.
pub(super) fn picked(slot: u32) -> Option<(Boost, u32)> {
    let mark = slot.checked_sub(PICK)?;
    let boost = *Boost::ALL.get(usize::try_from(mark % 4).ok()?)?;
    Some((boost, mark / 4))
}

fn picks_made(masteries: &Masteries) -> u32 {
    Boost::ALL.iter().map(|boost| boost.picks(masteries)).sum()
}

/// The boosts earned: at most as many as can be chosen.
fn earned(masteries: &Masteries) -> u32 {
    (masteries.kept_count(PAST_EXPERIENCE) / XP_PER_BOOST).min(MOST_PICKS * 4)
}

/// The boosts the player of `masteries` can choose now.
fn open(masteries: &Masteries) -> u32 {
    earned(masteries).saturating_sub(picks_made(masteries))
}

/// The luck of the boosts for a loot roll of `tradeskill` (`None`: enemies and chests).
pub(super) fn luck(masteries: &Masteries, tradeskill: Option<&str>) -> u32 {
    let is = |skill: &str| tradeskill.is_some_and(|of| of.eq_ignore_ascii_case(skill));
    if is(FISHING) {
        return 0;
    }
    let gathering = if GATHERING.iter().any(|skill| is(skill)) {
        Boost::Gathering.picks(masteries) * GATHER_LUCK
    } else {
        0
    };
    Boost::Luck.picks(masteries) * LUCK + gathering
}

/// The chance of an extra item the boosts give a craft.
pub(super) fn craft_chance(masteries: &Masteries) -> f64 {
    f64::from(Boost::Crafting.picks(masteries)) * CRAFT_CHANCE
}

/// Adds the combat boosts to the trophy effects `trophies` (effect, potency, by effect).
pub(super) fn add_combat_bonus(
    trophies: &mut Vec<(u32, f64)>,
    effects: &StatusEffectRules,
    masteries: &Masteries,
) {
    let potency = f64::from(Boost::Combat.picks(masteries)) * COMBAT_POTENCY;
    super::veteran::add_combat_potency(trophies, effects, potency);
}

/// What the player's own game is told, each in a progression without a use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shown {
    /// The boosts to choose.
    Open,
    /// The choices made: combat * 51^3 + gathering * 51^2 + crafting * 51 + luck.
    Picks,
    /// The experience towards the next boost.
    Next,
    /// The totals of trophies, boosts and veteran levels, in 0.01 %: the least and the most of
    /// the enemy families, of the gathering tradeskills and of the crafts.
    CombatLeast,
    CombatMost,
    GatherLeast,
    GatherMost,
    CraftLeast,
    CraftMost,
    /// The luck of enemies and chests, in 0.01 %.
    Luck,
    /// The gathering speed of the standing in the territory the player is in, in 0.01 %.
    GatherSpeed,
    /// The gear score added to the most of a craft.
    GearLeast,
    GearMost,
}

impl Shown {
    /// The progression that carries it.
    const fn id(self) -> &'static str {
        match self {
            Self::Open => "Territory2_HouseBonusType0",
            Self::Picks => "Territory4_HouseBonusType0",
            Self::Next => "Territory5_HouseBonusType0",
            Self::CombatLeast => "Territory6_HouseBonusType0",
            Self::CombatMost => "Territory8_HouseBonusType0",
            Self::GatherLeast => "Territory10_HouseBonusType0",
            Self::GatherMost => "Territory11_HouseBonusType0",
            Self::CraftLeast => "Territory12_HouseBonusType0",
            Self::CraftMost => "Territory13_HouseBonusType0",
            Self::Luck => "Territory14_HouseBonusType0",
            Self::GatherSpeed => "Territory15_HouseBonusType0",
            Self::GearLeast => "Territory16_HouseBonusType0",
            Self::GearMost => "Territory17_HouseBonusType0",
        }
    }

    /// Tells the player of `masteries` that it is `value`; one that never was above 0 gets no
    /// entry.
    fn tell(self, progression: &Progression, masteries: &mut Masteries, value: u32) {
        if let Some(shown) = progression.categorical(self.id())
            && masteries.experience(shown) != value
        {
            masteries.set(shown, value);
        }
    }
}

/// A share of 1 or a luck of 10,000 as whole steps of 0.01 %.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a bonus of some percent, at least 0"
)]
fn steps(value: f64) -> u32 {
    value.max(0.0).round() as u32
}

/// The least and the most of `values`.
fn range(values: impl Iterator<Item = u32>) -> (u32, u32) {
    values
        .fold(None, |range, value| {
            let (least, most) = range.unwrap_or((value, value));
            Some((value.min(least), value.max(most)))
        })
        .unwrap_or_default()
}

/// Tells the player of `masteries` its boosts and the totals with the trophy effects `trophies`
/// (veteran and boost damage in them) and the luck `veteran` of its veteran levels.
pub(super) fn show(
    progression: &Progression,
    effects: &StatusEffectRules,
    masteries: &mut Masteries,
    trophies: &[(u32, f64)],
    veteran: u32,
) {
    let trophy = |value: &dyn Fn(&StatusEffectRule) -> f64| -> f64 {
        trophies
            .iter()
            .filter_map(|(crc, potency)| Some(value(effects.get(*crc)?) * potency))
            .sum()
    };
    let families = effects
        .by_id(COMBAT_EFFECT)
        .map_or(&[][..], |rule| &rule.family_damage);
    let combat = range(families.iter().map(|(family, _)| {
        steps(
            10_000.0
                * trophy(&|rule| {
                    rule.family_damage
                        .iter()
                        .filter(|(of, _)| of.eq_ignore_ascii_case(family))
                        .map(|(_, share)| *share)
                        .sum()
                }),
        )
    }));
    let gather = range(GATHERING.iter().map(|skill| {
        steps(trophy(&|rule| rule.rewards.luck_of(skill))) + veteran + luck(masteries, Some(skill))
    }));
    let chance = 10_000.0 * craft_chance(masteries);
    let craft = range(
        EXTRA_ITEM
            .iter()
            .map(|skill| steps(chance + trophy(&|rule| rule.rewards.luck_of(skill)))),
    );
    #[allow(clippy::cast_precision_loss, reason = "a gear score of a few tens")]
    let gear = range(GEAR.iter().map(|skill| {
        steps(trophy(&|rule| {
            rule.craft_gear_score
                .iter()
                .filter(|(of, _, _)| of.eq_ignore_ascii_case(skill))
                .map(|(_, _, most)| *most as f64)
                .sum()
        }))
    }));
    let global = steps(trophy(&|rule| rule.rewards.global_luck)) + veteran + luck(masteries, None);
    let picks = Boost::ALL.iter().fold(0, |packed, boost| {
        packed * (MOST_PICKS + 1) + boost.picks(masteries)
    });
    let past = masteries.kept_count(PAST_EXPERIENCE);
    for (shown, value) in [
        (Shown::Open, open(masteries)),
        (Shown::Picks, picks),
        (Shown::Next, past % XP_PER_BOOST),
        (Shown::CombatLeast, combat.0),
        (Shown::CombatMost, combat.1),
        (Shown::GatherLeast, gather.0),
        (Shown::GatherMost, gather.1),
        (Shown::CraftLeast, craft.0),
        (Shown::CraftMost, craft.1),
        (Shown::Luck, global),
        (Shown::GearLeast, gear.0),
        (Shown::GearMost, gear.1),
    ] {
        shown.tell(progression, masteries, value);
    }
}

impl SimWorld {
    /// Tells each player in the world the boosts it earned, and the gathering speed of the
    /// territory it is in.
    pub(super) fn tick_season_boosts(&mut self) {
        let content = std::sync::Arc::clone(&self.content);
        let mut query = self.world.query::<(Entity, &Player)>();
        let players: Vec<(Entity, u64)> = query
            .iter(&self.world)
            .filter(|(_, player)| player.own_card_sent && !player.frozen)
            .map(|(entity, player)| (entity, player.number))
            .collect();
        for (entity, number) in players {
            let speed = steps(10_000.0 * self.standing_bonus(number, GATHER_SPEED_BONUS));
            let Some(mut player) = self.world.get_mut::<Player>(entity) else {
                continue;
            };
            if content
                .progression
                .categorical(Shown::GatherSpeed.id())
                .is_some_and(|shown| player.masteries.experience(shown) != speed)
            {
                Shown::GatherSpeed.tell(&content.progression, &mut player.masteries, speed);
            }
            let earned = earned(&player.masteries);
            if earned > player.masteries.kept_count(TOLD) {
                player.masteries.keep_count(TOLD, earned);
                let (character, waiting) = (player.character, open(&player.masteries));
                tracing::info!(target: "play", player = number, earned, waiting, "season boost earned");
                let line = format!(
                    "You earned a season boost! Open the season screen and press \"Season Boosts\" to choose it. Boosts to choose: {waiting}."
                );
                self.queue_system_lines(vec![character], vec![line]);
            }
        }
    }

    /// Player `number` (`entity`) chooses `boost`, after `made` choices.
    pub(super) fn pick_season_boost(
        &mut self,
        entity: Entity,
        number: u64,
        boost: Boost,
        made: u32,
    ) {
        let Some(mut player) = self.world.get_mut::<Player>(entity) else {
            return;
        };
        let (picks, before) = (
            boost.picks(&player.masteries),
            picks_made(&player.masteries),
        );
        if open(&player.masteries) == 0 || picks >= MOST_PICKS || made != before {
            tracing::info!(
                player = number,
                ?boost,
                picks,
                made,
                before,
                "season boost refused"
            );
            return;
        }
        let picks = picks + 1;
        player.masteries.keep_count(boost.entry(), picks);
        let character = player.character;
        tracing::info!(target: "play", player = number, ?boost, picks, "season boost chosen");
        self.queue_system_lines(vec![character], vec![boost.line(picks)]);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use nw_content::progression::ProgressionSource;
    use nw_content::status_effects::{EffectSourceRow, StatusEffectSource};

    use super::super::seasons::SEASON_PASS;
    use super::super::tradeskill::gain_progression;
    use super::*;
    use crate::player_content::PlayerContent;
    use crate::world::tests::{NOW, SERVER_TIME, admit_at, world_with_spawns};

    const PLAYER: u64 = 3;
    const LAST_LEVEL: u32 = 5_500;

    fn source(id: &str, ranks: Vec<(i64, i64)>) -> ProgressionSource {
        ProgressionSource {
            id: id.to_owned(),
            max_level: i64::try_from(ranks.len() - 1).expect("few ranks"),
            auto_rank_up: true,
            ranks,
        }
    }

    fn progression() -> Progression {
        let shown = [
            Shown::Open,
            Shown::Picks,
            Shown::Next,
            Shown::CombatLeast,
            Shown::CombatMost,
            Shown::GatherLeast,
            Shown::GatherMost,
            Shown::CraftLeast,
            Shown::CraftMost,
            Shown::Luck,
            Shown::GatherSpeed,
            Shown::GearLeast,
            Shown::GearMost,
        ];
        let mut sources: Vec<_> = shown
            .iter()
            .map(|shown| ProgressionSource {
                auto_rank_up: false,
                ..source(shown.id(), vec![(0, 10_000_000)])
            })
            .collect();
        sources.push(source(SEASON_PASS, vec![(0, 2_750), (1, 2_750), (2, 0)]));
        Progression::build([(0, 1_000)], [], []).with_progressions(sources)
    }

    fn effects() -> StatusEffectRules {
        StatusEffectRules::build(StatusEffectSource {
            effects: vec![
                EffectSourceRow {
                    status_id: COMBAT_EFFECT.to_owned(),
                    family_damage: Some("Corrupted=0.05+Beast=0.05".to_owned()),
                    ..EffectSourceRow::default()
                },
                EffectSourceRow {
                    status_id: "HousingDmgBeastsT3".to_owned(),
                    family_damage: Some("Beast=0.05".to_owned()),
                    ..EffectSourceRow::default()
                },
            ],
            ..StatusEffectSource::default()
        })
    }

    fn world() -> (SimWorld, Entity) {
        let mut world = world_with_spawns(Vec::new());
        world.content = Arc::new(PlayerContent {
            progression: progression(),
            status_effects: effects(),
            ..(*world.content).clone()
        });
        world
            .admit(&admit_at(PLAYER, 0.0, true), NOW, SERVER_TIME)
            .expect("admit");
        let entity = world.player_by_number(PLAYER).expect("player");
        world
            .world
            .get_mut::<Player>(entity)
            .expect("player")
            .own_card_sent = true;
        (world, entity)
    }

    fn gain(world: &mut SimWorld, entity: Entity, points: u32) {
        let content = Arc::clone(&world.content);
        let season = content
            .progression
            .categorical(SEASON_PASS)
            .expect("season");
        let mut player = world.world.get_mut::<Player>(entity).expect("player");
        let _ = gain_progression(&mut player, &content, season, points);
    }

    fn masteries(world: &SimWorld, entity: Entity) -> &Masteries {
        &world.world.get::<Player>(entity).expect("player").masteries
    }

    fn chosen(picks: [u32; 4]) -> Masteries {
        let mut masteries = Masteries::of(&BTreeMap::new(), &progression(), (0, 0));
        for (entry, count) in PICKS.iter().zip(picks) {
            masteries.keep_count(entry, count);
        }
        masteries
    }

    #[test]
    fn only_experience_past_the_last_level_earns_boosts() {
        let (mut world, entity) = world();
        gain(&mut world, entity, LAST_LEVEL - 50);
        assert_eq!(masteries(&world, entity).kept_count(PAST_EXPERIENCE), 0);
        gain(&mut world, entity, 100);
        assert_eq!(masteries(&world, entity).kept_count(PAST_EXPERIENCE), 50);
        gain(&mut world, entity, XP_PER_BOOST - 51);
        assert_eq!(open(masteries(&world, entity)), 0);
        gain(&mut world, entity, 1);
        assert_eq!(open(masteries(&world, entity)), 1);
        world.tick_season_boosts();
        assert_eq!(masteries(&world, entity).kept_count(TOLD), 1);
    }

    #[test]
    fn a_choice_takes_one_boost_and_a_repeated_request_none() {
        let (mut world, entity) = world();
        gain(&mut world, entity, LAST_LEVEL + 3 * XP_PER_BOOST);
        let mut pick = |slot: u32| {
            let (boost, made) = picked(PICK + slot).expect("a choice");
            world.pick_season_boost(entity, PLAYER, boost, made);
            let masteries = masteries(&world, entity);
            (
                open(masteries),
                PICKS.map(|entry| masteries.kept_count(entry)),
            )
        };
        assert_eq!(pick(0), (2, [1, 0, 0, 0]));
        assert_eq!(pick(0), (2, [1, 0, 0, 0]), "the same request again");
        assert_eq!(pick(4 + 3), (1, [1, 0, 0, 1]));
        assert_eq!(pick(2 * 4 + 1), (0, [1, 1, 0, 1]));
        assert_eq!(pick(3 * 4 + 2), (0, [1, 1, 0, 1]), "none left");
        // Saved with the masteries.
        let saved = masteries(&world, entity).carried();
        let again = Masteries::of(&saved, &progression(), (0, 0));
        assert_eq!(PICKS.map(|entry| again.kept_count(entry)), [1, 1, 0, 1]);
    }

    #[test]
    fn no_kind_goes_over_its_most() {
        let (mut world, entity) = world();
        gain(&mut world, entity, LAST_LEVEL + 500 * XP_PER_BOOST);
        for made in 0..=MOST_PICKS {
            world.pick_season_boost(entity, PLAYER, Boost::Luck, made);
        }
        let masteries = masteries(&world, entity);
        assert_eq!(Boost::Luck.picks(masteries), MOST_PICKS);
        assert_eq!(open(masteries), 3 * MOST_PICKS);
    }

    #[test]
    fn a_choice_is_no_charm_request_and_no_slot() {
        assert_eq!(picked(0), None);
        assert_eq!(picked(PICK - 1), None);
        assert_eq!(super::super::charms::taken_out(PICK), None);
        assert_eq!(super::super::charms::taken_out(PICK + 803), None);
        assert_eq!(picked(PICK + 803), Some((Boost::Luck, 200)));
    }

    #[test]
    fn the_boosts_stay_small_and_leave_fishing_alone() {
        let full = chosen([MOST_PICKS; 4]);
        assert_eq!(luck(&full, None), 250);
        assert_eq!(luck(&full, Some("Mining")), 750);
        assert_eq!(luck(&full, Some("Cooking")), 250);
        assert_eq!(luck(&full, Some("Fishing")), 0);
        assert!((craft_chance(&full) - 0.05).abs() < 1e-9);
        assert_eq!(luck(&chosen([1, 1, 1, 1]), None), 5);
        assert_eq!(luck(&chosen([1, 1, 1, 1]), Some("mining")), 15);
        let mut trophies = Vec::new();
        add_combat_bonus(&mut trophies, &effects(), &full);
        assert_eq!(trophies.len(), 1);
        assert!((trophies[0].1 - 1.0).abs() < 1e-9, "a whole trophy at most");
    }

    #[test]
    fn the_totals_are_trophies_and_boosts_together() {
        let (progression, effects) = (progression(), effects());
        let mut masteries = chosen([10, 2, 3, 4]);
        masteries.keep_count(PAST_EXPERIENCE, 20 * XP_PER_BOOST + 7);
        let beasts = effects.by_id("HousingDmgBeastsT3").expect("trophy").crc;
        let mut trophies = vec![(beasts, 1.0)];
        add_combat_bonus(&mut trophies, &effects, &masteries);
        show(&progression, &effects, &mut masteries, &trophies, 25);
        let told = |shown: Shown| {
            masteries.experience(progression.categorical(shown.id()).expect("counter"))
        };
        assert_eq!((told(Shown::Open), told(Shown::Next)), (1, 7));
        assert_eq!(
            told(Shown::Picks),
            10 * 51 * 51 * 51 + 2 * 51 * 51 + 3 * 51 + 4
        );
        assert_eq!(
            (told(Shown::CombatLeast), told(Shown::CombatMost)),
            (100, 600)
        );
        assert_eq!(
            (told(Shown::GatherLeast), told(Shown::GatherMost)),
            (65, 65)
        );
        assert_eq!((told(Shown::CraftLeast), told(Shown::CraftMost)), (30, 30));
        assert_eq!(told(Shown::Luck), 45);
    }
}
