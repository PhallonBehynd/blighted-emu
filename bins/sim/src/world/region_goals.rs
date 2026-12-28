// SPDX-License-Identifier: AGPL-3.0-or-later
//! Region goals (a local addition for a small server; retail has wars instead). A player who
//! finishes [`MISSIONS_NEEDED`] PvP faction missions of a claimable territory between two daily
//! resets has the right to it, and takes it for its company at a war board there.
//!
//! - The use of the town project board or a war board in the territory is the acceptance: the company owns it at once.
//! - A right not used by the daily reset (05:00 in the server's region) is gone.
//! - When players of two sides (companies) have the right to one territory in the same day, a duel
//!   between them decides. The side that loses is out until the reset; when it had taken the
//!   territory already, the owner from before the day's first take has it again until the winner
//!   accepts. A draw decides nothing.
//! - A contest that no duel decided by the reset goes to the side that finished its missions first.
//!
//! The state is a small JSON file, so a restart keeps the day; a reset that passed while the
//! server was off is applied at the next start.

use std::collections::BTreeMap;
use std::path::PathBuf;

use bevy_ecs::entity::Entity;
use nw_content::resets::{ResetClock, ResetCycle, ServerRegion};
use nw_messages::land_claim::CLAIM_KEYS;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::faction_board::mission_territory;
use super::{Player, SimWorld};

/// The PvP faction missions of a territory that give the right to it.
const MISSIONS_NEEDED: u32 = 3;
/// How often the reset is looked at, ms.
const CHECK_MS: u64 = 1000;
const MS_PER_SECOND: u64 = 1000;
/// The mission factions, for the start's count.
const FACTIONS: [&str; 3] = ["Marauder", "Covenant", "Syndicate"];

/// One player's missions in one territory today.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Runner {
    character: String,
    name: String,
    /// Its company; `None` when it was in none.
    company: Option<String>,
    done: u32,
    /// When it had finished enough missions, Unix ms.
    ready_ms: Option<u64>,
}

impl Runner {
    /// Whom it plays for: its company, or itself without one.
    fn side(&self) -> &str {
        self.company.as_deref().unwrap_or(&self.character)
    }
}

/// Who owned a territory (a plain `Option` of an `Option` does not come back from the file).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
enum Before {
    Nobody,
    Company(String),
}

impl Before {
    fn of(owner: Option<String>) -> Self {
        owner.map_or(Self::Nobody, Self::Company)
    }

    fn company(&self) -> Option<String> {
        match self {
            Self::Nobody => None,
            Self::Company(id) => Some(id.clone()),
        }
    }
}

/// One territory today.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Region {
    runners: Vec<Runner>,
    /// The sides and characters that lost a duel for it.
    out: Vec<String>,
    /// The side that took it.
    taken_by: Option<String>,
    /// Who owned it before the day's first take; `None` before a take.
    owner_before: Option<Before>,
}

impl Region {
    fn is_out(&self, runner: &Runner) -> bool {
        self.out
            .iter()
            .any(|id| *id == runner.character || id == runner.side())
    }

    /// The players with the right to it, the first to finish first.
    fn ready(&self) -> Vec<&Runner> {
        let mut ready: Vec<&Runner> = self
            .runners
            .iter()
            .filter(|runner| runner.ready_ms.is_some() && !self.is_out(runner))
            .collect();
        ready.sort_by_key(|runner| runner.ready_ms);
        ready
    }

    /// The players of other sides than `side` with the right to it.
    fn rivals(&self, side: &str) -> Vec<&Runner> {
        self.ready()
            .into_iter()
            .filter(|runner| runner.side() != side)
            .collect()
    }
}

/// A new owner for a territory: a company id, or nobody.
type Give = (u16, Option<String>);

/// What the use of a war board gives.
#[derive(Debug, Clone, PartialEq, Eq)]
enum BoardUse {
    /// The company of the player owns the territory now.
    Taken,
    /// Its side holds it already.
    Held,
    /// A duel with one of these players comes first.
    Contested(Vec<String>),
    NoCompany,
    /// Its side lost the duel today.
    Out,
    /// It finished this many missions.
    NotReady(u32),
}

/// Who asks: the character, its name and its company.
#[derive(Debug, Clone)]
struct Who {
    character: String,
    name: String,
    company: Option<String>,
}

/// The day's rights, as the file holds them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Day {
    /// The reset that ends it, Unix seconds; 0 before the first look.
    ends_s: i64,
    regions: BTreeMap<u16, Region>,
}

impl Day {
    /// `who` finished a PvP mission of `territory`: its count, and the names of the rivals when
    /// this gave it the right.
    fn mission_done(&mut self, territory: u16, who: &Who, now_ms: u64) -> (u32, Vec<String>) {
        let region = self.regions.entry(territory).or_default();
        let at = region
            .runners
            .iter()
            .position(|runner| runner.character == who.character)
            .unwrap_or_else(|| {
                region.runners.push(Runner {
                    character: who.character.clone(),
                    name: who.name.clone(),
                    company: None,
                    done: 0,
                    ready_ms: None,
                });
                region.runners.len() - 1
            });
        let runner = &mut region.runners[at];
        runner.company.clone_from(&who.company);
        runner.done += 1;
        if runner.done == MISSIONS_NEEDED {
            runner.ready_ms = Some(now_ms);
        }
        let (done, side) = (runner.done, runner.side().to_owned());
        let rivals = if done == MISSIONS_NEEDED && !region.is_out(&region.runners[at]) {
            region
                .rivals(&side)
                .iter()
                .map(|rival| rival.name.clone())
                .collect()
        } else {
            Vec::new()
        };
        (done, rivals)
    }

    /// `who` uses a war board of `territory`, which the company `owner` owns.
    fn board_used(&mut self, territory: u16, who: &Who, owner: Option<String>) -> BoardUse {
        let Some(region) = self.regions.get_mut(&territory) else {
            return BoardUse::NotReady(0);
        };
        let Some(at) = region
            .runners
            .iter()
            .position(|runner| runner.character == who.character)
        else {
            return BoardUse::NotReady(0);
        };
        region.runners[at].company.clone_from(&who.company);
        let runner = region.runners[at].clone();
        if runner.ready_ms.is_none() {
            return BoardUse::NotReady(runner.done);
        }
        if region.is_out(&runner) {
            return BoardUse::Out;
        }
        let Some(company) = who.company.clone() else {
            return BoardUse::NoCompany;
        };
        let rivals = region.rivals(&company);
        if !rivals.is_empty() {
            return BoardUse::Contested(rivals.iter().map(|rival| rival.name.clone()).collect());
        }
        if region.taken_by.as_ref() == Some(&company) || owner.as_ref() == Some(&company) {
            region.taken_by = Some(company);
            region.owner_before.get_or_insert(Before::of(owner));
            return BoardUse::Held;
        }
        region.taken_by = Some(company);
        region.owner_before.get_or_insert(Before::of(owner));
        BoardUse::Taken
    }

    /// The character `winner` beat `loser` in a duel: each territory both had the right to, for
    /// two sides, with the owner it gets back when the loser had taken it.
    fn duel_won(&mut self, winner: &str, loser: &str) -> Vec<(u16, Option<Give>)> {
        let mut decided = Vec::new();
        for (territory, region) in &mut self.regions {
            let ready = region.ready();
            let find = |id: &str| ready.iter().find(|runner| runner.character == id);
            let (Some(won), Some(lost)) = (find(winner), find(loser)) else {
                continue;
            };
            if won.side() == lost.side() {
                continue;
            }
            let side = lost.side().to_owned();
            region.out.push(loser.to_owned());
            region.out.push(side.clone());
            let back = (region.taken_by.as_ref() == Some(&side)).then(|| {
                region.taken_by = None;
                (
                    *territory,
                    region.owner_before.as_ref().and_then(Before::company),
                )
            });
            decided.push((*territory, back));
        }
        decided
    }

    /// The day ends: each contest no duel decided goes to the side that finished first (with its
    /// player's name), unless it holds the territory already. Every other right is gone.
    fn end(&mut self) -> Vec<(Give, String)> {
        std::mem::take(&mut self.regions)
            .into_iter()
            .filter_map(|(territory, region)| {
                let ready = region.ready();
                let first = ready.iter().find(|runner| runner.company.is_some())?;
                let contested = ready.iter().any(|runner| runner.side() != first.side());
                (contested && region.taken_by.as_deref() != Some(first.side()))
                    .then(|| ((territory, first.company.clone()), first.name.clone()))
            })
            .collect()
    }
}

/// The region goals of this sim.
#[derive(Debug, Default)]
pub(super) struct RegionGoals {
    day: Day,
    file: Option<PathBuf>,
    loaded: bool,
    next_check_ms: u64,
}

impl RegionGoals {
    fn load(&mut self, file: Option<PathBuf>) {
        self.loaded = true;
        self.file = file;
        let Some(path) = &self.file else { return };
        match std::fs::read(path) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(day) => self.day = day,
                Err(error) => {
                    // The bad file stays beside the new one.
                    let _ = std::fs::rename(path, path.with_extension("unread"));
                    tracing::error!(%error, "region goals not read: the day starts again");
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => tracing::error!(%error, "region goals not read"),
        }
    }

    fn save(&self) {
        let Some(path) = &self.file else { return };
        let new = path.with_extension("new");
        let stored = serde_json::to_vec_pretty(&self.day)
            .map_err(std::io::Error::other)
            .and_then(|bytes| std::fs::write(&new, bytes))
            .and_then(|()| std::fs::rename(&new, path));
        if let Err(error) = stored {
            tracing::error!(%error, "region goals not stored");
        }
    }
}

/// The name of claim `territory` in chat.
fn region_name(territory: u16) -> &'static str {
    match territory {
        2 => "Brightwood",
        4 => "Everfall",
        5 => "Reekwater",
        6 => "Windsward",
        8 => "Ebonscale Reach",
        10 => "Cutlass Keys",
        11 => "Mourningdale",
        12 => "Monarch's Bluffs",
        13 => "Weaver's Fen",
        14 => "Edengrove",
        15 => "Restless Shore",
        16 => "Brimstone Sands",
        17 => "Dunwood",
        _ => "the region",
    }
}

impl SimWorld {
    fn region_who(&self, entity: Entity) -> Option<Who> {
        let player = self.world.get::<Player>(entity)?;
        Some(Who {
            character: player.character.to_string(),
            name: player.name.clone(),
            company: player
                .social
                .company()
                .map(|id| Uuid::from_bytes(id).to_string()),
        })
    }

    pub(super) fn region_clock(&self) -> ResetClock {
        self.content.loot_limits.as_ref().map_or(
            ResetClock {
                region: ServerRegion::UsEast,
            },
            |rules| rules.clock,
        )
    }

    /// Reads the file at the first tick, and ends the day when its reset passed.
    pub(super) fn tick_region_goals(&mut self) {
        if self.is_tutorial() || self.settings.instance_role {
            return;
        }
        if !self.region_goals.loaded {
            let file = self.content.region_goals_file.clone();
            self.region_goals.load(file);
            self.log_region_missions();
        }
        let now_ms = self.unix_ms();
        if now_ms < self.region_goals.next_check_ms {
            return;
        }
        self.region_goals.next_check_ms = now_ms + CHECK_MS;
        let now_s = i64::try_from(now_ms / MS_PER_SECOND).unwrap_or(i64::MAX);
        if now_s < self.region_goals.day.ends_s {
            return;
        }
        let first_look = self.region_goals.day.ends_s == 0;
        let given = self.region_goals.day.end();
        self.region_goals.day.ends_s = self.region_clock().next(ResetCycle::Daily, now_s);
        self.region_goals.save();
        for ((territory, company), name) in given {
            self.give_region(territory, company);
            self.tell_every_player(vec![format!(
                "{}: no duel was fought by the daily reset, so it goes to {name}, who finished first.",
                region_name(territory)
            )]);
        }
        if !first_look {
            tracing::info!("region goals: a new day");
        }
    }

    /// How many PvP missions a board can offer per territory and faction.
    fn log_region_missions(&self) {
        let quests = &self.content.quests;
        for territory in CLAIM_KEYS {
            let runs: Vec<String> = FACTIONS
                .iter()
                .map(|faction| {
                    let ids: Vec<&str> = quests
                        .missions()
                        .filter(|row| {
                            row.pvp
                                && row.required_faction.as_deref() == Some(*faction)
                                && mission_territory(&row.id) == Some(territory)
                                && quests.quest(&row.id).is_some_and(|quest| quest.tree.runs())
                        })
                        .map(|row| row.id.as_str())
                        .collect();
                    format!("{faction} {} {ids:?}", ids.len())
                })
                .collect();
            tracing::info!(
                territory,
                name = region_name(territory),
                ?runs,
                "region PvP missions"
            );
        }
    }

    fn give_region(&mut self, territory: u16, company: Option<String>) {
        let company = company.and_then(|id| Uuid::parse_str(&id).ok());
        tracing::info!(territory, ?company, "region goals: new owner");
        self.territories.give(territory, company);
    }

    /// Tells the online players named by `characters` the lines `lines`.
    fn tell_characters(&mut self, characters: &[String], lines: Vec<String>) {
        let recipients: Vec<Uuid> = characters
            .iter()
            .filter_map(|id| Uuid::parse_str(id).ok())
            .collect();
        self.queue_system_lines(recipients, lines);
    }

    /// Player `number` finished mission `mission`.
    pub(super) fn region_mission_done(&mut self, number: u64, mission: &str) {
        let pvp = self
            .content
            .quests
            .missions()
            .any(|row| row.pvp && row.id.eq_ignore_ascii_case(mission));
        let Some(territory) =
            mission_territory(mission).filter(|territory| pvp && CLAIM_KEYS.contains(territory))
        else {
            return;
        };
        let Some(who) = self
            .player_by_number(number)
            .and_then(|entity| self.region_who(entity))
        else {
            return;
        };
        let now_ms = self.unix_ms();
        let (done, rivals) = self.region_goals.day.mission_done(territory, &who, now_ms);
        self.region_goals.save();
        tracing::info!(
            player = number,
            territory,
            done,
            ?rivals,
            "region goals: mission done"
        );
        let name = region_name(territory);
        if done < MISSIONS_NEEDED {
            self.tell_characters(
                &[who.character],
                vec![format!(
                    "{name}: {done} of {MISSIONS_NEEDED} PvP faction missions done today."
                )],
            );
        } else if done == MISSIONS_NEEDED {
            if rivals.is_empty() {
                self.tell_characters(
                    &[who.character],
                    vec![format!(
                        "You have earned {name}! Use the Town Project Board there before 5am server time to take it for your company."
                    )],
                );
            } else {
                self.tell_every_player(vec![format!(
                    "{} has also earned {name} and must duel {} for it. The loser is out until the daily reset at 5am server time.",
                    who.name,
                    rivals.join(" or ")
                )]);
            }
        }
    }

    /// Player `entity` uses a war board or the town project board of `territory`.
    pub(super) fn region_board_used(&mut self, entity: Entity, territory: u16) {
        if !CLAIM_KEYS.contains(&territory) {
            return;
        }
        let Some(who) = self.region_who(entity) else {
            return;
        };
        let owner = self
            .territories
            .owner(territory)
            .map(|owner| Uuid::from_bytes(owner.guild_id).to_string());
        let outcome = self.region_goals.day.board_used(territory, &who, owner);
        self.region_goals.save();
        tracing::info!(territory, name = %who.name, ?outcome, "region goals: board used");
        let name = region_name(territory);
        let line = match outcome {
            BoardUse::Taken => {
                self.give_region(territory, who.company.clone());
                self.tell_every_player(vec![format!(
                    "{} has taken {name} for their company!",
                    who.name
                )]);
                return;
            }
            BoardUse::Held => format!("Your company holds {name}."),
            BoardUse::Contested(rivals) => format!(
                "{name} is contested. Win a duel against {} first, then use this board again.",
                rivals.join(" or ")
            ),
            BoardUse::NoCompany => {
                format!(
                    "You have earned {name}, but only a company can own it. Create or join one, then use this board again before 5am server time."
                )
            }
            BoardUse::Out => {
                format!("Your side lost the duel for {name}. Try again after 5am server time.")
            }
            // Nothing started: the board is only a war board.
            BoardUse::NotReady(0) => return,
            BoardUse::NotReady(done) => format!(
                "{name}: {done} of {MISSIONS_NEEDED} PvP faction missions done today. Finish {MISSIONS_NEEDED} before 5am server time to earn it."
            ),
        };
        self.tell_characters(&[who.character], vec![line]);
    }

    /// The character `winner` beat `loser` in their duel in the arena. Either may be on its way
    /// back still, so their names come from the day's list.
    pub(super) fn region_arena_duel_won(&mut self, winner: Uuid, loser: Uuid) {
        let (winner, loser) = (winner.to_string(), loser.to_string());
        let name_of = |id: &str| {
            self.region_goals
                .day
                .regions
                .values()
                .flat_map(|region| &region.runners)
                .find(|runner| runner.character == id)
                .map_or_else(|| "A player".to_owned(), |runner| runner.name.clone())
        };
        let names = (name_of(&winner), name_of(&loser));
        tracing::info!(%winner, %loser, "an arena duel was won");
        self.region_duel_decided((&winner, &names.0), (&loser, &names.1));
    }

    /// `winner` beat `loser` (each its character and name): the territories it decides.
    fn region_duel_decided(&mut self, winner: (&str, &str), loser: (&str, &str)) {
        for (territory, back) in self.region_goals.day.duel_won(winner.0, loser.0) {
            if let Some((territory, company)) = back {
                self.give_region(territory, company);
            }
            self.region_goals.save();
            self.tell_every_player(vec![format!(
                "{} won the duel for {}! {} is out until 5am server time. The winner can take it at the Town Project Board there.",
                winner.1,
                region_name(territory),
                loser.1
            )]);
        }
    }

    /// The players of `winners` beat those of `losers` in a duel.
    pub(super) fn region_duel_won(&mut self, winners: &[Entity], losers: &[Entity]) {
        let who = |world: &Self, entities: &[Entity]| -> Vec<Who> {
            entities
                .iter()
                .filter_map(|entity| world.region_who(*entity))
                .collect()
        };
        let (winners, losers) = (who(self, winners), who(self, losers));
        for winner in &winners {
            for loser in &losers {
                self.region_duel_decided(
                    (&winner.character, &winner.name),
                    (&loser.character, &loser.name),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REGION: u16 = 14;
    const OLD: &str = "old company";

    fn who(name: &str, company: Option<&str>) -> Who {
        Who {
            character: format!("character {name}"),
            name: name.to_owned(),
            company: company.map(str::to_owned),
        }
    }

    fn earn(day: &mut Day, who: &Who, at_ms: u64) -> Vec<String> {
        for _ in 1..MISSIONS_NEEDED {
            day.mission_done(REGION, who, at_ms);
        }
        day.mission_done(REGION, who, at_ms).1
    }

    fn old() -> Option<String> {
        Some(OLD.to_owned())
    }

    #[test]
    fn three_missions_and_a_war_board_take_a_region() {
        let (mut day, ann) = (Day::default(), who("Ann", Some("A")));
        assert_eq!(day.board_used(REGION, &ann, old()), BoardUse::NotReady(0));
        day.mission_done(REGION, &ann, 1);
        day.mission_done(REGION, &ann, 2);
        day.mission_done(REGION + 1, &ann, 3);
        assert_eq!(
            day.board_used(REGION, &ann, old()),
            BoardUse::NotReady(2),
            "a mission of another region does not count"
        );
        assert_eq!(day.mission_done(REGION, &ann, 4), (3, Vec::new()));
        assert_eq!(day.board_used(REGION, &ann, old()), BoardUse::Taken);
        assert_eq!(
            day.board_used(REGION, &ann, Some("A".to_owned())),
            BoardUse::Held
        );
        assert!(day.end().is_empty(), "the taker keeps it with no change");
    }

    #[test]
    fn a_right_not_used_by_the_reset_is_gone() {
        let (mut day, ann) = (Day::default(), who("Ann", Some("A")));
        earn(&mut day, &ann, 1);
        assert!(day.end().is_empty());
        assert_eq!(day.board_used(REGION, &ann, old()), BoardUse::NotReady(0));
    }

    #[test]
    fn only_a_company_can_take_a_region() {
        let mut day = Day::default();
        earn(&mut day, &who("Ann", None), 1);
        assert_eq!(
            day.board_used(REGION, &who("Ann", None), old()),
            BoardUse::NoCompany
        );
        assert_eq!(
            day.board_used(REGION, &who("Ann", Some("A")), old()),
            BoardUse::Taken,
            "it joined one since"
        );
    }

    #[test]
    fn a_late_rival_must_win_a_duel_and_the_region_goes_back_until_the_winner_accepts() {
        let (mut day, ann, bob) = (Day::default(), who("Ann", Some("A")), who("Bob", Some("B")));
        earn(&mut day, &ann, 1);
        assert_eq!(day.board_used(REGION, &ann, old()), BoardUse::Taken);
        assert_eq!(earn(&mut day, &bob, 2), ["Ann"]);
        assert_eq!(
            day.board_used(REGION, &bob, Some("A".to_owned())),
            BoardUse::Contested(vec!["Ann".to_owned()])
        );
        assert_eq!(
            day.duel_won(&bob.character, &ann.character),
            [(REGION, Some((REGION, old())))]
        );
        assert_eq!(day.board_used(REGION, &ann, old()), BoardUse::Out);
        assert_eq!(day.board_used(REGION, &bob, old()), BoardUse::Taken);
        assert!(
            day.duel_won(&ann.character, &bob.character).is_empty(),
            "a second duel decides nothing"
        );
    }

    #[test]
    fn a_defender_that_wins_keeps_the_region() {
        let (mut day, ann, bob) = (Day::default(), who("Ann", Some("A")), who("Bob", Some("B")));
        earn(&mut day, &ann, 1);
        day.board_used(REGION, &ann, old());
        earn(&mut day, &bob, 2);
        assert_eq!(
            day.duel_won(&ann.character, &bob.character),
            [(REGION, None)]
        );
        assert_eq!(
            day.board_used(REGION, &bob, Some("A".to_owned())),
            BoardUse::Out
        );
        assert!(day.end().is_empty());
    }

    #[test]
    fn a_contest_without_a_duel_goes_to_the_first_to_finish() {
        let (mut day, ann, bob) = (Day::default(), who("Ann", Some("A")), who("Bob", Some("B")));
        earn(&mut day, &bob, 5);
        earn(&mut day, &ann, 9);
        assert_eq!(
            day.end(),
            [((REGION, Some("B".to_owned())), "Bob".to_owned())]
        );
        assert!(day.regions.is_empty(), "a new day");
    }

    #[test]
    fn a_duel_winner_that_does_not_accept_forfeits_too() {
        let (mut day, ann, bob) = (Day::default(), who("Ann", Some("A")), who("Bob", Some("B")));
        earn(&mut day, &ann, 1);
        earn(&mut day, &bob, 2);
        day.duel_won(&bob.character, &ann.character);
        assert!(day.end().is_empty());
    }

    #[test]
    fn players_of_one_company_are_one_side() {
        let (mut day, ann, amy, bob) = (
            Day::default(),
            who("Ann", Some("A")),
            who("Amy", Some("A")),
            who("Bob", Some("B")),
        );
        earn(&mut day, &ann, 1);
        assert!(earn(&mut day, &amy, 2).is_empty(), "no contest");
        assert!(day.duel_won(&ann.character, &amy.character).is_empty());
        assert_eq!(day.board_used(REGION, &amy, old()), BoardUse::Taken);
        earn(&mut day, &bob, 3);
        day.duel_won(&bob.character, &ann.character);
        assert_eq!(
            day.board_used(REGION, &amy, old()),
            BoardUse::Out,
            "the loss counts for the company"
        );
    }

    #[test]
    fn the_file_keeps_the_day() {
        let file = std::env::temp_dir().join(format!("region-goals-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let mut goals = RegionGoals::default();
        goals.load(Some(file.clone()));
        goals.day.ends_s = 7;
        earn(&mut goals.day, &who("Ann", Some("A")), 1);
        goals.day.board_used(REGION, &who("Ann", Some("A")), None);
        goals.save();
        let mut again = RegionGoals::default();
        again.load(Some(file.clone()));
        assert_eq!(again.day, goals.day);
        let _ = std::fs::remove_file(&file);
    }

    /// The owners that the region goals asked the database for, in order.
    fn given(world: &mut SimWorld) -> Vec<String> {
        world
            .territories
            .take_jobs(0, Vec::new(), 0)
            .iter()
            .map(|job| format!("{job:?}"))
            .filter(|job| job.contains("answer_to: None"))
            .map(|job| {
                if job.contains("Clear") {
                    "nobody".to_owned()
                } else {
                    job
                }
            })
            .collect()
    }

    /// A whole contest with the sim's own war board and duel: the first takes the region, a rival
    /// of another company earns it too, wins the duel and takes it.
    #[test]
    fn a_contest_runs_through_the_war_board_and_the_duel() {
        contest(false, false);
    }

    /// The same with the duel fought in the arena: its result comes from another sim.
    #[test]
    fn a_contest_is_decided_by_a_duel_in_the_arena() {
        contest(true, false);
    }

    /// The same at the town project board.
    #[test]
    fn a_region_is_taken_at_the_town_project_board() {
        contest(true, true);
    }

    fn contest(in_arena: bool, town_board: bool) {
        use crate::world::company_looks::tests::join_company;
        use crate::world::tests::{MANY, NOW, connection, join, settings, world_with_spawns_in};
        use nw_messages::client_input::{
            InteractionRequest, TOWN_BOARD_KIND, TOWN_BOARD_NAME, WAR_BOARD_KIND, WAR_BOARD_NAME,
        };
        let (kind, name) = if town_board {
            (TOWN_BOARD_KIND, TOWN_BOARD_NAME)
        } else {
            (WAR_BOARD_KIND, WAR_BOARD_NAME)
        };
        const HOME: Uuid = Uuid::from_u128(0xaaaa);
        const AWAY: Uuid = Uuid::from_u128(0xbbbb);
        const BOARD: [u8; 16] = [7; 16];
        const COUNTDOWN_MS: u64 = 6_000;
        let mut world = world_with_spawns_in(settings(MANY, 2), Vec::new());
        for (number, company) in [(1, HOME), (2, AWAY)] {
            join(&mut world, number, if number == 1 { 0.0 } else { 2.0 });
            let entity = world.player_by_number(number).expect("player");
            join_company(&mut world, entity, company);
            world
                .world
                .get_mut::<Player>(entity)
                .expect("player")
                .territories = vec![REGION];
        }
        let earn_now = |world: &mut SimWorld, number: u64| {
            let entity = world.player_by_number(number).expect("player");
            let who = world.region_who(entity).expect("who");
            earn(&mut world.region_goals.day, &who, number);
        };
        // Each press is an interaction of its own: a repeated one is a held key.
        let mut press = 0;
        let mut use_board = |world: &mut SimWorld, number: u64| {
            press += 1;
            let request = InteractionRequest {
                target: BOARD,
                target_entity: nw_messages::facet_of_raw_id(&BOARD),
                interaction: press,
                kind,
                gatherable: None,
            };
            world.interact(&connection(number), request, name, NOW);
        };
        use_board(&mut world, 1);
        assert!(given(&mut world).is_empty(), "nothing earned yet");
        earn_now(&mut world, 1);
        use_board(&mut world, 1);
        let jobs = given(&mut world);
        assert_eq!(jobs.len(), 1);
        assert!(jobs[0].contains(&HOME.to_string()), "{jobs:?}");
        earn_now(&mut world, 2);
        use_board(&mut world, 2);
        assert!(given(&mut world).is_empty(), "a duel comes first");
        if in_arena {
            let [loser, winner] = [1, 2].map(|number| {
                let entity = world.player_by_number(number).expect("player");
                world.world.get::<Player>(entity).expect("player").character
            });
            world.region_arena_duel_won(winner, loser);
        } else {
            let teams = [1, 2].map(|number| vec![world.player_by_number(number).expect("player")]);
            assert!(world.start_duel(teams));
            world.server_ms += COUNTDOWN_MS;
            world.tick_duels();
            world.forfeit_duel(1);
        }
        assert_eq!(given(&mut world), ["nobody"], "back to the owner before");
        use_board(&mut world, 1);
        assert!(given(&mut world).is_empty(), "the loser is out");
        use_board(&mut world, 2);
        let jobs = given(&mut world);
        assert_eq!(jobs.len(), 1);
        assert!(jobs[0].contains(&AWAY.to_string()), "{jobs:?}");
    }

    /// Only a PvP faction mission counts, for the region its id names.
    #[test]
    fn a_finished_pvp_mission_counts_for_its_region() {
        use std::sync::Arc;

        use crate::player_content::{MissionRow, PlayerContent, QuestBook};
        use crate::world::tests::{join, world_with_spawns};
        const PVP: &str = "FM_14_PVP_Spy_Covenant_quest";
        const PVE: &str = "FactionMission_C_14_EXP_01_quest";
        let mut world = world_with_spawns(Vec::new());
        let row = |id: &str, pvp| MissionRow {
            id: id.to_owned(),
            pvp,
            ..MissionRow::default()
        };
        world.content = Arc::new(PlayerContent {
            quests: QuestBook::default().with_missions([row(PVP, true), row(PVE, false)]),
            ..(*world.content).clone()
        });
        join(&mut world, 1, 0.0);
        world.region_mission_done(1, PVE);
        assert!(world.region_goals.day.regions.is_empty());
        world.region_mission_done(1, PVP);
        world.region_mission_done(1, PVP);
        let region = &world.region_goals.day.regions[&REGION];
        assert_eq!(region.runners.len(), 1);
        assert_eq!(region.runners[0].done, 2);
        assert_eq!(world.region_goals.day.regions.len(), 1);
    }
}
