//! The puzzles of server slayer scripts (`TaskSlayerScript`, the script in its `ItemName`): what
//! a player does to solve one, and the sim's [`Event::PuzzleSolved`] for the player's quests
//! when the player did it.
//!
//! No file of the client or of `Server.pak` holds the scripts `PuzzleMSQGong` and
//! `PuzzleMSQAttackMentally`; their rules here come from the retail captures:
//!
//! - `PuzzleMSQGong` (`99F_MSQ_ER_MeetWiseman_Puzzle`, capture `99f_msq_er_meetwiseman`): the
//!   player struck the three gongs (the quest gatherables `99F_MSQ_02_Puzzle1` to `3`) with
//!   weapon hits; each hit came back as `DamageDealt` (2071) and `GatheringInterrupted` (2724)
//!   on the gong, at 340.729 s (gong 2), 347.060 s (gong 1) and 353.460 s (gong 3), the player
//!   0.9 to 1.8 m from the gong. The task ended at 353.484 s, with the third hit (Observed).
//!   Any order is Inferred: the capture holds one run, in the order 2, 1, 3.
//! - `PuzzleMSQAttackMentally` (`99G_MSQ_SM_AttackMentally_CompletePuzzle`, capture
//!   `99g_msq_sm_attackmentally`): the player gathered three altars (2 s gathers); each gather's
//!   end gave the achievement of the next `PuzzleAchievement` task within 40 ms
//!   (`99G_MSQ_SM_AttackMentally_Altar_A` at 176.082 s, `_B` at 204.180 s, `_C` at
//!   236.446 s), and `CompletePuzzle` ended 15.07 s after the third (251.512 s). Inferred: the
//!   altar of each achievement (Brooch A, Log B, Cup C: the task `UsePuzzle1` of the brooch
//!   altar and the `Puzzle1` container share the place 9396.79 8990.15, the log altar's
//!   `UsePuzzle2` and the `Puzzle2` timer 9401.54 8985.03); a wrong order is not refused, as
//!   no capture shows one.
//!
//! The gongs are spawned slices of `master_quest_damageable_instanced_scripted` (variants
//! `99f_gong_a`, `99f_gong_bf`, `99f_gong_c`; the world file's spawned ids are the facet
//! entities of the retail hits, `14d1789a25a8180f` and so on), so a strike goes through the
//! quest object hits, which send the same 2071 and 2724 as retail.
//!
//! The gongs and the altars carry a `RequiredAchievement` (`99F_MSQ_02_Puzzle1`,
//! `99G_MSQ_SM_AttackMentally_PuzzlePiece1` and so on) that no quest step gives: the client offers
//! no use of the object without it, so the puzzle gives them when it starts (Inferred: the
//! script's part).
//!
//! No capture holds the other three. Their flags and objects come from the client's slices; how
//! each is solved is this server's rule, made so that no player can get stuck:
//!
//! - `PuzzleSeason04Q02` (Daichi's rockets, `95_s04_02_GetDaichi`): the launchers A to D wait for
//!   `95_S04_Q2_PuzzleStep_1` to `4`, so only the launcher whose turn it is can be used: water,
//!   earth, wind, fire, the order of the quest's scroll (rivers carve the earth; the wind throws
//!   itself in vain against stone; fire needs air).
//! - `Puzzle17ZQStatues` (`Quest_16015`): the inscription names Upyr angels that rain destruction
//!   on the beasts; the room has one werewolf (statue 5), three winged Upyr (7, 8, 9) and five
//!   people. Which of the two groups retail wanted is not known: destroying either solves it, and
//!   a statue of the people does no harm (retail reset the room).
//! - `Puzzle17ZQCoffins` (`Quest_16022`): three of the twelve sarcophagi hold it, which three is
//!   not known; any three solve it.

use nw_formats::objectstream::lowercase_crc32;

use super::{Player, SimWorld};
use crate::objectives::Event;

/// How a puzzle's objects are used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PuzzleUse {
    /// A weapon hit of the player on the object (a quest object hit, the swing reach of
    /// `super::quest_objects`).
    Strike,
    /// The end of the player's gather of the object.
    Gather,
}

/// One object of a puzzle: its gatherable, and the achievement its use gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PuzzleObject {
    /// The `GatherableID` of the object's gatherable points.
    pub gatherable: &'static str,
    /// The achievement the object's use gives, when it gives one.
    pub achievement: Option<&'static str>,
    /// The achievement without which the client's object cannot be used: set while it can.
    pub opens: Option<&'static str>,
    /// The achievement that shows the used object as used.
    pub shows: Option<&'static str>,
}

impl PuzzleObject {
    /// An object of `gatherable` without achievements.
    const fn of(gatherable: &'static str) -> Self {
        Self {
            gatherable,
            achievement: None,
            opens: None,
            shows: None,
        }
    }

    /// An object of `gatherable` whose use gives `achievement`.
    const fn giving(gatherable: &'static str, achievement: &'static str) -> Self {
        Self {
            achievement: Some(achievement),
            ..Self::of(gatherable)
        }
    }

    /// The object open with `opens`.
    const fn open_with(self, opens: &'static str) -> Self {
        Self {
            opens: Some(opens),
            ..self
        }
    }

    /// An object of `gatherable` open with `opens` and shown as used with `shows`.
    const fn gated(gatherable: &'static str, opens: &'static str, shows: &'static str) -> Self {
        Self {
            opens: Some(opens),
            shows: Some(shows),
            ..Self::of(gatherable)
        }
    }
}

/// When a puzzle is solved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Solved {
    /// Every object was used once, in any order.
    ByAll,
    /// Every object was used once, each only at its turn.
    InOrder,
    /// This many objects were used.
    ByAny(usize),
    /// Every object of one of these groups (indexes in [`Puzzle::objects`]) was used.
    ByGroup(&'static [&'static [usize]]),
}

/// The puzzle of one slayer script.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Puzzle {
    /// The script (`TaskSlayerScript` `ItemName`).
    pub script: &'static str,
    /// How its objects are used.
    pub used: PuzzleUse,
    /// Its objects.
    pub objects: &'static [PuzzleObject],
    /// Which uses solve it.
    pub solved: Solved,
    /// The achievements set while it runs, and once it is solved.
    pub started_flag: Option<&'static str>,
    pub solved_flag: Option<&'static str>,
    /// How long after the last object's use the puzzle is solved, ms.
    pub solved_after_ms: u64,
}

/// The 15.07 s from the third altar's achievement to `CompletePuzzle` (Observed).
const ALTARS_TO_SOLVED_MS: u64 = 15_066;

/// The last object's change is seen before the quest goes on (this server's value).
const SHOWN_BEFORE_SOLVED_MS: u64 = 1_500;

/// The puzzles the sim runs (module text).
pub(crate) const PUZZLES: &[Puzzle] = &[
    Puzzle {
        script: "PuzzleMSQGong",
        used: PuzzleUse::Strike,
        objects: &[
            PuzzleObject::of("99F_MSQ_02_Puzzle1").open_with("99F_MSQ_02_Puzzle1"),
            PuzzleObject::of("99F_MSQ_02_Puzzle2").open_with("99F_MSQ_02_Puzzle2"),
            PuzzleObject::of("99F_MSQ_02_Puzzle3").open_with("99F_MSQ_02_Puzzle3"),
        ],
        solved: Solved::ByAll,
        started_flag: None,
        solved_flag: None,
        solved_after_ms: 0,
    },
    Puzzle {
        script: "PuzzleMSQAttackMentally",
        used: PuzzleUse::Gather,
        objects: &[
            PuzzleObject::giving(
                "99G_MSQ_SM_AttackMentally_BroochAltar",
                "99G_MSQ_SM_AttackMentally_Altar_A",
            )
            .open_with("99G_MSQ_SM_AttackMentally_PuzzlePiece1"),
            PuzzleObject::giving(
                "99G_MSQ_SM_AttackMentally_LogAltar",
                "99G_MSQ_SM_AttackMentally_Altar_B",
            )
            .open_with("99G_MSQ_SM_AttackMentally_PuzzlePiece3"),
            PuzzleObject::giving(
                "99G_MSQ_SM_AttackMentally_CupAltar",
                "99G_MSQ_SM_AttackMentally_Altar_C",
            )
            .open_with("99G_MSQ_SM_AttackMentally_PuzzlePiece2"),
        ],
        solved: Solved::ByAll,
        started_flag: None,
        solved_flag: None,
        solved_after_ms: ALTARS_TO_SOLVED_MS,
    },
    Puzzle {
        script: "PuzzleSeason04Q02",
        used: PuzzleUse::Gather,
        objects: &[
            PuzzleObject::gated(
                "95_S04_Q2_ShootRocket_A",
                "95_S04_Q2_PuzzleStep_1",
                "SwapActive_95_S4_Q2_Water_onfire",
            ),
            PuzzleObject::gated(
                "95_S04_Q2_ShootRocket_B",
                "95_S04_Q2_PuzzleStep_2",
                "SwapActive_95_S4_Q2_Earth_onfire",
            ),
            PuzzleObject::gated(
                "95_S04_Q2_ShootRocket_C",
                "95_S04_Q2_PuzzleStep_3",
                "SwapActive_95_S4_Q2_Wind_onfire",
            ),
            PuzzleObject::gated(
                "95_S04_Q2_ShootRocket_D",
                "95_S04_Q2_PuzzleStep_4",
                "SwapActive_95_S4_Q2_Fire_onfire",
            ),
        ],
        solved: Solved::InOrder,
        started_flag: Some("95_S04_Q2_PuzzleActivated"),
        solved_flag: None,
        solved_after_ms: SHOWN_BEFORE_SOLVED_MS,
    },
    Puzzle {
        script: "Puzzle17ZQStatues",
        used: PuzzleUse::Strike,
        objects: &[
            PuzzleObject::gated(
                "17_ZQBRU4_Statue_01",
                "SwapActive_17ZQ_Statue1",
                "SwapVisual_17ZQ_DestroyStatue1",
            ),
            PuzzleObject::gated(
                "17_ZQBRU4_Statue_02",
                "SwapActive_17ZQ_Statue2",
                "SwapVisual_17ZQ_DestroyStatue2",
            ),
            PuzzleObject::gated(
                "17_ZQBRU4_Statue_03",
                "SwapActive_17ZQ_Statue3",
                "SwapVisual_17ZQ_DestroyStatue3",
            ),
            PuzzleObject::gated(
                "17_ZQBRU4_Statue_04",
                "SwapActive_17ZQ_Statue4",
                "SwapVisual_17ZQ_DestroyStatue4",
            ),
            PuzzleObject::gated(
                "17_ZQBRU4_Statue_05",
                "SwapActive_17ZQ_Statue5",
                "SwapVisual_17ZQ_DestroyStatue5",
            ),
            PuzzleObject::gated(
                "17_ZQBRU4_Statue_06",
                "SwapActive_17ZQ_Statue6",
                "SwapVisual_17ZQ_DestroyStatue6",
            ),
            PuzzleObject::gated(
                "17_ZQBRU4_Statue_07",
                "SwapActive_17ZQ_Statue7",
                "SwapVisual_17ZQ_DestroyStatue7",
            ),
            PuzzleObject::gated(
                "17_ZQBRU4_Statue_08",
                "SwapActive_17ZQ_Statue8",
                "SwapVisual_17ZQ_DestroyStatue8",
            ),
            PuzzleObject::gated(
                "17_ZQBRU4_Statue_09",
                "SwapActive_17ZQ_Statue9",
                "SwapVisual_17ZQ_DestroyStatue9",
            ),
        ],
        // The werewolf, or the three winged Upyr.
        solved: Solved::ByGroup(&[&[4], &[6, 7, 8]]),
        started_flag: Some("17ZQ_StatuePuzzle_Started"),
        solved_flag: Some("17ZQ_StatuePuzzle_Solved"),
        solved_after_ms: SHOWN_BEFORE_SOLVED_MS,
    },
    Puzzle {
        script: "Puzzle17ZQCoffins",
        used: PuzzleUse::Gather,
        objects: &[
            PuzzleObject::gated(
                "17_ZQUS3_Sarchophagus01",
                "SwapActive_17ZQ_Coffin01",
                "SwapVisual_17ZQ_InteractCoffin01",
            ),
            PuzzleObject::gated(
                "17_ZQUS3_Sarchophagus02",
                "SwapActive_17ZQ_Coffin02",
                "SwapVisual_17ZQ_InteractCoffin02",
            ),
            PuzzleObject::gated(
                "17_ZQUS3_Sarchophagus03",
                "SwapActive_17ZQ_Coffin03",
                "SwapVisual_17ZQ_InteractCoffin03",
            ),
            PuzzleObject::gated(
                "17_ZQUS3_Sarchophagus04",
                "SwapActive_17ZQ_Coffin04",
                "SwapVisual_17ZQ_InteractCoffin04",
            ),
            PuzzleObject::gated(
                "17_ZQUS3_Sarchophagus05",
                "SwapActive_17ZQ_Coffin05",
                "SwapVisual_17ZQ_InteractCoffin05",
            ),
            PuzzleObject::gated(
                "17_ZQUS3_Sarchophagus06",
                "SwapActive_17ZQ_Coffin06",
                "SwapVisual_17ZQ_InteractCoffin06",
            ),
            PuzzleObject::gated(
                "17_ZQUS3_Sarchophagus07",
                "SwapActive_17ZQ_Coffin07",
                "SwapVisual_17ZQ_InteractCoffin07",
            ),
            PuzzleObject::gated(
                "17_ZQUS3_Sarchophagus08",
                "SwapActive_17ZQ_Coffin08",
                "SwapVisual_17ZQ_InteractCoffin08",
            ),
            PuzzleObject::gated(
                "17_ZQUS3_Sarchophagus09",
                "SwapActive_17ZQ_Coffin09",
                "SwapVisual_17ZQ_InteractCoffin09",
            ),
            PuzzleObject::gated(
                "17_ZQUS3_Sarchophagus10",
                "SwapActive_17ZQ_Coffin10",
                "SwapVisual_17ZQ_InteractCoffin10",
            ),
            PuzzleObject::gated(
                "17_ZQUS3_Sarchophagus11",
                "SwapActive_17ZQ_Coffin11",
                "SwapVisual_17ZQ_InteractCoffin11",
            ),
            PuzzleObject::gated(
                "17_ZQUS3_Sarchophagus12",
                "SwapActive_17ZQ_Coffin12",
                "SwapVisual_17ZQ_InteractCoffin12",
            ),
        ],
        solved: Solved::ByAny(3),
        started_flag: Some("17ZQ_CoffinPuzzle_Started"),
        solved_flag: Some("17ZQ_CoffinPuzzle_Solved"),
        solved_after_ms: SHOWN_BEFORE_SOLVED_MS,
    },
];

/// The puzzle of slayer script `script` (any case).
pub(crate) fn puzzle_of(script: &str) -> Option<&'static Puzzle> {
    PUZZLES
        .iter()
        .find(|puzzle| puzzle.script.eq_ignore_ascii_case(script))
}

impl Puzzle {
    /// Whether the uses of the objects `used` solve it.
    fn is_solved(&self, used: &[usize]) -> bool {
        match self.solved {
            Solved::ByAll | Solved::InOrder => used.len() == self.objects.len(),
            Solved::ByAny(count) => used.len() >= count,
            Solved::ByGroup(groups) => groups
                .iter()
                .any(|group| group.iter().all(|index| used.contains(index))),
        }
    }

    /// Whether object `index` can be used after the objects `used`.
    fn is_open(&self, index: usize, used: &[usize]) -> bool {
        !used.contains(&index) && (self.solved != Solved::InOrder || index == used.len())
    }

    /// The gatherables whose uses, in this order, solve it.
    pub(crate) fn solution(&self) -> Vec<&'static str> {
        let all: Vec<usize> = (0..self.objects.len()).collect();
        let uses = match self.solved {
            Solved::ByAll | Solved::InOrder => all.as_slice(),
            Solved::ByAny(count) => all.get(..count).unwrap_or(&all),
            Solved::ByGroup(groups) => groups.first().copied().unwrap_or_default(),
        };
        uses.iter()
            .map(|index| self.objects[*index].gatherable)
            .collect()
    }
}

/// The puzzle object whose use gives achievement `achievement` (any case).
pub(crate) fn object_giving(achievement: &str) -> Option<&'static PuzzleObject> {
    PUZZLES
        .iter()
        .flat_map(|puzzle| puzzle.objects)
        .find(|object| {
            object
                .achievement
                .is_some_and(|own| own.eq_ignore_ascii_case(achievement))
        })
}

/// One player's progress in one puzzle.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PuzzleRun {
    /// The objects used, by index in [`Puzzle::objects`].
    pub(super) used: Vec<usize>,
    /// When the puzzle is solved, once every object was used.
    solved_at_ms: Option<u64>,
}

impl SimWorld {
    /// The puzzles that player `number`'s quests wait on now.
    fn running_puzzles(&self, number: u64) -> Vec<&'static Puzzle> {
        let Some(quests) = self.quests.get(&number) else {
            return Vec::new();
        };
        PUZZLES
            .iter()
            .filter(|puzzle| {
                quests
                    .iter()
                    .any(|quest| quest.run.runs_puzzle(puzzle.script))
            })
            .collect()
    }

    /// Whether gatherable `crc` (CRC-32 of its lowercase id) is an object of a gather puzzle
    /// that player `number`'s quests wait on: its gather is open to the player, though no
    /// active task names its interact tag (the altars' `UsePuzzle` tasks are in no container).
    pub(super) fn puzzle_opens(&self, number: u64, crc: u32) -> bool {
        self.running_puzzles(number).iter().any(|puzzle| {
            let used = self
                .puzzle_runs
                .get(&(number, puzzle.script))
                .map_or(&[][..], |run| &run.used);
            // The altars stay open to a second use, which does nothing.
            puzzle.used == PuzzleUse::Gather
                && puzzle.objects.iter().enumerate().any(|(index, object)| {
                    lowercase_crc32(object.gatherable) == crc
                        && (puzzle.solved == Solved::ByAll || puzzle.is_open(index, used))
                })
        })
    }

    /// The gatherable of the next use that solves `puzzle` for player `number`; `None` when every
    /// use is done.
    pub(super) fn next_puzzle_gather(&self, number: u64, puzzle: &Puzzle) -> Option<&'static str> {
        let used = self
            .puzzle_runs
            .get(&(number, puzzle.script))
            .map_or(&[][..], |run| &run.used);
        puzzle.solution().into_iter().find(|gatherable| {
            !used
                .iter()
                .any(|index| puzzle.objects[*index].gatherable == *gatherable)
        })
    }

    /// Player `number`'s gather of gatherable `gatherable` ended at `now_ms`.
    pub(super) fn puzzle_gathered(&mut self, number: u64, gatherable: &str, now_ms: u64) {
        for puzzle in self.running_puzzles(number) {
            if puzzle.used != PuzzleUse::Gather {
                continue;
            }
            if let Some(index) = puzzle
                .objects
                .iter()
                .position(|object| object.gatherable.eq_ignore_ascii_case(gatherable))
            {
                self.use_puzzle_object(number, puzzle, index, now_ms);
            }
        }
    }

    /// The objects of the strike puzzles that player `number`'s quests wait on and that the
    /// player has not struck yet: the quest objects its weapon hits strike
    /// ([`SimWorld::quest_object_hit`]).
    pub(super) fn open_strike_objects(&self, number: u64) -> Vec<&'static str> {
        self.running_puzzles(number)
            .into_iter()
            .filter(|puzzle| puzzle.used == PuzzleUse::Strike)
            .flat_map(|puzzle| {
                let used = self
                    .puzzle_runs
                    .get(&(number, puzzle.script))
                    .map(|run| run.used.clone())
                    .unwrap_or_default();
                puzzle
                    .objects
                    .iter()
                    .enumerate()
                    .filter(move |(index, _)| !used.contains(index))
                    .map(|(_, object)| object.gatherable)
            })
            .collect()
    }

    /// Player `number`'s weapon hit struck the object of gatherable `gatherable` at `now_ms`.
    pub(super) fn puzzle_struck(&mut self, number: u64, gatherable: &str, now_ms: u64) {
        for puzzle in self.running_puzzles(number) {
            if puzzle.used != PuzzleUse::Strike {
                continue;
            }
            if let Some(index) = puzzle
                .objects
                .iter()
                .position(|object| object.gatherable.eq_ignore_ascii_case(gatherable))
            {
                self.use_puzzle_object(number, puzzle, index, now_ms);
            }
        }
    }

    /// Player `number` used object `index` of `puzzle` at `now_ms`: its achievement, once; the
    /// puzzle's solve time once every object was used.
    fn use_puzzle_object(&mut self, number: u64, puzzle: &Puzzle, index: usize, now_ms: u64) {
        self.start_puzzle(number, puzzle, now_ms);
        let run = self.puzzle_runs.entry((number, puzzle.script)).or_default();
        if !puzzle.is_open(index, &run.used) || run.solved_at_ms.is_some() {
            return;
        }
        run.used.push(index);
        let used = run.used.len();
        if puzzle.is_solved(&run.used) {
            run.solved_at_ms = Some(now_ms.saturating_add(puzzle.solved_after_ms));
        }
        tracing::debug!(
            player = number,
            script = puzzle.script,
            object = puzzle.objects[index].gatherable,
            used,
            "puzzle object used"
        );
        if let Some(achievement) = puzzle.objects[index].achievement {
            self.earn_achievement(number, achievement, now_ms);
        }
        if let Some(shows) = puzzle.objects[index].shows {
            self.flag_puzzle(number, shows, true);
        }
        self.open_puzzle_objects(number, puzzle);
        self.solve_puzzles_due(now_ms);
    }

    /// Sets or clears achievement `id` of player `number`: a flag of a puzzle, no quest's step.
    fn flag_puzzle(&mut self, number: u64, id: &str, on: bool) {
        let Some(entity) = self.player_by_number(number) else {
            return;
        };
        let rules = &self.achievement_rules;
        if let Some(mut player) = self.world.get_mut::<Player>(entity)
            && player.flow.has_achievement(rules, id) != on
        {
            if on {
                player.flow.set_achievement(rules, id);
            } else {
                player.flow.clear_achievement(rules, id);
            }
        }
    }

    /// Whether player `number` has flag `id` of a puzzle.
    fn has_puzzle_flag(&mut self, number: u64, id: &str) -> bool {
        self.player_by_number(number)
            .and_then(|entity| self.world.get::<Player>(entity))
            .is_some_and(|player| player.flow.has_achievement(&self.achievement_rules, id))
    }

    /// Opens the objects of `puzzle` that player `number` can use now, and closes the others.
    fn open_puzzle_objects(&mut self, number: u64, puzzle: &Puzzle) {
        let run = self.puzzle_runs.get(&(number, puzzle.script)).cloned();
        for (index, object) in puzzle.objects.iter().enumerate() {
            if let Some(opens) = object.opens {
                // A gong or an altar stays open to a second use, which does nothing.
                let open = puzzle.solved == Solved::ByAll
                    || run.as_ref().is_some_and(|run| {
                        run.solved_at_ms.is_none() && puzzle.is_open(index, &run.used)
                    });
                self.flag_puzzle(number, opens, open);
            }
        }
    }

    /// Begins `puzzle` for player `number`, unless it runs. One the player left half done (a
    /// logout, a change of server) goes on with the objects its flags show as used.
    fn start_puzzle(&mut self, number: u64, puzzle: &Puzzle, now_ms: u64) {
        let key = (number, puzzle.script);
        if self.puzzle_runs.contains_key(&key) {
            return;
        }
        let goes_on = puzzle
            .started_flag
            .is_none_or(|started| self.has_puzzle_flag(number, started))
            && !puzzle
                .solved_flag
                .is_some_and(|solved| self.has_puzzle_flag(number, solved));
        let shown: Vec<usize> = puzzle
            .objects
            .iter()
            .enumerate()
            .filter(|(_, object)| {
                object
                    .shows
                    .or(object.achievement)
                    .is_some_and(|shows| self.has_puzzle_flag(number, shows))
            })
            .map(|(index, _)| index)
            .collect();
        let used = if goes_on {
            shown
        } else {
            for object in puzzle.objects {
                if let Some(shows) = object.shows {
                    self.flag_puzzle(number, shows, false);
                }
            }
            Vec::new()
        };
        tracing::info!(
            player = number,
            script = puzzle.script,
            used = used.len(),
            "puzzle started"
        );
        // The player left between the last use and the end.
        let solved_at_ms = puzzle.is_solved(&used).then_some(now_ms);
        self.puzzle_runs
            .insert(key, PuzzleRun { used, solved_at_ms });
        if let Some(solved) = puzzle.solved_flag {
            self.flag_puzzle(number, solved, false);
        }
        if let Some(started) = puzzle.started_flag {
            self.flag_puzzle(number, started, true);
        }
        self.open_puzzle_objects(number, puzzle);
    }

    /// The puzzles whose solve time came by `now_ms` are solved for their players; a run of a
    /// player no longer on it goes.
    pub(super) fn solve_puzzles_due(&mut self, now_ms: u64) {
        let players: Vec<u64> = self.quests.keys().copied().collect();
        for number in players {
            for puzzle in self.running_puzzles(number) {
                self.start_puzzle(number, puzzle, now_ms);
            }
        }
        let due: Vec<(u64, &'static str)> = self
            .puzzle_runs
            .iter()
            .filter(|(_, run)| run.solved_at_ms.is_some_and(|at| at <= now_ms))
            .map(|(key, _)| *key)
            .collect();
        for (number, script) in due {
            self.puzzle_runs.remove(&(number, script));
            tracing::info!(player = number, script, "puzzle solved");
            if let Some(solved) = puzzle_of(script).and_then(|puzzle| puzzle.solved_flag) {
                self.flag_puzzle(number, solved, true);
            }
            self.quest_event(number, Event::PuzzleSolved(script), now_ms);
        }
        let running: Vec<(u64, &'static str)> = self.puzzle_runs.keys().copied().collect();
        for (number, script) in running {
            let waits = self
                .running_puzzles(number)
                .iter()
                .any(|puzzle| puzzle.script == script);
            if !waits {
                self.puzzle_runs.remove(&(number, script));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_puzzle_is_found_by_its_script_and_each_altar_by_its_achievement() {
        assert_eq!(
            puzzle_of("puzzlemsqgong").map(|puzzle| puzzle.used),
            Some(PuzzleUse::Strike)
        );
        assert_eq!(
            puzzle_of("PuzzleMSQAttackMentally").map(|puzzle| puzzle.solved_after_ms),
            Some(ALTARS_TO_SOLVED_MS)
        );
        assert!(puzzle_of("PuzzleUnknown").is_none());
        assert_eq!(
            object_giving("99G_MSQ_SM_AttackMentally_Altar_B").map(|object| object.gatherable),
            Some("99G_MSQ_SM_AttackMentally_LogAltar")
        );
        assert!(object_giving("Altar_D").is_none());
    }

    #[test]
    fn the_launchers_open_one_after_the_other() {
        let rockets = puzzle_of("PuzzleSeason04Q02").expect("puzzle");
        assert!(rockets.is_open(0, &[]) && !rockets.is_open(1, &[]));
        assert!(rockets.is_open(1, &[0]) && !rockets.is_open(0, &[0]));
        assert!(!rockets.is_solved(&[0, 1, 2]) && rockets.is_solved(&[0, 1, 2, 3]));
    }

    #[test]
    fn the_statues_are_solved_by_the_werewolf_or_by_the_three_winged_upyr() {
        let statues = puzzle_of("Puzzle17ZQStatues").expect("puzzle");
        assert!(!statues.is_solved(&[0, 1, 2, 3, 5]), "the people");
        assert!(statues.is_solved(&[0, 4]));
        assert!(!statues.is_solved(&[6, 7]) && statues.is_solved(&[8, 6, 7]));
        assert_eq!(statues.solution(), ["17_ZQBRU4_Statue_05"]);
    }

    #[test]
    fn any_three_sarcophagi_solve_their_puzzle() {
        let coffins = puzzle_of("Puzzle17ZQCoffins").expect("puzzle");
        assert!(!coffins.is_solved(&[11, 3]) && coffins.is_solved(&[11, 3, 7]));
        assert_eq!(coffins.solution().len(), 3);
    }
}
