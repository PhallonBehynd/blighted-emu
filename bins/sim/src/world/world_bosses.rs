// SPDX-License-Identifier: AGPL-3.0-or-later
//! The rotating world bosses (local add-on, `[combat.world_bosses]`). One boss is up each week
//! ([`ROTATION`]), at one of its sites at a time; the site changes after each win and the next
//! one opens after a wait. The players start it as the game's own script says (its site's mobs,
//! then the boss, [`super::dungeon_script`]).
//!
//! - Scaling: the hits on and of its mobs, and of the mobs that live at its site, scale with the number of players of the scaling level
//!   or above near the site, as an expedition does with its party
//!   ([`crate::config::PartyScaling`]); with none near nothing scales. Players below the level
//!   never count.
//! - Score: a player's share of the damage done plus its share of the healing. The damage is
//!   that on the boss, or on every mob of an event without one boss ([`BossRow::boss`]). The
//!   healing is what it healed other players, over what the event's mobs did to the players,
//!   but at least the full health of the players they hurt.
//! - Reward: a score of the major share, or of an equal share of the contributors of the scaling
//!   level when that is lower, gives the major reward; any other score the minor one. A reset
//!   event forgets its scores; a dead player and one that walked off keep theirs.
//! - Loot: the major reward at the scaling level is the event's own game event (its normal box
//!   and, three times a day, its bonus box). Every other reward rolls the game's leveled gear
//!   table at the player's level, with coins and materials of its tier.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use nw_formats::objectstream::lowercase_crc32;
use nw_world::dungeon_scripts::LevelScript;
use nw_world::records::VitalsSpawn;
use uuid::Uuid;

use super::dungeon_script::DungeonRun;
use super::gear::ItemReason;
use super::quest_objects::grant;
use super::wallet::CoinReason;
use super::{Body, Player, Position, SimWorld};
use crate::config::PartyScaling;

/// The starts of the names of the other open world encounters whose hits scale as a world boss's
/// (user rule, 2026-12-27): the 15 Soulwarden events of Reekwater. No score and no reward: they
/// keep the game's own.
const SCALED_EVENTS: [&str; 1] = ["WorldEvent_SpawnGroup_Soulwarden"];
/// The share of a world boss's help that a [`SCALED_EVENTS`] event gives (user, 2026-12-27: with
/// all of it "too easy", half of it).
const EVENT_HELP: f64 = 0.5;
/// How far from the middle of a running event the mobs that live there leave, and their spawners
/// stop, metres. Observed (data): each event places `slices/worldboss/worldboss_ai_destroy` as it
/// starts, whose `AI_Destroy` and detectors of `AICast` and `Spawner` have this radius. The user's
/// rule too (2026-12-28): the usual enemies leave for the event and come back after it.
const CLEARED_M: f32 = 40.0;
/// The sites whose events stand at another place than the game's, with the new middle (user
/// 2026-12-29: Ebonscale Reach from the hill at (7086, 5083) to the flat shore where they stood).
const MOVED_SITES: [(&str, [f32; 3]); 1] = [("EBONSCALEREACH", [7271.606, 5017.979, 41.0625])];
/// The start of the name of a world boss encounter; its site and boss follow.
const NAME_PREFIX: &str = "WorldBoss_SpawnGroup_";
const MS_PER_MINUTE: u64 = 60_000;
const MS_PER_S: u64 = 1_000;
const S_PER_WEEK: u64 = 7 * 24 * 3_600;
/// The game's gear table that rolls by the content level.
const GEAR_TABLE: &str = "CreatureLootCommonGear";
/// The highest content level the gear table has entries for (`MinContLevel:49-64`).
const TOP_GEAR_LEVEL: u32 = 64;
/// The materials of a reward, without their tier.
const MATERIALS: [&str; 4] = ["IngotT", "TimberT", "ClothT", "BlockT"];
/// Of 100: the chance of one piece of gear in a minor reward.
const MINOR_GEAR_PERCENT: u32 = 35;
const PERCENT: u32 = 100;

/// One week's event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BossRow {
    /// The end of its encounters' names.
    name: &'static str,
    /// The vitals row whose damage scores; `None`: every mob of the event.
    boss: Option<&'static str>,
    /// The loot limit of its bonus box.
    bonus: &'static str,
}

/// The events by week, in the order of the retail calendar.
const ROTATION: [BossRow; 7] = [
    BossRow {
        name: "Mammoth",
        boss: Some("WB_Mammoth_FL_Mahantaram"),
        bonus: "OWBRewardContainerBonus_Mammoth",
    },
    BossRow {
        name: "LotusScarab",
        boss: Some("WB_Scarab_BS_LotusScarab"),
        bonus: "OWBRewardContainerBonus_Scarab",
    },
    BossRow {
        name: "FireNaga",
        boss: Some("WB_Naga_Fire"),
        bonus: "OWBRewardContainerBonus_Naga",
    },
    BossRow {
        name: "Admiral",
        boss: Some("WB_Brute_Cutlass_AdmiralBrute"),
        bonus: "OWBRewardContainerBonus_Admiral",
    },
    BossRow {
        name: "Empress",
        boss: Some("WB_Dynasty_Empress"),
        bonus: "OWBRewardContainerBonus_Empress",
    },
    BossRow {
        name: "Crassus",
        boss: None,
        bonus: "WorldEvent_Crassus_BonusBox",
    },
    BossRow {
        name: "Spriggan",
        boss: None,
        bonus: "WorldEvent_S1_BonusBox_S8",
    },
];

/// The site and the boss of encounter `name`; `None` for no world boss encounter.
fn site_and_boss(name: &str) -> Option<(&str, &str)> {
    name.strip_prefix(NAME_PREFIX)?.rsplit_once('_')
}

/// Moves the events of [`MOVED_SITES`] in `script`: their middles, their areas and the places
/// they spawn at, all by the same way. How many it moved.
pub(super) fn move_sites(script: &mut LevelScript) -> usize {
    let mut moved = 0;
    for encounter in &mut script.encounters {
        let Some((site, _)) = site_and_boss(&encounter.name) else {
            continue;
        };
        let Some((_, middle)) = MOVED_SITES.iter().find(|(name, _)| *name == site) else {
            continue;
        };
        let way: [f32; 3] = std::array::from_fn(|axis| middle[axis] - encounter.position[axis]);
        encounter.position = *middle;
        if let Some(area) = &mut encounter.detector {
            for (row, by) in area.place.iter_mut().zip(way) {
                row[3] += by;
            }
        }
        let places = encounter
            .stages
            .iter_mut()
            .flat_map(|stage| &mut stage.spawns)
            .flat_map(|spawn| &mut spawn.locations);
        for place in places {
            for (axis, by) in place.iter_mut().zip(way) {
                *axis += by;
            }
        }
        moved += 1;
    }
    moved
}

/// Whether the hits at encounter `name` scale as a world boss's ([`SCALED_EVENTS`]).
pub(super) fn scales_too(name: &str) -> bool {
    SCALED_EVENTS.iter().any(|start| name.starts_with(start))
}

/// The rotation row of encounter `name`.
fn row_of(name: &str) -> Option<BossRow> {
    let (_, boss) = site_and_boss(name)?;
    ROTATION.into_iter().find(|row| row.name == boss)
}

/// The place in the rotation at `unix_ms` when its first week starts at `first_week_unix_s`.
fn week_of(unix_ms: u64, first_week_unix_s: u64) -> usize {
    let weeks = (unix_ms / MS_PER_S).saturating_sub(first_week_unix_s) / S_PER_WEEK;
    usize::try_from(weeks).unwrap_or_default() % ROTATION.len()
}

/// What one player did in the running event.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Share {
    damage: f64,
    healed: f64,
    level: u32,
}

/// The running event.
#[derive(Debug, Clone, Default, PartialEq)]
struct Fight {
    /// Its encounter in the open world's script.
    encounter: Option<usize>,
    row: Option<BossRow>,
    at: [f32; 3],
    /// Its mobs, by entity number.
    mobs: HashSet<u64>,
    /// The players of the scaling level near it.
    helpers: u32,
    shares: BTreeMap<Uuid, Share>,
    /// What its mobs did to the players.
    hurt: f64,
    /// The full health of each player they hurt.
    hurt_health: BTreeMap<Uuid, f64>,
}

/// A player's reward.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Prize {
    Major,
    Minor,
}

impl Fight {
    /// Each contributor's score and reward (module text).
    fn prizes(&self, major_share: f64, scaling_level: u32) -> Vec<(Uuid, f64, Prize)> {
        let damage: f64 = self.shares.values().map(|share| share.damage).sum();
        let pool = self.hurt.max(self.hurt_health.values().sum());
        let part = |value: f64, whole: f64| if whole > 0.0 { value / whole } else { 0.0 };
        let equals = self
            .shares
            .values()
            .filter(|share| share.level >= scaling_level && share.damage + share.healed > 0.0)
            .count();
        let equal = u32::try_from(equals).map_or(0.0, |count| 1.0 / f64::from(count.max(1)));
        let needed = major_share.min(equal);
        self.shares
            .iter()
            .map(|(player, share)| {
                let score = part(share.damage, damage) + part(share.healed, pool);
                let prize = if score + f64::EPSILON * 8.0 >= needed {
                    Prize::Major
                } else {
                    Prize::Minor
                };
                (*player, score, prize)
            })
            .filter(|(_, score, _)| *score > 0.0)
            .collect()
    }
}

/// A running event of [`SCALED_EVENTS`] with standing mobs.
#[derive(Debug, Clone, PartialEq)]
struct ScaledEvent {
    at: [f32; 3],
    /// Its mobs, by entity number.
    mobs: HashSet<u64>,
    /// The players of the scaling level near it.
    helpers: u32,
}

/// The world bosses of this sim.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct WorldBosses {
    /// The wins since the sim started: they pick the site.
    wins: usize,
    /// When the next event opens, Unix ms.
    opens_ms: u64,
    /// The boss a game master picked in the place of the week's.
    picked: Option<BossRow>,
    fight: Fight,
    /// The other events that scale now.
    scaled: Vec<ScaledEvent>,
}

impl WorldBosses {
    /// The indexes of the level's `spawns` that stand empty while an event runs ([`CLEARED_M`]).
    pub(super) fn cleared(&self, spawns: &[VitalsSpawn]) -> HashSet<u32> {
        if self.fight.encounter.is_none() {
            return HashSet::new();
        }
        let middle = place(self.fight.at);
        (0..)
            .zip(spawns)
            .filter(|(_, spawn)| place(spawn.position).horizontal_distance(middle) <= CLEARED_M)
            .map(|(index, _)| index)
            .collect()
    }

    /// The encounter of `script` that is up at `unix_ms`, open or not yet.
    fn next(&self, script: &LevelScript, unix_ms: u64, first_week_unix_s: u64) -> Option<usize> {
        let row = self
            .picked
            .unwrap_or(ROTATION[week_of(unix_ms, first_week_unix_s)]);
        let sites: Vec<usize> = script
            .encounters
            .iter()
            .enumerate()
            .filter(|(_, encounter)| row_of(&encounter.name) == Some(row))
            .map(|(index, _)| index)
            .collect();
        sites.get(self.wins.checked_rem(sites.len())?).copied()
    }
}

impl SimWorld {
    /// The world boss encounter that may start at `unix_ms`; the outer `None`: the rotation is
    /// off and the game's schedules hold.
    pub(super) fn open_world_boss(
        &self,
        script: &LevelScript,
        unix_ms: u64,
    ) -> Option<Option<usize>> {
        let rules = self.combat.world_bosses;
        rules.enabled.then(|| {
            self.world_bosses
                .next(script, unix_ms, rules.first_week_unix_s)
                .filter(|_| unix_ms >= self.world_bosses.opens_ms)
        })
    }

    /// Whether encounter `name` is run by the rotation ([`Self::open_world_boss`]).
    pub(super) fn is_world_boss(name: &str) -> bool {
        site_and_boss(name).is_some()
    }

    /// After a tick of the open world's `run`: the running event, its mobs and the players it
    /// scales with. An event that reset or ended loses its scores.
    pub(super) fn follow_world_boss(&mut self, run: &DungeonRun) {
        let rules = self.combat.world_bosses;
        if !rules.enabled {
            return;
        }
        self.follow_scaled_events(run);
        let script = run.script();
        let running = script
            .encounters
            .iter()
            .enumerate()
            .find(|(index, encounter)| {
                Self::is_world_boss(&encounter.name) && run.is_running(*index)
            });
        let Some((index, encounter)) = running else {
            if self.world_bosses.fight.encounter.is_some() {
                self.recheck_timed_spawns();
            }
            self.world_bosses.fight = Fight::default();
            return;
        };
        if self.world_bosses.fight.encounter != Some(index) {
            tracing::info!(encounter = %encounter.name, "world boss event started");
            self.recheck_timed_spawns();
            self.world_bosses.fight = Fight {
                encounter: Some(index),
                row: row_of(&encounter.name),
                at: encounter.position,
                ..Fight::default()
            };
        }
        let helpers = self.scaling_players_near(encounter.position);
        let fight = &mut self.world_bosses.fight;
        fight.helpers = helpers;
        fight.mobs = run.encounter_mobs(index).collect();
    }

    /// The players of the scaling level near `at`.
    fn scaling_players_near(&mut self, at: [f32; 3]) -> u32 {
        let rules = self.combat.world_bosses;
        let at = place(at);
        let mut query = self.world.query::<(&Player, &Body)>();
        let near = query
            .iter(&self.world)
            .filter(|(player, body)| {
                self.content.progression.shown_level_of(player.experience) >= rules.scaling_level
                    && body.motion.position().horizontal_distance(at) <= rules.near_m
            })
            .count();
        u32::try_from(near).unwrap_or(u32::MAX)
    }

    /// The running events of [`SCALED_EVENTS`] and the players they scale with. One without a
    /// standing mob (it waits for its trigger, or between two waves) scales nothing: the mobs
    /// that live there keep their own damage then.
    fn follow_scaled_events(&mut self, run: &DungeonRun) {
        let events: Vec<([f32; 3], HashSet<u64>)> = run
            .script()
            .encounters
            .iter()
            .enumerate()
            .filter(|(index, encounter)| run.is_running(*index) && scales_too(&encounter.name))
            .map(|(index, encounter)| (encounter.position, run.encounter_mobs(index).collect()))
            .filter(|(_, mobs): &(_, HashSet<u64>)| !mobs.is_empty())
            .collect();
        self.world_bosses.scaled = events
            .into_iter()
            .map(|(at, mobs)| ScaledEvent {
                at,
                mobs,
                helpers: self.scaling_players_near(at),
            })
            .collect();
    }

    /// Whether `number` is a mob of `event` or one that lives at its site, as
    /// [`Self::near_world_boss_event`].
    fn near_scaled_event(&self, number: u64, event: &ScaledEvent) -> bool {
        event.mobs.contains(&number)
            || self.mobs.get(number).is_some_and(|mob| {
                mob.position.horizontal_distance(place(event.at)) <= self.combat.world_bosses.near_m
            })
    }

    /// The factor of a hit of `source` on `target` at a [`ScaledEvent`]: [`EVENT_HELP`] of a world
    /// boss's, never against the players; 1 outside them.
    fn scaled_event_factor(&self, target: u64, source: u64) -> f64 {
        self.world_bosses
            .scaled
            .iter()
            .find_map(|event| {
                let hits_mob = self.near_scaled_event(target, event);
                if hits_mob == self.near_scaled_event(source, event) {
                    return None;
                }
                let (dealt, taken) = self.combat.world_bosses.factors(event.helpers);
                Some(if hits_mob {
                    (dealt * EVENT_HELP).max(1.0)
                } else {
                    (taken / EVENT_HELP).min(1.0)
                })
            })
            .unwrap_or(1.0)
    }

    /// Whether `number` is a mob of the running event: one of its script, or one summoned near
    /// its place.
    fn in_world_boss_event(&self, number: u64) -> bool {
        let fight = &self.world_bosses.fight;
        if fight.encounter.is_none() {
            return false;
        }
        fight.mobs.contains(&number)
            || (self.mobs.is_summoned(number) && self.near_world_boss_event(number))
    }

    /// Whether `number` is a mob in the running event's range: its own, or one that lives at the
    /// site. Lab, 2026-12-24: the mobs that stand at the Ebonscale site at all times killed a
    /// lone player in five seconds with full hits while the event's own were scaled.
    fn near_world_boss_event(&self, number: u64) -> bool {
        let fight = &self.world_bosses.fight;
        fight.encounter.is_some()
            && (fight.mobs.contains(&number)
                || self.mobs.get(number).is_some_and(|mob| {
                    mob.position.horizontal_distance(place(fight.at))
                        <= self.combat.world_bosses.near_m
                }))
    }

    /// The factor of a hit of `source` on `target` in the running event; 1 outside it.
    pub(super) fn world_boss_factor(&self, target: u64, source: u64) -> f64 {
        let (hits_mob, hits_player) = (
            self.near_world_boss_event(target),
            self.near_world_boss_event(source),
        );
        if hits_mob == hits_player {
            return self.scaled_event_factor(target, source);
        }
        let (dealt, taken) = self
            .combat
            .world_bosses
            .factors(self.world_bosses.fight.helpers);
        if hits_mob { dealt } else { taken }
    }

    /// The character and the shown level of player `number` of this sim.
    fn contributor(&mut self, number: u64) -> Option<(Uuid, u32)> {
        let entity = self.player_by_number(number)?;
        let player = self.world.get::<Player>(entity)?;
        let level = self.content.progression.shown_level_of(player.experience);
        Some((player.character, level))
    }

    /// Player `attacker` took `taken` health off mob `mob`: it counts for its score.
    pub(super) fn world_boss_damage(&mut self, mob: u64, attacker: u64, taken: u32) {
        if taken == 0 || !self.in_world_boss_event(mob) {
            return;
        }
        if let Some(boss) = self.world_bosses.fight.row.and_then(|row| row.boss)
            && self.mobs.vitals_of(mob) != Some(lowercase_crc32(boss))
        {
            return;
        }
        if let Some((character, level)) = self.contributor(attacker) {
            let share = self.world_bosses.fight.shares.entry(character).or_default();
            share.damage += f64::from(taken);
            share.level = level;
        }
    }

    /// Mob `source` took `taken` health off player `target`, whose full health is `full`.
    pub(super) fn world_boss_hurt(&mut self, target: u64, source: u64, taken: u32, full: u32) {
        if taken == 0 || !self.near_world_boss_event(source) {
            return;
        }
        if let Some((character, _)) = self.contributor(target) {
            let fight = &mut self.world_bosses.fight;
            fight.hurt += f64::from(taken);
            fight.hurt_health.insert(character, f64::from(full));
        }
    }

    /// Player `healer` healed player `target` for `healed` health: it counts for its score when
    /// the target is another player near the event.
    pub(super) fn world_boss_heal(&mut self, healer: u64, target: u64, healed: u32) {
        let fight = &self.world_bosses.fight;
        if fight.encounter.is_none() || healer == target || healed == 0 {
            return;
        }
        let at = place(fight.at);
        let near_m = self.combat.world_bosses.near_m;
        let near = self
            .player_by_number(target)
            .and_then(|entity| self.world.get::<Body>(entity))
            .is_some_and(|body| body.motion.position().horizontal_distance(at) <= near_m);
        if !near {
            return;
        }
        if let Some((character, level)) = self.contributor(healer) {
            let share = self.world_bosses.fight.shares.entry(character).or_default();
            share.healed += f64::from(healed);
            share.level = level;
        }
    }

    /// Event `name` was won at `now_ms`: each contributor on this sim gets its reward (`event`:
    /// the encounter's own game event), and the next site opens after the wait.
    pub(super) fn world_boss_won(&mut self, name: &str, event: Option<&str>, now_ms: u64) {
        let rules = self.combat.world_bosses;
        let fight = std::mem::take(&mut self.world_bosses.fight);
        self.world_bosses.wins += 1;
        self.world_bosses.opens_ms = self
            .unix_now_ms()
            .saturating_add(u64::from(rules.reopen_minutes) * MS_PER_MINUTE);
        let prizes = fight.prizes(rules.major_share, rules.scaling_level);
        tracing::info!(
            encounter = name,
            players = prizes.len(),
            "world boss event won"
        );
        let Some(row) = row_of(name) else {
            return;
        };
        for (character, score, prize) in prizes {
            let mut query = self.world.query::<&Player>();
            let Some((number, experience)) = query
                .iter(&self.world)
                .find(|player| player.character == character)
                .map(|player| (player.number, player.experience))
            else {
                continue;
            };
            let level = self.content.progression.shown_level_of(experience);
            tracing::info!(player = number, level, score, ?prize, "world boss reward");
            match (prize, event) {
                (Prize::Major, Some(event)) if level >= rules.scaling_level => {
                    self.fire_game_event(number, event, now_ms);
                }
                (Prize::Major, _) => {
                    let bonus = self.limited_firings(number, row.bonus, 1);
                    self.world_boss_loot(number, level, 2 + bonus, (150, 15), now_ms);
                }
                (Prize::Minor, _) => {
                    let gear = u32::from(self.dice.below(PERCENT) < MINOR_GEAR_PERCENT);
                    self.world_boss_loot(number, level, gear, (50, 5), now_ms);
                }
            }
        }
    }

    /// Player `number` of level `level` gets `gear` pieces of its level, `coins` hundredths of a
    /// coin per level and `materials` of each material of its tier.
    fn world_boss_loot(
        &mut self,
        number: u64,
        level: u32,
        gear: u32,
        (coins, materials): (u64, u32),
        now_ms: u64,
    ) {
        let content = Arc::clone(&self.content);
        if let Some(entity) = self.player_by_number(number)
            && let Some(mut player) = self.world.get_mut::<Player>(entity)
        {
            let reward = nw_content::rewards::Reward {
                coins: coins * u64::from(level),
                ..Default::default()
            };
            grant(
                &mut player,
                (&reward, CoinReason::GameEvent),
                &content.gameplay,
            );
        }
        for _ in 0..gear {
            let reached = self.reached_loot_limits(number);
            let mut context = self.loot_context(number, None, &reached);
            let at = context.player.map(|level| level.min(TOP_GEAR_LEVEL));
            (context.enemy, context.content) = (at, at);
            let dice = &mut self.dice;
            let rolled = content
                .loot
                .roll(GEAR_TABLE, context, &mut |below| dice.below(below));
            let hints = rolled.gear_scores.clone();
            let loot = self.limit_loot(number, rolled);
            let (items, rolls) = self.roll_drops(number, None, loot, &hints);
            self.give_drops(
                number,
                items.into_iter().zip(rolls).collect(),
                (nw_messages::items::SYNC_MOVED, ItemReason::GameEvent),
                now_ms,
            );
        }
        let tier = material_tier(level);
        let loot = MATERIALS
            .iter()
            .map(|material| (format!("{material}{tier}"), materials))
            .collect();
        self.give_loot(number, loot, ItemReason::GameEvent, now_ms);
    }

    /// The `!worldboss` answer: `auto` goes back to the week's boss, `now` ends the wait, `next`
    /// takes the next site, a boss's name puts it up at once; then what is up.
    pub(super) fn world_boss_command(&mut self, word: Option<&str>) -> String {
        let rules = self.combat.world_bosses;
        if !rules.enabled {
            return "the world boss rotation is off".to_owned();
        }
        match word.map(str::to_lowercase).as_deref() {
            None => {}
            Some("auto") => self.world_bosses.picked = None,
            Some("now") => self.world_bosses.opens_ms = 0,
            Some("next") => self.world_bosses.wins += 1,
            Some(name) => {
                let Some(row) = ROTATION
                    .into_iter()
                    .find(|row| row.name.eq_ignore_ascii_case(name))
                else {
                    let names: Vec<&str> = ROTATION.iter().map(|row| row.name).collect();
                    return format!("no such world boss; use one of {}", names.join(", "));
                };
                self.world_bosses.picked = Some(row);
                self.world_bosses.opens_ms = 0;
            }
        }
        let now_ms = self.unix_now_ms();
        let Some(encounter) = self.world_events.as_ref().and_then(|run| {
            let script = run.script();
            let index = self
                .world_bosses
                .next(script, now_ms, rules.first_week_unix_s)?;
            script.encounters.get(index)
        }) else {
            return "no world boss on this server part".to_owned();
        };
        let (site, boss) = site_and_boss(&encounter.name).unwrap_or_default();
        let [x, y, z] = encounter.position;
        let wait = self.world_bosses.opens_ms.saturating_sub(now_ms);
        let state = if self.world_bosses.fight.encounter.is_some() {
            format!("running, scaled for {}", self.world_bosses.fight.helpers)
        } else if wait > 0 {
            format!("opens in {} minutes", wait.div_ceil(MS_PER_MINUTE))
        } else {
            "open".to_owned()
        };
        format!("world boss {boss} at {site} ({x:.0} {y:.0} {z:.0}): {state}")
    }
}

/// The tier of the materials for a player of `level`.
const fn material_tier(level: u32) -> u32 {
    match level {
        0..=19 => 2,
        20..=39 => 3,
        40..=59 => 4,
        _ => 5,
    }
}

fn place([x, y, z]: [f32; 3]) -> Position {
    Position { x, y, z }
}

/// The rules of the rotation (`[combat.world_bosses]`, module text).
#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WorldBossRules {
    /// Off: the game's own schedules.
    pub enabled: bool,
    /// When the first week of the rotation starts, Unix seconds.
    pub first_week_unix_s: u64,
    /// The wait from a win to the next site.
    pub reopen_minutes: u32,
    /// A player this near takes part.
    pub near_m: f32,
    /// The players of the scaling level the bosses were made for.
    pub full_group: u32,
    /// A player of this shown level or above counts for the scaling.
    pub scaling_level: u32,
    /// The score of a major reward, or an equal share when that is lower.
    pub major_share: f64,
    /// The power of the players' damage ([`PartyScaling`]).
    pub player_damage_power: f64,
    /// The power of the mobs' damage.
    pub enemy_damage_power: f64,
}

impl Default for WorldBossRules {
    fn default() -> Self {
        Self {
            enabled: false,
            first_week_unix_s: 0,
            reopen_minutes: 30,
            near_m: 100.0,
            full_group: 10,
            scaling_level: 65,
            major_share: 0.25,
            player_damage_power: 1.0,
            enemy_damage_power: 1.0,
        }
    }
}

impl WorldBossRules {
    /// The factors of the players' and of the mobs' damage with `helpers` players of the scaling
    /// level near; the game's own damage with none.
    fn factors(self, helpers: u32) -> (f64, f64) {
        if helpers == 0 {
            return (1.0, 1.0);
        }
        PartyScaling {
            enabled: self.enabled,
            player_damage_power: self.player_damage_power,
            enemy_damage_power: self.enemy_damage_power,
            ..PartyScaling::default()
        }
        .factors(helpers, self.full_group)
    }

    /// Whether each value is in its range.
    pub(crate) fn valid(&self) -> bool {
        let power = |value: f64| (0.0..=PartyScaling::MAX_POWER).contains(&value);
        self.near_m.is_finite()
            && self.near_m > 0.0
            && (0.0..=1.0).contains(&self.major_share)
            && power(self.player_damage_power)
            && power(self.enemy_damage_power)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOP: u32 = 70;
    const LOW: u32 = 30;
    const LIMIT: u32 = 65;
    const MAJOR: f64 = 0.25;

    fn fight(players: &[(f64, f64, u32)], hurt: f64) -> Fight {
        Fight {
            shares: (1_u128..)
                .zip(players)
                .map(|(id, (damage, healed, level))| {
                    let (damage, healed, level) = (*damage, *healed, *level);
                    (
                        Uuid::from_u128(id),
                        Share {
                            damage,
                            healed,
                            level,
                        },
                    )
                })
                .collect(),
            hurt,
            ..Fight::default()
        }
    }

    fn prizes(fight: &Fight) -> Vec<Prize> {
        fight
            .prizes(MAJOR, LIMIT)
            .into_iter()
            .map(|(_, _, prize)| prize)
            .collect()
    }

    #[test]
    fn the_rotation_changes_each_week_and_starts_over() {
        const FIRST_S: u64 = 1_797_937_200;
        let at = |weeks: u64, seconds: u64| {
            ROTATION[week_of((FIRST_S + weeks * S_PER_WEEK + seconds) * MS_PER_S, FIRST_S)].name
        };
        assert_eq!(at(0, 0), "Mammoth");
        assert_eq!(at(0, S_PER_WEEK - 1), "Mammoth");
        assert_eq!(at(1, 0), "LotusScarab");
        assert_eq!(at(6, 0), "Spriggan");
        assert_eq!(at(7, 0), "Mammoth");
        assert_eq!(ROTATION[week_of(0, FIRST_S)].name, "Mammoth", "before it");
    }

    /// User 2026-12-29: all 12 Ebonscale Reach events stand around the place they chose; each
    /// spawn keeps its distance from the middle, and no other event moves.
    #[test]
    fn the_real_ebonscale_events_stand_at_their_new_place() {
        use nw_world::dungeon_scripts::{DungeonScripts, OPEN_WORLD_LEVEL};
        const EVENTS: usize = 12;
        const NEAR_M: f32 = 0.01;
        let scripts =
            DungeonScripts::load(&nw_content::layout::repo_layout()).expect("dungeon scripts");
        let before = scripts.game_mode(OPEN_WORLD_LEVEL).expect("open world");
        let mut after = before.clone();
        assert_eq!(move_sites(&mut after), EVENTS);
        let middle = MOVED_SITES[0].1;
        let mut spawns = 0;
        for (old, new) in before.encounters.iter().zip(&after.encounters) {
            if !old.name.starts_with("WorldBoss_SpawnGroup_EBONSCALEREACH_") {
                assert_eq!(old, new);
                continue;
            }
            assert_eq!(new.position, middle, "{}", new.name);
            let area = new.detector.as_ref().expect("an area").place_m();
            assert!(place(area).distance(place(middle)) < NEAR_M);
            let places = |encounter: &nw_world::dungeon_scripts::Encounter| -> Vec<[f32; 3]> {
                encounter
                    .stages
                    .iter()
                    .flat_map(|stage| &stage.spawns)
                    .flat_map(|spawn| spawn.locations.clone())
                    .collect()
            };
            for (was, is) in places(old).into_iter().zip(places(new)) {
                let off = |at: [f32; 3], from: [f32; 3]| place(at).distance(place(from));
                assert!((off(was, old.position) - off(is, middle)).abs() < NEAR_M);
                assert!(off(is, middle) < CLEARED_M + 5.0, "{} {is:?}", new.name);
                spawns += 1;
            }
        }
        assert_eq!(spawns, 740);
    }

    #[test]
    fn a_name_gives_its_site_and_its_row() {
        let name = "WorldBoss_SpawnGroup_BRIGHTWOOD_Admiral";
        assert_eq!(site_and_boss(name), Some(("BRIGHTWOOD", "Admiral")));
        assert_eq!(row_of(name).map(|row| row.name), Some("Admiral"));
        assert_eq!(row_of("WorldBoss_SpawnGroup_BRIGHTWOOD_Eggciting"), None);
        assert_eq!(site_and_boss("WorldEvent_Holdout"), None);
    }

    #[test]
    fn a_quarter_of_the_damage_is_major_and_less_is_minor() {
        let fight = fight(&[(75.0, 0.0, TOP), (24.0, 0.0, LOW), (1.0, 0.0, LOW)], 0.0);
        assert_eq!(prizes(&fight), [Prize::Major, Prize::Minor, Prize::Minor]);
        let four = [(25.0, 0.0, TOP); 4];
        assert_eq!(prizes(&self::fight(&four, 0.0)), [Prize::Major; 4]);
    }

    /// Five equal players of the scaling level each get the major reward; low level players do
    /// not lower the bar.
    #[test]
    fn an_equal_share_of_a_large_group_is_major() {
        assert_eq!(
            prizes(&fight(&[(20.0, 0.0, TOP); 5], 0.0)),
            [Prize::Major; 5]
        );
        assert_eq!(
            prizes(&fight(&[(20.0, 0.0, LOW); 5], 0.0)),
            [Prize::Minor; 5]
        );
    }

    /// A healer's score is its damage share plus its healing share (8 % and 30 %).
    #[test]
    fn a_healer_scores_its_healing_and_its_damage() {
        let mut fight = fight(&[(92.0, 0.0, TOP), (8.0, 300.0, TOP)], 1_000.0);
        let scores = fight.prizes(MAJOR, LIMIT);
        assert!((scores[1].1 - 0.38).abs() < 1e-9 && scores[1].2 == Prize::Major);
        // A boss that barely hurt anyone: the full health of the hurt player is the floor.
        fight.hurt = 300.0;
        fight.hurt_health.insert(Uuid::from_u128(1), 10_000.0);
        let scores = fight.prizes(MAJOR, LIMIT);
        assert!((scores[1].1 - 0.11).abs() < 1e-9 && scores[1].2 == Prize::Minor);
    }

    #[test]
    fn no_contribution_gives_nothing() {
        assert!(prizes(&fight(&[(0.0, 0.0, TOP)], 10.0)).is_empty());
    }

    #[test]
    fn the_scaling_counts_top_players_and_is_off_without_one() {
        let rules = WorldBossRules {
            enabled: true,
            ..WorldBossRules::default()
        };
        assert_eq!(rules.factors(0), (1.0, 1.0));
        assert_eq!(rules.factors(1), (10.0, 0.1));
        assert_eq!(rules.factors(10), (1.0, 1.0));
        assert_eq!(rules.factors(25), (1.0, 1.0));
    }

    /// One player of the scaling level at a Soulwarden event: its hits on the event's mob are
    /// times 5 and the mob's on it a fifth (half of a world boss's help); without such a player, or once the event ended, both
    /// are the game's own.
    #[test]
    fn a_soulwarden_event_scales_half_as_much_as_a_world_boss() {
        use crate::world::tests::world_with_spawns;
        const PLAYER: u64 = 1;
        const MOB: u64 = 17_197_695_130;
        assert!(scales_too("WorldEvent_SpawnGroup_SoulwardenB"));
        assert!(!scales_too("WorldEvent_SpawnGroup_MidnightMass"));
        let mut world = world_with_spawns(Vec::new());
        world.combat.world_bosses = WorldBossRules {
            enabled: true,
            ..WorldBossRules::default()
        };
        for (helpers, dealt, taken) in [
            (1, 5.0, 0.2),
            (2, 2.5, 0.4),
            (5, 1.0, 1.0),
            (0, 1.0, 1.0),
            (10, 1.0, 1.0),
        ] {
            world.world_bosses.scaled = vec![ScaledEvent {
                at: [0.0; 3],
                mobs: HashSet::from([MOB]),
                helpers,
            }];
            assert_eq!(world.world_boss_factor(MOB, PLAYER), dealt);
            assert_eq!(world.world_boss_factor(PLAYER, MOB), taken);
        }
        world.world_bosses.scaled.clear();
        assert_eq!(world.world_boss_factor(PLAYER, MOB), 1.0);
    }

    /// The user, 2026-12-28: the usual enemies of the place go for the event and come back after.
    #[test]
    fn the_spawns_of_the_place_stand_empty_only_while_the_event_runs() {
        const AT: [f32; 3] = [100.0, 200.0, 50.0];
        let spawns = [0.0, 39.0, 41.0].map(|away| VitalsSpawn {
            position: [AT[0] + away, AT[1], AT[2] + away],
            ..VitalsSpawn::default()
        });
        let mut bosses = WorldBosses::default();
        bosses.fight.at = AT;
        assert!(bosses.cleared(&spawns).is_empty(), "no event runs");
        bosses.fight.encounter = Some(0);
        assert_eq!(bosses.cleared(&spawns), HashSet::from([0, 1]));
        bosses.fight = Fight::default();
        assert!(bosses.cleared(&spawns).is_empty(), "they come back");
    }

    #[test]
    fn the_site_moves_after_each_win() {
        let script = LevelScript {
            encounters: ["A_Mammoth", "A_Admiral", "B_Mammoth"]
                .map(|name| nw_world::dungeon_scripts::Encounter {
                    name: format!("{NAME_PREFIX}{name}"),
                    ..Default::default()
                })
                .to_vec(),
            ..LevelScript::default()
        };
        let mut bosses = WorldBosses::default();
        assert_eq!(bosses.next(&script, 0, 0), Some(0));
        bosses.wins = 1;
        assert_eq!(bosses.next(&script, 0, 0), Some(2));
        bosses.wins = 2;
        assert_eq!(bosses.next(&script, 0, 0), Some(0));
        bosses.picked = Some(ROTATION[3]);
        assert_eq!(bosses.next(&script, 0, 0), Some(1));
        bosses.picked = Some(ROTATION[4]);
        assert_eq!(bosses.next(&script, 0, 0), None);
    }

    /// A win pays each contributor on this sim by its score (module text), nobody else, opens the
    /// next site after the wait and forgets the fight.
    #[test]
    fn a_win_pays_the_contributors_and_starts_the_wait() {
        use crate::world::tests::{NOW, SERVER_TIME, admit_at, table, world_with_spawns};
        const WAIT_MINUTES: u32 = 30;
        let mut world = world_with_spawns(Vec::new());
        world.combat.world_bosses = WorldBossRules {
            enabled: true,
            reopen_minutes: WAIT_MINUTES,
            ..WorldBossRules::default()
        };
        world.set_table(&table(&["sim-a"])).expect("table");
        for number in 1..=3 {
            world
                .admit(&admit_at(number, 100.0, true), NOW, SERVER_TIME)
                .expect("admit");
        }
        let coins = |world: &mut SimWorld| {
            [1, 2, 3].map(|number| {
                let entity = world.player_by_number(number).expect("player");
                world.world.get::<Player>(entity).expect("player").coins
            })
        };
        let before = coins(&mut world);
        world.world_bosses.fight.encounter = Some(0);
        for (number, damage) in [(1, 90.0), (2, 10.0)] {
            let (character, level) = world.contributor(number).expect("contributor");
            world.world_bosses.fight.shares.insert(
                character,
                Share {
                    damage,
                    healed: 0.0,
                    level,
                },
            );
        }
        world.world_boss_won("WorldBoss_SpawnGroup_BRIGHTWOOD_Admiral", None, NOW);
        let after = coins(&mut world);
        let gained = [0, 1, 2].map(|index| after[index] - before[index]);
        assert!(
            gained[0] > gained[1] && gained[1] > 0,
            "major, minor: {gained:?}"
        );
        assert_eq!(gained[2], 0, "no damage, no reward");
        assert_eq!(world.world_bosses.wins, 1);
        assert_eq!(
            world.world_bosses.opens_ms,
            world.unix_now_ms() + u64::from(WAIT_MINUTES) * MS_PER_MINUTE
        );
        assert_eq!(world.world_bosses.fight, Fight::default());
    }
}
