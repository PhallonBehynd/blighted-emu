// SPDX-License-Identifier: AGPL-3.0-or-later
//! The meta achievements of the game data (`MetaAchievementData`, the achievements window) and
//! what counts for each (progression note, section 8).
//!
//! A row's `Type` names what it measures and `Total` the progress that completes it. The tiers
//! of one measure share a counter: the first tier names it in `ProgressId` with its filters
//! (`VitalsCategories`, `IsPvP`, `InGroup`, `FactionType`, `TradeskillType`), the later tiers
//! name it in `ProgressIdParent` and have no filters of their own (Observed, content bundle
//! 25810808: `PvE_KillsWhileInGroup1` to `5`). The client names a meta achievement by the CRC-32
//! of its lowercase id and a window tab by the CRC-32 of its lowercase `UIDisplayCategory`
//! (retail menus-linux 2026-09-12: 3794 `a5aa3c61` is `Places_Discovered`, and the answer listed
//! its 8 meta achievements).

use std::collections::HashMap;

use nw_formats::objectstream::lowercase_crc32;

use crate::Tables;

/// The `Total` of a row that names none: one event completes it (Observed: every
/// `BinaryAchievement` row says 1).
const ONE_EVENT: u32 = 1;
/// The `NotificationVerbosity` of a row whose player hears of it at 75 % as well as at 100 %.
const THREE_QUARTERS_VERBOSITY: &str = "SeventyFiveOneHundred";
/// Separates the ids of a list cell.
const LIST_SEPARATOR: char = ',';
/// The `IsPvP` / `InGroup` cells.
const YES: &str = "YES";
const ANY: &str = "ANY";
/// The `FactionType` cell of a row that takes every faction, and none.
const ANY_FACTION: &str = "Any";

/// The `Type` cells this server measures.
mod types {
    pub const CATEGORY_KILLS: &str = "CategoryKills";
    pub const TOTAL_KILLS: &str = "TotalKills";
    pub const CHARACTER_LEVEL: &str = "CharacterLevel";
    pub const CATEGORICAL_PROGRESSION: &str = "CategoricalProgression";
    pub const RANK_TABLE_ANY: &str = "RankTableIdProgressionAny";
    pub const META_ACHIEVEMENT_COUNT: &str = "MetaAchievementCount";
    pub const TITLE_COUNT: &str = "TitleCount";
    pub const BINARY_ACHIEVEMENT: &str = "BinaryAchievement";
    pub const ACHIEVEMENT_CATEGORY_COUNT: &str = "AchievementCategoryCount";
    pub const QUEST_TOTAL: &str = "QuestTotal";
    pub const QUEST_ARC: &str = "QuestArc";
    pub const GATHERING: &str = "Gathering";
    pub const PLAYER_DEATH: &str = "PlayerDeath";
    pub const FACTION_MISSIONS: &str = "FactionMissions";
    pub const COMPLETED_FACTION_MISSIONS: &str = "CompletedFactionMissions";
    pub const CRAFT_OR_REFINING: &str = "CraftOrRefining";
    pub const NAMED_WEAPON_COUNT: &str = "NamedWeaponCount";
    pub const FIRST_NAMED_WEAPON: &str = "FirstNamedWeapon";
    pub const CAMP_CRAFTING: &str = "CampCrafting";
    pub const CAMP_CREATED: &str = "CampCreated";
    pub const RESPAWN: &str = "Respawn";
    pub const REPAIRS: &str = "Repairs";
    pub const EMOTE_COUNT: &str = "EmoteCount";
    pub const ALLY_REVIVAL: &str = "AllyRevival";
    pub const DUEL_PARTICIPATION: &str = "DuelParticipation";
    pub const SUPPLIES_LOOTED: &str = "SuppliesLooted";
    pub const CONTROL_POINT_CAPTURES: &str = "ControlPointCaptures";
    pub const GAME_MODE_RESULTS: &str = "GameModeResults";
    pub const ENCOUNTER_COMPLETED: &str = "EncounterCompleted";
    pub const PLAYED_TIME: &str = "PlayedTime";
    pub const GEAR_SCORE_PROGRESSION: &str = "GearScoreProgression";
    pub const POI_CHARTED_COUNT: &str = "PoiChartedCount";
    pub const POI_CHARTED_COUNT_ELITE: &str = "PoiChartedCountElite";
    pub const SETTLEMENT_DISCOVERED: &str = "SettlementDiscovered";
    pub const LORE_PAGES: &str = "LorePages";
    pub const HOUSES_OWNED: &str = "HousesOwned";
    pub const TRADESKILLS_ALL: &str = "TradeskillsAll";
    pub const FISH_CAUGHT: &str = "FishCaught";
    pub const FISH_LENGTH_OR_WEIGHT: &str = "FishLengthOrWeight";
}

/// The minutes of an hour: a play time counts minutes, its row's `Total` is in hours.
pub const MINUTES_PER_HOUR: u64 = 60;

/// The counters of the length and the weight of the fish caught ([`Deed::FishLength`],
/// [`Deed::FishWeight`]) run in hundredths, so that no catch loses its fraction; `Total` is in
/// whole units.
pub const FISH_MEASURE_STEPS: u64 = 100;

/// Whether a kill's side must be so: `IsPvP` or `InGroup`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// `YES`: it must be.
    Yes,
    /// `NO` or empty: it must not be.
    No,
    /// `ANY`.
    Any,
}

impl Side {
    fn of(cell: Option<&str>) -> Self {
        match cell.map(str::trim) {
            Some(cell) if cell.eq_ignore_ascii_case(YES) => Self::Yes,
            Some(cell) if cell.eq_ignore_ascii_case(ANY) => Self::Any,
            _ => Self::No,
        }
    }

    /// Whether a kill that is (`is`) or is not on this side counts.
    pub const fn allows(self, is: bool) -> bool {
        match self {
            Self::Yes => is,
            Self::No => !is,
            Self::Any => true,
        }
    }
}

/// What a player did, that a counter counts ([`MetaKind::Count`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Deed {
    /// `FactionMissions`: it finished a mission of a faction board.
    FactionMission {
        /// `MissionGoalType`; `None` for any.
        goal: Option<String>,
        /// `TerritoryID`; `None` for any.
        territory: Option<u32>,
        /// `IsPvP`.
        pvp: Side,
    },
    /// `CompletedFactionMissions`: the same, of any kind.
    AnyFactionMission,
    /// `CraftOrRefining`: items made with this tradeskill.
    Craft(String),
    /// `NamedWeaponCount` and `FirstNamedWeapon`: named weapons made, of this item class.
    NamedWeapon(Option<String>),
    /// `CampCrafting`: items made at a camp.
    CampCraft,
    /// `CampCreated`: camps built.
    CampBuilt,
    /// `Respawn`: respawns at the own camp.
    CampRespawn,
    /// `Repairs`: items repaired.
    Repair,
    /// `EmoteCount`: emotes started.
    Emote,
    /// `AllyRevival`: players revived.
    Revive,
    /// `DuelParticipation`: duels fought.
    Duel,
    /// `SuppliesLooted`: supplies containers searched.
    Supplies,
    /// `ControlPointCaptures`: control points taken.
    ControlPoint,
    /// `GameModeResults`: matches of the game mode that ended so.
    ModeResult {
        /// `GameModeId`.
        mode: String,
        /// `GameModeResult`.
        result: String,
    },
    /// `EncounterCompleted`: encounters won whose `GameEventType` is this.
    Encounter(String),
    /// `PlayedTime`: minutes in the game.
    MinutePlayed,
    /// `FishCaught` with `TrueFalse`: fish caught.
    FishCaught,
    /// `FishCaught` without it: hooked fish that got away.
    FishLost,
    /// `FishLengthOrWeight` with `TrueFalse`: the length of the fish caught.
    FishLength,
    /// `FishLengthOrWeight` without it: their weight.
    FishWeight,
}

/// One thing a player did ([`Deed::counts`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Done<'a> {
    /// It finished a mission of a faction board.
    FactionMission {
        /// `MissionGoalType`.
        goal: &'a str,
        /// The territory of its board.
        territory: Option<u32>,
        /// `IsPvpMission`.
        pvp: bool,
    },
    /// It made items.
    Crafted {
        /// The recipe's `Tradeskill`.
        tradeskill: Option<&'a str>,
        /// The made item's classes, when it is a named weapon.
        named_weapon: Option<&'a [String]>,
        /// At a camp.
        camp: bool,
    },
    /// It built a camp.
    CampBuilt,
    /// It respawned at its own camp.
    CampRespawn,
    /// It repaired items.
    Repaired,
    /// It started an emote.
    Emote,
    /// It revived a player.
    Revived,
    /// It fought a duel.
    Duel,
    /// It searched a supplies container.
    Supplies,
    /// It took a control point.
    ControlPoint,
    /// Its match of a game mode ended.
    ModeResult {
        /// `GameModeId`.
        mode: &'a str,
        /// `GameModeResult`.
        result: &'a str,
    },
    /// It won an encounter of this `GameEventType`.
    Encounter(&'a str),
    /// It played a minute.
    MinutePlayed,
    /// Caught a fish.
    FishCaught,
    /// A hooked fish got away.
    FishLost,
    /// Caught length, one per [`FISH_MEASURE_STEPS`]th.
    FishLength,
    /// Caught weight, one per [`FISH_MEASURE_STEPS`]th.
    FishWeight,
}

impl Deed {
    /// Whether `done` counts for it.
    pub fn counts(&self, done: Done<'_>) -> bool {
        match (self, done) {
            (
                Self::FactionMission {
                    goal,
                    territory,
                    pvp,
                },
                Done::FactionMission {
                    goal: did,
                    territory: at,
                    pvp: flagged,
                },
            ) => {
                pvp.allows(flagged)
                    && goal
                        .as_deref()
                        .is_none_or(|goal| goal.eq_ignore_ascii_case(did))
                    && territory.is_none_or(|territory| at == Some(territory))
            }
            (Self::Craft(wanted), Done::Crafted { tradeskill, .. }) => {
                tradeskill.is_some_and(|tradeskill| tradeskill.eq_ignore_ascii_case(wanted))
            }
            (Self::NamedWeapon(class), Done::Crafted { named_weapon, .. }) => named_weapon
                .is_some_and(|classes| {
                    class.as_deref().is_none_or(|class| {
                        classes.iter().any(|held| held.eq_ignore_ascii_case(class))
                    })
                }),
            (Self::CampCraft, Done::Crafted { camp, .. }) => camp,
            (
                Self::ModeResult { mode, result },
                Done::ModeResult {
                    mode: at,
                    result: end,
                },
            ) => mode.eq_ignore_ascii_case(at) && result.eq_ignore_ascii_case(end),
            (Self::Encounter(wanted), Done::Encounter(kind)) => wanted.eq_ignore_ascii_case(kind),
            (Self::AnyFactionMission, Done::FactionMission { .. })
            | (Self::CampBuilt, Done::CampBuilt)
            | (Self::CampRespawn, Done::CampRespawn)
            | (Self::Repair, Done::Repaired)
            | (Self::Emote, Done::Emote)
            | (Self::Revive, Done::Revived)
            | (Self::Duel, Done::Duel)
            | (Self::Supplies, Done::Supplies)
            | (Self::ControlPoint, Done::ControlPoint)
            | (Self::MinutePlayed, Done::MinutePlayed)
            | (Self::FishCaught, Done::FishCaught)
            | (Self::FishLost, Done::FishLost)
            | (Self::FishLength, Done::FishLength)
            | (Self::FishWeight, Done::FishWeight) => true,
            _ => false,
        }
    }
}

/// What one meta achievement measures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MetaKind {
    /// `CategoryKills` and `TotalKills`: kills of mobs with every one of `categories` (none for
    /// any mob), on the `pvp` and `group` sides, for `faction` (`None` for any).
    Kills {
        /// `VitalsCategories`, lowercase.
        categories: Vec<String>,
        /// `IsPvP`.
        pvp: Side,
        /// `InGroup`.
        group: Side,
        /// `FactionType` unless `Any`.
        faction: Option<String>,
    },
    /// `CharacterLevel`: the zero-based level.
    CharacterLevel,
    /// `CategoricalProgression`: the rank of the categorical progression.
    Progression(String),
    /// `RankTableIdProgressionAny`: the highest rank of the progressions on the rank table.
    RankTableAny(String),
    /// `MetaAchievementCount`: the meta achievements completed.
    MetaAchievementCount,
    /// `TitleCount`: the titles earned.
    TitleCount,
    /// `BinaryAchievement`: 1 once every one of the achievements is set.
    Achievements(Vec<String>),
    /// `AchievementCategoryCount`: the set achievements of the `AchievementData` category.
    AchievementCategory(String),
    /// `QuestTotal`: the objectives done.
    QuestTotal,
    /// `QuestArc`: 1 once every objective whose `QuestArcTag` is the tag is done.
    QuestArc(String),
    /// `Gathering`: gathers of the tradeskill.
    Gathering(String),
    /// `PlayerDeath`: deaths.
    Deaths,
    /// A deed counted each time.
    Count(Deed),
    /// `GearScoreProgression`: the highest gear score of an item it had.
    BestGearScore,
    /// `PoiChartedCount`: the places of interest charted, of this territory or of all.
    Charted(Option<u32>),
    /// `PoiChartedCountElite`: those of them that are elite.
    ChartedElite,
    /// `SettlementDiscovered`: 1 once it was in the settlement of this territory id.
    Settlement(u32),
    /// `LorePages`: the lore pages found of this topic (`LoreID`).
    LorePages(String),
    /// `HousesOwned`: the houses owned.
    HousesOwned,
    /// `TradeskillsAll`: the lowest rank of all tradeskills.
    AllTradeskills,
    /// A measure of a system this server does not run (the `Type`): never progresses.
    Untracked(String),
}

impl MetaKind {
    /// Whether its progress is a counter kept per player (kills, gathers, deaths); else it is
    /// measured from the player's state.
    pub const fn counted(&self) -> bool {
        matches!(
            self,
            Self::Kills { .. }
                | Self::Gathering(_)
                | Self::Deaths
                | Self::Count(_)
                | Self::BestGearScore
        )
    }

    /// Whether the kill `kill` counts for it.
    pub fn counts_kill(&self, kill: KillOf<'_>) -> bool {
        let Self::Kills {
            categories: wanted,
            pvp,
            group,
            faction,
        } = self
        else {
            return false;
        };
        pvp.allows(kill.player)
            && group.allows(kill.grouped)
            && faction.as_deref().is_none_or(|wanted| {
                kill.faction
                    .is_some_and(|faction| faction.eq_ignore_ascii_case(wanted))
            })
            && wanted.iter().all(|wanted| {
                kill.categories
                    .iter()
                    .any(|category| category.eq_ignore_ascii_case(wanted))
            })
    }
}

/// A kill, as the meta achievements see it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KillOf<'a> {
    /// The mob's categories (any case); none for a player.
    pub categories: &'a [String],
    /// The dead one is a player.
    pub player: bool,
    /// The killer is in a group.
    pub grouped: bool,
    /// The dead player's faction.
    pub faction: Option<&'a str>,
}

/// One meta achievement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetaRule {
    /// `MetaAchievementId`.
    pub id: String,
    /// The CRC-32 of the lowercase id: its id on the wire.
    pub crc: u32,
    /// The CRC-32 of the lowercase `UIDisplayCategory`: its window tab.
    pub category: u32,
    /// `Total`: the progress that completes it.
    pub total: u32,
    /// The lowercase key of its counter: its `ProgressId`, else its `ProgressIdParent`, else
    /// its id.
    pub counter: String,
    /// What it measures (a later tier measures what its first tier does).
    pub kind: MetaKind,
    /// Whether the player hears of it at 75 % too (`NotificationVerbosity`).
    pub notify_three_quarters: bool,
    /// `PredecessorMetaAchievementIds`: those to complete first.
    pub predecessors: Vec<String>,
    /// `HideFromUI`: the window does not show it.
    pub hidden: bool,
}

/// One `MetaAchievementData` row as [`MetaAchievementRules::build`] takes it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MetaRow<'a> {
    /// `MetaAchievementId`.
    pub id: &'a str,
    /// `Type`.
    pub kind: &'a str,
    /// `UIDisplayCategory`.
    pub category: &'a str,
    /// `Total`.
    pub total: Option<i64>,
    /// `ProgressId`.
    pub progress_id: Option<&'a str>,
    /// `ProgressIdParent`.
    pub progress_parent: Option<&'a str>,
    /// `NotificationVerbosity`.
    pub verbosity: &'a str,
    /// `PredecessorMetaAchievementIds`.
    pub predecessors: Option<&'a str>,
    /// `HideFromUI`.
    pub hidden: bool,
    /// `VitalsCategories`.
    pub vitals_categories: Option<&'a str>,
    /// `IsPvP`.
    pub is_pvp: Option<&'a str>,
    /// `InGroup`.
    pub in_group: Option<&'a str>,
    /// `FactionType`.
    pub faction: Option<&'a str>,
    /// `CategoricalProgression`.
    pub progression: Option<&'a str>,
    /// `RankTableId`.
    pub rank_table: Option<&'a str>,
    /// `AchievementsId`.
    pub achievements: Option<&'a str>,
    /// `AchievementCategory`.
    pub achievement_category: Option<&'a str>,
    /// `QuestGroupTag`.
    pub quest_group: Option<&'a str>,
    /// `TradeskillType`.
    pub tradeskill: Option<&'a str>,
    /// `MissionGoalType`.
    pub mission_goal: Option<&'a str>,
    /// `TerritoryID`.
    pub territory: Option<i64>,
    /// `ItemClass`.
    pub item_class: Option<&'a str>,
    /// `GameEventType`.
    pub event_type: Option<&'a str>,
    /// `GameModeId`.
    pub game_mode: Option<&'a str>,
    /// `GameModeResult`.
    pub mode_result: Option<&'a str>,
    /// `LorePagesTopicIds`.
    pub lore_topic: Option<&'a str>,
    /// `TrueFalse`: which of its two measures a fishing row has.
    pub true_false: bool,
}

/// Every meta achievement of the game data, with the objectives of each quest arc and the
/// achievements of each achievement category.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetaAchievementRules {
    rules: Vec<MetaRule>,
    by_id: HashMap<String, usize>,
    /// The objective ids of each lowercase `QuestArcTag`.
    arcs: HashMap<String, Vec<String>>,
    /// The achievement ids of each lowercase `AchievementData` category.
    achievement_categories: HashMap<String, Vec<String>>,
    /// The achievements of the lore pages of each lowercase topic (`LoreID`).
    lore_topics: HashMap<String, Vec<String>>,
}

impl MetaAchievementRules {
    /// The meta achievements of `tables`.
    pub fn from_tables(tables: &Tables) -> Self {
        let rows = tables
            .meta_achievement_data
            .iter()
            .flat_map(|table| &table.rows)
            .map(|row| MetaRow {
                id: &row.meta_achievement_id,
                kind: &row.r#type,
                category: &row.ui_display_category,
                total: row.total,
                progress_id: row.progress_id.as_deref(),
                progress_parent: row.progress_id_parent.as_deref(),
                verbosity: &row.notification_verbosity,
                predecessors: row.predecessor_meta_achievement_ids.as_deref(),
                hidden: row.hide_from_ui.unwrap_or_default(),
                vitals_categories: row.vitals_categories.as_deref(),
                is_pvp: row.is_pvp.as_deref(),
                in_group: row.in_group.as_deref(),
                faction: row.faction_type.as_deref(),
                progression: row.categorical_progression.as_deref(),
                rank_table: row.rank_table_id.as_deref(),
                achievements: row.achievements_id.as_deref(),
                achievement_category: row.achievement_category.as_deref(),
                quest_group: row.quest_group_tag.as_deref(),
                tradeskill: row.tradeskill_type.as_deref(),
                mission_goal: row.mission_goal_type.as_deref(),
                territory: row.territory_id,
                item_class: row.item_class.as_deref(),
                event_type: row.game_event_type.as_deref(),
                game_mode: row.game_mode_id.as_deref(),
                mode_result: row.game_mode_result.as_deref(),
                lore_topic: row.lore_pages_topic_ids.as_deref(),
                true_false: row.true_false.unwrap_or_default(),
            });
        let arcs = tables
            .objectives
            .iter()
            .flat_map(|table| &table.rows)
            .filter_map(|row| Some((row.quest_arc_tag.as_deref()?, row.objective_id.as_str())));
        let achievements = tables
            .achievement_data
            .iter()
            .flat_map(|table| &table.rows)
            .filter_map(|row| Some((row.category.as_deref()?, row.achievement_id.as_str())));
        Self::build(rows, arcs, achievements).with_lore_topics(crate::lore::pages_by_topic(tables))
    }

    /// The same with the achievements of the lore pages of each topic. A `LorePages` row has no
    /// `Total`: it asks for every page of its topic (Inferred: "Recover {number} lore pages.",
    /// and none of the 17 rows gives a number).
    #[must_use]
    pub fn with_lore_topics(
        mut self,
        topics: impl IntoIterator<Item = (String, Vec<String>)>,
    ) -> Self {
        self.lore_topics = topics
            .into_iter()
            .map(|(topic, pages)| (topic.to_lowercase(), pages))
            .collect();
        for rule in &mut self.rules {
            if let MetaKind::LorePages(topic) = &rule.kind
                && let Some(pages) = self.lore_topics.get(&topic.to_lowercase())
                && let Ok(pages) = u32::try_from(pages.len())
                && pages > 0
            {
                rule.total = pages;
            }
        }
        self
    }

    /// The achievements of the lore pages of topic `topic`, in any case.
    pub fn lore_pages(&self, topic: &str) -> &[String] {
        self.lore_topics
            .get(&topic.to_lowercase())
            .map_or(&[], Vec::as_slice)
    }

    /// The rules of `rows`, the quest `arcs` (`QuestArcTag`, objective id) and the
    /// `achievements` (category, achievement id). The first row of an id wins.
    pub fn build<'a>(
        rows: impl IntoIterator<Item = MetaRow<'a>>,
        arcs: impl IntoIterator<Item = (&'a str, &'a str)>,
        achievements: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Self {
        let rows: Vec<MetaRow<'a>> = rows.into_iter().collect();
        // The first tier of each counter, whose filters the later tiers take.
        let heads: HashMap<String, &MetaRow<'a>> = rows
            .iter()
            .filter_map(|row| Some((present(row.progress_id)?.to_lowercase(), row)))
            .collect();
        let mut rules = Self::default();
        for row in &rows {
            let key = row.id.to_lowercase();
            if rules.by_id.contains_key(&key) {
                continue;
            }
            let counter = present(row.progress_id)
                .or_else(|| present(row.progress_parent))
                .map_or_else(|| key.clone(), str::to_lowercase);
            let head = heads.get(&counter).copied().unwrap_or(row);
            let index = rules.rules.len();
            rules.rules.push(MetaRule {
                id: row.id.to_owned(),
                crc: lowercase_crc32(row.id),
                category: lowercase_crc32(row.category),
                total: row
                    .total
                    .and_then(|total| u32::try_from(total).ok())
                    .unwrap_or(ONE_EVENT),
                counter,
                kind: kind_of(head),
                notify_three_quarters: row.verbosity == THREE_QUARTERS_VERBOSITY,
                predecessors: list(row.predecessors),
                hidden: row.hidden,
            });
            rules.by_id.insert(key, index);
        }
        for (tag, objective) in arcs {
            rules
                .arcs
                .entry(tag.to_lowercase())
                .or_default()
                .push(objective.to_owned());
        }
        for (category, achievement) in achievements {
            rules
                .achievement_categories
                .entry(category.to_lowercase())
                .or_default()
                .push(achievement.to_owned());
        }
        rules
    }

    /// Every meta achievement, in sheet order.
    pub fn rules(&self) -> &[MetaRule] {
        &self.rules
    }

    /// The meta achievement `id` (any case).
    pub fn rule(&self, id: &str) -> Option<&MetaRule> {
        self.by_id
            .get(&id.to_lowercase())
            .map(|index| &self.rules[*index])
    }

    /// The meta achievements of the window tab `category` (CRC-32 of the lowercase
    /// `UIDisplayCategory`), by ascending wire id (retail order of a 3800 answer).
    pub fn in_category(&self, category: u32) -> Vec<&MetaRule> {
        let mut rules: Vec<&MetaRule> = self
            .rules
            .iter()
            .filter(|rule| rule.category == category)
            .collect();
        rules.sort_by_key(|rule| rule.crc);
        rules
    }

    /// The objective ids of the quest arc `tag` (any case).
    pub fn arc_objectives(&self, tag: &str) -> &[String] {
        self.arcs
            .get(&tag.to_lowercase())
            .map_or(&[], Vec::as_slice)
    }

    /// The achievement ids of the `AchievementData` category `category` (any case).
    pub fn category_achievements(&self, category: &str) -> &[String] {
        self.achievement_categories
            .get(&category.to_lowercase())
            .map_or(&[], Vec::as_slice)
    }
}

/// What the first tier `row` of a counter measures.
fn kind_of(row: &MetaRow<'_>) -> MetaKind {
    let text = |cell: Option<&str>| present(cell).map(str::to_owned);
    match row.kind {
        types::CATEGORY_KILLS | types::TOTAL_KILLS => MetaKind::Kills {
            categories: list(row.vitals_categories)
                .into_iter()
                .map(|category| category.to_lowercase())
                .collect(),
            pvp: Side::of(row.is_pvp),
            group: Side::of(row.in_group),
            faction: present(row.faction)
                .filter(|faction| !faction.eq_ignore_ascii_case(ANY_FACTION))
                .map(str::to_owned),
        },
        types::CHARACTER_LEVEL => MetaKind::CharacterLevel,
        types::CATEGORICAL_PROGRESSION => {
            text(row.progression).map_or_else(|| untracked(row), MetaKind::Progression)
        }
        types::RANK_TABLE_ANY => {
            text(row.rank_table).map_or_else(|| untracked(row), MetaKind::RankTableAny)
        }
        types::META_ACHIEVEMENT_COUNT => MetaKind::MetaAchievementCount,
        types::TITLE_COUNT => MetaKind::TitleCount,
        types::BINARY_ACHIEVEMENT => MetaKind::Achievements(list(row.achievements)),
        types::ACHIEVEMENT_CATEGORY_COUNT => text(row.achievement_category)
            .map_or_else(|| untracked(row), MetaKind::AchievementCategory),
        types::QUEST_TOTAL => MetaKind::QuestTotal,
        types::QUEST_ARC => {
            text(row.quest_group).map_or_else(|| untracked(row), MetaKind::QuestArc)
        }
        types::GATHERING => {
            text(row.tradeskill).map_or_else(|| untracked(row), MetaKind::Gathering)
        }
        types::PLAYER_DEATH => MetaKind::Deaths,
        types::FACTION_MISSIONS => MetaKind::Count(Deed::FactionMission {
            goal: text(row.mission_goal),
            territory: territory_of(row),
            pvp: Side::of(row.is_pvp),
        }),
        types::COMPLETED_FACTION_MISSIONS => MetaKind::Count(Deed::AnyFactionMission),
        types::CRAFT_OR_REFINING => text(row.tradeskill)
            .map_or_else(|| untracked(row), |id| MetaKind::Count(Deed::Craft(id))),
        types::NAMED_WEAPON_COUNT | types::FIRST_NAMED_WEAPON => {
            MetaKind::Count(Deed::NamedWeapon(text(row.item_class)))
        }
        types::CAMP_CRAFTING => MetaKind::Count(Deed::CampCraft),
        types::CAMP_CREATED => MetaKind::Count(Deed::CampBuilt),
        types::RESPAWN => MetaKind::Count(Deed::CampRespawn),
        types::REPAIRS => MetaKind::Count(Deed::Repair),
        types::EMOTE_COUNT => MetaKind::Count(Deed::Emote),
        types::ALLY_REVIVAL => MetaKind::Count(Deed::Revive),
        types::DUEL_PARTICIPATION => MetaKind::Count(Deed::Duel),
        types::SUPPLIES_LOOTED => MetaKind::Count(Deed::Supplies),
        types::CONTROL_POINT_CAPTURES => MetaKind::Count(Deed::ControlPoint),
        types::PLAYED_TIME => MetaKind::Count(Deed::MinutePlayed),
        types::GAME_MODE_RESULTS => match (text(row.game_mode), text(row.mode_result)) {
            (Some(mode), Some(result)) => MetaKind::Count(Deed::ModeResult { mode, result }),
            _ => untracked(row),
        },
        types::ENCOUNTER_COMPLETED => text(row.event_type).map_or_else(
            || untracked(row),
            |kind| MetaKind::Count(Deed::Encounter(kind)),
        ),
        types::GEAR_SCORE_PROGRESSION => MetaKind::BestGearScore,
        types::POI_CHARTED_COUNT => MetaKind::Charted(territory_of(row)),
        types::POI_CHARTED_COUNT_ELITE => MetaKind::ChartedElite,
        types::SETTLEMENT_DISCOVERED => {
            territory_of(row).map_or_else(|| untracked(row), MetaKind::Settlement)
        }
        types::LORE_PAGES => {
            text(row.lore_topic).map_or_else(|| untracked(row), MetaKind::LorePages)
        }
        types::HOUSES_OWNED => MetaKind::HousesOwned,
        types::TRADESKILLS_ALL => MetaKind::AllTradeskills,
        // Observed, content bundle 25810808: `Fishing_CaughtTotal1` and `Fishing_ByLength1` have
        // `TrueFalse`, `Fishing_LostFish` and `Fishing_ByWeight1` do not.
        types::FISH_CAUGHT if row.true_false => MetaKind::Count(Deed::FishCaught),
        types::FISH_CAUGHT => MetaKind::Count(Deed::FishLost),
        types::FISH_LENGTH_OR_WEIGHT if row.true_false => MetaKind::Count(Deed::FishLength),
        types::FISH_LENGTH_OR_WEIGHT => MetaKind::Count(Deed::FishWeight),
        _ => untracked(row),
    }
}

/// The `TerritoryID` of `row`.
fn territory_of(row: &MetaRow<'_>) -> Option<u32> {
    row.territory.and_then(|id| u32::try_from(id).ok())
}

fn untracked(row: &MetaRow<'_>) -> MetaKind {
    MetaKind::Untracked(row.kind.to_owned())
}

/// A cell with text, trimmed.
fn present(cell: Option<&str>) -> Option<&str> {
    cell.map(str::trim).filter(|cell| !cell.is_empty())
}

/// The ids of a comma-separated cell.
fn list(cell: Option<&str>) -> Vec<String> {
    present(cell)
        .map(|cell| {
            cell.split(LIST_SEPARATOR)
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `Places_Discovered`, the tab of retail's first 3794 (menus-linux 2026-09-12).
    const PLACES_TAB: u32 = 0xa5aa_3c61;
    /// `POIVisitedCount1`, one of its meta achievements.
    const POI_1: u32 = 0x39a2_2307;

    fn rows() -> Vec<MetaRow<'static>> {
        vec![
            MetaRow {
                id: "PvE_FamilyKills_Corrupted1",
                kind: "CategoryKills",
                category: "Enemies_By_Type",
                total: Some(250),
                progress_id: Some("PvE_FamilyKills_Corrupted"),
                verbosity: "OneHundred",
                vitals_categories: Some("Named,Corrupted"),
                is_pvp: Some("NO"),
                in_group: Some("ANY"),
                ..MetaRow::default()
            },
            MetaRow {
                id: "PvE_FamilyKills_Corrupted2",
                kind: "CategoryKills",
                category: "Enemies_By_Type",
                total: Some(1_000),
                progress_parent: Some("PvE_FamilyKills_Corrupted"),
                verbosity: "SeventyFiveOneHundred",
                ..MetaRow::default()
            },
            MetaRow {
                id: "PvE_KillsWhileInGroup1",
                kind: "TotalKills",
                category: "PvE_Kill_Counts",
                total: Some(100),
                progress_id: Some("PvE_KillsWhileInGroup"),
                verbosity: "OneHundred",
                is_pvp: Some("NO"),
                in_group: Some("YES"),
                faction: Some("Any"),
                ..MetaRow::default()
            },
            MetaRow {
                id: "POIVisitedCount1",
                kind: "PoiChartedCount",
                category: "Places_Discovered",
                total: Some(25),
                verbosity: "OneHundred",
                ..MetaRow::default()
            },
            MetaRow {
                id: "CharacterProgression2",
                kind: "CharacterLevel",
                category: "Overall",
                total: Some(19),
                verbosity: "OneHundred",
                predecessors: Some("CharacterProgression1"),
                ..MetaRow::default()
            },
            MetaRow {
                id: "QuestArc_FishTraining",
                kind: "QuestArc",
                category: "Territory_Stories",
                total: Some(1),
                verbosity: "OneHundred",
                quest_group: Some("FishingQuestsArc"),
                ..MetaRow::default()
            },
            MetaRow {
                id: "Lore_Brimstone_AncientGlyphs",
                kind: "BinaryAchievement",
                category: "Lore_Pages",
                verbosity: "OneHundred",
                achievements: Some("Lore_A, Lore_B"),
                ..MetaRow::default()
            },
            MetaRow {
                id: "POIVisitedCount1",
                kind: "Duplicate",
                category: "Other",
                verbosity: "OneHundred",
                ..MetaRow::default()
            },
        ]
    }

    fn rules() -> MetaAchievementRules {
        MetaAchievementRules::build(
            rows(),
            [
                ("FishingQuestsArc", "C91_FQ_01_UnpathedWaters"),
                ("FishingQuestsArc", "C91_FQ_08_FisherKing"),
            ],
            [("Recipe", "Recipe_A")],
        )
    }

    /// A solo kill of a mob of `categories`.
    fn of(categories: &[String]) -> KillOf<'_> {
        KillOf {
            categories,
            ..KillOf::default()
        }
    }

    #[test]
    fn a_fishing_row_measures_what_its_true_false_says() {
        let kind = |kind, true_false| {
            kind_of(&MetaRow {
                kind,
                true_false,
                ..MetaRow::default()
            })
        };
        assert_eq!(kind("FishCaught", true), MetaKind::Count(Deed::FishCaught));
        assert_eq!(kind("FishCaught", false), MetaKind::Count(Deed::FishLost));
        let measure = "FishLengthOrWeight";
        assert_eq!(kind(measure, true), MetaKind::Count(Deed::FishLength));
        assert_eq!(kind(measure, false), MetaKind::Count(Deed::FishWeight));
        assert!(Deed::FishLost.counts(Done::FishLost));
        assert!(!Deed::FishLost.counts(Done::FishCaught));
    }

    #[test]
    fn later_tiers_count_on_the_first_tiers_counter_and_filters() {
        let rules = rules();
        let second = rules.rule("pve_familykills_corrupted2").expect("tier 2");
        assert_eq!(second.counter, "pve_familykills_corrupted");
        assert_eq!(second.total, 1_000);
        assert!(second.notify_three_quarters);
        let named_corrupted = [
            "Hostile".to_owned(),
            "Named".to_owned(),
            "Corrupted".to_owned(),
        ];
        assert!(second.kind.counts_kill(of(&named_corrupted)));
        assert!(
            second
                .kind
                .counts_kill(of(&["CORRUPTED".to_owned(), "named".to_owned()]))
        );
        assert!(
            !second.kind.counts_kill(of(&["Corrupted".to_owned()])),
            "not named"
        );
        assert!(second.kind.counted());
        let grouped = rules.rule("PvE_KillsWhileInGroup1").expect("group");
        assert!(
            !grouped.kind.counts_kill(of(&named_corrupted)),
            "a solo kill is no kill in a group"
        );
        assert!(grouped.kind.counts_kill(KillOf {
            grouped: true,
            ..of(&named_corrupted)
        }));
        assert_eq!(
            rules
                .rule("CharacterProgression2")
                .map(|rule| &rule.predecessors),
            Some(&vec!["CharacterProgression1".to_owned()])
        );
        assert_eq!(
            rules
                .rule("CharacterProgression2")
                .map(|rule| &rule.counter),
            Some(&"characterprogression2".to_owned())
        );
    }

    #[test]
    fn rows_name_their_kind_and_tab() {
        let rules = rules();
        assert_eq!(rules.rules().len(), 7, "the first row of an id wins");
        let poi = rules
            .rules()
            .iter()
            .find(|rule| rule.crc == POI_1)
            .expect("poi");
        assert_eq!(poi.kind, MetaKind::Charted(None));
        assert_eq!(poi.category, PLACES_TAB);
        assert_eq!(rules.in_category(PLACES_TAB).len(), 1);
        let glyphs = rules.rule("Lore_Brimstone_AncientGlyphs").expect("binary");
        assert_eq!(glyphs.total, ONE_EVENT);
        assert_eq!(
            glyphs.kind,
            MetaKind::Achievements(vec!["Lore_A".to_owned(), "Lore_B".to_owned()])
        );
        assert_eq!(rules.arc_objectives("fishingquestsarc").len(), 2);
        assert_eq!(
            rules.category_achievements("RECIPE"),
            ["Recipe_A".to_owned()]
        );
        assert!(rules.category_achievements("none").is_empty());
        assert_eq!(
            rules.rule("QuestArc_FishTraining").map(|rule| &rule.kind),
            Some(&MetaKind::QuestArc("FishingQuestsArc".to_owned()))
        );
    }

    #[test]
    fn deeds_count_what_their_rows_name() {
        let rules = MetaAchievementRules::build(
            [
                MetaRow {
                    id: "PVP_Windsward1",
                    kind: "FactionMissions",
                    territory: Some(6),
                    is_pvp: Some("YES"),
                    ..MetaRow::default()
                },
                MetaRow {
                    id: "Hunt1",
                    kind: "FactionMissions",
                    mission_goal: Some("Hunt"),
                    is_pvp: Some("NO"),
                    ..MetaRow::default()
                },
                MetaRow {
                    id: "Bow1",
                    kind: "FirstNamedWeapon",
                    item_class: Some("bow"),
                    ..MetaRow::default()
                },
                MetaRow {
                    id: "Lore_Windsward",
                    kind: "LorePages",
                    lore_topic: Some("Topic_06"),
                    ..MetaRow::default()
                },
                MetaRow {
                    id: "Tanks",
                    kind: "SiegeWarWins",
                    ..MetaRow::default()
                },
            ],
            [],
            [],
        )
        .with_lore_topics([(
            "topic_06".to_owned(),
            vec!["Page_A".to_owned(), "Page_B".to_owned()],
        )]);
        let counts = |id: &str, done| match &rules.rule(id).expect("rule").kind {
            MetaKind::Count(deed) => deed.counts(done),
            _ => false,
        };
        let mission = |goal, territory, pvp| Done::FactionMission {
            goal,
            territory: Some(territory),
            pvp,
        };
        assert!(counts("PVP_Windsward1", mission("control", 6, true)));
        assert!(!counts("PVP_Windsward1", mission("control", 6, false)));
        assert!(!counts("PVP_Windsward1", mission("control", 7, true)));
        assert!(counts("Hunt1", mission("hunt", 7, false)));
        assert!(!counts("Hunt1", mission("loot", 7, false)));
        let bow = ["Weapon".to_owned(), "Bow".to_owned()];
        let made = |named_weapon| Done::Crafted {
            tradeskill: Some("Weaponsmithing"),
            named_weapon,
            camp: false,
        };
        assert!(counts("Bow1", made(Some(&bow))));
        assert!(!counts("Bow1", made(None)), "not a named one");
        assert_eq!(rules.rule("Lore_Windsward").map(|rule| rule.total), Some(2));
        assert_eq!(rules.lore_pages("TOPIC_06").len(), 2);
        assert_eq!(
            rules.rule("Tanks").map(|rule| &rule.kind),
            Some(&MetaKind::Untracked("SiegeWarWins".to_owned()))
        );
    }

    #[test]
    fn sides_follow_their_cells() {
        assert!(Side::of(Some("YES")).allows(true));
        assert!(!Side::of(Some("YES")).allows(false));
        assert!(Side::of(Some("ANY")).allows(false));
        assert!(Side::of(None).allows(false));
        assert!(!Side::of(Some("NO")).allows(true));
    }
}
