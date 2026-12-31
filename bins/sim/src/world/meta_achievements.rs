// SPDX-License-Identifier: AGPL-3.0-or-later
//! A player's meta achievements, the achievements window (progression note, section 8): the
//! counters its kills, gathers and deaths raise, the completed meta achievements in completion
//! order, and the client's calls of the window: the summary (3092, answered by 1679), a tab's
//! progress (3794, answered by 3800), the waiting rewards (843, answered by 3802) and their
//! clearing (3227, answered with an empty 3802). A completion goes to the client as a 331
//! notice, and so does 75 % of a meta achievement whose `NotificationVerbosity` asks for it.
//!
//! What a meta achievement measures comes from `MetaAchievementData` ([`MetaKind`]): kills,
//! gathers and deaths are counted here; the level, the categorical progression ranks, the
//! achievements, the done quests, the titles and the completed meta achievements are read from
//! the player. A measure of a system this server does not run never progresses.
//!
//! The same check finds the titles a player earned in play ([`TitleNews`]).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use bevy_ecs::entity::Entity;
use nw_bus::ConnectionRef;
use nw_content::meta_achievements::{
    Deed, Done, FISH_MEASURE_STEPS, KillOf, MINUTES_PER_HOUR, MetaKind, MetaRule,
};
use nw_content::progression::WEAPON_MASTERY_RANK_TABLE;
use nw_messages::social::SocialFacet;
use nw_messages::{
    FacetHeader, MetaAchievementProgressMsg, MetaAchievementRequest, MetaAchievementSummaryMsg,
    MetaProgress, MetaProgressChangedMsg, PendingMetaAchievementsMsg, ServerMessage,
};

use super::social::{EarnedTitles, TitleNews};
use super::{Player, SimWorld, send_now};
use crate::player_content::PlayerContent;

/// How many of the latest completions a summary lists (Observed: two in all 9 retail summaries).
const LATEST_SHOWN: usize = 2;
/// How many meta achievements nearest completion a summary lists at most (Observed: two in four
/// sessions, none in two).
const NEAREST_SHOWN: usize = 2;
/// A meta achievement is near completion from three quarters of its total: the
/// `SeventyFiveOneHundred` notice threshold (Inferred: the six retail entries were at 82 % to
/// 97 %, and a character with 214 completed had none).
const NEAR_NUMERATOR: u64 = 3;
const NEAR_DENOMINATOR: u64 = 4;

/// What a player did that a meta achievement counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MetaEvent<'a> {
    /// It killed a mob or a player.
    Kill(KillOf<'a>),
    /// It gathered with `tradeskill`.
    Gathered {
        /// The gatherable's `Tradeskill`.
        tradeskill: &'a str,
    },
    /// It died.
    Died,
    /// It did this, so many times.
    Did(Done<'a>, u64),
}

/// The time that counts as a minute played, ms.
const MINUTE_MS: u64 = 60_000;

/// The places a player charted and the lore pages it found, counted once per version of its
/// achievements: the many rows that ask for them would each look every achievement up again.
#[derive(Debug, Clone, Default, PartialEq)]
struct Explored {
    /// The achievement version it was counted at.
    version: u64,
    /// The charted places of each territory.
    charted: BTreeMap<u32, u64>,
    /// Every charted place.
    charted_all: u64,
    /// The elite ones of them.
    elite: u64,
    /// The lore pages found, by lowercase topic.
    lore: BTreeMap<String, u64>,
}

/// What the player's meta achievements were last checked against: its level, the version of
/// its categorical progressions, its achievements, its done quests, its houses and the towns it
/// was in.
type Fingerprint = (u32, u64, u64, usize, usize, usize);

/// A player's meta achievements.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct MetaState {
    /// The counters, by lowercase counter key.
    counters: BTreeMap<String, u64>,
    /// The completed meta achievements in completion order, each with whether its reward (a
    /// title) waits for the player to see it.
    completed: Vec<(String, bool)>,
    /// The meta achievements whose 75 % notice went out (this session).
    near_noticed: BTreeSet<String>,
    /// The state the meta achievements were last checked against; `None` checks at the next
    /// tick.
    checked: Option<Fingerprint>,
    /// The titles earned up to the last check; `None` before the first check of this session,
    /// which announces none (`javelin.suppress-player-title-notification-during-initialization`).
    titles: Option<Vec<u32>>,
    /// The places and lore pages found; `None` before the first check.
    explored: Option<Explored>,
    /// The gear version its best gear score was last looked up at.
    gear_seen: Option<u64>,
    /// When the minute it plays now started.
    minute_from_ms: Option<u64>,
    /// The emote its last input asked for.
    emote: Option<u32>,
}

impl MetaState {
    /// The state of the saved `counters` and `completed`.
    pub(super) fn of(counters: &BTreeMap<String, u64>, completed: &[(String, bool)]) -> Self {
        Self {
            counters: counters.clone(),
            completed: completed.to_vec(),
            ..Self::default()
        }
    }

    /// The counters, as a save or a handoff carries them.
    pub(super) fn carried_counters(&self) -> BTreeMap<String, u64> {
        self.counters.clone()
    }

    /// The completed meta achievements, as a save or a handoff carries them.
    pub(super) fn carried_completed(&self) -> Vec<(String, bool)> {
        self.completed.clone()
    }

    /// Whether meta achievement `id` (any case) is completed.
    pub(super) fn is_completed(&self, id: &str) -> bool {
        self.completed
            .iter()
            .any(|(done, _)| done.eq_ignore_ascii_case(id))
    }

    /// Raises the counter of each meta achievement that `event` counts for, once per counter.
    fn count(&mut self, rules: &[MetaRule], event: MetaEvent<'_>) {
        let times = match event {
            MetaEvent::Did(_, times) => times,
            _ => ONCE,
        };
        let keys: BTreeSet<&str> = rules
            .iter()
            .filter(|rule| match (event, &rule.kind) {
                (MetaEvent::Kill(kill), kind) => kind.counts_kill(kill),
                (MetaEvent::Did(done, _), MetaKind::Count(deed)) => deed.counts(done),
                (MetaEvent::Gathered { tradeskill }, MetaKind::Gathering(wanted)) => {
                    wanted.eq_ignore_ascii_case(tradeskill)
                }
                (MetaEvent::Died, MetaKind::Deaths) => true,
                _ => false,
            })
            .map(|rule| rule.counter.as_str())
            .collect();
        if keys.is_empty() || times == 0 {
            return;
        }
        for key in keys {
            let counter = self.counters.entry(key.to_owned()).or_default();
            *counter = counter.saturating_add(times);
        }
        self.checked = None;
    }

    /// Its best item has gear score `gear_score` now: the counters of the gear score keep the
    /// highest.
    fn had_gear_score(&mut self, rules: &[MetaRule], gear_score: u64) {
        for rule in rules
            .iter()
            .filter(|rule| rule.kind == MetaKind::BestGearScore)
        {
            if self
                .counters
                .get(&rule.counter)
                .copied()
                .unwrap_or_default()
                < gear_score
            {
                self.counters.insert(rule.counter.clone(), gear_score);
                self.checked = None;
            }
        }
    }

    /// The ids of the completed meta achievements whose reward waits.
    fn pending(&self) -> impl Iterator<Item = &str> {
        self.completed
            .iter()
            .filter(|(_, pending)| *pending)
            .map(|(id, _)| id.as_str())
    }
}

impl SimWorld {
    /// Player `entity` did `event`: the meta achievements that count it progress, and the next
    /// tick checks them.
    pub(super) fn meta_event(&mut self, entity: Entity, event: MetaEvent<'_>) {
        let content = Arc::clone(&self.content);
        if let Some(mut player) = self.world.get_mut::<Player>(entity) {
            player.meta.count(content.meta_achievements.rules(), event);
        }
    }

    /// Player `number` did `done`, `times` times ([`Self::meta_event`]).
    pub(super) fn player_did(&mut self, number: u64, done: Done<'_>, times: u64) {
        if let Some(entity) = self.player_by_number(number) {
            self.meta_event(entity, MetaEvent::Did(done, times));
        }
    }

    /// The input of player `entity` asks for emote `emote` (`None`: for none). The records of an
    /// emote come in more than one input, so an emote counts when the input before had none.
    pub(super) fn emote_input(&mut self, entity: Entity, emote: Option<u32>) {
        let Some(mut player) = self.world.get_mut::<Player>(entity) else {
            return;
        };
        if player.meta.emote == emote {
            return;
        }
        let starts = emote.is_some();
        player.meta.emote = emote;
        if starts {
            self.meta_event(entity, MetaEvent::Did(Done::Emote, ONCE));
        }
    }

    /// Checks the meta achievements of every player in the world whose state changed since
    /// the last check: a completion is kept and noticed (331), and so is the 75 % of one that
    /// asks for it. Then the titles that change earned wait for [`Self::take_title_news`].
    pub(super) fn tick_meta_achievements(&mut self) {
        let content = Arc::clone(&self.content);
        let rules = content.meta_achievements.rules();
        let mut notices: Vec<(ConnectionRef, ServerMessage)> = Vec::new();
        let now_ms = self.server_ms;
        let mut query = self.world.query::<&mut Player>();
        for mut player in query.iter_mut(&mut self.world) {
            if !player.own_card_sent {
                continue;
            }
            let minute_from_ms = *player.meta.minute_from_ms.get_or_insert(now_ms);
            let minutes = now_ms.saturating_sub(minute_from_ms) / MINUTE_MS;
            if minutes > 0 {
                player.meta.minute_from_ms = Some(minute_from_ms + minutes * MINUTE_MS);
                player
                    .meta
                    .count(rules, MetaEvent::Did(Done::MinutePlayed, minutes));
            }
            let gear_version = player.gear.as_ref().map(super::gear::Gear::version);
            if player.meta.gear_seen != gear_version {
                player.meta.gear_seen = gear_version;
                let best = player.gear.as_ref().map_or(0, |gear| {
                    gear.best_gear_score(|item| {
                        content
                            .item_rolls
                            .item(item)
                            .is_some_and(|row| row.durability > 0)
                    })
                });
                player.meta.had_gear_score(rules, u64::from(best));
            }
            let fingerprint = fingerprint(&content, &player);
            if player.meta.checked == Some(fingerprint) {
                continue;
            }
            let held = player.meta.completed.len();
            let entries = check(&content, &self.achievement_rules, &mut player, rules);
            if player
                .meta
                .completed
                .iter()
                .skip(held)
                .any(|(_, title)| *title)
            {
                self.titles_due
                    .push((player.connection.clone(), player.number));
            }
            for entry in entries {
                notices.push((
                    player.connection.clone(),
                    ServerMessage::MetaProgressChanged(MetaProgressChangedMsg::of(
                        player.number,
                        entry,
                    )),
                ));
            }
            player.meta.checked = Some(fingerprint);
            let earned = EarnedTitles::of(&content, &self.achievement_rules, &player);
            let Some(known) = &mut player.meta.titles else {
                player.meta.titles = Some(earned.all().collect());
                continue;
            };
            let earned = earned.without(known);
            if earned.count() > 0 {
                known.extend(earned.all());
                self.title_news.push(TitleNews {
                    connection: player.connection.clone(),
                    header: SocialFacet::Social.header(player.number),
                    earned,
                });
            }
        }
        for (connection, notice) in notices {
            send_now(&mut self.combat_messages, &connection, &[notice]);
        }
    }

    /// The players whose new titles are due, once each.
    pub fn take_titles_due(&mut self) -> Vec<(ConnectionRef, u64)> {
        std::mem::take(&mut self.titles_due)
    }

    /// Answers the meta achievement call `request` of the client of `connection`.
    pub fn meta_achievement_call(
        &mut self,
        connection: &ConnectionRef,
        request: &MetaAchievementRequest,
    ) {
        let Some(&entity) = self.by_connection.get(connection) else {
            return;
        };
        let content = Arc::clone(&self.content);
        let Some(mut player) = self.world.get_mut::<Player>(entity) else {
            return;
        };
        explore(&content, &self.achievement_rules, &mut player);
        let answer = match *request {
            MetaAchievementRequest::Summary { header } => {
                let summary = summary(&content, &self.achievement_rules, &player, header);
                ServerMessage::MetaAchievementSummary(summary)
            }
            MetaAchievementRequest::CategoryProgress { header, category } => {
                let tab = content.meta_achievements.in_category(category);
                let progress = tab
                    .iter()
                    .map(|rule| MetaProgress {
                        id: rule.crc,
                        progress: clamp(progress_of(
                            &content,
                            &self.achievement_rules,
                            &player,
                            rule,
                        )),
                    })
                    .collect();
                let completed = tab
                    .iter()
                    .filter(|rule| player.meta.is_completed(&rule.id))
                    .map(|rule| rule.crc)
                    .collect();
                ServerMessage::MetaAchievementProgress(MetaAchievementProgressMsg {
                    header,
                    progress,
                    completed,
                })
            }
            MetaAchievementRequest::ClearPending { header, .. } => {
                for (_, pending) in &mut player.meta.completed {
                    *pending = false;
                }
                // Observed, retail: each of the 18 retail 3227 calls (17 ledgers) got an
                // empty 3802 on the call's header 20 to 155 ms later, before the 1679 of
                // the 3092 sent with it (claim_achievement_titles, 2026-06-13 19:53:23.724
                // UTC: +39 ms; Playthrough_Part_05: two clears 60 s apart, both answered).
                // The client needs it: OnClaimRewards (client Lua metaachievements.lua)
                // keeps pendingMetaAchievementData; OnReceiveRewardPendingMetaAchievements
                // empties it on a list without title rewards.
                ServerMessage::PendingMetaAchievements(PendingMetaAchievementsMsg {
                    header,
                    achievements: Vec::new(),
                })
            }
        };
        send_now(&mut self.combat_messages, connection, &[answer]);
    }

    /// The answer to 843: the completed meta achievements of player `entity` whose reward
    /// waits (retail linux 2026-09-12 sent `AchievementsEarnedCount3`, whose title waited).
    pub(super) fn pending_meta_achievements(
        &self,
        entity: Entity,
        header: FacetHeader,
    ) -> Option<ServerMessage> {
        let player = self.world.get::<Player>(entity)?;
        let rules = &self.content.meta_achievements;
        Some(ServerMessage::PendingMetaAchievements(
            PendingMetaAchievementsMsg {
                header,
                achievements: player
                    .meta
                    .pending()
                    .filter_map(|id| rules.rule(id).map(|rule| rule.crc))
                    .collect(),
            },
        ))
    }
}

/// What the meta achievements of `player` depend on now.
fn fingerprint(content: &PlayerContent, player: &Player) -> Fingerprint {
    (
        content.progression.level_of(player.experience)
            + content.progression.veteran_level_of(player.experience),
        player.masteries.versions().0,
        player.flow.achievement_version(),
        player.done_quests.len(),
        player.travel.homes().len(),
        player.travel.visited_towns().len(),
    )
}

/// Counts the places `player` charted and its lore pages anew when its achievements changed.
fn explore(
    content: &PlayerContent,
    achievements: &super::level_flow::AchievementRules,
    player: &mut Player,
) {
    let version = player.flow.achievement_version();
    if player
        .meta
        .explored
        .as_ref()
        .is_some_and(|explored| explored.version == version)
    {
        return;
    }
    let mut explored = Explored {
        version,
        ..Explored::default()
    };
    let has = |id: &str| player.flow.has_achievement(achievements, id);
    for (_, territory, elite) in content.charting.places().filter(|(id, ..)| has(id)) {
        explored.charted_all += 1;
        explored.elite += u64::from(elite);
        if let Some(territory) = territory {
            *explored.charted.entry(territory).or_default() += 1;
        }
    }
    for rule in content.meta_achievements.rules() {
        if let MetaKind::LorePages(topic) = &rule.kind {
            let pages = content.meta_achievements.lore_pages(topic);
            let found = count(pages.iter().filter(|id| has(id)).count());
            explored.lore.insert(topic.to_lowercase(), found);
        }
    }
    player.meta.explored = Some(explored);
}

/// Completes every meta achievement of `rules` that `player` reached, until none more does (a
/// completion counts for the meta achievement count), and returns the notices to send.
fn check(
    content: &PlayerContent,
    achievements: &super::level_flow::AchievementRules,
    player: &mut Player,
    rules: &[MetaRule],
) -> Vec<MetaProgress> {
    explore(content, achievements, player);
    let mut notices = Vec::new();
    loop {
        let mut completed_now = Vec::new();
        for rule in rules {
            if player.meta.is_completed(&rule.id) {
                continue;
            }
            let progress = progress_of(content, achievements, player, rule);
            let total = u64::from(rule.total);
            let predecessors_done = rule
                .predecessors
                .iter()
                .all(|id| player.meta.is_completed(id));
            if progress >= total && predecessors_done {
                completed_now.push((rule, progress));
            } else if rule.notify_three_quarters
                && progress.saturating_mul(NEAR_DENOMINATOR) >= total * NEAR_NUMERATOR
                && progress < total
                && !player.meta.near_noticed.contains(&rule.id)
            {
                player.meta.near_noticed.insert(rule.id.clone());
                notices.push(MetaProgress {
                    id: rule.crc,
                    progress: clamp(progress),
                });
            }
        }
        if completed_now.is_empty() {
            return notices;
        }
        for (rule, progress) in completed_now {
            let pending = content.titles.meta_achievement_earns(&rule.id);
            player.meta.completed.push((rule.id.clone(), pending));
            tracing::info!(player = player.number, meta_achievement = %rule.id, "meta achievement completed");
            notices.push(MetaProgress {
                id: rule.crc,
                progress: clamp(progress),
            });
        }
    }
}

/// The progress of `player` on `rule`.
fn progress_of(
    content: &PlayerContent,
    achievements: &super::level_flow::AchievementRules,
    player: &Player,
    rule: &MetaRule,
) -> u64 {
    let progression = &content.progression;
    let has = |id: &str| player.flow.has_achievement(achievements, id);
    let counted = || {
        player
            .meta
            .counters
            .get(&rule.counter)
            .copied()
            .unwrap_or_default()
    };
    let explored = |of: &dyn Fn(&Explored) -> u64| player.meta.explored.as_ref().map_or(0, of);
    match &rule.kind {
        MetaKind::Count(Deed::MinutePlayed) => counted() / MINUTES_PER_HOUR,
        MetaKind::Count(Deed::FishLength | Deed::FishWeight) => counted() / FISH_MEASURE_STEPS,
        MetaKind::Kills { .. }
        | MetaKind::Gathering(_)
        | MetaKind::Deaths
        | MetaKind::Count(_)
        | MetaKind::BestGearScore => counted(),
        MetaKind::Charted(None) => explored(&|explored| explored.charted_all),
        MetaKind::Charted(Some(territory)) => {
            explored(&|explored| explored.charted.get(territory).copied().unwrap_or_default())
        }
        MetaKind::ChartedElite => explored(&|explored| explored.elite),
        MetaKind::LorePages(topic) => explored(&|explored| {
            explored
                .lore
                .get(&topic.to_lowercase())
                .copied()
                .unwrap_or_default()
        }),
        MetaKind::Settlement(id) => u64::from(
            player
                .travel
                .visited_towns()
                .iter()
                .any(|town| u32::from(*town) == *id)
                || content.charting.charted_achievement(*id).is_some_and(has),
        ),
        MetaKind::HousesOwned => count(player.travel.homes().len()),
        MetaKind::AllTradeskills => progression
            .tradeskills()
            .iter()
            .map(|skill| u64::from(player.masteries.rank(progression, &skill.id)))
            .min()
            .unwrap_or_default(),
        MetaKind::CharacterLevel => u64::from(progression.level_of(player.experience)),
        MetaKind::Progression(id) => u64::from(player.masteries.rank(progression, id)),
        MetaKind::RankTableAny(table) if table.eq_ignore_ascii_case(WEAPON_MASTERY_RANK_TABLE) => {
            u64::from(player.masteries.highest_rank(progression, |id| {
                progression
                    .masteries()
                    .iter()
                    .any(|mastery| mastery.id.eq_ignore_ascii_case(id))
            }))
        }
        MetaKind::MetaAchievementCount => count(player.meta.completed.len()),
        MetaKind::TitleCount => count(EarnedTitles::of(content, achievements, player).count()),
        MetaKind::Achievements(ids) => u64::from(!ids.is_empty() && ids.iter().all(|id| has(id))),
        MetaKind::AchievementCategory(category) => count(
            content
                .meta_achievements
                .category_achievements(category)
                .iter()
                .filter(|id| has(id))
                .count(),
        ),
        MetaKind::QuestTotal => count(player.done_quests.len()),
        MetaKind::QuestArc(tag) => {
            let arc = content.meta_achievements.arc_objectives(tag);
            u64::from(
                !arc.is_empty()
                    && arc.iter().all(|objective| {
                        player
                            .done_quests
                            .iter()
                            .any(|done| done.eq_ignore_ascii_case(objective))
                    }),
            )
        }
        MetaKind::RankTableAny(_) | MetaKind::Untracked(_) => 0,
    }
}

/// An event that counts one time.
pub(super) const ONCE: u64 = 1;

/// The summary (1679) of `player` on `header`.
fn summary(
    content: &PlayerContent,
    achievements: &super::level_flow::AchievementRules,
    player: &Player,
    header: FacetHeader,
) -> MetaAchievementSummaryMsg {
    let rules = &content.meta_achievements;
    let crc_of = |id: &str| rules.rule(id).map(|rule| rule.crc);
    let completed: Vec<u32> = player
        .meta
        .completed
        .iter()
        .filter_map(|(id, _)| crc_of(id))
        .collect();
    let latest = completed[completed.len().saturating_sub(LATEST_SHOWN)..].to_vec();
    let mut near: Vec<(&MetaRule, u64)> = rules
        .rules()
        .iter()
        .filter(|rule| !rule.hidden && rule.total > 0 && !player.meta.is_completed(&rule.id))
        .map(|rule| (rule, progress_of(content, achievements, player, rule)))
        .filter(|(rule, progress)| {
            progress.saturating_mul(NEAR_DENOMINATOR) >= u64::from(rule.total) * NEAR_NUMERATOR
        })
        .collect();
    // The share of the total, highest first: a / b > c / d when a d > c b.
    near.sort_by(|(a, a_progress), (b, b_progress)| {
        (u128::from(*b_progress) * u128::from(a.total))
            .cmp(&(u128::from(*a_progress) * u128::from(b.total)))
            .then(a.crc.cmp(&b.crc))
    });
    MetaAchievementSummaryMsg {
        header,
        latest,
        nearest: near
            .into_iter()
            .take(NEAREST_SHOWN)
            .map(|(rule, progress)| MetaProgress {
                id: rule.crc,
                progress: clamp(progress),
            })
            .collect(),
        completed,
    }
}

/// A count as a progress.
fn count(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

/// A progress as the wire's `u32`.
fn clamp(progress: u64) -> u32 {
    u32::try_from(progress).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use nw_content::meta_achievements::{MetaAchievementRules, MetaRow};
    use nw_content::titles::{TitleRequirement, TitleRules, TitleScope};
    use nw_formats::objectstream::lowercase_crc32;
    use nw_messages::LookupRequest;

    use super::*;
    use crate::world::tests::{
        NOW, SERVER_TIME, admit_at, connection, messages_to, world_with_spawns,
    };

    const PLAYER: u64 = 9;
    const FIRST: &str = "PvE_TotalKills1";
    const SECOND: &str = "PvE_TotalKills2";
    const TAB: &str = "PvE_Kill_Counts";
    const HEADER: FacetHeader = FacetHeader {
        target: 1,
        entity: 2,
    };

    fn rules() -> MetaAchievementRules {
        MetaAchievementRules::build(
            [
                MetaRow {
                    id: FIRST,
                    kind: "TotalKills",
                    category: TAB,
                    total: Some(2),
                    progress_id: Some("PvE_TotalKills"),
                    verbosity: "OneHundred",
                    is_pvp: Some("NO"),
                    in_group: Some("ANY"),
                    faction: Some("Any"),
                    ..MetaRow::default()
                },
                MetaRow {
                    id: SECOND,
                    kind: "TotalKills",
                    category: TAB,
                    total: Some(4),
                    progress_parent: Some("PvE_TotalKills"),
                    verbosity: "SeventyFiveOneHundred",
                    predecessors: Some(FIRST),
                    ..MetaRow::default()
                },
            ],
            [],
            [],
        )
    }

    fn world() -> SimWorld {
        let mut world = world_with_spawns(Vec::new());
        world.content = Arc::new(PlayerContent {
            meta_achievements: rules(),
            titles: TitleRules::build([(
                "PlayerTitle_Killer",
                TitleScope::Account,
                TitleRequirement::MetaAchievement(vec![FIRST.to_owned()]),
            )]),
            ..PlayerContent::default()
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
        world
    }

    fn kill(world: &mut SimWorld) {
        let entity = world.player_by_number(PLAYER).expect("player");
        world.meta_event(
            entity,
            MetaEvent::Kill(KillOf {
                categories: &["Hostile".to_owned()],
                ..KillOf::default()
            }),
        );
    }

    fn notices(world: &mut SimWorld) -> Vec<(u32, u32)> {
        world.tick_meta_achievements();
        messages_to(&world.take_messages(), PLAYER)
            .into_iter()
            .filter_map(|message| match message {
                ServerMessage::MetaProgressChanged(notice) => {
                    Some((notice.entry.id, notice.entry.progress))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn title_unlock_targets_the_player_even_outside_the_world_thread() {
        // Observed in the 25810808 client log, 2026-12-28 19:58:56.535 UTC:
        // RMIDispatch could not find the target of SocialComponentClientFacet_OnTitlesUnlock
        // (3585). The account had already received the title.
        use nw_messages::entity_ids::IdRealm;

        let (news, target) = IdRealm::default().enter(|| {
            let mut world = world();
            world.tick_meta_achievements();
            for _ in 0..2 {
                kill(&mut world);
                world.tick_meta_achievements();
            }
            let news = world.take_title_news().pop().expect("new title");
            (news, SocialFacet::Social.header(PLAYER))
        });
        let Some(ServerMessage::TitlesUnlock(message)) =
            news.announcement(news.earned.account.clone())
        else {
            panic!("missing title unlock");
        };
        assert_eq!(message.header, target);
    }

    #[test]
    fn a_title_earned_in_play_is_news_once_and_not_again_after_a_relog() {
        let title = lowercase_crc32("PlayerTitle_Killer");
        let mut world = world();
        world.tick_meta_achievements();
        kill(&mut world);
        world.tick_meta_achievements();
        assert!(world.take_title_news().is_empty(), "1 of 2 kills");
        kill(&mut world);
        world.tick_meta_achievements();
        let news = world.take_title_news();
        assert_eq!(news.len(), 1);
        assert_eq!(news[0].header, SocialFacet::Social.header(PLAYER));
        assert_eq!(news[0].earned.account, [title]);
        kill(&mut world);
        world.tick_meta_achievements();
        assert!(world.take_title_news().is_empty(), "announced once");
        // A login brings the saved completions and no titles from before.
        let entity = world.player_by_number(PLAYER).expect("player");
        let mut player = world.world.get_mut::<Player>(entity).expect("player");
        player.meta = MetaState::of(
            &player.meta.carried_counters(),
            &player.meta.carried_completed(),
        );
        world.tick_meta_achievements();
        assert!(world.take_title_news().is_empty(), "a relog has no news");
    }

    #[test]
    fn kills_complete_tiers_notice_them_and_fill_the_window() {
        let mut world = world();
        let (first, second) = (lowercase_crc32(FIRST), lowercase_crc32(SECOND));
        assert!(notices(&mut world).is_empty());
        kill(&mut world);
        assert!(notices(&mut world).is_empty(), "1 of 2");
        kill(&mut world);
        assert_eq!(
            notices(&mut world),
            [(first, 2)],
            "the first tier completes"
        );
        assert_eq!(
            world.take_titles_due(),
            [(connection(PLAYER), PLAYER)],
            "its title is given at once"
        );
        assert!(world.take_titles_due().is_empty(), "and once");
        assert!(notices(&mut world).is_empty(), "noticed once");
        kill(&mut world);
        assert_eq!(
            notices(&mut world),
            [(second, 3)],
            "75 % of the second tier"
        );
        world.meta_achievement_call(
            &connection(PLAYER),
            &MetaAchievementRequest::Summary { header: HEADER },
        );
        world.meta_achievement_call(
            &connection(PLAYER),
            &MetaAchievementRequest::CategoryProgress {
                header: HEADER,
                category: lowercase_crc32(TAB),
            },
        );
        let entity = world.player_by_number(PLAYER).expect("player");
        let pending = world
            .pending_meta_achievements(entity, HEADER)
            .expect("a player");
        let answers = messages_to(&world.take_messages(), PLAYER);
        let summary = MetaAchievementSummaryMsg {
            header: HEADER,
            latest: vec![first],
            nearest: vec![MetaProgress {
                id: second,
                progress: 3,
            }],
            completed: vec![first],
        };
        let mut tab = vec![
            MetaProgress {
                id: first,
                progress: 3,
            },
            MetaProgress {
                id: second,
                progress: 3,
            },
        ];
        tab.sort_by_key(|entry| entry.id);
        assert_eq!(
            answers,
            [
                ServerMessage::MetaAchievementSummary(summary),
                ServerMessage::MetaAchievementProgress(MetaAchievementProgressMsg {
                    header: HEADER,
                    progress: tab,
                    completed: vec![first],
                }),
            ]
        );
        // The first tier earns a title: its reward waits until the client clears it.
        assert_eq!(
            pending,
            ServerMessage::PendingMetaAchievements(PendingMetaAchievementsMsg {
                header: HEADER,
                achievements: vec![first],
            })
        );
        // Retail answers every clear, a second one too, with an empty 3802 on the call's
        // header (Playthrough_Part_05: two 3227 calls 60 s apart, each got `<header>00`).
        for _ in 0..2 {
            world.meta_achievement_call(
                &connection(PLAYER),
                &MetaAchievementRequest::ClearPending {
                    header: HEADER,
                    flag: 0,
                },
            );
            assert!(matches!(
                &messages_to(&world.take_messages(), PLAYER)[..],
                [ServerMessage::PendingMetaAchievements(none)]
                    if none.header == HEADER && none.achievements.is_empty()
            ));
        }
        world.lookup(
            &connection(PLAYER),
            &LookupRequest::PendingMetaAchievements { header: HEADER },
        );
        assert!(matches!(
            &messages_to(&world.take_messages(), PLAYER)[..],
            [ServerMessage::PendingMetaAchievements(none)] if none.achievements.is_empty()
        ));
        let saved = world
            .positions()
            .into_iter()
            .find_map(|departure| departure.progression)
            .expect("a save");
        assert_eq!(saved.meta_completed, [(FIRST.to_owned(), false)]);
        assert_eq!(
            saved.meta_counters,
            BTreeMap::from([("pve_totalkills".to_owned(), 3)])
        );
    }
}
