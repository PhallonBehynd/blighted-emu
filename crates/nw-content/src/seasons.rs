// SPDX-License-Identifier: AGPL-3.0-or-later
//! The season pass of the live season (`SeasonsRewards*` tables, `SeasonPassRankData`): its
//! reward track, journey, activity card and tracked stats (seasons finding 2026-11-12).
//!
//! **Observed** (retail newchar 2026-09-18 and every retail season rewards state of the capture
//! index): `SeasonIds` starts with `Season10`, the last row of `SeasonsRewardsSeasonData` in
//! client build 25810808, and its card tasks and tracked stats are the content's season 10 rows.
//! So the live season is [`LIVE_SEASON`].
//!
//! - Reward track: `SeasonPassRankData` level `n` names the free (`FreeRewardId`) and the premium
//!   (`PremiumRewardId`) reward of the level; a reward's `RewardIndex` is its bit in the redeem
//!   bit words. Each level takes `MaximumInfluence` season experience (2,750 in every season).
//! - Journey: `SeasonsRewardsJourneyData` rows are the tasks of each chapter
//!   (`SeasonsRewardsChapterData`); a task's `Task` names a `SeasonsRewardsTasks` row, whose
//!   `SeasonsTrackedStatId` stat must reach `TaskMaxValue`.
//! - Activity card: 21 tasks (`TasksPerList`) of `SeasonsRewardsActivitiesTasksData`, at least 3
//!   of each `Type` (`RequiredFromEachType`), on a 4 x 4 card of `SeasonsRewardsCardTemplates`
//!   (`Card<NNN>Row<R>`, columns 1 to 4: the square's task type and experience).
//! - Tracked stats: every `SeasonsRewardsStats` row, sorted by the CRC-32 of the lowercase
//!   `TrackedStatId`; a stat's index on the wire is its place in that order
//!   (`nw_messages::seasons::SeasonsTrackedStatsState`).

use std::collections::BTreeSet;

use nw_formats::objectstream::lowercase_crc32;

use crate::Tables;
use crate::generated::SeasonsRewardsStats;

/// The live season of client build 25810808 (module doc).
pub const LIVE_SEASON: &str = "Season10";
/// The tracked stat group of the activity card's tasks (Observed: group `8d0024e9` in every
/// retail tracked stats state; its name is the lowercase string whose CRC-32 that is).
pub const CARD_TASKS_GROUP: &str = "ActivitiesCurrentTasks";
/// Squares per row and rows per card.
pub const CARD_SIDE: usize = 4;
/// `SeasonsRewardsActivitiesConfig` ids.
const TASKS_PER_LIST: &str = "TasksPerList";
const REQUIRED_FROM_EACH_TYPE: &str = "RequiredFromEachType";
/// The card id prefix and the row infix of a `SeasonsRewardsCardTemplates` row id.
const CARD_PREFIX: &str = "Card";
const ROW_INFIX: &str = "Row";
/// `SeasonsRewardData` `RewardType` values.
const FREE_REWARD: &str = "BattlePass_Free";
const PREMIUM_REWARD: &str = "BattlePass_Premium";
const JOURNEY_REWARD: &str = "Journey";
const CHAPTER_REWARD: &str = "Chapter";
/// `SeasonsRewardsChapterData` `ChapterType` of the challenge chapter.
const CHALLENGE_CHAPTER: &str = "Challenge";
/// `TrackingType` of a categorical progression stat that counts ranks.
const RANKED_TRACKING: &str = "Ranked";
/// The separator of a class list cell.
const CLASS_SEPARATOR: char = '+';
/// The `VitalsCategories` value of the player kill stats.
pub const PLAYER_CATEGORY: &str = "Player";
/// `QuestType` of a town project's mission, and of any mission.
const TOWN_QUEST: &str = "CommunityGoal";
const MISSION_QUEST: &str = "Mission";
/// The game mode of the `Combat` stat this server counts (`DamageOrHealInArena3v3`).
const ARENA_MODE: &str = "Arena3v3";
/// `CraftingType` of the refining stats.
const REFINING_CRAFT: &str = "Refining";
/// `ItemType` of the gather stats: all that the gathering tradeskills give is a resource.
const RESOURCE_ITEM: &str = "Resource";
/// `GameEventTypes` of the breaches, and what the `CreatureTypes` of a major and of a minor one
/// start with.
const BREACH_EVENTS: &str = "Darkness";
const MAJOR_BREACH: &str = "DarknessMajor";
const MINOR_BREACH: &str = "DarknessMinor";
/// The progression whose `Reasons` filter is left out: this server gives PvP experience for
/// missions, captures and matches and none for a kill, so the filter would let nothing count.
const PVP_EXPERIENCE: &str = "PvP_XP";
/// The store currency as a reward (`Marks of Fortune:500`): everything is free here, so it buys
/// nothing. PhallonWorld gives one [`CHARM_CACHE`] for each [`MARKS_PER_CACHE`] (user
/// 2026-12-31).
const MARKS_REWARD: &str = "Marks of Fortune";
const MARKS_PER_CACHE: u32 = 500;
/// The box of one random artifact charm (`content/items`).
const CHARM_CACHE: &str = "PW_ArtifactCharmCache";
/// The separator of a list cell.
const LIST_SEPARATOR: char = ',';

/// What kind of reward a season reward is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RewardKind {
    /// A free reward of the reward track.
    Free,
    /// A premium reward of the reward track: only for an account with the season's
    /// `PremiumEntitlementId`.
    Premium,
    /// The reward of a journey task.
    Journey,
    /// The reward of a whole chapter.
    Chapter,
}

/// One `SeasonsRewardData` row of the live season.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeasonReward {
    /// `RewardId`.
    pub id: String,
    /// Its CRC-32 (lowercase): the high half of a 5611 call's reward id.
    pub crc: u32,
    /// `RewardIndex`: its bit in the redeem words.
    pub index: u16,
    /// `RewardType`.
    pub kind: RewardKind,
    /// The reward track level that gives it; `None` for a journey or chapter reward.
    pub level: Option<u16>,
    /// `ItemId`: the item it gives.
    pub item: Option<String>,
    /// How many of [`Self::item`] it gives.
    pub quantity: u32,
    /// `SeasonsXp`: the season experience it gives.
    pub experience: u32,
    /// `EntitlementIds`: the entitlements it gives (`id:count` list).
    pub entitlements: Vec<SeasonEntitlement>,
    /// `LimitingEntitlementId`: the client offers the reward only to an account that holds one
    /// of it (its bit in the entitlement state), and shows it as claimed on the account otherwise.
    pub limit: Option<String>,
}

/// One entitlement of a season reward.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeasonEntitlement {
    /// `UniqueTagID`.
    pub id: String,
    /// How many of it: an account holds a durable one once.
    pub amount: u32,
    /// `IsConsumable`: a balance that is used up (a dye, a boost, a firework).
    pub consumable: bool,
}

/// The entitlements of an `EntitlementIds` cell; `consumable` tells the ones that are used up.
fn entitlements_of(
    cell: Option<&str>,
    consumable: impl Fn(&str) -> bool,
) -> Vec<SeasonEntitlement> {
    list_of(cell, LIST_SEPARATOR)
        .into_iter()
        .map(|entry| {
            let (id, amount) = entry
                .split_once(':')
                .and_then(|(id, amount)| Some((id.trim().to_owned(), amount.trim().parse().ok()?)))
                .unwrap_or((entry, 1));
            SeasonEntitlement {
                consumable: consumable(&id),
                id,
                amount,
            }
        })
        .collect()
}

/// Takes the store currency out of `entitlements`: the charm caches given for it.
fn caches_for_marks(entitlements: &mut Vec<SeasonEntitlement>) -> u32 {
    let mut caches = 0_u32;
    entitlements.retain(|entitlement| {
        let marks = entitlement.id.eq_ignore_ascii_case(MARKS_REWARD);
        if marks {
            caches = caches.saturating_add((entitlement.amount / MARKS_PER_CACHE).max(1));
        }
        !marks
    });
    caches
}

/// What a tracked stat counts (`StatType`), with the filters this server reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatKind {
    /// `Kill`: a kill of a mob of one of `categories` (`VitalsCategories`; `Player` for a player)
    /// with one of `tags` (`LootTags`), of one of `targets` (`TargetId`, the vitals id), at least
    /// `level`, with a weapon of one of `weapons` (`WeaponMasteryIds`), at one of `places`
    /// (`POITags`). An empty list takes any.
    Kill {
        /// Vitals categories (any one).
        categories: Vec<String>,
        /// Loot tags (any one).
        tags: Vec<String>,
        /// Vitals ids (any one).
        targets: Vec<String>,
        /// The lowest mob level.
        level: u32,
        /// Weapon masteries of the weapon in the hand (any one).
        weapons: Vec<String>,
        /// `POITag`s of the areas the player is in (any one).
        places: Vec<String>,
        /// `GameMode`: only in an instance of it.
        mode: Option<String>,
        /// `OpenWorldOnly`: not in an instance.
        open_world: bool,
    },
    /// `Gather`: a gather of one of `gatherables` (`GatherableIds`) with one of `tradeskills`
    /// that gave an item of one of `classes` (`ItemClass`) and at least `tier` (`Level`); each
    /// gather counts one when `per_use`, else the items it gave.
    Gather {
        /// Gatherable ids (any one).
        gatherables: Vec<String>,
        /// Tradeskills (any one).
        tradeskills: Vec<String>,
        /// Item classes (any one).
        classes: Vec<String>,
        /// The lowest item tier; 0 for any.
        tier: u32,
        /// `PerUse`.
        per_use: bool,
    },
    /// `Craft`: a craft of one of `items` (`ResultItemId`), of one of `classes` (`ItemClass`,
    /// `+` separated: any one), of at least `tier` (`ItemTier`), by a recipe of one of
    /// `categories` (`CraftingCategories`), a refining one when `refining` (`CraftingType`);
    /// each made item counts.
    Craft {
        /// Result item ids (any one).
        items: Vec<String>,
        /// Item classes (any one).
        classes: Vec<String>,
        /// The lowest item tier; 0 for any.
        tier: u32,
        /// Recipe categories (any one).
        categories: Vec<String>,
        /// Only refining recipes.
        refining: bool,
    },
    /// `Salvage`: a salvaged item of at least `tier` (`Level`) of none of the classes `without`
    /// (`ExcludeItemClass`).
    Salvage {
        /// The lowest item tier.
        tier: u32,
        /// The classes that do not count.
        without: Vec<String>,
    },
    /// `Fishing`: a catch of one of `targets` (`TargetID`, item ids), of at least `tier` (`Level`)
    /// and of at least rarity `rarity` (`ItemRarity`, the item's `ForceRarity`). Observed,
    /// content bundle 25810808: `CatchTreasureChest` names ten items, `CatchRareFish` asks for
    /// tier 2 and rarity 1.
    Fishing {
        /// Item ids (any one).
        targets: Vec<String>,
        /// The lowest item tier; 0 for any.
        tier: u32,
        /// The lowest rarity; 0 for any.
        rarity: u32,
    },
    /// `CompleteQuest`: a finished quest; a mission when `missions_only` (`QuestType`
    /// `Mission`), a town project's when `town_only` (`CommunityGoal`), a PvP one when `pvp`.
    CompleteQuest {
        /// Only missions count.
        missions_only: bool,
        /// Only the missions of a town project count.
        town_only: bool,
        /// Only the PvP missions count.
        pvp: bool,
    },
    /// `CompleteExpedition`: a finished expedition of at least mutation `mutation`; 0 for any.
    CompleteExpedition {
        /// `MutationLevel`.
        mutation: u32,
    },
    /// `CompleteArena`: a finished arena match; a won one when `won`.
    CompleteArena {
        /// `MustWin`.
        won: bool,
    },
    /// `CompleteOutpostRush`: a finished Outpost Rush match; a won one when `won`.
    CompleteOutpostRush {
        /// `MustWin`.
        won: bool,
    },
    /// `CompleteDuel`: a finished duel.
    CompleteDuel,
    /// `CaptureFCP`: a taken fort or tower.
    CapturePoint,
    /// `CompleteSong`: a finished song.
    CompleteSong,
    /// `Combat` in the arena: the damage and the healing of its matches.
    ArenaAmount,
    /// `GameEvent` of type `Darkness`: a closed breach, a major one when `major`.
    Breach {
        /// The breach is a major one.
        major: bool,
    },
    /// `CategoricalProgression`: a gain of one of `progressions`: its points, or its ranks when
    /// `ranks` (`TrackingType` `Ranked`).
    CategoricalProgression {
        /// Categorical progression ids (any one).
        progressions: Vec<String>,
        /// Counts ranks, not points.
        ranks: bool,
    },
    /// `ObtainLevel`: 1 once the character level is at least `level`.
    ObtainLevel {
        /// The level.
        level: u32,
    },
    /// `GameEvent`: a game event of one of `events` (`GameEventIDs`, any case; Observed,
    /// content bundle 25810808: `WinCTF` counts `CaptureTheFlag_T4`, `PlayCTF` the events
    /// `CaptureTheFlag_T2`, `_T3` and `_T4`). An empty list takes any.
    GameEvent {
        /// Game event ids (any one).
        events: Vec<String>,
    },
    /// `CompleteActivityCard`: a finished activity card (a new card after it).
    CompleteActivityCard,
    /// `CompleteJourneyTask`: a redeemed journey task of a chapter of kind `challenge`
    /// (`ChapterType` `Challenge`) or not.
    CompleteJourneyTask {
        /// The task is of the challenge chapter.
        challenge: bool,
    },
    /// A stat of a system this server does not run, or with a filter it does not read
    /// ([`unread_filters`]): it never counts.
    Unread,
}

/// One tracked stat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackedStat {
    /// `TrackedStatId`.
    pub id: String,
    /// Its CRC-32 (lowercase).
    pub crc: u32,
    /// What it counts.
    pub kind: StatKind,
}

/// A journey chapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chapter {
    /// `ChapterId`.
    pub id: String,
    /// `ChapterType` is `Challenge`.
    pub challenge: bool,
    /// `ChapterTaskCount`: the redeemed tasks its reward needs (Inferred from the name).
    pub tasks_needed: u32,
    /// `ChapterRewardId`'s index in [`SeasonCatalog::rewards`].
    pub reward: Option<usize>,
}

/// A journey task or an activity card task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeasonTask {
    /// `JourneyTaskId` or `ActivitiesTaskID`.
    pub id: String,
    /// Its CRC-32 (lowercase).
    pub crc: u32,
    /// The index in [`SeasonCatalog::stats`] of its `SeasonsTrackedStatId`.
    pub stat: u16,
    /// `TaskMaxValue`: the stat count that completes it.
    pub goal: u32,
    /// A journey task: its chapter's index in [`SeasonCatalog::chapters`]; a card task: `None`.
    pub chapter: Option<usize>,
    /// A journey task: its `RewardId`'s index in [`SeasonCatalog::rewards`].
    pub reward: Option<usize>,
    /// A card task: its `Type` (the squares it may stamp).
    pub kind: String,
}

/// One square of an activity card: its task type and the experience a stamp of it gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardSquare {
    /// `Column<N>Type`.
    pub kind: String,
    /// `Column<N>Xp`.
    pub experience: u32,
}

/// The card experience of `SeasonsRewardsCardData` (`Default`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CardBonus {
    /// `CardBonusXp`: a finished card's experience.
    pub card: u32,
    /// `LineBonusXp`: each full row or column's experience.
    pub line: u32,
    /// `StampsToComplete`: the stamps that finish a card.
    pub stamps_to_complete: u32,
}

/// The live season's pass ([`LIVE_SEASON`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SeasonCatalog {
    /// `SeasonId`; empty when the content has no such season.
    pub season: String,
    /// Its CRC-32 (lowercase): its `SeasonIds` entry and its stat group.
    pub season_crc: u32,
    /// `PremiumEntitlementId`.
    pub premium_entitlement: String,
    /// The rewards, in table order.
    pub rewards: Vec<SeasonReward>,
    /// Every tracked stat, in wire index order.
    pub stats: Vec<TrackedStat>,
    /// The journey chapters, in `ChapterIndex` order.
    pub chapters: Vec<Chapter>,
    /// The journey tasks, in table order.
    pub journey: Vec<SeasonTask>,
    /// The activity card tasks that are not `Disabled`, in table order.
    pub card_tasks: Vec<SeasonTask>,
    /// The cards: each a row-major 4 x 4 of squares, by card number (template 0 is `Card001`).
    pub cards: Vec<Vec<CardSquare>>,
    /// The card experience.
    pub card_bonus: CardBonus,
    /// `TasksPerList`.
    pub tasks_per_card: usize,
    /// `RequiredFromEachType`.
    pub required_per_type: usize,
}

/// The items of a list cell, trimmed; none for an empty cell.
fn list_of(cell: Option<&str>, separator: char) -> Vec<String> {
    cell.map(|cell| {
        cell.split(separator)
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(str::to_owned)
            .collect()
    })
    .unwrap_or_default()
}

fn set(flag: Option<bool>) -> bool {
    flag == Some(true)
}

/// Whether the breach stat `row` asks for major ones; `None` for a stat of no breach.
fn breach_size(row: &SeasonsRewardsStats) -> Option<bool> {
    let types = row.creature_types.as_deref()?;
    (row.game_event_types.as_deref() == Some(BREACH_EVENTS)
        && (types.starts_with(MAJOR_BREACH) || types.starts_with(MINOR_BREACH)))
    .then(|| types.starts_with(MAJOR_BREACH))
}

/// Whether the kill stat `row` is of players: only the one who killed a player gets that kill.
fn kills_players(row: &SeasonsRewardsStats) -> bool {
    row.stat_type == "Kill" && row.vitals_categories.as_deref() == Some(PLAYER_CATEGORY)
}

/// Whether `row` sets a filter that its stat kind's reader does not read: such a stat never
/// counts. Read are the filters [`StatKind`] names, `IsPermanent` (one season runs here) and
/// `PerUse`.
fn unread_filters(row: &SeasonsRewardsStats) -> bool {
    let kill = row.stat_type == "Kill";
    let gather = row.stat_type == "Gather";
    let craft = row.stat_type == "Craft";
    let game_event = row.stat_type == "GameEvent";
    let salvage = row.stat_type == "Salvage";
    let quest = row.stat_type == "CompleteQuest";
    let arena = row.stat_type == "CompleteArena";
    let combat = row.stat_type == "Combat";
    let fishing = row.stat_type == "Fishing";
    let level_read = kill || gather || salvage || fishing || row.stat_type == "ObtainLevel";
    let win_read = arena || row.stat_type == "CompleteOutpostRush";
    let breach = game_event && breach_size(row).is_some();
    let arena_combat = combat
        && row.game_mode.as_deref() == Some(ARENA_MODE)
        && set(row.is_damage)
        && set(row.is_healing);
    let quest_type_read = row
        .quest_type
        .as_deref()
        .is_none_or(|kind| kind == MISSION_QUEST || kind == TOWN_QUEST);
    // `FlawlessVictoryArena3x3` and `WinArena3x3Map2` name what they ask for in their id only.
    let other_arena =
        arena && !matches!(row.tracked_stat_id.as_str(), "PlayArena3x3" | "WinArena3x3");
    let tracking_read = row
        .tracking_type
        .as_deref()
        .is_none_or(|kind| kind == RANKED_TRACKING || kind == "Points");
    [
        row.categories.is_some(),
        row.challenge_task_id.is_some(),
        row.chapter_index.is_some(),
        row.crafting_categories.is_some() && !craft,
        row.crafting_groups.is_some(),
        row.crafting_type.is_some()
            && !(craft && row.crafting_type.as_deref() == Some(REFINING_CRAFT)),
        row.creature_types.is_some() && !breach,
        row.exclude_item_class.is_some() && !salvage,
        row.game_event_i_ds.is_some() && !game_event,
        row.game_event_types.is_some() && !breach,
        row.game_mode.is_some() && !kill && !arena_combat,
        row.game_mode_result.is_some() && !arena,
        other_arena,
        row.gatherable_ids.is_some() && !gather,
        row.ingredient_id.is_some(),
        row.ingredient_item_id.is_some(),
        set(row.is_damage) && !arena_combat,
        set(row.is_debit),
        set(row.is_flawless),
        set(row.is_healing) && !arena_combat,
        set(row.is_invasion),
        set(row.is_killing_blow) && !kills_players(row),
        row.is_mutated_expedition.is_some(),
        set(row.is_outpost_rush),
        set(row.is_pvp) && !quest && !arena_combat,
        row.is_war.is_some(),
        row.item_class.is_some() && !craft && !gather,
        row.item_class_equipped_min_count.is_some(),
        row.item_gs.is_some(),
        row.item_rarity.is_some() && !fishing,
        row.item_tier.is_some() && !craft,
        row.item_type.is_some() && !(gather && row.item_type.as_deref() == Some(RESOURCE_ITEM)),
        row.level.is_some() && !level_read,
        row.loot_tags.is_some() && !kill,
        row.max_participants_on_dungeon_clear.is_some(),
        row.min_weight.is_some(),
        set(row.must_win) && !win_read,
        row.mutation_level.is_some() && row.stat_type != "CompleteExpedition",
        set(row.open_world_only) && !kill,
        row.poi_tags.is_some() && !kill,
        row.precision.is_some(),
        !quest_type_read,
        row.reasons.is_some() && row.categorical_progression_ids.as_deref() != Some(PVP_EXPERIENCE),
        set(row.require_group),
        row.required_world_tag.is_some(),
        set(row.requires_pristine_group),
        row.requires_status_effect.is_some(),
        row.result_item_id.is_some() && !craft,
        row.score.is_some(),
        row.song_difficulty.is_some(),
        row.song_rank.is_some(),
        row.target_id.is_some() && !kill && !fishing,
        !tracking_read,
        row.tradeskills.is_some() && !gather,
        row.trading_categories.is_some(),
        row.trading_families.is_some(),
        row.trading_groups.is_some(),
        row.vitals_categories.is_some() && !kill,
        row.weapon_mastery_ids.is_some() && !kill,
    ]
    .contains(&true)
}

/// The kind of the stat of `row`.
fn stat_kind(row: &SeasonsRewardsStats) -> StatKind {
    if unread_filters(row) {
        return StatKind::Unread;
    }
    let list = |cell: &Option<String>| list_of(cell.as_deref(), LIST_SEPARATOR);
    let count = |cell: Option<i64>| {
        cell.and_then(|value| u32::try_from(value).ok())
            .unwrap_or_default()
    };
    let level = count(row.level);
    if let Some(major) = breach_size(row).filter(|_| row.stat_type == "GameEvent") {
        return StatKind::Breach { major };
    }
    match row.stat_type.as_str() {
        "Kill" => StatKind::Kill {
            categories: list(&row.vitals_categories),
            tags: list(&row.loot_tags),
            targets: list(&row.target_id),
            level,
            weapons: list(&row.weapon_mastery_ids),
            places: list(&row.poi_tags),
            mode: row.game_mode.clone(),
            open_world: set(row.open_world_only),
        },
        "Gather" => StatKind::Gather {
            gatherables: list(&row.gatherable_ids),
            tradeskills: list(&row.tradeskills),
            classes: list_of(row.item_class.as_deref(), CLASS_SEPARATOR),
            tier: level,
            per_use: set(row.per_use),
        },
        "Craft" => StatKind::Craft {
            items: list(&row.result_item_id),
            classes: list_of(row.item_class.as_deref(), CLASS_SEPARATOR),
            tier: count(row.item_tier),
            categories: list(&row.crafting_categories),
            refining: row.crafting_type.is_some(),
        },
        "Salvage" => StatKind::Salvage {
            tier: level,
            without: list_of(row.exclude_item_class.as_deref(), CLASS_SEPARATOR),
        },
        "Fishing" => StatKind::Fishing {
            targets: list(&row.target_id),
            tier: level,
            rarity: count(row.item_rarity),
        },
        "CompleteQuest" => StatKind::CompleteQuest {
            missions_only: row.quest_type.is_some(),
            town_only: row.quest_type.as_deref() == Some(TOWN_QUEST),
            pvp: set(row.is_pvp),
        },
        "CompleteExpedition" => StatKind::CompleteExpedition {
            mutation: count(row.mutation_level),
        },
        "CompleteArena" => StatKind::CompleteArena {
            won: set(row.must_win),
        },
        "CompleteOutpostRush" => StatKind::CompleteOutpostRush {
            won: set(row.must_win),
        },
        "CompleteDuel" => StatKind::CompleteDuel,
        "CaptureFCP" => StatKind::CapturePoint,
        "CompleteSong" => StatKind::CompleteSong,
        "Combat" if row.game_mode.as_deref() == Some(ARENA_MODE) => StatKind::ArenaAmount,
        "CategoricalProgression" => StatKind::CategoricalProgression {
            progressions: list(&row.categorical_progression_ids),
            ranks: row.tracking_type.as_deref() == Some(RANKED_TRACKING),
        },
        "ObtainLevel" => StatKind::ObtainLevel { level },
        "GameEvent" => StatKind::GameEvent {
            events: list(&row.game_event_i_ds),
        },
        "CompleteActivityCard" => StatKind::CompleteActivityCard,
        "CompleteJourneyTask" => StatKind::CompleteJourneyTask {
            challenge: row.chapter_type.as_deref() == Some(CHALLENGE_CHAPTER),
        },
        _ => StatKind::Unread,
    }
}

/// The template number (1-based) and the row (1-based) of a card row id `Card<NNN>Row<R>`.
fn card_row(id: &str) -> Option<(usize, usize)> {
    let (card, row) = id.strip_prefix(CARD_PREFIX)?.split_once(ROW_INFIX)?;
    Some((card.parse().ok()?, row.parse().ok()?))
}

/// Whether `source_path` is a datasheet of the season of folder `folder` (`season10`).
fn of_season(source_path: &str, folder: &str) -> bool {
    source_path
        .to_ascii_lowercase()
        .split('/')
        .any(|part| part == folder)
}

impl SeasonCatalog {
    /// The live season of `tables`; the default (no season) when the tables have none.
    pub fn from_tables(tables: &Tables) -> Self {
        let Some(season_row) = tables
            .seasons_rewards_season_data
            .iter()
            .flat_map(|table| &table.rows)
            .find(|row| row.season_id.eq_ignore_ascii_case(LIVE_SEASON))
        else {
            return Self::default();
        };
        let folder = season_row.season_id.to_ascii_lowercase();
        let live = |path: &str| of_season(path, &folder);
        let mut stat_rows: Vec<&SeasonsRewardsStats> = tables
            .seasons_rewards_stats
            .iter()
            .flat_map(|table| &table.rows)
            .collect();
        stat_rows.sort_by_key(|row| lowercase_crc32(&row.tracked_stat_id));
        let stats: Vec<TrackedStat> = stat_rows
            .iter()
            .map(|row| TrackedStat {
                id: row.tracked_stat_id.clone(),
                crc: lowercase_crc32(&row.tracked_stat_id),
                kind: stat_kind(row),
            })
            .collect();
        let levels: Vec<(u16, &str, Option<&str>)> = tables
            .season_pass_rank_data
            .iter()
            .filter(|table| live(&table.source_path))
            .flat_map(|table| &table.rows)
            .filter_map(|row| {
                Some((
                    u16::try_from(row.level).ok()?,
                    row.free_reward_id.as_str(),
                    row.premium_reward_id.as_deref(),
                ))
            })
            .collect();
        let used_up: BTreeSet<String> = tables
            .entitlement_data
            .iter()
            .flat_map(|table| &table.rows)
            .filter(|row| set(row.is_consumable))
            .map(|row| row.unique_tag_id.to_lowercase())
            .collect();
        let rewards: Vec<SeasonReward> = tables
            .seasons_reward_data
            .iter()
            .filter(|table| live(&table.source_path))
            .flat_map(|table| &table.rows)
            .filter_map(|row| {
                let kind = match row.reward_type.as_str() {
                    FREE_REWARD => RewardKind::Free,
                    PREMIUM_REWARD => RewardKind::Premium,
                    JOURNEY_REWARD => RewardKind::Journey,
                    CHAPTER_REWARD => RewardKind::Chapter,
                    _ => return None,
                };
                let level = levels
                    .iter()
                    .find(|(_, free, premium)| {
                        free.eq_ignore_ascii_case(&row.reward_id)
                            || premium
                                .is_some_and(|premium| premium.eq_ignore_ascii_case(&row.reward_id))
                    })
                    .map(|(level, _, _)| *level);
                let mut entitlements = entitlements_of(row.entitlement_ids.as_deref(), |id| {
                    used_up.contains(&id.to_lowercase())
                });
                let caches = caches_for_marks(&mut entitlements);
                let item = row.item_id.clone().filter(|item| !item.is_empty());
                let (item, quantity) = match (item, caches) {
                    (None, caches) if caches > 0 => (Some(CHARM_CACHE.to_owned()), caches),
                    (item, _) => (item, 1),
                };
                Some(SeasonReward {
                    id: row.reward_id.clone(),
                    crc: lowercase_crc32(&row.reward_id),
                    index: u16::try_from(row.reward_index).ok()?,
                    kind,
                    level,
                    item,
                    quantity,
                    experience: row
                        .seasons_xp
                        .and_then(|xp| u32::try_from(xp).ok())
                        .unwrap_or_default(),
                    entitlements,
                    limit: row
                        .limiting_entitlement_id
                        .clone()
                        .filter(|limit| !limit.is_empty()),
                })
            })
            .collect();
        let reward_of = |id: &str| {
            rewards
                .iter()
                .position(|reward| reward.id.eq_ignore_ascii_case(id))
        };
        let mut chapter_rows: Vec<_> = tables
            .seasons_rewards_chapter_data
            .iter()
            .filter(|table| live(&table.source_path))
            .flat_map(|table| &table.rows)
            .collect();
        chapter_rows.sort_by_key(|row| row.chapter_index);
        let chapters: Vec<Chapter> = chapter_rows
            .iter()
            .map(|row| Chapter {
                id: row.chapter_id.clone(),
                challenge: row.chapter_type.eq_ignore_ascii_case(CHALLENGE_CHAPTER),
                tasks_needed: u32::try_from(row.chapter_task_count).unwrap_or_default(),
                reward: row.chapter_reward_id.as_deref().and_then(reward_of),
            })
            .collect();
        let task_rows: Vec<_> = tables
            .seasons_rewards_tasks
            .iter()
            .flat_map(|table| &table.rows)
            .collect();
        let task = |id: &str| {
            let row = task_rows
                .iter()
                .find(|row| row.seasons_task_id.eq_ignore_ascii_case(id))?;
            let stat = stats
                .iter()
                .position(|stat| stat.id.eq_ignore_ascii_case(&row.seasons_tracked_stat_id))?;
            Some((
                u16::try_from(stat).ok()?,
                u32::try_from(row.task_max_value).ok()?,
            ))
        };
        let journey = tables
            .seasons_rewards_journey_data
            .iter()
            .filter(|table| live(&table.source_path))
            .flat_map(|table| &table.rows)
            .filter_map(|row| {
                let (stat, goal) = task(&row.task)?;
                Some(SeasonTask {
                    id: row.journey_task_id.clone(),
                    crc: lowercase_crc32(&row.journey_task_id),
                    stat,
                    goal,
                    chapter: chapters
                        .iter()
                        .position(|chapter| chapter.id.eq_ignore_ascii_case(&row.chapter)),
                    reward: reward_of(&row.reward_id),
                    kind: String::new(),
                })
            })
            .collect();
        let card_tasks = tables
            .seasons_rewards_activities_tasks_data
            .iter()
            .filter(|table| live(&table.source_path))
            .flat_map(|table| &table.rows)
            .filter(|row| row.disabled.as_deref().is_none_or(str::is_empty))
            .filter_map(|row| {
                let (stat, goal) = task(&row.task)?;
                Some(SeasonTask {
                    id: row.activities_task_id.clone(),
                    crc: lowercase_crc32(&row.activities_task_id),
                    stat,
                    goal,
                    chapter: None,
                    reward: None,
                    kind: row.r#type.clone(),
                })
            })
            .collect();
        let mut card_rows: Vec<(usize, usize, [CardSquare; CARD_SIDE])> = tables
            .seasons_rewards_card_templates
            .iter()
            .filter(|table| live(&table.source_path))
            .flat_map(|table| &table.rows)
            .filter_map(|row| {
                let (card, line) = card_row(&row.card_and_row_id)?;
                let square = |kind: &str, xp: i64| CardSquare {
                    kind: kind.to_owned(),
                    experience: u32::try_from(xp).unwrap_or_default(),
                };
                Some((
                    card,
                    line,
                    [
                        square(&row.column1_type, row.column1_xp),
                        square(&row.column2_type, row.column2_xp),
                        square(&row.column3_type, row.column3_xp),
                        square(&row.column4_type, row.column4_xp),
                    ],
                ))
            })
            .collect();
        card_rows.sort_by_key(|(card, line, _)| (*card, *line));
        let numbers: BTreeSet<usize> = card_rows.iter().map(|(card, _, _)| *card).collect();
        let cards = numbers
            .into_iter()
            .map(|number| {
                card_rows
                    .iter()
                    .filter(|(card, _, _)| *card == number)
                    .flat_map(|(_, _, squares)| squares.iter().cloned())
                    .collect::<Vec<_>>()
            })
            .filter(|squares| squares.len() == CARD_SIDE * CARD_SIDE)
            .collect();
        let card_bonus = tables
            .seasons_rewards_card_data
            .iter()
            .filter(|table| live(&table.source_path))
            .flat_map(|table| &table.rows)
            .next()
            .map(|row| CardBonus {
                card: u32::try_from(row.card_bonus_xp).unwrap_or_default(),
                line: u32::try_from(row.line_bonus_xp).unwrap_or_default(),
                stamps_to_complete: u32::try_from(row.stamps_to_complete).unwrap_or_default(),
            })
            .unwrap_or_default();
        let config = |id: &str| {
            tables
                .seasons_rewards_activities_config
                .iter()
                .filter(|table| live(&table.source_path))
                .flat_map(|table| &table.rows)
                .find(|row| row.config_id.eq_ignore_ascii_case(id))
                .and_then(|row| usize::try_from(row.config_value).ok())
                .unwrap_or_default()
        };
        Self {
            season: season_row.season_id.clone(),
            season_crc: lowercase_crc32(&season_row.season_id),
            premium_entitlement: season_row.premium_entitlement_id.clone(),
            rewards,
            stats,
            chapters,
            journey,
            card_tasks,
            cards,
            card_bonus,
            tasks_per_card: config(TASKS_PER_LIST),
            required_per_type: config(REQUIRED_FROM_EACH_TYPE),
        }
    }

    /// The reward whose CRC-32 is `crc`.
    pub fn reward(&self, crc: u32) -> Option<&SeasonReward> {
        self.rewards.iter().find(|reward| reward.crc == crc)
    }

    /// The card task whose CRC-32 is `crc`.
    pub fn card_task(&self, crc: u32) -> Option<&SeasonTask> {
        self.card_tasks.iter().find(|task| task.crc == crc)
    }

    /// The distinct stat indexes of the journey tasks, ascending: the season group's stats.
    pub fn journey_stats(&self) -> Vec<u16> {
        let stats: BTreeSet<u16> = self.journey.iter().map(|task| task.stat).collect();
        stats.into_iter().collect()
    }

    /// The card task types, in first-seen order.
    pub fn card_task_kinds(&self) -> Vec<&str> {
        let mut kinds: Vec<&str> = Vec::new();
        for task in &self.card_tasks {
            if !kinds.contains(&task.kind.as_str()) {
                kinds.push(&task.kind);
            }
        }
        kinds
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_row_id_names_its_card_and_row() {
        assert_eq!(card_row("Card001Row1"), Some((1, 1)));
        assert_eq!(card_row("Card010Row4"), Some((10, 4)));
        assert_eq!(card_row("Default"), None);
    }

    #[test]
    fn a_season_table_is_found_by_its_folder() {
        let path =
            "sharedassets/springboardentitites/datatables/seasonsrewards/season10/x.datasheet";
        assert!(of_season(path, "season10"));
        assert!(!of_season(path, "season1"));
    }

    fn stat_row(stat_type: &str) -> SeasonsRewardsStats {
        serde_json::from_value(serde_json::json!({
            "stat_type": stat_type,
            "tracked_stat_id": "Test",
        }))
        .expect("row")
    }

    #[test]
    fn a_stat_reads_its_filters_or_never_counts() {
        // Content bundle 25810808: `KillNamed60` (loot tag Named, level 60), `KillLost`.
        let mut named = stat_row("Kill");
        named.loot_tags = Some("Named".to_owned());
        named.level = Some(60);
        assert_eq!(
            stat_kind(&named),
            StatKind::Kill {
                categories: Vec::new(),
                tags: vec!["Named".to_owned()],
                targets: Vec::new(),
                level: 60,
                weapons: Vec::new(),
                places: Vec::new(),
                mode: None,
                open_world: false,
            }
        );
        // `KillLost65Nighthaven` asks for a place.
        let mut placed = stat_row("Kill");
        placed.poi_tags = Some("dunwood1,dunwood2".to_owned());
        assert!(matches!(
            stat_kind(&placed),
            StatKind::Kill { places, .. } if places == ["dunwood1", "dunwood2"]
        ));
        // `KillingBlowInOutpostRush` is of players; a mob's last blow is not told apart.
        let mut blow = stat_row("Kill");
        blow.is_killing_blow = Some(true);
        assert_eq!(stat_kind(&blow), StatKind::Unread);
        blow.vitals_categories = Some("Player".to_owned());
        assert!(matches!(stat_kind(&blow), StatKind::Kill { .. }));
        let mut refine = stat_row("Craft");
        refine.item_tier = Some(5);
        refine.crafting_type = Some("Refining".to_owned());
        assert!(matches!(
            stat_kind(&refine),
            StatKind::Craft {
                tier: 5,
                refining: true,
                ..
            }
        ));
        let mut scored = stat_row("CompleteOutpostRush");
        scored.score = Some(750);
        assert_eq!(
            stat_kind(&scored),
            StatKind::Unread,
            "the score is not read"
        );
        let mut town = stat_row("CompleteQuest");
        town.quest_type = Some("CommunityGoal".to_owned());
        assert_eq!(
            stat_kind(&town),
            StatKind::CompleteQuest {
                missions_only: true,
                town_only: true,
                pvp: false,
            }
        );
        let mut mission = stat_row("CompleteQuest");
        mission.quest_type = Some("Mission".to_owned());
        assert_eq!(
            stat_kind(&mission),
            StatKind::CompleteQuest {
                missions_only: true,
                town_only: false,
                pvp: false,
            }
        );
        let mut level = stat_row("ObtainLevel");
        level.level = Some(70);
        level.is_permanent = Some(true);
        assert_eq!(stat_kind(&level), StatKind::ObtainLevel { level: 70 });
        assert_eq!(stat_kind(&stat_row("CompleteSong")), StatKind::CompleteSong);
        let mut rare = stat_row("Fishing");
        rare.level = Some(2);
        rare.item_rarity = Some(1);
        rare.per_use = Some(true);
        assert_eq!(
            stat_kind(&rare),
            StatKind::Fishing {
                targets: Vec::new(),
                tier: 2,
                rarity: 1,
            }
        );
        let mut treasure = stat_row("Fishing");
        treasure.target_id = Some("FishingTreasureChestT3,FishingTreasureBootT2".to_owned());
        assert!(matches!(
            stat_kind(&treasure),
            StatKind::Fishing { targets, tier: 0, rarity: 0 } if targets.len() == 2
        ));
        let mut pounds = stat_row("Fishing");
        pounds.precision = Some(2);
        assert_eq!(stat_kind(&pounds), StatKind::Unread, "no weight is counted");
        assert_eq!(stat_kind(&stat_row("Trade")), StatKind::Unread);
    }

    #[test]
    fn a_game_event_stat_names_its_events() {
        // Content bundle 25810808: `PlayCTF` and `WinCTF`.
        let mut play = stat_row("GameEvent");
        play.game_event_i_ds =
            Some("CaptureTheFlag_T2,CaptureTheFlag_T3,CaptureTheFlag_T4".to_owned());
        assert_eq!(
            stat_kind(&play),
            StatKind::GameEvent {
                events: vec![
                    "CaptureTheFlag_T2".to_owned(),
                    "CaptureTheFlag_T3".to_owned(),
                    "CaptureTheFlag_T4".to_owned(),
                ],
            }
        );
        let mut typed = stat_row("GameEvent");
        typed.game_event_types = Some("Breach".to_owned());
        assert_eq!(
            stat_kind(&typed),
            StatKind::Unread,
            "event types are not read"
        );
        typed.game_event_types = Some("Darkness".to_owned());
        typed.creature_types = Some("DarknessMajor,DarknessMajor+,Myrkgard".to_owned());
        assert_eq!(stat_kind(&typed), StatKind::Breach { major: true });
        let mut kill = stat_row("Kill");
        kill.game_event_i_ds = Some("CaptureTheFlag_T4".to_owned());
        assert_eq!(stat_kind(&kill), StatKind::Unread);
    }

    #[test]
    fn the_store_currency_becomes_charm_caches() {
        let of = |cell: &str| entitlements_of(Some(cell), |id| id.ends_with("_dye"));
        let mut marks = of("Marks of Fortune:1000");
        assert_eq!(caches_for_marks(&mut marks), 2);
        assert!(marks.is_empty());
        assert_eq!(caches_for_marks(&mut of("Marks of Fortune:500")), 1);
        let mut dyes = of("angelicsatin_dye:5,Ent_Emote_ThumbsDown");
        assert_eq!(caches_for_marks(&mut dyes), 0);
        let read: Vec<(&str, u32, bool)> = dyes
            .iter()
            .map(|got| (got.id.as_str(), got.amount, got.consumable))
            .collect();
        assert_eq!(
            read,
            [
                ("angelicsatin_dye", 5, true),
                ("Ent_Emote_ThumbsDown", 1, false)
            ]
        );
    }
}
