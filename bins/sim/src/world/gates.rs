// SPDX-License-Identifier: AGPL-3.0-or-later
//! The gates, doors, light bridges, portal stones, switches and arena blockers of the running
//! instance ([`nw_content::dungeon_gates`]; dungeon gates note 2026-11-11).
//!
//! Observed (retail captures): each one is a network entity of its own that the players of the
//! instance see: a card of its slice, its position, its `GatherableControllerReplicatedState`
//! and one `TimelineComponentReplicatedState` per timeline of the slice, on the slice's own
//! component numbers. A closed gate spawns with gatherable 4, its close timeline stopped at its
//! end and its open timeline stopped at 0 (Amrine tall gate at 243.836). When it opens, the
//! server sends gatherable 8 and the open timeline's start body in the same tick, then the end
//! body the timeline's length later; a close is the same with 4 and the close timeline (Amrine
//! boss door 349.098 and 356.931). A change that comes before the last one's timeline ended
//! drops that end (the Amrine boss door's close end never went out: its open came 7.8 s into the
//! 8 s close). Starstone's arena blocker spawns with a card and a position when the boss fight
//! starts and its slot stops at the boss encounter's success.
//!
//! What changes a gate is the level script's server state machine, which no client data holds
//! (the rule source is Unknown). The sim runs the rules mined from the retail captures
//! ([`nw_content::dungeon_gates::GateRules`], Observed): an encounter's success, start or stage
//! start, a player's use of a switch, or a player coming into the boss encounter's volume (the
//! stand-in for the level script's boss area, Inferred). A close made by an encounter's start or
//! engage is undone when that encounter resets after a wipe (Inferred: the players must be able
//! to come back in).
//!
//! A level with no mined rule, and a gate of a mined level that no capture shows: every gate is
//! open from the start and no blocker spawns, so a run can never be blocked (Inferred). The
//! general rule "a gate opens when its nearest encounter succeeds, or when a switch nearer than
//! any encounter is used; the gate nearest the boss closes at its start and opens at its
//! success" reproduces 181 of the 984 mined changes of the non-switch gates (18.4 %, below the
//! 80 % bar; `gaterules.py` of the capture tools over 65 retail ledgers of 28 level scripts), so
//! it is not used.
//!
//! The object that offers to leave an expedition ([`Gate::offers_exit`]) stands beside the portal
//! stone's picture; the retail server spawns it (its spawner starts nothing itself). Ours comes
//! with the success of the encounter next to it, or stands from the start without one
//! (Inferred, `make-gate-rules.py`). Bug before: it was never sent, so a finished Amrine had no
//! way out at its stone (live 2026-12-25 02:59 UTC).
//!
//! While a gate stands, its slice's solids stand in every player's ground, those of its state
//! ([`crate::asset_solids`]; level-collision note section 5.2): the bridges the players cross,
//! the blockers and doors that stop them.

use std::sync::Arc;

use nw_content::dungeon_gates::{
    Entry, Gate, GateAction, GateLevel, GatePart, GateRule, LevelRules, TimelineRole, Trigger,
};
use nw_messages::timeline_state::{TIMELINE_TYPE_INDEX, TimelineState};
use nw_messages::{
    BundleMember, DEPLETED_GATHERABLE, DYNAMIC_SLICE_SUB_ID, GatherableControllerState,
    HEALTHY_GATHERABLE, InteractState, MemberState, RAW_ID_LEN,
};
use nw_sim_core::Position;
use nw_world::collision::{Body, SliceState};

use super::crafting::{Station, dynamic_ref};
use super::dungeon_script::DungeonRun;
use super::encounter_roots::{
    STATUS_IN_PROGRESS, STATUS_NOT_STARTED, STATUS_SUCCEEDED, VARIATION_CLASS, card, place_member,
    recorded, variation_body,
};
use super::teleport_pads::{Arrival, arrival_of};
use super::{Player, SimWorld};
use crate::asset_solids::{ShownSolids, SliceSolids};

/// The namespace of the `GdeRef`s of gate entities ("gatesdor").
const GATE_NAMESPACE: u64 = 0x6761_7465_7364_6f72;
/// The versions each timeline of a gate takes before its spawn: the entity's version counter
/// starts at this many times its timeline count, and goes up by one with each change of one of
/// its states (its gatherable, its interact state, a timeline's start or end). Observed: 4 on
/// the closed Amrine tall gate (two timelines, 243.836 s) and on the catacomb hidden gate (two),
/// 2 on the catacomb wall torch lever (one); the hidden gate went to 8 and then played at 6
/// (`CATACOMBS2` 431.572 and 431.605 s), the lever took its interact state twice and its
/// gatherable, then played at 6 and ended at 7 (431.572 to 436.938 s), and the Amrine boss door
/// played at 6 and ended at 7 after its gatherable change. Inferred for the other timeline
/// counts.
const VERSIONS_PER_TIMELINE: u64 = 2;
/// The `HasInteractors` a switch's interact state takes when its use begins (Observed:
/// `CATACOMBS2` 431.572 s, the one retail lever pull).
const ONE_INTERACTOR: u32 = 1;
/// Milliseconds per second.
const MS_PER_S: f32 = 1_000.0;
/// Half of an angle.
const HALF: f32 = 0.5;

/// What the level script did in one tick that a gate rule can name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ScriptEvent {
    /// The encounter of that name succeeded.
    EncounterSucceeded(String),
    /// The encounter started.
    EncounterStarted(String),
    /// A living player came into the running encounter's volume.
    EncounterEngaged(String),
    /// The running encounter reset (a wipe).
    EncounterReset(String),
    /// A stage of the encounter started: (encounter, stage).
    StageStarted(String, String),
    /// A player used the switch of that gate name.
    SwitchUsed(String),
    /// A player began to use the switch of that gate name.
    SwitchStarted(String),
}

/// A change of the gate entities for the sim to send.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum GateChange {
    /// Gate `gate` comes with its spawn members.
    Spawn {
        /// The gate's index in its level.
        gate: usize,
        /// Its card and states.
        members: Vec<BundleMember>,
    },
    /// The states of gate `gate` change.
    Change {
        /// The gate's index in its level.
        gate: usize,
        /// The changed states.
        members: Vec<BundleMember>,
    },
    /// Gate `gate`'s slot stops.
    Remove {
        /// The gate's index in its level.
        gate: usize,
    },
}

/// A timeline end that goes out later: (due time, component, length).
type TimelineEnd = (u64, u64, f32);

/// Which timeline plays with a gatherable change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Play<'a> {
    /// The timeline of that name, or none (a mined rule: retail played it, or none).
    Named(Option<&'a str>),
    /// The timeline of the new state's role ([`role_of`]).
    OfRole,
}

/// One gate of the running instance.
#[derive(Debug, Clone, PartialEq)]
struct LiveGate {
    def: Gate,
    gde_ref: [u8; RAW_ID_LEN],
    /// Its entity is in the world.
    present: bool,
    /// Its gatherable value.
    state: Option<u8>,
    /// The version of its timeline lists (one counter per entity).
    version: u64,
    end: Option<TimelineEnd>,
    /// The encounter whose start or engage closed it.
    closed_by: Option<String>,
    /// Its slot key in [`super::crafting::Stations`].
    number: Option<u64>,
    /// The slot keys of its parts ([`Gate::parts`]).
    part_numbers: Vec<u64>,
    /// The `GdeRef` it takes when it opens as a chest without a lock ([`Self::open_chest`]).
    opened_ref: [u8; RAW_ID_LEN],
    /// The variation row of the [`OPEN_CHEST`] it is; `None` for any other gate.
    open_chest: Option<u16>,
    /// Where it takes the player who uses it ([`super::teleport_pads`]).
    pad: Option<Arrival>,
    /// Set while it is used up: when it stands again, sim ms ([`LevelGates::object_used`]).
    back_at_ms: Option<u64>,
}

/// The gatherable state member of component `component`.
pub(super) fn gatherable_member(component: u64, state: u8) -> BundleMember {
    BundleMember {
        component,
        state: MemberState::GatherableController(GatherableControllerState {
            gatherable_state: Some(state),
        }),
    }
}

/// `seconds` in whole milliseconds (a timeline's length, a delay).
pub(super) fn seconds_ms(seconds: f32) -> u64 {
    // A length of at most a few minutes.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a length of a few seconds"
    )]
    let ms = (seconds.max(0.0) * MS_PER_S) as u64;
    ms
}

/// The 1647 member of component `component` in `state`; `None` (logged) when it cannot encode.
pub(super) fn timeline_member(component: u64, state: &TimelineState) -> Option<BundleMember> {
    match state.body() {
        Ok(body) => Some(BundleMember {
            component,
            state: MemberState::Recorded {
                class: TIMELINE_TYPE_INDEX,
                body,
            },
        }),
        Err(reason) => {
            tracing::warn!(component, %reason, "gate timeline body");
            None
        }
    }
}

/// The timeline role that plays when a gate takes `state`.
const fn role_of(state: u8) -> TimelineRole {
    match state {
        DEPLETED_GATHERABLE => TimelineRole::Open,
        HEALTHY_GATHERABLE => TimelineRole::Close,
        _ => TimelineRole::Other,
    }
}

/// How near a plate's middle a player stands on it, metres (Observed: the 3.0 m detection
/// sphere for players of `interactobject_pressureplate_ancient_locked` and
/// `dungeon_reekwater_pressureplate_large`).
const PLATE_RADIUS_M: f32 = 3.0;

/// Puts `changed` into `members`: each replaces the member of its component, or joins them.
pub(super) fn merge_members(members: &mut Vec<BundleMember>, changed: &[BundleMember]) {
    for change in changed {
        match members
            .iter_mut()
            .find(|member| member.component == change.component)
        {
            Some(member) => *member = change.clone(),
            None => members.push(change.clone()),
        }
    }
}

/// `gatherableState` Locked (client enum).
const LOCKED_GATHERABLE: u8 = 0x80;
/// The world's own loot chest (`slices/master_lootcontainer.dynamicslice`): it has no `Locked`
/// part and takes its pictures, its gatherable and its table from its variant.
const OPEN_CHEST: [u8; 16] = [
    0xb0, 0x0a, 0x72, 0xfe, 0xba, 0x8f, 0x5c, 0xd6, 0xa5, 0xfc, 0x01, 0x4f, 0x7e, 0x77, 0x17, 0x69,
];
/// The components of [`OPEN_CHEST`]'s variation, position and gatherable states.
const OPEN_CHEST_VARIATION: u64 = 1;
const OPEN_CHEST_POSITION: u64 = 2;
const OPEN_CHEST_GATHERABLE: u64 = 3;
/// The rows of `Abandoned_T3_L` and `Ancient_T3_L` in `Gatherable_LootContainers` (build
/// 25810808): both hold the gatherable `LootLargeT3` of the expeditions' chests.
const ABANDONED_CHEST_ROW: u16 = 6;
const ANCIENT_CHEST_ROW: u16 = 22;
/// The pictures of the ancient chest (`ancient_t3_l_chest`, `ancient_t3_l_loot`), for a chest
/// whose own slice draws it without parts.
const ANCIENT_CHEST_PARTS: [(&str, [u8; 16]); 2] = [
    (
        "Visual_Chest",
        [
            0x27, 0x4f, 0xd8, 0xf3, 0xf4, 0x35, 0x50, 0x80, 0x87, 0x40, 0x67, 0xfb, 0x25, 0xa2,
            0x24, 0xd3,
        ],
    ),
    (
        "Visual_Loot",
        [
            0x9b, 0x0f, 0x89, 0xe3, 0xc6, 0xad, 0x59, 0xe4, 0x8f, 0xad, 0x9d, 0x8d, 0x27, 0x4a,
            0x99, 0xa5,
        ],
    ),
];
/// The component of a chest picture's position state.
const CHEST_PART_POSITION: u64 = 1;
/// How long a used quest object of a trial (a smashed heartgem) is gone, ms (our choice: its
/// player goes on meanwhile, and another player of the group can still do its own step).
const USED_OBJECT_MS: u64 = 30_000;
/// What an opened chest's id namespace differs by from its locked one's: another object for the
/// client, not a change of the locked one.
const OPENED_NAMESPACE: u64 = 0x6f70_656e;

/// The version of `gate`'s timeline lists at its spawn ([`VERSIONS_PER_TIMELINE`]).
fn entry_version(gate: &Gate) -> u64 {
    VERSIONS_PER_TIMELINE.saturating_mul(u64::try_from(gate.timelines.len()).unwrap_or(u64::MAX))
}

impl LiveGate {
    fn new(def: Gate, namespace: u64, index: usize) -> Self {
        let version = entry_version(&def);
        Self {
            def,
            gde_ref: dynamic_ref(namespace, index),
            present: false,
            state: None,
            version,
            end: None,
            closed_by: None,
            number: None,
            part_numbers: Vec::new(),
            opened_ref: dynamic_ref(namespace ^ OPENED_NAMESPACE, index),
            open_chest: None,
            pad: None,
            back_at_ms: None,
        }
    }

    /// It is a locked expedition chest.
    fn is_locked_chest(&self) -> bool {
        self.def.container.is_some() && self.def.locked_component.is_some()
    }

    /// A locked expedition chest becomes the world's own chest of the same gatherable, which has
    /// no lock ([`OPEN_CHEST`]), under a new id. The client never left the `Locked` part of the
    /// expeditions' chest slices, whatever it was sent: live 2026-12-25 and 2026-12-26, every
    /// chest of Amrine but the candle's (which is of the world's own kind) stayed locked, with
    /// the gatherable state alone and with the interact states.
    fn open_chest(&mut self) {
        if self.def.parts.is_empty() {
            self.open_chest = Some(ANCIENT_CHEST_ROW);
            self.def.parts = ANCIENT_CHEST_PARTS
                .into_iter()
                .map(|(name, asset)| GatePart {
                    name: name.to_owned(),
                    asset,
                    position_component: CHEST_PART_POSITION,
                })
                .collect();
        } else {
            self.open_chest = Some(ABANDONED_CHEST_ROW);
        }
        self.gde_ref = self.opened_ref;
        self.def.position_component = Some(OPEN_CHEST_POSITION);
        self.def.gatherable_component = Some(OPEN_CHEST_GATHERABLE);
        self.def.interact_component = None;
        self.def.locked_component = None;
        self.def.timelines.clear();
        self.state = Some(HEALTHY_GATHERABLE);
        self.end = None;
    }

    /// The cards of its parts, each at its own place with an id made from its own: the parts of
    /// a loot container are what a player sees of it ([`Gate::parts`]).
    fn part_cards(&self) -> Vec<([u8; RAW_ID_LEN], Vec<BundleMember>)> {
        let half_yaw = self.def.yaw_deg.to_radians() * HALF;
        let namespace = u64::from_be_bytes(std::array::from_fn(|index| self.gde_ref[index]));
        self.def
            .parts
            .iter()
            .enumerate()
            .map(|(index, part)| {
                let gde_ref = dynamic_ref(namespace, index);
                (
                    gde_ref,
                    vec![
                        card(part.asset, gde_ref),
                        place_member(part.position_component, self.def.position, half_yaw),
                    ],
                )
            })
            .collect()
    }

    fn position(&self) -> Position {
        let [x, y, z] = self.def.position;
        Position { x, y, z }
    }

    /// Its spawn members: card, position, gatherable and every timeline, the one of its state
    /// stopped at its end and the others at 0.
    fn spawn_members(&self) -> Vec<BundleMember> {
        let asset = self.open_chest.map_or(self.def.asset, |_| OPEN_CHEST);
        let mut members = vec![card(asset, self.gde_ref)];
        members.extend(
            self.open_chest
                .map(|row| recorded(OPEN_CHEST_VARIATION, VARIATION_CLASS, variation_body(row))),
        );
        if let Some(component) = self.def.position_component {
            let half_yaw = self.def.yaw_deg.to_radians() * HALF;
            members.push(place_member(component, self.def.position, half_yaw));
        }
        if let (Some(component), Some(state)) = (self.def.gatherable_component, self.state) {
            members.push(gatherable_member(component, state));
        }
        if self.def.offers_exit() {
            members.extend(self.def.interact_component.map(|component| BundleMember {
                component,
                state: MemberState::Interact(InteractState {
                    enabled: Some(true),
                    has_interactors: None,
                }),
            }));
        }
        let current = self.state.map(role_of);
        for timeline in &self.def.timelines {
            let state =
                if current == Some(timeline.role()) && timeline.role() != TimelineRole::Other {
                    TimelineState::end(self.version, timeline.length_s)
                } else {
                    TimelineState::unplayed(self.version)
                };
            members.extend(timeline_member(timeline.component, &state));
        }
        members
    }

    /// It takes gatherable `state` at `now_ms`, with the timeline `play` names; `None` when
    /// nothing changes.
    fn set(&mut self, state: u8, play: Play<'_>, now_ms: u64) -> Option<Vec<BundleMember>> {
        if !self.present || self.state == Some(state) {
            return None;
        }
        self.state = Some(state);
        let mut members: Vec<BundleMember> = self
            .def
            .gatherable_component
            .map(|component| gatherable_member(component, state))
            .into_iter()
            .collect();
        if !members.is_empty() {
            self.version += 1;
        }
        let played = match play {
            Play::Named(name) => {
                name.and_then(|name| self.def.timelines.iter().find(|t| t.name == name))
            }
            Play::OfRole => self.def.timeline(role_of(state)),
        };
        self.end = None;
        if let Some(played) = played {
            self.version += 1;
            members.extend(timeline_member(
                played.component,
                &TimelineState::start(self.version),
            ));
            self.end = Some((
                now_ms.saturating_add(seconds_ms(played.length_s)),
                played.component,
                played.length_s,
            ));
        }
        Some(members)
    }
}

impl LiveGate {
    /// Its interact state changes to `state` (a switch's use begins or ends); `None` for a
    /// gate without an interact state or out of the world.
    fn interact(&mut self, state: InteractState) -> Option<Vec<BundleMember>> {
        let component = self.def.interact_component.filter(|_| self.present)?;
        self.version += 1;
        Some(vec![BundleMember {
            component,
            state: MemberState::Interact(state),
        }])
    }
}

/// The interact state a switch named by `event` takes: one interactor when its use begins, no
/// longer enabled when it ends (Observed: the catacomb wall torch lever, `CATACOMBS2` 431.572
/// and 433.574 s).
fn interact_change(event: &ScriptEvent) -> Option<(&str, InteractState)> {
    match event {
        ScriptEvent::SwitchStarted(name) => Some((
            name,
            InteractState {
                enabled: None,
                has_interactors: Some(ONE_INTERACTOR),
            },
        )),
        ScriptEvent::SwitchUsed(name) => Some((
            name,
            InteractState {
                enabled: Some(false),
                has_interactors: None,
            },
        )),
        _ => None,
    }
}

/// Whether `trigger` names `event`.
fn fires(trigger: &Trigger, event: &ScriptEvent) -> bool {
    match (trigger, event) {
        (Trigger::EncounterSucceeded { encounter }, ScriptEvent::EncounterSucceeded(name))
        | (Trigger::EncounterStarted { encounter }, ScriptEvent::EncounterStarted(name))
        | (Trigger::EncounterEngaged { encounter }, ScriptEvent::EncounterEngaged(name)) => {
            encounter == name
        }
        (
            Trigger::StageStarted { encounter, stage },
            ScriptEvent::StageStarted(name, stage_name),
        ) => encounter == name && stage == stage_name,
        (Trigger::SwitchUsed { switch }, ScriptEvent::SwitchUsed(name))
        | (Trigger::SwitchStarted { switch }, ScriptEvent::SwitchStarted(name)) => switch == name,
        _ => false,
    }
}

/// The encounter whose start or engage `trigger` names.
fn closing_encounter(trigger: &Trigger) -> Option<&str> {
    match trigger {
        Trigger::EncounterStarted { encounter } | Trigger::EncounterEngaged { encounter } => {
            Some(encounter)
        }
        _ => None,
    }
}

/// The gates of the running instance and their rules.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct LevelGates {
    gates: Vec<LiveGate>,
    /// The rules: (gate index, rule).
    rules: Vec<(usize, GateRule)>,
    /// Switches used since the last step.
    switches_used: Vec<String>,
    /// Switches whose use began since the last step.
    switches_started: Vec<String>,
    /// What the script did that a rule of several triggers waits for ([`GateRule::and`]).
    happened: Vec<ScriptEvent>,
    /// The encounter statuses of the last step.
    watch: EncounterWatch,
    /// The solids of the standing gates.
    solids: ShownSolids,
}

impl LevelGates {
    /// The gates of `level` with the mined `rules` of its level script (`None`: every gate open
    /// from the start), their ids in `namespace`; and their entry spawns.
    pub(super) fn new(
        level: &GateLevel,
        rules: Option<&LevelRules>,
        namespace: u64,
    ) -> (Self, Vec<GateChange>) {
        let mut gates: Vec<LiveGate> = level
            .gates
            .iter()
            .enumerate()
            .map(|(index, gate)| LiveGate::new(gate.clone(), namespace, index))
            .collect();
        let mut all_rules = Vec::new();
        let mut spawns = Vec::new();
        for (index, gate) in gates.iter_mut().enumerate() {
            gate.pad = arrival_of(&level.script_slice, &gate.def.name);
            let mined = rules.and_then(|rules| rules.of_gate(&gate.def.name));
            let entry = match mined {
                Some(set) => set.entry,
                // A teleport pad offers its use in this state alone.
                None if gate.pad.is_some() => Entry::Present {
                    state: Some(HEALTHY_GATHERABLE),
                },
                // An expedition chest without a rule is open from the start (the user,
                // 2026-12-26).
                None if gate.def.container.is_some() => Entry::Present {
                    state: Some(HEALTHY_GATHERABLE),
                },
                None if gate.def.gatherable_component.is_some() => Entry::Present {
                    state: Some(gate.def.entry_state.unwrap_or(DEPLETED_GATHERABLE)),
                },
                None if gate.def.offers_exit() => Entry::Present { state: None },
                None => Entry::Absent,
            };
            if let Some(set) = mined {
                all_rules.extend(set.rules.iter().map(|rule| (index, rule.clone())));
            }
            if let Entry::Present { state } = entry {
                gate.present = true;
                gate.state = state;
                if gate.is_locked_chest() && state != Some(LOCKED_GATHERABLE) {
                    gate.open_chest();
                }
                spawns.push(GateChange::Spawn {
                    gate: index,
                    members: gate.spawn_members(),
                });
            }
        }
        let gates = Self {
            gates,
            rules: all_rules,
            switches_used: Vec::new(),
            switches_started: Vec::new(),
            happened: Vec::new(),
            watch: EncounterWatch::default(),
            solids: ShownSolids::default(),
        };
        (gates, spawns)
    }

    /// The cards of the parts of gate `gate`, and its place.
    fn part_cards(&self, gate: usize) -> Vec<([u8; RAW_ID_LEN], Vec<BundleMember>)> {
        self.gates
            .get(gate)
            .map(LiveGate::part_cards)
            .unwrap_or_default()
    }

    /// The parts of gate `gate` have the slot keys `numbers`; returns those they had.
    fn set_part_numbers(&mut self, gate: usize, numbers: Vec<u64>) -> Vec<u64> {
        self.gates
            .get_mut(gate)
            .map(|live| std::mem::replace(&mut live.part_numbers, numbers))
            .unwrap_or_default()
    }

    /// Gate `gate`'s entity has slot key `number`.
    pub(super) fn set_number(&mut self, gate: usize, number: Option<u64>) {
        if let Some(live) = self.gates.get_mut(gate) {
            live.number = number;
        }
    }

    /// The slot key of gate `gate`.
    pub(super) fn number(&self, gate: usize) -> Option<u64> {
        self.gates.get(gate).and_then(|live| live.number)
    }

    /// The solids of the standing gates, each in its gatherable state (a gate without one stands
    /// as it spawns: healthy), from the level's deferred slices `solids`.
    fn standing_bodies(&self, solids: &SliceSolids) -> Vec<Body> {
        self.gates
            .iter()
            .filter(|live| live.present)
            .filter(|live| !(live.def.opens_healthy() && live.state == Some(HEALTHY_GATHERABLE)))
            .flat_map(|live| {
                let state = match live.state {
                    Some(DEPLETED_GATHERABLE) => SliceState::Depleted,
                    _ => SliceState::Healthy,
                };
                solids.bodies_in(
                    live.def.asset,
                    DYNAMIC_SLICE_SUB_ID,
                    live.def.position,
                    state,
                )
            })
            .collect()
    }

    /// The slot keys of every gate in the world.
    pub(super) fn numbers(&self) -> impl Iterator<Item = u64> + '_ {
        self.gates.iter().filter_map(|live| live.number)
    }

    /// The `GdeRef` and place of gate `gate`.
    pub(super) fn identity(&self, gate: usize) -> Option<([u8; RAW_ID_LEN], Position)> {
        self.gates
            .get(gate)
            .map(|live| (live.gde_ref, live.position()))
    }

    /// The slot key of the standing gate with `GdeRef` `gde_ref` within `reach_m` of
    /// `position` (a switch a player gathers); a loot container is none: its gather is that of
    /// the level's gather point it stands on, with its loot and each player's own lock.
    pub(super) fn switch_at(
        &self,
        gde_ref: &[u8; RAW_ID_LEN],
        position: Position,
        reach_m: f32,
    ) -> Option<u64> {
        self.gates
            .iter()
            .find(|live| {
                live.present
                    && live.def.container.is_none()
                    && live.gde_ref == *gde_ref
                    && live.position().horizontal_distance(position) <= reach_m
            })
            .and_then(|live| live.number)
    }

    /// The slot keys of the waiting plates that one of the players at `players` stands on
    /// ([`PLATE_RADIUS_M`]). One player on one plate is enough: a solo player can go on.
    fn plates_under(&self, players: &[Position]) -> Vec<u64> {
        self.gates
            .iter()
            .filter(|live| {
                live.present && live.state == Some(HEALTHY_GATHERABLE) && live.def.is_plate()
            })
            .filter(|live| {
                let at = live.position();
                players.iter().any(|player| {
                    player.horizontal_distance(at) <= PLATE_RADIUS_M
                        && (player.z - at.z).abs() <= PLATE_RADIUS_M
                })
            })
            .filter_map(|live| live.number)
            .collect()
    }

    /// The gate of slot key `number`, when its use changes the gates: a teleport pad's does not,
    /// it stays as it is for the next player.
    fn switch(&self, number: u64) -> Option<&LiveGate> {
        self.gates
            .iter()
            .find(|live| live.number == Some(number) && live.pad.is_none())
    }

    /// Where the pad of slot key `number` leads; `None` for another gate.
    pub(super) fn pad_arrival(&self, number: u64) -> Option<Arrival> {
        self.gates
            .iter()
            .find(|live| live.number == Some(number))
            .and_then(|live| live.pad)
    }

    /// A player used the gate of slot key `number` (its gather ended).
    pub(super) fn switch_used(&mut self, number: u64) {
        if let Some(live) = self.switch(number) {
            self.switches_used.push(live.def.name.clone());
        }
    }

    /// A player finished its gather of the quest object of gatherable `gatherable` at `now_ms`: it
    /// goes from the next step on, and stands again [`USED_OBJECT_MS`] later for the next player.
    fn object_used(&mut self, gatherable: &str, now_ms: u64) {
        for live in &mut self.gates {
            let its = live.def.container.as_deref();
            if live.present && its.is_some_and(|id| id.eq_ignore_ascii_case(gatherable)) {
                live.back_at_ms = Some(now_ms.saturating_add(USED_OBJECT_MS));
            }
        }
    }

    /// A player began to use the gate of slot key `number` (its gather started).
    pub(super) fn switch_started(&mut self, number: u64) {
        if let Some(live) = self.switch(number) {
            self.switches_started.push(live.def.name.clone());
        }
    }

    /// One step at `now_ms` with the script's `events` (and the switches begun and used since
    /// the last step): the rules that fire, the reopenings after a reset, and the timeline ends
    /// due.
    pub(super) fn step(&mut self, events: &[ScriptEvent], now_ms: u64) -> Vec<GateChange> {
        let mut events = events.to_vec();
        events.extend(
            std::mem::take(&mut self.switches_started)
                .into_iter()
                .map(ScriptEvent::SwitchStarted),
        );
        events.extend(
            std::mem::take(&mut self.switches_used)
                .into_iter()
                .map(ScriptEvent::SwitchUsed),
        );
        let mut changes = Vec::new();
        for event in &events {
            if let Some((switch, state)) = interact_change(event) {
                for (index, live) in self.gates.iter_mut().enumerate() {
                    if live.def.name == switch
                        && let Some(members) = live.interact(state)
                    {
                        changes.push(GateChange::Change {
                            gate: index,
                            members,
                        });
                    }
                }
            }
            if let ScriptEvent::EncounterReset(name) = event {
                for (index, live) in self.gates.iter_mut().enumerate() {
                    if live.closed_by.as_deref() == Some(name.as_str()) {
                        live.closed_by = None;
                        if let Some(members) = live.set(DEPLETED_GATHERABLE, Play::OfRole, now_ms) {
                            changes.push(GateChange::Change {
                                gate: index,
                                members,
                            });
                        }
                    }
                }
            }
            self.happened.push(event.clone());
            for (index, rule) in &self.rules {
                let of_rule = || std::iter::once(&rule.when).chain(&rule.and);
                if !of_rule().any(|trigger| fires(trigger, event))
                    || !of_rule()
                        .all(|trigger| self.happened.iter().any(|event| fires(trigger, event)))
                {
                    continue;
                }
                let Some(live) = self.gates.get_mut(*index) else {
                    continue;
                };
                match &rule.then {
                    GateAction::Set { state, .. }
                        if live.is_locked_chest() && *state != LOCKED_GATHERABLE =>
                    {
                        if live.present {
                            changes.push(GateChange::Remove { gate: *index });
                        }
                        live.open_chest();
                        live.present = true;
                        tracing::info!(chest = live.def.name, "chest unlocks");
                        changes.push(GateChange::Spawn {
                            gate: *index,
                            members: live.spawn_members(),
                        });
                    }
                    GateAction::Set { state, timeline } => {
                        if let Some(members) =
                            live.set(*state, Play::Named(timeline.as_deref()), now_ms)
                        {
                            live.closed_by = (*state == HEALTHY_GATHERABLE)
                                .then(|| closing_encounter(&rule.when).map(str::to_owned))
                                .flatten();
                            changes.push(GateChange::Change {
                                gate: *index,
                                members,
                            });
                        }
                    }
                    GateAction::Spawn if !live.present => {
                        live.present = true;
                        live.state = live.def.gatherable_component.map(|_| HEALTHY_GATHERABLE);
                        live.closed_by = closing_encounter(&rule.when).map(str::to_owned);
                        changes.push(GateChange::Spawn {
                            gate: *index,
                            members: live.spawn_members(),
                        });
                    }
                    GateAction::Remove if live.present => {
                        live.present = false;
                        live.end = None;
                        live.closed_by = None;
                        changes.push(GateChange::Remove { gate: *index });
                    }
                    GateAction::Spawn | GateAction::Remove => {}
                }
            }
        }
        for (index, live) in self.gates.iter_mut().enumerate() {
            let Some(back_at_ms) = live.back_at_ms else {
                continue;
            };
            if live.present {
                live.present = false;
                changes.push(GateChange::Remove { gate: index });
            } else if now_ms >= back_at_ms {
                live.back_at_ms = None;
                live.present = true;
                live.state = live.def.gatherable_component.map(|_| HEALTHY_GATHERABLE);
                changes.push(GateChange::Spawn {
                    gate: index,
                    members: live.spawn_members(),
                });
            }
        }
        for (index, live) in self.gates.iter_mut().enumerate() {
            let Some((due_ms, component, length_s)) = live.end else {
                continue;
            };
            if now_ms < due_ms {
                continue;
            }
            live.end = None;
            live.version += 1;
            if let Some(member) =
                timeline_member(component, &TimelineState::end(live.version, length_s))
            {
                changes.push(GateChange::Change {
                    gate: index,
                    members: vec![member],
                });
            }
        }
        changes
    }
}

/// The encounter statuses a script showed at the last step, to tell what changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct EncounterWatch {
    managers: Vec<u32>,
    stages: Vec<Vec<u32>>,
    engaged: Vec<bool>,
}

impl EncounterWatch {
    /// What changed in `run` since the last call.
    pub(super) fn events(&mut self, run: &DungeonRun) -> Vec<ScriptEvent> {
        let encounters = &run.script().encounters;
        self.managers.resize(encounters.len(), STATUS_NOT_STARTED);
        self.stages.resize(encounters.len(), Vec::new());
        self.engaged.resize(encounters.len(), false);
        let mut events = Vec::new();
        for (index, encounter) in encounters.iter().enumerate() {
            let Some((manager, stages)) = run.client_status(index) else {
                continue;
            };
            let name = &encounter.name;
            let before = self.managers[index];
            if manager != before {
                match manager {
                    STATUS_IN_PROGRESS => events.push(ScriptEvent::EncounterStarted(name.clone())),
                    STATUS_SUCCEEDED => events.push(ScriptEvent::EncounterSucceeded(name.clone())),
                    STATUS_NOT_STARTED if before == STATUS_IN_PROGRESS => {
                        events.push(ScriptEvent::EncounterReset(name.clone()));
                    }
                    _ => {}
                }
            }
            let known = &self.stages[index];
            for (stage, status) in stages.iter().enumerate() {
                let was = known.get(stage).copied().unwrap_or(STATUS_NOT_STARTED);
                if *status == STATUS_IN_PROGRESS && was != STATUS_IN_PROGRESS {
                    let stage_name = encounter
                        .stages
                        .get(stage)
                        .map(|def| def.name.clone())
                        .unwrap_or_default();
                    events.push(ScriptEvent::StageStarted(name.clone(), stage_name));
                }
            }
            let engaged = manager == STATUS_IN_PROGRESS && run.engaged(index);
            if engaged && !self.engaged[index] {
                events.push(ScriptEvent::EncounterEngaged(name.clone()));
            }
            self.managers[index] = manager;
            self.stages[index] = stages;
            self.engaged[index] = engaged;
        }
        events
    }
}

impl SimWorld {
    /// The gates of game mode `game_mode`'s level for the instance whose ids take `salt` (a
    /// catacombs run's: its secret doors and levers, [`super::catacombs`]): the last instance's
    /// gates go, the new ones spawn in their entry state.
    pub(super) fn start_gates(&mut self, game_mode: Option<&str>, salt: u64) {
        self.stop_gates();
        if let Some((level, rules)) = self
            .catacomb_run()
            .map(super::catacombs::CatacombRun::gates)
        {
            self.spawn_gates(&level, Some(&rules), salt);
            return;
        }
        let content = std::sync::Arc::clone(&self.content);
        let Some(level) = game_mode.and_then(|mode| content.dungeon_gates.of_mode(mode)) else {
            return;
        };
        let rules = content.dungeon_gate_rules.of_level(&level.script_slice);
        self.spawn_gates(level, rules, salt);
    }

    /// The gates of `level` with its `rules`, their ids salted with `salt`, in the world.
    fn spawn_gates(&mut self, level: &GateLevel, rules: Option<&LevelRules>, salt: u64) {
        tracing::info!(
            level = %level.script_slice,
            gates = level.gates.len(),
            mined = rules.is_some(),
            "dungeon gates"
        );
        let namespace = GATE_NAMESPACE ^ self.me.generation ^ salt;
        let (gates, spawns) = LevelGates::new(level, rules, namespace);
        self.dungeon_gates = Some(gates);
        self.apply_gate_changes(spawns);
        self.sync_gate_solids();
    }

    /// The gates of the instance that ended go, and their solids with them.
    pub(super) fn stop_gates(&mut self) {
        if let Some(gates) = self.dungeon_gates.take() {
            for number in gates.numbers() {
                self.stations.remove_camp(number);
            }
            if let Some(shown) = gates.solids.index() {
                let mut query = self.world.query::<&mut Player>();
                for mut player in query.iter_mut(&mut self.world) {
                    if player
                        .solids
                        .as_ref()
                        .is_some_and(|held| Arc::ptr_eq(held, shown))
                    {
                        player.solids = None;
                    }
                }
            }
        }
    }

    /// The standing gates' solids, in every player's ground. A catacombs run's players stand on
    /// its tiles' solids instead ([`super::catacombs`]), which its gates have none of.
    fn sync_gate_solids(&mut self) {
        if self.catacomb_run().is_some() {
            return;
        }
        let Some(gates) = &mut self.dungeon_gates else {
            return;
        };
        let bodies = gates.standing_bodies(&self.content.slice_solids);
        gates.solids.show(&self.content.slice_solids, bodies);
        let shown = gates.solids.index();
        let mut query = self.world.query::<&mut Player>();
        for mut player in query.iter_mut(&mut self.world) {
            let same = match (&player.solids, shown) {
                (Some(held), Some(shown)) => Arc::ptr_eq(held, shown),
                (held, shown) => held.is_none() && shown.is_none(),
            };
            if !same {
                player.solids = shown.cloned();
            }
        }
    }

    /// The plates that living players stand on are used, as a switch is by its gather: their
    /// rules fire and the run's task of them ends.
    fn use_plates(&mut self) {
        let standing = self.standing_players();
        let used = self
            .dungeon_gates
            .as_ref()
            .map(|gates| gates.plates_under(&standing))
            .unwrap_or_default();
        for plate in used {
            tracing::info!(plate, "pressure plate used");
            self.expedition_object_used(plate);
            self.gate_switch_used(plate);
        }
    }

    /// Where the living players stand.
    fn standing_players(&mut self) -> Vec<Position> {
        let mut query = self
            .world
            .query::<(&Player, &super::Body, &super::Vitals)>();
        query
            .iter(&self.world)
            .filter(|(_, _, vitals)| vitals.spawned && !vitals.health.is_dead())
            .map(|(_, body, _)| body.motion.position())
            .collect()
    }

    /// The gates' part of the tick at `now_ms`, after `run`'s step.
    pub(super) fn tick_gates(&mut self, run: &DungeonRun, now_ms: u64) {
        self.use_plates();
        let Some(mut gates) = self.dungeon_gates.take() else {
            return;
        };
        let events = gates.watch.events(run);
        let changes = gates.step(&events, now_ms);
        self.dungeon_gates = Some(gates);
        self.apply_gate_changes(changes);
        self.sync_gate_solids();
    }

    /// The slot key of the switch with `GdeRef` `gde_ref` within `reach_m` of `position`.
    pub(super) fn gate_switch_at(
        &self,
        gde_ref: &[u8; RAW_ID_LEN],
        position: Position,
        reach_m: f32,
    ) -> Option<u64> {
        self.dungeon_gates
            .as_ref()
            .and_then(|gates| gates.switch_at(gde_ref, position, reach_m))
    }

    /// A player's gather of the gate of slot key `number` ended.
    pub(super) fn gate_switch_used(&mut self, number: u64) {
        if let Some(gates) = &mut self.dungeon_gates {
            gates.switch_used(number);
        }
    }

    /// A player's gather of the trial's quest object of gatherable `gatherable` ended at
    /// `now_ms`. Player report 2026-12-28 00:02 UTC: the heartgem of Caer Dun stayed whole after
    /// each of ten complete smashes, so its player went on smashing.
    pub(super) fn gate_object_used(&mut self, gatherable: &str, now_ms: u64) {
        if let Some(gates) = &mut self.dungeon_gates {
            gates.object_used(gatherable, now_ms);
        }
    }

    /// A player's gather of the gate of slot key `number` started.
    pub(super) fn gate_switch_started(&mut self, number: u64) {
        if let Some(gates) = &mut self.dungeon_gates {
            gates.switch_started(number);
        }
    }

    fn apply_gate_changes(&mut self, changes: Vec<GateChange>) {
        for change in changes {
            let Some(gates) = &mut self.dungeon_gates else {
                return;
            };
            match change {
                GateChange::Spawn { gate, members } => {
                    let Some((gde_ref, position)) = gates.identity(gate) else {
                        continue;
                    };
                    let number = self.stations.place_camp(|_| Station {
                        gde_ref,
                        position,
                        station_type: String::new(),
                        name: Vec::new(),
                        members,
                    });
                    gates.set_number(gate, Some(number));
                    let mut numbers = Vec::new();
                    for (gde_ref, members) in gates.part_cards(gate) {
                        numbers.push(self.stations.place_camp(|_| Station {
                            gde_ref,
                            position,
                            station_type: String::new(),
                            name: Vec::new(),
                            members,
                        }));
                    }
                    gates.set_part_numbers(gate, numbers);
                }
                GateChange::Change { gate, members } => {
                    if let Some(number) = gates.number(gate) {
                        self.stations.change_camp(
                            number,
                            |spawn| merge_members(spawn, &members),
                            members.clone(),
                        );
                    }
                }
                GateChange::Remove { gate } => {
                    if let Some(number) = gates.number(gate) {
                        self.stations.remove_camp(number);
                    }
                    gates.set_number(gate, None);
                    for number in gates.set_part_numbers(gate, Vec::new()) {
                        self.stations.remove_camp(number);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
pub(in crate::world) mod tests {
    use nw_content::dungeon_gates::GateRuleSet;
    use nw_content::dungeon_gates::GateTimeline;

    use super::super::crafting::{CARD_COMPONENT, Stations};
    use super::super::slots::Slot;
    use super::*;

    const NOW: u64 = 10_000;
    const GATE_S: f32 = 8.0;
    const GATE_MS: u64 = 8_000;
    const NAMESPACE: u64 = 7;
    const POSITION: u64 = 1;
    const GATHERABLE: u64 = 2;
    const CLOSE_TIMELINE: u64 = 3;
    const OPEN_TIMELINE: u64 = 4;
    /// An Amrine-shaped made-up level: an exit door, the boss door and the portal stone.
    const EXIT_DOOR: &str = "ChamberExitDoor";
    const BOSS_DOOR: &str = "ObeliskEntryDoor";
    const PORTAL: &str = "PortalStoneArt";
    const CHAMBER: &str = "EncounterChamber";
    const BOSS: &str = "EncounterBoss";
    /// The version of a test gate (two timelines) at its spawn: retail's 4 (Amrine 243.836 s).
    const ENTRY: u64 = 4;

    fn gate(name: &str, at: [f32; 3]) -> Gate {
        Gate {
            name: name.to_owned(),
            entity: 1,
            slice: "slices/test/gate.dynamicslice".to_owned(),
            asset: [9; 16],
            position: at,
            yaw_deg: 90.0,
            position_component: Some(POSITION),
            gatherable_component: Some(GATHERABLE),
            interact_component: None,
            container: None,
            parts: Vec::new(),
            locked_component: None,
            entry_state: None,
            timelines: vec![
                GateTimeline {
                    name: "Timeline_Close".to_owned(),
                    component: CLOSE_TIMELINE,
                    length_s: GATE_S,
                    plays_in: None,
                },
                GateTimeline {
                    name: "Timeline_Open".to_owned(),
                    component: OPEN_TIMELINE,
                    length_s: GATE_S,
                    plays_in: None,
                },
            ],
        }
    }

    pub(in crate::world) fn level() -> GateLevel {
        GateLevel {
            script_slice: "slices/dungeon/levelscripts/test.dynamicslice".to_owned(),
            level: "nw_dungeon_test_00".to_owned(),
            game_modes: vec!["DungeonTest".to_owned()],
            gates: vec![
                gate(EXIT_DOOR, [895.5, 797.3, 145.2]),
                gate(BOSS_DOOR, [899.7, 861.6, 141.8]),
                gate(PORTAL, [868.2, 891.9, 142.6]),
            ],
        }
    }

    fn set(state: u8, timeline: &str) -> GateAction {
        GateAction::Set {
            state,
            timeline: Some(timeline.to_owned()),
        }
    }

    fn rules() -> LevelRules {
        let succeeded = |encounter: &str| Trigger::EncounterSucceeded {
            encounter: encounter.to_owned(),
        };
        let closed = Entry::Present {
            state: Some(HEALTHY_GATHERABLE),
        };
        let rule = |when, then| GateRule {
            when,
            and: Vec::new(),
            then,
        };
        LevelRules {
            script_slice: level().script_slice,
            ledgers: vec!["test".to_owned()],
            gates: vec![
                GateRuleSet {
                    gate: EXIT_DOOR.to_owned(),
                    entry: closed,
                    rules: vec![rule(
                        succeeded(CHAMBER),
                        set(DEPLETED_GATHERABLE, "Timeline_Open"),
                    )],
                },
                GateRuleSet {
                    gate: BOSS_DOOR.to_owned(),
                    entry: closed,
                    rules: vec![
                        rule(
                            succeeded(CHAMBER),
                            set(DEPLETED_GATHERABLE, "Timeline_Open"),
                        ),
                        rule(
                            Trigger::EncounterEngaged {
                                encounter: BOSS.to_owned(),
                            },
                            set(HEALTHY_GATHERABLE, "Timeline_Close"),
                        ),
                        rule(succeeded(BOSS), set(DEPLETED_GATHERABLE, "Timeline_Open")),
                    ],
                },
                GateRuleSet {
                    gate: PORTAL.to_owned(),
                    entry: closed,
                    rules: vec![rule(
                        succeeded(BOSS),
                        set(DEPLETED_GATHERABLE, "Timeline_Open"),
                    )],
                },
            ],
        }
    }

    fn body_of(members: &[BundleMember], component: u64) -> Option<Vec<u8>> {
        members.iter().find_map(|member| match &member.state {
            MemberState::Recorded { body, .. } if member.component == component => {
                Some(body.clone())
            }
            _ => None,
        })
    }

    fn gatherable_of(members: &[BundleMember]) -> Option<u8> {
        members.iter().find_map(|member| match &member.state {
            MemberState::GatherableController(state) if member.component == GATHERABLE => {
                state.gatherable_state
            }
            _ => None,
        })
    }

    fn change_of(changes: &[GateChange], wanted: usize) -> Option<&[BundleMember]> {
        changes.iter().find_map(|change| match change {
            GateChange::Change { gate, members } if *gate == wanted => Some(members.as_slice()),
            _ => None,
        })
    }

    #[test]
    fn an_encounter_success_opens_its_door_in_the_same_tick_and_ends_the_timeline_later() {
        let rules = rules();
        let (mut gates, spawns) = LevelGates::new(&level(), Some(&rules), NAMESPACE);
        assert_eq!(spawns.len(), 3, "every mined gate spawns closed");
        let changes = gates.step(&[ScriptEvent::EncounterSucceeded(CHAMBER.to_owned())], NOW);
        let opened = change_of(&changes, 0).expect("the exit door changes");
        assert_eq!(gatherable_of(opened), Some(DEPLETED_GATHERABLE));
        assert_eq!(
            body_of(opened, OPEN_TIMELINE),
            Some(TimelineState::start(ENTRY + 2).body().expect("start"))
        );
        assert!(
            change_of(&changes, 1).is_some(),
            "the boss door opens with it"
        );
        assert!(gates.step(&[], NOW + GATE_MS - 1).is_empty());
        let ended = gates.step(&[], NOW + GATE_MS);
        assert_eq!(
            body_of(change_of(&ended, 0).expect("end"), OPEN_TIMELINE),
            Some(TimelineState::end(ENTRY + 3, GATE_S).body().expect("end"))
        );
    }

    /// Player report 2026-12-26 ("Lost Legacy" does not complete): the two doors to the crown
    /// stand closed when the trial starts, and both open in the tick Gawain falls.
    #[cfg(feature = "local-data")]
    #[test]
    fn gawain_s_two_doors_stand_closed_until_he_falls() {
        use nw_content::dungeon_gates::{DungeonGates, GateRules};

        let layout = nw_content::layout::repo_layout();
        let content = DungeonGates::load(&layout).expect("gates");
        let level = content.of_mode("QuestGawain").expect("the trial");
        let rules = GateRules::load(&layout).expect("rules");
        let (mut gates, spawns) =
            LevelGates::new(level, rules.of_level(&level.script_slice), NAMESPACE);
        let state = |members: &[BundleMember]| {
            members.iter().find_map(|member| match &member.state {
                MemberState::GatherableController(state) => state.gatherable_state,
                _ => None,
            })
        };
        let doors = ["GawainsDoorLeft", "GawainsDoorRight"]
            .map(|name| level.gate(name).expect("the door").0);
        for door in doors {
            let stood = spawns.iter().find_map(|spawn| match spawn {
                GateChange::Spawn { gate, members, .. } if *gate == door => Some(state(members)),
                _ => None,
            });
            assert_eq!(
                stood,
                Some(Some(HEALTHY_GATHERABLE)),
                "door {door} at the start"
            );
        }
        let changes = gates.step(&[ScriptEvent::EncounterSucceeded(BOSS.to_owned())], NOW);
        for door in doors {
            let opened = change_of(&changes, door).expect("the door changes");
            assert_eq!(
                state(opened),
                Some(DEPLETED_GATHERABLE),
                "door {door} opens"
            );
        }
    }

    /// Player report 2026-12-26: J. O. stood in Gawain's crown room and had nothing to take. The
    /// quest objects that a trial's script places stand, seen, from the start of the trial.
    #[cfg(feature = "local-data")]
    #[test]
    fn the_quest_objects_of_a_trial_stand_from_its_start() {
        use nw_content::dungeon_gates::{DungeonGates, GateRules};

        let layout = nw_content::layout::repo_layout();
        let content = DungeonGates::load(&layout).expect("gates");
        let rules = GateRules::load(&layout).expect("rules");
        for (mode, name, parts) in [
            ("QuestGawain", "DefeatGawain_Crown", 2),
            ("QuestCaerDun", "PlaceHeartgem", 0),
            ("QuestCaerDun", "SmashHeartgem", 1),
        ] {
            let level = content.of_mode(mode).expect("the trial");
            let object = level.gate(name).expect(name).0;
            let (gates, spawns) =
                LevelGates::new(level, rules.of_level(&level.script_slice), NAMESPACE);
            let members = spawns
                .iter()
                .find_map(|spawn| match spawn {
                    GateChange::Spawn { gate, members, .. } if *gate == object => Some(members),
                    _ => None,
                })
                .expect(name);
            assert_eq!(gatherable_of(members), Some(HEALTHY_GATHERABLE), "{name}");
            assert_eq!(gates.gates[object].part_cards().len(), parts, "{name}");
            // Used up, it goes for a while.
            let mut gates = gates;
            let Some(gatherable) = gates.gates[object].def.container.clone() else {
                continue;
            };
            gates.object_used(&gatherable, NOW);
            let gone = gates.step(&[], NOW);
            assert!(
                matches!(gone[..], [GateChange::Remove { gate }] if gate == object),
                "{name}"
            );
            assert!(
                gates.step(&[], NOW + USED_OBJECT_MS - 1).is_empty(),
                "{name}"
            );
            let back = gates.step(&[], NOW + USED_OBJECT_MS);
            assert!(matches!(back[..], [GateChange::Spawn { gate, .. }] if gate == object));
            assert!(
                gates.step(&[], NOW + 2 * USED_OBJECT_MS).is_empty(),
                "{name}"
            );
        }
    }

    #[test]
    fn the_boss_door_closes_at_engage_and_opens_with_the_portal_stone_at_success() {
        let rules = rules();
        let (mut gates, _) = LevelGates::new(&level(), Some(&rules), NAMESPACE);
        gates.step(&[ScriptEvent::EncounterSucceeded(CHAMBER.to_owned())], NOW);
        let closed = gates.step(&[ScriptEvent::EncounterEngaged(BOSS.to_owned())], NOW + 1);
        let door = change_of(&closed, 1).expect("the boss door closes");
        assert_eq!(gatherable_of(door), Some(HEALTHY_GATHERABLE));
        assert!(body_of(door, CLOSE_TIMELINE).is_some());
        let opened = gates.step(
            &[ScriptEvent::EncounterSucceeded(BOSS.to_owned())],
            NOW + GATE_MS,
        );
        assert_eq!(
            gatherable_of(change_of(&opened, 1).expect("door")),
            Some(DEPLETED_GATHERABLE)
        );
        assert_eq!(
            gatherable_of(change_of(&opened, 2).expect("portal stone")),
            Some(DEPLETED_GATHERABLE)
        );
        assert!(
            body_of(change_of(&opened, 1).expect("door"), CLOSE_TIMELINE).is_none(),
            "the close's end is dropped: the open came before it"
        );
    }

    #[test]
    fn a_reset_reopens_the_door_its_encounter_closed() {
        let rules = rules();
        let (mut gates, _) = LevelGates::new(&level(), Some(&rules), NAMESPACE);
        gates.step(&[ScriptEvent::EncounterSucceeded(CHAMBER.to_owned())], NOW);
        gates.step(&[ScriptEvent::EncounterEngaged(BOSS.to_owned())], NOW + 1);
        let reset = gates.step(&[ScriptEvent::EncounterReset(BOSS.to_owned())], NOW + 2);
        assert_eq!(
            gatherable_of(change_of(&reset, 1).expect("door")),
            Some(DEPLETED_GATHERABLE)
        );
    }

    #[test]
    fn a_level_without_mined_rules_is_open_from_the_start() {
        let (mut gates, spawns) = LevelGates::new(&level(), None, NAMESPACE);
        for spawn in &spawns {
            let GateChange::Spawn { members, .. } = spawn else {
                panic!("a spawn");
            };
            assert_eq!(gatherable_of(members), Some(DEPLETED_GATHERABLE));
        }
        assert!(
            gates
                .step(&[ScriptEvent::EncounterSucceeded(BOSS.to_owned())], NOW)
                .is_empty()
        );
    }

    /// The pad behind the priest's hall of The Depths offers its use (live 2026-12-27: it glowed
    /// without a prompt), leads into the core room, and stays usable after a player took it.
    #[test]
    fn a_teleport_pad_offers_its_use_again_and_again() {
        let mut depths = level();
        depths.script_slice =
            "slices/dungeon/levelscripts/restlessshores01dungeon.dynamicslice".to_owned();
        depths.gates = vec![
            gate("InteractTeleport_02", [838.249, 1_357.25, 194.5]),
            gate(EXIT_DOOR, [895.5, 797.3, 145.2]),
        ];
        let (mut gates, spawns) = LevelGates::new(&depths, None, NAMESPACE);
        let states: Vec<_> = spawns
            .iter()
            .map(|spawn| match spawn {
                GateChange::Spawn { members, .. } => gatherable_of(members),
                _ => None,
            })
            .collect();
        assert_eq!(
            states,
            [Some(HEALTHY_GATHERABLE), Some(DEPLETED_GATHERABLE)]
        );
        gates.set_number(0, Some(70));
        gates.set_number(1, Some(71));
        let arrival = gates.pad_arrival(70).expect("a pad");
        assert!((arrival.to[0] - 1_008.5).abs() < 0.01);
        assert_eq!(gates.pad_arrival(71), None);
        gates.switch_started(70);
        gates.switch_used(70);
        assert!(gates.step(&[], NOW).is_empty());
    }

    /// One player on Amrine's plate draws the light bridge out; nobody near it, or a plate
    /// already down, does nothing.
    #[test]
    fn one_player_on_the_plate_draws_the_bridge_out() {
        const PLATE: &str = "PressureGlyph";
        const BRIDGE: &str = "LightBridge";
        const PLATE_NUMBER: u64 = 70;
        let plate = Gate {
            slice: "slices/test/interactobject_pressureplate_ancient_locked.dynamicslice"
                .to_owned(),
            ..gate(PLATE, [855.0, 674.0, 141.1])
        };
        let level = GateLevel {
            gates: vec![plate, gate(BRIDGE, [855.0, 685.0, 141.0])],
            ..level()
        };
        let opens = |name: &str| GateRuleSet {
            gate: name.to_owned(),
            entry: Entry::Present {
                state: Some(HEALTHY_GATHERABLE),
            },
            rules: vec![GateRule {
                and: Vec::new(),
                when: Trigger::SwitchUsed {
                    switch: PLATE.to_owned(),
                },
                then: set(DEPLETED_GATHERABLE, "Timeline_Open"),
            }],
        };
        let rules = LevelRules {
            gates: vec![opens(PLATE), opens(BRIDGE)],
            ..rules()
        };
        let (mut gates, _) = LevelGates::new(&level, Some(&rules), NAMESPACE);
        gates.set_number(0, Some(PLATE_NUMBER));
        let at = |y| Position {
            x: 856.0,
            y,
            z: 141.2,
        };
        assert!(gates.plates_under(&[at(682.8)]).is_empty(), "beside it");
        assert_eq!(gates.plates_under(&[at(675.0)]), [PLATE_NUMBER]);
        gates.switch_used(PLATE_NUMBER);
        let changes = gates.step(&[], NOW);
        assert_eq!(
            gatherable_of(change_of(&changes, 1).expect("the bridge")),
            Some(DEPLETED_GATHERABLE)
        );
        assert!(gates.plates_under(&[at(675.0)]).is_empty(), "already down");
    }

    /// Amrine's light bridge (its timeline named for no state, not usable in the game on
    /// 2026-12-24) spawns drawn out, and a bridge that is gone at 8 spawns whole at 4.
    #[test]
    fn a_bridge_without_rules_spawns_whole() {
        const BRIDGE_S: f32 = 6.0;
        let bridge = |entry_state, plays_in| Gate {
            entry_state,
            timelines: vec![GateTimeline {
                name: "Timeline_Bridge".to_owned(),
                component: OPEN_TIMELINE,
                length_s: BRIDGE_S,
                plays_in: Some(plays_in),
            }],
            ..gate("LightBridge", [855.0, 685.0, 141.0])
        };
        for (entry_state, plays_in) in [
            (None, DEPLETED_GATHERABLE),
            (Some(HEALTHY_GATHERABLE), HEALTHY_GATHERABLE),
        ] {
            let level = GateLevel {
                gates: vec![bridge(entry_state, plays_in)],
                ..level()
            };
            let (_, spawns) = LevelGates::new(&level, None, NAMESPACE);
            let GateChange::Spawn { members, .. } = &spawns[0] else {
                panic!("the bridge spawns");
            };
            assert_eq!(gatherable_of(members), Some(plays_in));
            assert_eq!(
                body_of(members, OPEN_TIMELINE),
                Some(TimelineState::end(2, BRIDGE_S).body().expect("end"))
            );
        }
    }

    /// A locked expedition chest named `name`.
    fn locked_chest(name: &str, parts: &[&str]) -> Gate {
        Gate {
            container: Some("LootLargeT3".to_owned()),
            interact_component: Some(3),
            locked_component: Some(4),
            parts: parts
                .iter()
                .map(|name| GatePart {
                    name: (*name).to_owned(),
                    asset: [0xe3; 16],
                    position_component: POSITION,
                })
                .collect(),
            timelines: Vec::new(),
            ..gate(name, [755.0, 647.3, 137.0])
        }
    }

    /// Whether `members` are the card of an expedition chest without a lock that shows `row`.
    fn is_open_chest(members: &[BundleMember], gde_ref: [u8; RAW_ID_LEN], row: u16) -> bool {
        let shows = recorded(OPEN_CHEST_VARIATION, VARIATION_CLASS, variation_body(row));
        members[0] == card(OPEN_CHEST, gde_ref)
            && members.contains(&shows)
            && members.contains(&gatherable_member(
                OPEN_CHEST_GATHERABLE,
                HEALTHY_GATHERABLE,
            ))
            && members
                .iter()
                .any(|member| member.component == OPEN_CHEST_POSITION)
    }

    /// The chests of an expedition's level script stand open from the start without a rule, as
    /// the world's own chest that has no lock, and are no switch (live 2026-12-26: Amrine's
    /// entrance, statue and waterfall chests stayed locked).
    #[test]
    fn an_expedition_chest_without_a_rule_is_open_from_the_start() {
        const CHEST_NUMBER: u64 = 70;
        for (own, row) in [
            (&["Visual_Chest", "Visual_Loot"][..], ABANDONED_CHEST_ROW),
            (&[], ANCIENT_CHEST_ROW),
        ] {
            let mut level = level();
            let chest = level.gates.len();
            level.gates.push(locked_chest("LockedChest_Entrance", own));
            for rules in [None, Some(&rules())] {
                let (mut gates, spawns) = LevelGates::new(&level, rules, NAMESPACE);
                let members = spawned(&spawns, chest).expect("the chest spawns");
                let (gde_ref, at) = gates.identity(chest).expect("identity");
                assert!(is_open_chest(members, gde_ref, row), "{members:?}");
                // What a player sees of it: one card per part, at the chest's place.
                let parts = gates.part_cards(chest);
                assert_eq!(parts.len(), 2);
                assert_ne!(parts[0].0, parts[1].0);
                for (part_ref, part) in &parts {
                    assert_eq!(part[0].component, CARD_COMPONENT);
                    assert!(part.iter().any(|member| member.component == POSITION));
                    assert_ne!(*part_ref, gde_ref);
                }
                gates.set_number(chest, Some(CHEST_NUMBER));
                assert_eq!(gates.switch_at(&gde_ref, at, 15.0), None);
            }
        }
    }

    /// The members gate `wanted` spawns with in `changes`.
    fn spawned(changes: &[GateChange], wanted: usize) -> Option<&[BundleMember]> {
        changes.iter().find_map(|change| match change {
            GateChange::Spawn { gate, members } if *gate == wanted => Some(members.as_slice()),
            _ => None,
        })
    }

    /// The user's rules for Amrine (2026-12-26), as the content holds them: the vestibule's
    /// chest opens with the orb, the Foreman's and Simon's with their deaths, the others stand
    /// open; the bridge's plate works only once the orb is used and the vestibule's fight is
    /// won, in either order.
    #[test]
    fn amrine_s_chests_and_plate_follow_the_user_s_rules() {
        const ORB: &str = "PressureGlyphVestibule";
        const ORB_NUMBER: u64 = 71;
        const PLATE_NUMBER: u64 = 72;
        let layout = nw_content::layout::repo_layout();
        let levels = nw_content::dungeon_gates::DungeonGates::load(&layout).expect("gates");
        let rules = nw_content::dungeon_gates::GateRules::load(&layout).expect("rules");
        let level = levels.of_mode("DungeonAmrine").expect("Amrine");
        let rules = rules.of_level(&level.script_slice);
        let index = |name: &str| {
            level
                .gates
                .iter()
                .position(|gate| gate.name == name)
                .expect("gate")
        };
        let won = |name: &str| ScriptEvent::EncounterSucceeded(name.to_owned());
        let start = || {
            let (mut gates, spawns) = LevelGates::new(level, rules, NAMESPACE);
            gates.set_number(index(ORB), Some(ORB_NUMBER));
            gates.set_number(index("PressureGlyph"), Some(PLATE_NUMBER));
            (gates, spawns)
        };
        let (mut gates, spawns) = start();
        let chest = |name: &str| index(&format!("LockedChest_{name}"));
        for name in ["Entrance", "Statue", "Waterfall"] {
            let (gde_ref, _) = gates.identity(chest(name)).expect("identity");
            let members = spawned(&spawns, chest(name)).expect("spawns");
            assert!(
                is_open_chest(members, gde_ref, ABANDONED_CHEST_ROW),
                "{name}"
            );
        }
        let opens = |gates: &mut LevelGates, name: &str, event: Option<ScriptEvent>| {
            let gate = chest(name);
            let before = gates.identity(gate).expect("identity").0;
            let members = spawned(&spawns, gate).expect("spawns");
            assert_eq!(gatherable_of(members), Some(LOCKED_GATHERABLE), "{name}");
            let events: Vec<ScriptEvent> = event.into_iter().collect();
            let changes = gates.step(&events, NOW);
            assert!(changes.contains(&GateChange::Remove { gate }), "{name}");
            let after = gates.identity(gate).expect("identity").0;
            assert_ne!(before, after, "another object for the client");
            let members = spawned(&changes, gate).expect("opens");
            assert!(is_open_chest(members, after, ABANDONED_CHEST_ROW), "{name}");
            assert!(spawned(&gates.step(&events, NOW), gate).is_none(), "once");
        };
        gates.switch_used(ORB_NUMBER);
        opens(&mut gates, "Vestibule", None);
        opens(&mut gates, "Foreman", Some(won("EncounterChamber")));
        opens(&mut gates, "Simon", Some(won("EncounterBoss")));

        for orb_first in [true, false] {
            let (mut gates, _) = start();
            let [x, y, z] = level.gates[index("PressureGlyph")].position;
            let on_plate = [Position { x, y, z }];
            for orb in [orb_first, !orb_first] {
                assert!(gates.plates_under(&on_plate).is_empty(), "too early");
                if orb {
                    gates.switch_used(ORB_NUMBER);
                    gates.step(&[], NOW);
                } else {
                    gates.step(&[won("EncounterVestibule")], NOW);
                }
            }
            assert_eq!(gates.plates_under(&on_plate), [PLATE_NUMBER]);
            gates.switch_used(PLATE_NUMBER);
            let changes = gates.step(&[], NOW);
            let bridge = change_of(&changes, index("LightBridge")).expect("the bridge");
            assert_eq!(gatherable_of(bridge), Some(DEPLETED_GATHERABLE));
        }
    }

    #[test]
    fn a_new_viewer_gets_card_position_gatherable_and_timelines_on_the_slice_components() {
        let rules = rules();
        let (gates, spawns) = LevelGates::new(&level(), Some(&rules), NAMESPACE);
        let GateChange::Spawn { gate, members } = spawns[0].clone() else {
            panic!("a spawn");
        };
        let (gde_ref, position) = gates.identity(gate).expect("identity");
        let mut stations = Stations::default();
        let number = stations.place_camp(|_| Station {
            gde_ref,
            position,
            station_type: String::new(),
            name: Vec::new(),
            members,
        });
        let group = stations
            .group(
                number,
                Slot {
                    interest: 5,
                    new: true,
                },
            )
            .expect("the spawn group");
        let components: Vec<u64> = group
            .members
            .iter()
            .map(|member| member.component)
            .collect();
        assert_eq!(
            components,
            [
                CARD_COMPONENT,
                POSITION,
                GATHERABLE,
                CLOSE_TIMELINE,
                OPEN_TIMELINE
            ]
        );
        assert!(matches!(
            &group.members[0].state,
            MemberState::GdeMetadata(card) if card.asset.is_some_and(|asset| asset.id == [9; 16])
        ));
        assert!(matches!(group.members[1].state, MemberState::Position(_)));
        assert_eq!(gatherable_of(&group.members), Some(HEALTHY_GATHERABLE));
        // Retail closed tall gate (Amrine 243.836): close at its end, open at 0.
        assert_eq!(
            body_of(&group.members, CLOSE_TIMELINE),
            Some(TimelineState::end(ENTRY, GATE_S).body().expect("end"))
        );
        assert_eq!(
            body_of(&group.members, OPEN_TIMELINE),
            Some(TimelineState::unplayed(ENTRY).body().expect("unplayed"))
        );
    }

    #[test]
    fn the_exit_of_an_expedition_comes_with_its_boss_death_or_stands_from_the_start() {
        const EXIT: &str = "PortalStoneInteract";
        const EXIT_INTERACT: u64 = 3;
        let mut level = level();
        let mut exit = gate(EXIT, [868.2, 891.9, 142.6]);
        exit.slice =
            "slices/interactobjects/portalstone/interactobject_portalstone.dynamicslice".to_owned();
        exit.gatherable_component = None;
        exit.interact_component = Some(EXIT_INTERACT);
        exit.timelines.clear();
        assert!(exit.offers_exit());
        level.gates.push(exit);
        let offers = |members: &[BundleMember]| {
            members.iter().any(|member| {
                member.component == EXIT_INTERACT
                    && matches!(&member.state, MemberState::Interact(state) if state.enabled == Some(true))
            })
        };
        let mut rules = rules();
        rules.gates.push(GateRuleSet {
            gate: EXIT.to_owned(),
            entry: Entry::Absent,
            rules: vec![GateRule {
                and: Vec::new(),
                when: Trigger::EncounterSucceeded {
                    encounter: BOSS.to_owned(),
                },
                then: GateAction::Spawn,
            }],
        });
        let (mut gates, spawns) = LevelGates::new(&level, Some(&rules), NAMESPACE);
        assert_eq!(spawns.len(), 3, "no exit before the boss is dead");
        let changes = gates.step(&[ScriptEvent::EncounterSucceeded(BOSS.to_owned())], NOW);
        assert!(
            changes.iter().any(|change| matches!(change,
                GateChange::Spawn { gate: 3, members } if offers(members))),
            "{changes:?}"
        );
        let (_, unruled) = LevelGates::new(&level, None, NAMESPACE);
        assert!(
            unruled.iter().any(|change| matches!(change,
                GateChange::Spawn { gate: 3, members } if offers(members))),
            "without a rule nobody is locked in"
        );
    }

    #[test]
    fn an_arena_blocker_spawns_at_the_fight_stage_and_its_slot_stops_at_success() {
        const BLOCKER: &str = "BossArenaBlockerInivs";
        const FIGHT_STAGE: &str = "Phase 1 - Wait";
        let mut level = level();
        let mut blocker = gate(BLOCKER, [401.2, 575.0, 335.8]);
        blocker.gatherable_component = None;
        blocker.timelines.clear();
        level.gates.push(blocker);
        let mut rules = rules();
        rules.gates.push(GateRuleSet {
            gate: BLOCKER.to_owned(),
            entry: Entry::Absent,
            rules: vec![
                GateRule {
                    and: Vec::new(),
                    when: Trigger::StageStarted {
                        encounter: BOSS.to_owned(),
                        stage: FIGHT_STAGE.to_owned(),
                    },
                    then: GateAction::Spawn,
                },
                GateRule {
                    and: Vec::new(),
                    when: Trigger::EncounterSucceeded {
                        encounter: BOSS.to_owned(),
                    },
                    then: GateAction::Remove,
                },
            ],
        });
        let (mut gates, spawns) = LevelGates::new(&level, Some(&rules), NAMESPACE);
        assert_eq!(spawns.len(), 3, "the blocker waits for its rule");
        let spawned = gates.step(
            &[ScriptEvent::StageStarted(
                BOSS.to_owned(),
                FIGHT_STAGE.to_owned(),
            )],
            NOW,
        );
        let [GateChange::Spawn { gate: 3, members }] = spawned.as_slice() else {
            panic!("the blocker spawns: {spawned:?}");
        };
        assert_eq!(
            members
                .iter()
                .map(|member| member.component)
                .collect::<Vec<_>>(),
            [CARD_COMPONENT, POSITION],
            "Starstone form: card and position only"
        );
        gates.set_number(3, Some(43));
        let removed = gates.step(&[ScriptEvent::EncounterSucceeded(BOSS.to_owned())], NOW + 1);
        assert!(removed.contains(&GateChange::Remove { gate: 3 }));
    }

    #[test]
    fn a_switch_use_opens_what_names_it() {
        const SWITCH: &str = "PressureGlyphVestibule";
        let mut level = level();
        level.gates.push(gate(SWITCH, [855.1, 604.2, 141.0]));
        let mut rules = rules();
        rules.gates.push(GateRuleSet {
            gate: SWITCH.to_owned(),
            entry: Entry::Present {
                state: Some(HEALTHY_GATHERABLE),
            },
            rules: vec![GateRule {
                and: Vec::new(),
                when: Trigger::SwitchUsed {
                    switch: SWITCH.to_owned(),
                },
                then: set(DEPLETED_GATHERABLE, "Timeline_Open"),
            }],
        });
        let (mut gates, _) = LevelGates::new(&level, Some(&rules), NAMESPACE);
        gates.set_number(3, Some(42));
        let (gde_ref, position) = gates.identity(3).expect("switch");
        assert_eq!(gates.switch_at(&gde_ref, position, 3.0), Some(42));
        gates.switch_used(42);
        let changes = gates.step(&[], NOW);
        assert_eq!(
            gatherable_of(change_of(&changes, 3).expect("the switch")),
            Some(DEPLETED_GATHERABLE)
        );
    }

    /// The retail lever pull (`CATACOMBS2` 431.572 to 436.938 s): the lever (one timeline)
    /// spawns at version 2; the pull's start gives it one interactor (3); its end turns its
    /// interact state off (4) and its gatherable to 8 (5) and plays its timeline at 6, which
    /// ends at 7.
    #[test]
    fn a_lever_takes_its_interact_states_and_plays_at_the_retail_versions() {
        const LEVER: &str = "SecretLeverA@0";
        const INTERACT: u64 = 4;
        const LEVER_S: f32 = 3.325;
        const LEVER_MS: u64 = 3_325;
        let mut lever = gate(LEVER, [10.0, 20.0, 30.0]);
        lever.interact_component = Some(INTERACT);
        lever.timelines = vec![GateTimeline {
            name: "Timeline_Lever".to_owned(),
            component: CLOSE_TIMELINE,
            length_s: LEVER_S,
            plays_in: None,
        }];
        let level = GateLevel {
            gates: vec![lever],
            ..level()
        };
        let rules = LevelRules {
            script_slice: level.script_slice.clone(),
            ledgers: Vec::new(),
            gates: vec![GateRuleSet {
                gate: LEVER.to_owned(),
                entry: Entry::Present {
                    state: Some(HEALTHY_GATHERABLE),
                },
                rules: vec![GateRule {
                    and: Vec::new(),
                    when: Trigger::SwitchUsed {
                        switch: LEVER.to_owned(),
                    },
                    then: set(DEPLETED_GATHERABLE, "Timeline_Lever"),
                }],
            }],
        };
        let (mut gates, spawns) = LevelGates::new(&level, Some(&rules), NAMESPACE);
        let GateChange::Spawn { members, .. } = &spawns[0] else {
            panic!("the lever spawns");
        };
        assert_eq!(
            body_of(members, CLOSE_TIMELINE),
            Some(TimelineState::unplayed(2).body().expect("unplayed"))
        );
        assert!(
            body_of(members, INTERACT).is_none(),
            "no interact state at the spawn"
        );
        gates.set_number(0, Some(7));
        gates.switch_started(7);
        let started = gates.step(&[], NOW);
        let interact = |changes: &[GateChange]| {
            change_of(changes, 0).and_then(|members| {
                members.iter().find_map(|member| match &member.state {
                    MemberState::Interact(state) if member.component == INTERACT => Some(*state),
                    _ => None,
                })
            })
        };
        assert_eq!(
            interact(&started),
            Some(InteractState {
                enabled: None,
                has_interactors: Some(1),
            })
        );
        gates.switch_used(7);
        let used = gates.step(&[], NOW + 2_000);
        let members: Vec<BundleMember> = used
            .iter()
            .filter_map(|change| match change {
                GateChange::Change { gate: 0, members } => Some(members.clone()),
                _ => None,
            })
            .flatten()
            .collect();
        assert!(members.iter().any(|member| matches!(
            member.state,
            MemberState::Interact(InteractState {
                enabled: Some(false),
                ..
            })
        )));
        assert_eq!(gatherable_of(&members), Some(DEPLETED_GATHERABLE));
        assert_eq!(
            body_of(&members, CLOSE_TIMELINE),
            Some(TimelineState::start(6).body().expect("start"))
        );
        let ended = gates.step(&[], NOW + 2_000 + LEVER_MS);
        assert_eq!(
            body_of(change_of(&ended, 0).expect("end"), CLOSE_TIMELINE),
            Some(TimelineState::end(7, LEVER_S).body().expect("end"))
        );
    }

    /// A collision whose deferred slice at `at` is the test gate's slice ([`gate`]): a floor box
    /// of every state 1 m high, a blocker box 2 m high while healthy and a ledge 3 m high while
    /// depleted, all at `at`.
    fn gate_collision(at: [f32; 3]) -> nw_world::collision::LevelCollision {
        use nw_world::collision::{DeferredSlice, Geometry, IDENTITY_AFFINE, LevelCollision};
        let body = |geometry: u32, half_height: f32| {
            let mut place = IDENTITY_AFFINE;
            place[0][3] = at[0];
            place[1][3] = at[1];
            place[2][3] = at[2] + half_height;
            Body { geometry, place }
        };
        let slab = |half_height: f32| Geometry::Box {
            half_extents: [2.0, 2.0, half_height],
        };
        LevelCollision {
            geometries: vec![slab(0.5), slab(1.0), slab(1.5)],
            deferred: vec![DeferredSlice {
                slice: gate(EXIT_DOOR, at).asset,
                sub_id: DYNAMIC_SLICE_SUB_ID,
                origin: at,
                bodies: vec![body(0, 0.5)],
                healthy: vec![body(1, 1.0)],
                depleted: vec![body(2, 1.5)],
            }],
            ..LevelCollision::default()
        }
    }

    #[test]
    fn a_standing_gate_s_solids_are_those_of_its_state() {
        use nw_world::collision_index::CollisionIndex;
        let level = level();
        let at = level.gates[0].position;
        let collision = gate_collision(at);
        let index = Arc::new(CollisionIndex::new(collision.clone()));
        let solids = SliceSolids::of(&collision, &index);
        let (mut gates, _) = LevelGates::new(&level, None, NAMESPACE);
        let geometries = |gates: &LevelGates| {
            gates
                .standing_bodies(&solids)
                .iter()
                .map(|body| body.geometry)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            geometries(&gates),
            [0, 2],
            "open: depleted, as no rule mined"
        );
        gates.gates[0].set(HEALTHY_GATHERABLE, Play::OfRole, NOW);
        assert_eq!(geometries(&gates), [0, 1], "closed: healthy");
        gates.gates[0].present = false;
        assert!(geometries(&gates).is_empty(), "a gate out of the world");
    }

    #[test]
    fn the_standing_gates_solids_stand_in_every_player_s_ground_until_the_instance_ends() {
        use nw_world::collision_index::CollisionIndex;

        use crate::player_content::PlayerContent;
        use crate::world::tests::{join, world_with_spawns};
        let level = level();
        let [x, y, z] = level.gates[0].position;
        let collision = gate_collision([x, y, z]);
        let index = Arc::new(CollisionIndex::new(collision.clone()));
        let mut world = world_with_spawns(Vec::new());
        world.content = Arc::new(PlayerContent {
            slice_solids: SliceSolids::of(&collision, &index),
            ..PlayerContent::default()
        });
        join(&mut world, 1, 0.0);
        let floor = |world: &mut SimWorld| {
            let entity = world.player_by_number(1).expect("player");
            world
                .world
                .get::<Player>(entity)
                .and_then(|player| player.solids.clone())
                .and_then(|solids| solids.floor_at(x, y, z + 4.0))
        };
        world.spawn_gates(&level, None, 0);
        let open = floor(&mut world).expect("the open gate's solids");
        assert!(
            (open - (z + 3.0)).abs() < 1e-3,
            "the depleted ledge: {open}"
        );
        if let Some(gates) = &mut world.dungeon_gates {
            gates.gates[0].set(HEALTHY_GATHERABLE, Play::OfRole, NOW);
        }
        world.sync_gate_solids();
        let closed = floor(&mut world).expect("the closed gate's solids");
        assert!(
            (closed - (z + 2.0)).abs() < 1e-3,
            "the healthy blocker: {closed}"
        );
        world.stop_gates();
        assert_eq!(floor(&mut world), None, "no gate stands after the instance");
    }
}
