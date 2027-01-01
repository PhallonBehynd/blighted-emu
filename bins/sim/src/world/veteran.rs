// SPDX-License-Identifier: AGPL-3.0-or-later
//! The rewards of the veteran levels ([`Progression::veteran_level_of`]), PhallonWorld's own
//! (user 2026-12-29):
//!
//! - every level: 1,000 gold and 0.05 % luck;
//! - every 5 levels: also an artifact charm cache, 5,000 umbral shards and 1 % more damage against
//!   every enemy family, as a fifth of the Ultimate Combat Trophy ([`COMBAT_EFFECT`]);
//! - every 25 levels: also 25,000 gold, 25,000 umbral shards and five caches;
//! - titles at 1, 25 and 50 ([`nw_content::titles`]).
//!
//! Luck, damage and titles follow the level a player has. Gold, shards and caches are paid once
//! for each level: how many levels are paid is kept with the masteries, so a level that staff
//! takes and gives back pays nothing again. Shards over the currency's cap wait until there is
//! room. The luck leaves fishing out (user 2026-12-29: nothing of fishing changes unasked).

use std::sync::Arc;

use bevy_ecs::entity::Entity;
use nw_content::progression::Progression;
use nw_content::status_effects::StatusEffectRules;

use super::game_event_log::UMBRAL_CURRENCY;
use super::gear::ItemReason;
use super::progression::Masteries;
use super::quest_objects::with_coins;
use super::seasons::SeasonEvent;
use super::tradeskill::gain_progression;
use super::wallet::CoinReason;
use super::{Player, SimWorld};

/// The entry of the masteries that counts the veteran levels paid. No game table has this id
/// (as [`super::progression::FLAGGED_EXPERIENCE`]).
pub(super) const PAID_LEVELS: &str = "PhallonWorld_VeteranPaid";
/// The entry of the masteries that counts the umbral shards that wait for room.
pub(super) const OWED_SHARDS: &str = "PhallonWorld_VeteranShards";

/// The progression that tells the player's own game its veteran level, which has no place in the
/// level it is sent: the launcher's changed copy of the experience bar reads it. The game's table
/// has it for a house bonus of First Light, which was never made: no name, no rank, no use.
pub(super) const SHOWN_LEVEL: &str = "Territory9_HouseBonusType0";

/// The levels between two smaller extra rewards.
const SMALL_STEP: u32 = 5;
/// The levels between two bigger extra rewards.
const BIG_STEP: u32 = 25;
/// The coins of one gold.
const GOLD: u64 = 100;
/// The cache with one random artifact charm (design file of the charms).
const CACHE: &str = "PW_ArtifactCharmCache";
/// The luck of one level: 100 are 1 % (`PerkID_Common_Luck_Description`: 50 x 0.01 %).
const LUCK_PER_LEVEL: u32 = 5;
/// The tradeskill whose luck stays as it is.
const FISHING: &str = "Fishing";
/// The effect of the Ultimate Combat Trophy: `DMGVitalsCategory` 0.05 for each enemy family.
pub(super) const COMBAT_EFFECT: &str = "HousingDmg_AllCombatT3";
/// The share of that effect each [`SMALL_STEP`] gives: 1 % of its 5 %.
const COMBAT_POTENCY: f64 = 0.2;

/// Tells the player of `masteries` its veteran level at `experience`; one without any gets no
/// entry.
pub(super) fn show(progression: &Progression, masteries: &mut Masteries, experience: u32) {
    let level = progression.veteran_level_of(experience);
    if let Some(shown) = progression.categorical(SHOWN_LEVEL)
        && masteries.experience(shown) != level
    {
        masteries.set(shown, level);
    }
}

/// What a player gets once.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Pay {
    gold: u64,
    shards: u32,
    caches: u32,
}

/// The pay of the levels after `paid` up to `level`.
fn pay_of(paid: u32, level: u32) -> Pay {
    let steps = |step: u32| (level / step).saturating_sub(paid / step);
    let (small, big) = (steps(SMALL_STEP), steps(BIG_STEP));
    let levels = level.saturating_sub(paid);
    Pay {
        gold: u64::from(levels) * 1_000 + u64::from(big) * 25_000,
        shards: small * 5_000 + big * 25_000,
        caches: small + big * 5,
    }
}

/// `number` with a comma between the thousands.
fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// The chat line that tells a player its new level and what it brought.
fn line(level: u32, pay: Pay) -> String {
    let mut text = format!(
        "You reached veteran level {level}! Reward: {} gold",
        grouped(pay.gold)
    );
    if pay.shards > 0 {
        text.push_str(&format!(", {} umbral shards", grouped(pay.shards.into())));
    }
    match pay.caches {
        0 => {}
        1 => text.push_str(", 1 Artifact Charm Cache"),
        caches => text.push_str(&format!(", {caches} Artifact Charm Caches")),
    }
    let luck = f64::from(level * LUCK_PER_LEVEL) / 100.0;
    text.push_str(&format!(". Your veteran luck is now {luck:.2}%"));
    let damage = level / SMALL_STEP;
    if damage > 0 {
        text.push_str(&format!(
            ", your veteran damage against all enemies {damage}%"
        ));
    }
    text.push('.');
    text
}

/// The luck a veteran of `experience` has for a loot roll of `tradeskill` (`None`: enemies and
/// chests).
pub(super) fn luck(progression: &Progression, experience: u32, tradeskill: Option<&str>) -> u32 {
    if tradeskill.is_some_and(|skill| skill.eq_ignore_ascii_case(FISHING)) {
        return 0;
    }
    progression.veteran_level_of(experience) * LUCK_PER_LEVEL
}

/// Adds the combat bonus of a veteran of `experience` to the trophy effects `trophies` (effect,
/// potency, by effect) of its houses.
pub(super) fn add_combat_bonus(
    trophies: &mut Vec<(u32, f64)>,
    progression: &Progression,
    effects: &StatusEffectRules,
    experience: u32,
) {
    let steps = progression.veteran_level_of(experience) / SMALL_STEP;
    add_combat_potency(trophies, effects, f64::from(steps) * COMBAT_POTENCY);
}

/// Adds `potency` of the effect of the Ultimate Combat Trophy to the trophy effects `trophies`.
pub(super) fn add_combat_potency(
    trophies: &mut Vec<(u32, f64)>,
    effects: &StatusEffectRules,
    potency: f64,
) {
    let Some(rule) = effects.by_id(COMBAT_EFFECT).filter(|_| potency > 0.0) else {
        return;
    };
    match trophies.binary_search_by_key(&rule.crc, |(crc, _)| *crc) {
        Ok(at) => trophies[at].1 += potency,
        Err(at) => trophies.insert(at, (rule.crc, potency)),
    }
}

impl SimWorld {
    /// Pays each player in the world the veteran levels it reached and was not paid for yet, and
    /// the shards that waited for room.
    pub(super) fn give_veteran_rewards(&mut self) {
        let content = Arc::clone(&self.content);
        let progression = &content.progression;
        let shards = progression.categorical(UMBRAL_CURRENCY);
        let mut query = self.world.query::<(Entity, &Player)>();
        let due: Vec<Entity> = query
            .iter(&self.world)
            .filter(|(_, player)| {
                let level = progression.veteran_level_of(player.experience);
                let room =
                    shards.is_some_and(|of| player.masteries.experience(of) < of.max_experience());
                player.own_card_sent
                    && !player.frozen
                    && player.gear.is_some()
                    && (level > player.masteries.kept_count(PAID_LEVELS)
                        || (room && player.masteries.kept_count(OWED_SHARDS) > 0))
            })
            .map(|(entity, _)| entity)
            .collect();
        for entity in due {
            let Some(mut player) = self.world.get_mut::<Player>(entity) else {
                continue;
            };
            let (number, character) = (player.number, player.character);
            let level = progression.veteran_level_of(player.experience);
            let paid = player.masteries.kept_count(PAID_LEVELS);
            let pay = pay_of(paid, level);
            if level > paid {
                player.masteries.keep_count(PAID_LEVELS, level);
                let cap = content.gameplay.wallet_cap;
                let coins = with_coins(player.coins, pay.gold * GOLD, cap);
                player.set_coins(coins, CoinReason::GameEvent);
                tracing::info!(target: "play", player = number, level, paid, ?pay, "veteran levels paid");
            }
            let owed = player
                .masteries
                .kept_count(OWED_SHARDS)
                .saturating_add(pay.shards);
            let mut given = 0;
            if let Some(of) = shards {
                let room = of
                    .max_experience()
                    .saturating_sub(player.masteries.experience(of));
                given = owed.min(room);
                if given > 0 {
                    // A currency has no rank, so no rank event comes back.
                    let _ = gain_progression(&mut player, &content, of, given);
                }
            }
            let waiting = owed - given;
            player.masteries.keep_count(OWED_SHARDS, waiting);
            if given > 0 {
                let gained = SeasonEvent::Progression {
                    id: UMBRAL_CURRENCY,
                    points: given,
                    ranks: 0,
                };
                self.season_event(entity, gained);
            }
            if pay.caches > 0 {
                let caches = vec![(CACHE.to_owned(), pay.caches)];
                self.give_loot(number, caches, ItemReason::GameEvent, self.last_now_ms);
            }
            if level > paid {
                let mut lines = vec![line(level, pay)];
                if waiting > 0 {
                    lines.push(format!(
                        "You hold as many umbral shards as you can. {} more wait for you: spend some and they come by themselves.",
                        grouped(waiting.into())
                    ));
                }
                self.queue_system_lines(vec![character], lines);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use nw_content::progression::ProgressionSource;

    use super::*;
    use crate::player_content::PlayerContent;
    use crate::world::tests::{NOW, SERVER_TIME, admit_at, world_with_spawns};
    use crate::world::turrets::tests::bag_count;

    const PLAYER: u64 = 3;
    const TOP: u32 = 1_000;
    const CAP: u32 = 100_000;

    /// Two levels, the top one from [`TOP`] experience on.
    fn levels() -> Progression {
        let levels = Progression::build([(0, i64::from(TOP))], [], []);
        assert_eq!(levels.experience_for_level(levels.max_level()), Some(TOP));
        levels
    }

    fn world() -> (SimWorld, Entity) {
        let mut world = world_with_spawns(Vec::new());
        world.content = Arc::new(PlayerContent {
            kits: crate::world::gear::tests::kits_with_resources(&[(CACHE, "Resource")]),
            progression: levels().with_progressions([ProgressionSource {
                id: UMBRAL_CURRENCY.to_owned(),
                max_level: 0,
                auto_rank_up: false,
                ranks: vec![(0, i64::from(CAP))],
            }]),
            ..(*world.content).clone()
        });
        let mut admit = admit_at(PLAYER, 0.0, true);
        admit.backstory = Some(crate::world::gear::tests::BACKSTORY.to_owned());
        world.admit(&admit, NOW, SERVER_TIME).expect("admit");
        let entity = world.player_by_number(PLAYER).expect("player");
        let mut player = world.world.get_mut::<Player>(entity).expect("player");
        player.own_card_sent = true;
        player.coins = 0;
        (world, entity)
    }

    /// The gold, shards and caches of the player once it has veteran level `level`.
    fn at(world: &mut SimWorld, entity: Entity, level: u32) -> (u64, u32, u32) {
        let mut player = world.world.get_mut::<Player>(entity).expect("player");
        player.experience = TOP + level * 100_000;
        world.give_veteran_rewards();
        world.give_veteran_rewards();
        let caches = bag_count(world, entity, CACHE);
        let player = world.world.get::<Player>(entity).expect("player");
        let of = world.content.progression.categorical(UMBRAL_CURRENCY);
        let shards = player.masteries.experience(of.expect("shards"));
        (player.coins / GOLD, shards, caches)
    }

    #[test]
    fn each_level_pays_once_and_the_fifth_and_the_twenty_fifth_more() {
        let (mut world, entity) = world();
        assert_eq!(at(&mut world, entity, 0), (0, 0, 0));
        assert_eq!(at(&mut world, entity, 1), (1_000, 0, 0));
        assert_eq!(at(&mut world, entity, 3), (3_000, 0, 0), "two at once");
        assert_eq!(at(&mut world, entity, 5), (5_000, 5_000, 1));
        assert_eq!(
            at(&mut world, entity, 2),
            (5_000, 5_000, 1),
            "staff took it"
        );
        assert_eq!(at(&mut world, entity, 5), (5_000, 5_000, 1), "and gave it");
        // A log out and a log in: what is paid is saved with the masteries.
        let content = Arc::clone(&world.content);
        let mut player = world.world.get_mut::<Player>(entity).expect("player");
        let saved = player.masteries.carried();
        assert_eq!(saved.get(PAID_LEVELS), Some(&5));
        player.masteries = Masteries::of(&saved, &content.progression, (0, 0));
        assert_eq!(at(&mut world, entity, 24), (24_000, 20_000, 4));
        assert_eq!(at(&mut world, entity, 25), (50_000, 50_000, 10));
        assert_eq!(at(&mut world, entity, 50), (100_000, 100_000, 20));
    }

    #[test]
    fn shards_over_the_cap_wait_for_room() {
        let (mut world, entity) = world();
        assert_eq!(at(&mut world, entity, 55).1, CAP);
        let owed = |world: &SimWorld| {
            let player = world.world.get::<Player>(entity).expect("player");
            player.masteries.kept_count(OWED_SHARDS)
        };
        assert_eq!(owed(&world), 5_000, "11 x 5,000 + 2 x 25,000 - the cap");
        let content = Arc::clone(&world.content);
        let of = content.progression.categorical(UMBRAL_CURRENCY);
        let mut player = world.world.get_mut::<Player>(entity).expect("player");
        player
            .masteries
            .set_balance(of.expect("shards"), CAP - 30_000);
        assert_eq!(at(&mut world, entity, 55), (105_000, 75_000, 21));
        assert_eq!(owed(&world), 0);
    }

    #[test]
    fn the_own_game_is_told_the_veteran_level() {
        let progression = levels().with_progressions([ProgressionSource {
            id: SHOWN_LEVEL.to_owned(),
            max_level: 0,
            auto_rank_up: false,
            ranks: vec![(0, 10_000_000)],
        }]);
        let shown = progression.categorical(SHOWN_LEVEL).expect("shown");
        let mut masteries = Masteries::of(&BTreeMap::new(), &progression, (0, 0));
        let mut sent = |experience: u32| {
            show(&progression, &mut masteries, experience);
            let changed = masteries.take_change(&progression).0.is_some();
            (masteries.experience(shown), changed)
        };
        assert_eq!(sent(TOP + 99_999), (0, false), "no veteran, no entry");
        assert_eq!(sent(TOP + 100_000), (1, true));
        assert_eq!(sent(TOP + 150_000), (1, false), "only a change is sent");
        assert_eq!(sent(TOP + 5_700_000), (57, true));
        assert_eq!(sent(TOP), (0, true), "staff took them");
        for (experience, listed) in [(0, 0), (TOP, 0), (TOP + 100_000, 1), (TOP + 5_700_000, 57)] {
            assert_eq!(progression.listed_level_of(experience), listed);
        }
    }

    #[test]
    fn luck_and_damage_grow_with_the_level_and_leave_fishing_alone() {
        let progression = levels();
        let of = |level: u32, skill| luck(&progression, TOP + level * 100_000, skill);
        assert_eq!((of(0, None), of(1, None), of(20, None)), (0, 5, 100));
        assert_eq!(of(20, Some("Mining")), 100);
        assert_eq!(of(20, Some("Fishing")), 0);
    }

    #[test]
    fn five_levels_are_a_fifth_of_the_ultimate_combat_trophy() {
        use nw_content::status_effects::{EffectSourceRow, StatusEffectSource};
        let effects = StatusEffectRules::build(StatusEffectSource {
            effects: vec![EffectSourceRow {
                status_id: COMBAT_EFFECT.to_owned(),
                family_damage: Some(
                    "Corrupted=0.05+Beast=0.05+Ancient=0.05+Lost=0.05+AngryEarth=0.05+Human=0.05"
                        .to_owned(),
                ),
                stack_max: Some(5),
                ..EffectSourceRow::default()
            }],
            ..StatusEffectSource::default()
        });
        let crc = effects.by_id(COMBAT_EFFECT).expect("effect").crc;
        let damage = |level: u32, trophies: Vec<(u32, f64)>, family: &str| {
            let mut trophies = trophies;
            add_combat_bonus(&mut trophies, &levels(), &effects, TOP + level * 100_000);
            let mut held = crate::world::status_effects::StatusEffects::default();
            held.set_trophy_effects(&effects, trophies, PLAYER, 0);
            held.family_shares(&effects, &[family.to_owned()]).0
        };
        for (level, trophies, share) in [
            (4, vec![], 0.0),
            (5, vec![], 0.01),
            (9, vec![], 0.01),
            (25, vec![], 0.05),
            (100, vec![], 0.20),
            (5, vec![(crc, 1.0)], 0.06),
        ] {
            for family in [
                "Corrupted",
                "Beast",
                "Ancient",
                "Lost",
                "AngryEarth",
                "Human",
            ] {
                let got = damage(level, trophies.clone(), family);
                assert!((got - share).abs() < 1e-9, "level {level} {family}: {got}");
            }
        }
    }

    #[test]
    fn the_line_names_only_what_came() {
        assert_eq!(
            line(1, pay_of(0, 1)),
            "You reached veteran level 1! Reward: 1,000 gold. Your veteran luck is now 0.05%."
        );
        assert_eq!(
            line(25, pay_of(24, 25)),
            "You reached veteran level 25! Reward: 26,000 gold, 30,000 umbral shards, 6 Artifact Charm Caches. Your veteran luck is now 1.25%, your veteran damage against all enemies 5%."
        );
    }

    /// The game's own tables have all of it: the titles at veteran level 1, 25 and 50, the
    /// trophy effect with 5 % for each family, the cache and the shard currency.
    #[cfg(feature = "local-data")]
    #[test]
    fn the_real_tables_have_the_rewards() {
        use nw_content::titles::{TitleProgress, TitleRules};
        use nw_formats::objectstream::lowercase_crc32;
        let bundle =
            nw_content::ContentBundle::load(&nw_content::layout::repo_layout()).expect("bundle");
        let tables = &bundle.tables;
        let progression = Progression::of_tables(tables);
        let top = progression
            .experience_for_level(progression.max_level())
            .expect("top level");
        assert_eq!((progression.max_level(), top), (69, 2_718_521));
        let titles = TitleRules::from_tables(tables);
        let has = |veteran: u32, id: &str| {
            let experience = top + veteran * 100_000;
            let progress = TitleProgress {
                level: progression.level_of(experience) + progression.veteran_level_of(experience),
                rank: &|_: &str| 0,
                achievement: &|_: &str| false,
                meta_achievement: &|_: &str| false,
            };
            titles
                .earned(&progress)
                .any(|title| title.id == lowercase_crc32(id))
        };
        for (level, id) in [
            (1, "PlayerTitle_LeaderboardPTR_Victorious"),
            (25, "PlayerTitle_LeaderboardPTR_Welp"),
            (50, "PlayerTitle_AlphaTester"),
        ] {
            assert!(!has(level - 1, id), "{id} too early");
            assert!(has(level, id) && has(level + 9, id), "{id}");
        }
        let effects = StatusEffectRules::from_tables(tables);
        let rule = effects.by_id(COMBAT_EFFECT).expect("trophy effect");
        assert_eq!(rule.family_damage.len(), 6);
        assert!(
            rule.family_damage
                .iter()
                .all(|(_, share)| (share - 0.05).abs() < 1e-9)
        );
        assert!(rule.potency_max.is_none());
        let shards = progression.categorical(UMBRAL_CURRENCY).expect("shards");
        assert_eq!(
            shards.max_experience(),
            10_000,
            "the table's own cap; the live server's remote config raises it to 100,000"
        );
        // The number for the own experience bar: a plain count, with room for any level.
        let shown = progression.categorical(SHOWN_LEVEL).expect("shown level");
        assert_eq!(shown.max_experience(), 10_000_000);
        assert_eq!(shown.rank_of(57), (0, 57));
        assert_eq!(shown.crc, 0x5088_28C1, "the scripts ask for this number");
        let kits = nw_content::starter::StarterKits::from_tables(tables);
        assert!(
            kits.item(CACHE).is_some(),
            "the cache of the charm design files"
        );
    }
}
