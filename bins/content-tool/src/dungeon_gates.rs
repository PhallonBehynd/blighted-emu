// SPDX-License-Identifier: AGPL-3.0-or-later
//! `content-tool dungeon-gates`: the gates file ([`nw_content::dungeon_gates`], dungeon gates
//! note 2026-11-11) from the game paks and the content bundle.
//!
//! Each instance level script ([`placed_scripts`]: the game mode's `SlicePath` slice where a
//! capital of its level places it) is read entity by entity. A spawner is a gate when its slice
//! has a replicated `GatherableControllerComponent` and its slice is an interact object or names
//! a gate part ([`GATE_PARTS`]: a gate, a door, a light bridge, a portal stone, a switch, a
//! pressure plate, rubble), or when its slice has a replicated position and no gatherable and its
//! entity or slice names a blocker ([`BLOCKER_PARTS`]: an arena blocker). The name test is
//! Inferred: the findings' 64 gate-like slice kinds of the captures all pass it. Checkpoints,
//! gathering nodes, encounter slices and mob spawners are left out (the dungeon script file has
//! the encounters). An expedition's loot containers are written too, marked as such
//! ([`Gate::container`]): the level script alone places them (Amrine's six
//! `dg_lootcontainer_locked_chestelitet3`, on the level's `LootLargeT3` points). Each gate keeps its name, its place
//! (the level-script placement after the spawner's own transform), its slice asset and the
//! component numbers of its position, gatherable and timelines, each timeline with its entity
//! name and length.
//!
//! For every encounter slice the level scripts spawn, the entities with a replicated timeline,
//! delayed event or placement obstruction are listed with their component numbers: the targets
//! of the stages' entity events.
//!
//! A timeline's length is the latest clip end (field `endTime`, CRC `547e44c2`) of its
//! `.timeline` asset (Inferred: it gives the retail end bodies' play heads of the Amrine,
//! Starstone and Dynasty gates).

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use nw_content::Tables;
use nw_content::dungeon_gates::{
    DungeonGates, EntityComponent, Gate, GateLevel, GatePart, GateTimeline, SliceEntity,
};
use nw_content::layout::{ContentLayout, DUNGEON_GATES};
use nw_formats::objectstream::Element;
use nw_world::interact_tags::interact_tags_of;
use nw_world::level_script::{ReplicatedKind, ScriptEntity, SliceScript, Spawner, Transform};

use crate::collision::PakIndex;
use crate::dungeon_scripts::{
    DungeonScriptsBuildError, PakSlices, SliceSource, placed_scripts, position_of, read_script,
};

/// The name CRC of a timeline clip's end, `endTime`, seconds (a big-endian `f32`; Observed: the
/// lower-case CRC-32 of the client string `endTime` in `NewWorld.exe`).
const CLIP_END_NAME: u32 = 0x547e_44c2;
/// The bytes of a clip end.
const CLIP_END_LEN: usize = size_of::<f32>();
/// The parts of a gate-like gatherable slice's path (lower case).
const GATE_PARTS: [&str; 12] = [
    "interactobject",
    "gate",
    "door",
    "wall",
    "fog",
    "bridge",
    "blocker",
    "seal",
    "portalstone",
    "switch",
    "pressureplate",
    "rubble",
];
/// The part of a loot container's slice path (lower case).
const CONTAINER_PART: &str = "lootcontainer";
/// The start of the game modes that are expeditions: only their containers are written (a
/// trial's or a raid's would stand open to loot before its boss, and is no instanced one).
const EXPEDITION_MODE: &str = "Dungeon";
/// The parts of a slice path that is no gate although it has a gatherable (lower case).
const NOT_GATE_PARTS: [&str; 3] = ["lootcontainer", "checkpoint", "/master_"];
/// The parts of an arena blocker's entity or slice name (lower case).
const BLOCKER_PARTS: [&str; 2] = ["blocker", "barrier"];
/// The part of the slice path of the object that offers to leave an expedition: beside the stone
/// itself (`interactobject_portalstone_triggered`, a gate) the level holds a spawner of
/// `interactobject_portalstone`, without a gatherable, whose interact is `ExitDungeon`.
const EXIT_PART: &str = "portalstone";
/// The entity of a loot container's slice that holds its locked state.
const LOCKED_ENTITY: &str = "Locked";
/// The picture of a quest object that nobody took yet: its slice draws it by its healthy state.
const HEALTHY_PICTURE: &str = "Visual_Healthy";
/// What the file says it was built from.
const SOURCE: &str = "content-tool dungeon-gates (game paks)";

/// What a build wrote and left out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DungeonGatesReport {
    /// Level scripts written.
    pub levels: usize,
    /// Gates written.
    pub gates: usize,
    /// Gates without a gatherable (arena blockers), of [`Self::gates`].
    pub blockers: usize,
    /// Timelines written on gates.
    pub timelines: usize,
    /// Timelines whose asset is not in the paks (length 0).
    pub unread_timelines: usize,
    /// Encounter slices with replicated entities.
    pub encounter_slices: usize,
    /// Their replicated entities.
    pub encounter_entities: usize,
    /// Game modes without a placed script.
    pub skipped_modes: Vec<String>,
    /// The parts written for loot containers ([`Gate::parts`]).
    pub parts: usize,
    /// The parts of other gates, which the server does not send: slice and spawner.
    pub unsent_parts: Vec<String>,
    /// The quests' own objects written, of [`Self::gates`].
    pub quest_objects: Vec<String>,
    /// Slice paths named but not in the paks.
    pub missing_slices: Vec<String>,
    /// The file written.
    pub path: PathBuf,
}

/// The latest clip end under `element`, seconds; `None` when it has none.
pub(crate) fn latest_clip_end(element: &Element) -> Option<f32> {
    let own = (element.name_crc == Some(CLIP_END_NAME) && element.value.len() == CLIP_END_LEN)
        .then(|| element.as_f32().ok())
        .flatten();
    element
        .children
        .iter()
        .filter_map(latest_clip_end)
        .chain(own)
        .reduce(f32::max)
}

/// Reads slices and timeline lengths once each.
struct Reader<'a> {
    slices: PakSlices<'a>,
    lengths: HashMap<String, f32>,
    report: DungeonGatesReport,
}

impl Reader<'_> {
    fn script(&mut self, path: &str) -> Result<Option<SliceScript>, DungeonScriptsBuildError> {
        read_script(&mut self.slices, path, &mut self.report.missing_slices)
    }

    /// The length of the timeline asset at `path`, seconds; 0 when it is not in the paks.
    fn length(&mut self, path: &str) -> Result<f32, DungeonScriptsBuildError> {
        if let Some(known) = self.lengths.get(path) {
            return Ok(*known);
        }
        let length = match self.slices.root(path)? {
            Some(root) => latest_clip_end(&root).unwrap_or_default(),
            None => {
                self.report.unread_timelines += 1;
                0.0
            }
        };
        self.lengths.insert(path.to_owned(), length);
        Ok(length)
    }

    /// The timelines of `spawned` with their lengths ([`SliceScript::timelines`]).
    fn timelines(
        &mut self,
        spawned: &SliceScript,
    ) -> Result<Vec<GateTimeline>, DungeonScriptsBuildError> {
        for asset in spawned.timeline_assets() {
            self.length(&asset.path)?;
        }
        Ok(spawned.timelines(|path| self.lengths.get(path).copied().unwrap_or_default()))
    }

    /// The length of a timeline component of `kind`.
    fn timeline_length(&mut self, kind: &ReplicatedKind) -> Result<f32, DungeonScriptsBuildError> {
        match kind {
            ReplicatedKind::Timeline { asset: Some(asset) } => self.length(&asset.path),
            _ => Ok(0.0),
        }
    }

    /// The objects `spawned` spawns as it starts ([`GatePart`]).
    fn parts(&mut self, spawned: &SliceScript) -> Result<Vec<GatePart>, DungeonScriptsBuildError> {
        let mut parts = Vec::new();
        for entity in &spawned.entities {
            let Some(slice) = entity
                .spawner
                .as_ref()
                .filter(|spawner| {
                    (spawner.on_initialize && !spawner.on_trigger) || entity.name == HEALTHY_PICTURE
                })
                .and_then(|spawner| spawner.slice.as_ref())
            else {
                continue;
            };
            let Some(part) = self.script(&slice.path)? else {
                continue;
            };
            let position = part
                .entities
                .iter()
                .flat_map(|entity| &entity.replicated)
                .find(|component| matches!(component.kind, ReplicatedKind::Position));
            if let Some(position) = position {
                parts.push(GatePart {
                    name: entity.name.clone(),
                    asset: slice.guid,
                    position_component: u64::from(position.index),
                });
            }
        }
        Ok(parts)
    }

    /// The gate that `entity` (a spawner of `spawner`'s slice `slice`, placed at `placed`)
    /// spawns, when the slice is gate-like.
    fn gate(
        &mut self,
        entity: &ScriptEntity,
        spawner: &Spawner,
        spawned: &SliceScript,
        placed: &Transform,
    ) -> Result<Option<Gate>, DungeonScriptsBuildError> {
        let Some(slice) = &spawner.slice else {
            return Ok(None);
        };
        let gatherable_component = spawned.gatherable_component();
        let position_component = spawned
            .entities
            .iter()
            .flat_map(|entity| &entity.replicated)
            .find(|component| matches!(component.kind, ReplicatedKind::Position))
            .map(|component| u64::from(component.index));
        let path = slice.path.to_lowercase();
        let named = |parts: &[&str], text: &str| parts.iter().any(|part| text.contains(part));
        let gate = gatherable_component.is_some()
            && named(&GATE_PARTS, &path)
            && !named(&NOT_GATE_PARTS, &path);
        // A quest's own object, which the level script alone places: Gawain's crown
        // (`io_worldevent_12a_msq_defeatgawain_crown_b`, live 2026-12-26: a player stood in
        // its room and had nothing to take). It names its gatherable and an interact tag.
        let quest_object = !gate
            && gatherable_component.is_some()
            && self
                .slices
                .root(&slice.path)?
                .is_some_and(|root| !interact_tags_of(&root).is_empty());
        let container = (gatherable_component.is_some()
            && position_component.is_some()
            && (path.contains(CONTAINER_PART) || quest_object))
            .then(|| {
                spawned
                    .entities
                    .iter()
                    .find_map(|entity| entity.gatherable.clone())
            })
            .flatten();
        let blocker = gatherable_component.is_none()
            && position_component.is_some()
            && (named(&BLOCKER_PARTS, &path) || named(&BLOCKER_PARTS, &entity.name.to_lowercase()));
        let exit = gatherable_component.is_none()
            && position_component.is_some()
            && spawned.interact_component().is_some()
            && path.contains(EXIT_PART);
        if !gate && !blocker && !exit && container.is_none() {
            return Ok(None);
        }
        let timelines = self.timelines(spawned)?;
        let mut parts = self.parts(spawned)?;
        if quest_object && container.is_some() {
            self.report.quest_objects.push(format!(
                "{} {} {}",
                entity.name, slice.path, spawner.on_initialize
            ));
        }
        if container.is_some() {
            self.report.parts += parts.len();
        } else {
            for part in parts.drain(..) {
                let line = format!("{}: {}", slice.path, part.name);
                if !self.report.unsent_parts.contains(&line) {
                    self.report.unsent_parts.push(line);
                }
            }
        }
        let locked_component = container.as_ref().and_then(|_| {
            spawned
                .entities
                .iter()
                .filter(|entity| entity.name == LOCKED_ENTITY)
                .flat_map(|entity| &entity.replicated)
                .find(|component| matches!(component.kind, ReplicatedKind::Interact))
                .map(|component| u64::from(component.index))
        });
        self.report.gates += 1;
        self.report.blockers += usize::from(blocker);
        self.report.timelines += timelines.len();
        // Degrees of a yaw.
        #[allow(clippy::cast_possible_truncation, reason = "degrees")]
        let yaw_deg = placed.yaw_degrees() as f32;
        Ok(Some(Gate {
            name: entity.name.clone(),
            entity: entity.id,
            slice: slice.path.clone(),
            asset: slice.guid,
            position: position_of(placed),
            yaw_deg,
            position_component,
            gatherable_component,
            timelines,
            interact_component: if container.is_some() {
                // Not the `Locked` part's: in some chest slices it comes first.
                spawned
                    .entities
                    .iter()
                    .filter(|entity| entity.name != LOCKED_ENTITY)
                    .flat_map(|entity| &entity.replicated)
                    .find(|component| matches!(component.kind, ReplicatedKind::Interact))
                    .map(|component| u64::from(component.index))
            } else {
                spawned.interact_component()
            },
            container,
            parts,
            locked_component,
            entry_state: None,
        }))
    }

    /// The replicated entities of the encounter slice `script`.
    fn slice_entities(
        &mut self,
        script: &SliceScript,
    ) -> Result<Vec<SliceEntity>, DungeonScriptsBuildError> {
        let mut entities = Vec::new();
        for entity in &script.entities {
            let mut components = Vec::new();
            for component in &entity.replicated {
                let index = u64::from(component.index);
                components.push(match &component.kind {
                    ReplicatedKind::Timeline { .. } => EntityComponent::Timeline {
                        component: index,
                        length_s: self.timeline_length(&component.kind)?,
                    },
                    ReplicatedKind::DelayedEvent { delay_s, .. } => EntityComponent::DelayedEvent {
                        component: index,
                        delay_s: *delay_s,
                    },
                    ReplicatedKind::PlacementObstruction => {
                        EntityComponent::PlacementObstruction { component: index }
                    }
                    ReplicatedKind::Position
                    | ReplicatedKind::Gatherable
                    | ReplicatedKind::Interact => continue,
                });
            }
            if !components.is_empty() {
                entities.push(SliceEntity {
                    entity: entity.id,
                    name: entity.name.clone(),
                    components,
                });
            }
        }
        Ok(entities)
    }
}

/// Builds the gates file of `tables` from the paks of `index` into `layout`.
///
/// # Errors
///
/// Returns [`DungeonScriptsBuildError`] when a pak entry cannot be read or decoded, or the file
/// cannot be written or reads back other.
pub fn build_dungeon_gates(
    index: &PakIndex,
    tables: &Tables,
    layout: &ContentLayout,
) -> Result<DungeonGatesReport, DungeonScriptsBuildError> {
    let mut reader = Reader {
        slices: PakSlices::new(index),
        lengths: HashMap::new(),
        report: DungeonGatesReport::default(),
    };
    let placed = placed_scripts(index, tables, &mut reader.report.skipped_modes)?;
    let mut levels = Vec::new();
    let mut encounter_entities: BTreeMap<String, Vec<SliceEntity>> = BTreeMap::new();
    for script in placed {
        let Some(level_script) = reader.script(&script.script)? else {
            reader.report.skipped_modes.extend(script.modes);
            continue;
        };
        let mut level = GateLevel {
            script_slice: script.script.clone(),
            level: script.folder.clone(),
            game_modes: script.modes,
            gates: Vec::new(),
        };
        for entity in &level_script.entities {
            let Some(spawner) = &entity.spawner else {
                continue;
            };
            let Some(slice) = &spawner.slice else {
                continue;
            };
            let Some(spawned) = reader.script(&slice.path)? else {
                continue;
            };
            if spawned.manager().is_some() {
                if !encounter_entities.contains_key(&slice.path) {
                    let entities = reader.slice_entities(&spawned)?;
                    if !entities.is_empty() {
                        reader.report.encounter_slices += 1;
                        reader.report.encounter_entities += entities.len();
                        encounter_entities.insert(slice.path.clone(), entities);
                    }
                }
                continue;
            }
            let container = slice.path.to_lowercase().contains(CONTAINER_PART);
            let expedition = level
                .game_modes
                .iter()
                .any(|mode| mode.starts_with(EXPEDITION_MODE));
            if container && !expedition {
                continue;
            }
            if !container && (spawned.loot_table().is_some() || spawned.variant().is_some()) {
                continue;
            }
            let placed = script.placement.then(&level_script.placement_of(entity.id));
            level
                .gates
                .extend(reader.gate(entity, spawner, &spawned, &placed)?);
        }
        reader.report.levels += 1;
        levels.push(level);
    }
    let gates = DungeonGates::new(SOURCE.to_owned(), levels, encounter_entities);
    let path = layout.file(DUNGEON_GATES);
    gates.write(&path)?;
    if DungeonGates::load(layout)? != gates {
        return Err(DungeonScriptsBuildError::Reload(path));
    }
    reader.report.path = path;
    Ok(reader.report)
}

/// One line of text for each entity of the slices `paths` that holds something a server sends:
/// a local reader for the objects of the locked loot chests (`LootLockSlice`).
///
/// # Errors
///
/// Returns [`DungeonScriptsBuildError`] when a pak entry cannot be read or decoded.
pub fn describe_slices(
    index: &PakIndex,
    paths: &[String],
) -> Result<Vec<String>, DungeonScriptsBuildError> {
    let mut reader = Reader {
        slices: PakSlices::new(index),
        lengths: HashMap::new(),
        report: DungeonGatesReport::default(),
    };
    let mut lines = Vec::new();
    for path in paths {
        let Some(script) = reader.script(path)? else {
            lines.push(format!("{path}\tMISSING"));
            continue;
        };
        for timeline in reader.timelines(&script)? {
            lines.push(format!("{path}\tTIMELINE\t{timeline:?}"));
        }
        for part in reader.parts(&script)? {
            lines.push(format!("{path}\tPART\t{part:?}"));
        }
        for entity in &script.entities {
            if entity.replicated.is_empty()
                && entity.spawner.is_none()
                && entity.gatherable.is_none()
            {
                continue;
            }
            lines.push(format!(
                "{path}\tENTITY\t{}\t{:?}\t{:?}\t{:?}\t{:?}",
                entity.name, entity.replicated, entity.gatherable, entity.spawner, entity.world
            ));
        }
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip_end(seconds: f32) -> Element {
        Element::with_value(CLIP_END_NAME, seconds.to_be_bytes().to_vec())
    }

    /// The clip end field is the lower-case CRC-32 of the client string `endTime`.
    #[test]
    fn the_clip_end_crc_is_the_client_field_name() {
        assert_eq!(
            CLIP_END_NAME,
            nw_formats::objectstream::lowercase_crc32("endTime")
        );
    }

    #[test]
    fn a_timeline_lasts_until_its_latest_clip_end() {
        const TRACK: u32 = 0x10;
        const CLIP: u32 = 0x11;
        let root = Element::with_children(
            TRACK,
            vec![
                Element::with_children(CLIP, vec![clip_end(6.0)]),
                Element::with_children(CLIP, vec![clip_end(8.0), clip_end(2.0)]),
            ],
        );
        assert_eq!(latest_clip_end(&root), Some(8.0));
        assert_eq!(
            latest_clip_end(&Element::with_children(TRACK, Vec::new())),
            None
        );
    }
}
