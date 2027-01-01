// SPDX-License-Identifier: AGPL-3.0-or-later
//! The loot chests of the expeditions (this server's own): the level script places them
//! (`LockedChest_Entrance`, the group `Chests` of `amrinedungeon.dynamicslice`), and no script of
//! the game that we hold brings or opens one, so without this module no expedition has a chest
//! (user, 2026-12-28, Amrine).
//!
//! The client never left the `Locked` part of the expeditions' own chest slices, whatever it was
//! sent (live 2026-12-25 and 2026-12-26), so a chest shows as the world's own chest of the same
//! gatherable ([`OPEN_CHEST`]), with the pictures of its own slice. A chest stands from the start,
//! or comes when an encounter succeeds or a switch is used (`opens`; the user's rules for
//! Amrine, 2026-12-26). Its gather is that of a chest at a gather point, one for each player.
//!
//! The table is `instances/chests.json` of the build's content, written by `make-chests.py`.

use nw_formats::objectstream::lowercase_crc32;
use nw_messages::encounter_state::STATUS_SUCCEEDED;
use nw_messages::variation_state::VARIATION_TYPE_INDEX;
use nw_messages::{BundleMember, HEALTHY_GATHERABLE, RAW_ID_LEN};
use nw_sim_core::Position;
use serde::Deserialize;

use super::SimWorld;
use super::crafting::{Station, dynamic_ref};
use super::dungeon_script::DungeonRun;
use super::encounter_roots::{card, place_member, recorded};
use super::gates::gatherable_member;

/// The table's place under the build's folder.
const TABLE: &str = "instances/chests.json";
/// The world's own loot chest (`slices/master_lootcontainer.dynamicslice`): it has no `Locked`
/// part and takes its gatherable and its table from its variant.
const OPEN_CHEST: [u8; 16] = [
    0xb0, 0x0a, 0x72, 0xfe, 0xba, 0x8f, 0x5c, 0xd6, 0xa5, 0xfc, 0x01, 0x4f, 0x7e, 0x77, 0x17, 0x69,
];
/// The components of [`OPEN_CHEST`]'s variation, position and gatherable states.
const VARIATION: u64 = 1;
const POSITION: u64 = 2;
const GATHERABLE: u64 = 3;
/// The rows of `Abandoned_T3_L` and `Ancient_T3_L` in `Gatherable_LootContainers` (build
/// 25810808): both hold the gatherable `LootLargeT3` of the expeditions' chests.
const ABANDONED_ROW: u8 = 6;
const ANCIENT_ROW: u8 = 22;
/// The pictures of the ancient chest (`ancient_t3_l_chest`, `ancient_t3_l_loot`), for a chest
/// whose own slice draws it without parts.
const ANCIENT_PICTURES: [[u8; 16]; 2] = [
    [
        0x27, 0x4f, 0xd8, 0xf3, 0xf4, 0x35, 0x50, 0x80, 0x87, 0x40, 0x67, 0xfb, 0x25, 0xa2, 0x24,
        0xd3,
    ],
    [
        0x9b, 0x0f, 0x89, 0xe3, 0xc6, 0xad, 0x59, 0xe4, 0x8f, 0xad, 0x9d, 0x8d, 0x27, 0x4a, 0x99,
        0xa5,
    ],
];
/// The component of a picture's position state.
const PICTURE_POSITION: u64 = 1;
/// The state bodies of a variation: a row below 256 (`01 01 row`).
const VARIATION_HEAD: [u8; 2] = [0x01, 0x01];
/// The ids of the chests differ from those of the level's gates by this.
const CHEST_NAMESPACE: u64 = 0x6368_6573_7473;
/// The cards of one chest, at most: itself and its pictures.
const CARDS_PER_CHEST: usize = 8;

/// What brings a chest that does not stand from the start.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Opens {
    /// The success of the encounter of this name.
    EncounterSucceeded(String),
    /// A player's finished use of the switch of this name.
    SwitchUsed(String),
}

/// One chest.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Chest {
    /// The level script's name for it.
    pub name: String,
    /// Its place, metres.
    pub position: [f32; 3],
    /// Its yaw, degrees.
    pub yaw_deg: f32,
    /// Its gatherable.
    pub gatherable: String,
    /// The slices that draw it, by asset id (hex).
    pub pictures: Vec<String>,
    /// What brings it; `None`: it stands from the start.
    pub opens: Option<Opens>,
}

/// The chests of one level script.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct LevelChests {
    /// The level script's slice.
    pub script_slice: String,
    /// The level.
    pub level: String,
    /// Its chests.
    pub chests: Vec<Chest>,
}

/// The chests of every expedition.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct ExpeditionChests {
    /// By level script.
    pub levels: Vec<LevelChests>,
}

impl ExpeditionChests {
    /// The table of the build folder `build`.
    ///
    /// # Errors
    ///
    /// Returns the reason when the file is not there or is not the table.
    pub fn load(build: &std::path::Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(build.join(TABLE)).map_err(|error| error.to_string())?;
        serde_json::from_str(&text).map_err(|error| error.to_string())
    }

    /// The gatherable and place of each chest in `level`.
    pub fn places(&self, level: &str) -> impl Iterator<Item = (&str, [f32; 3])> {
        self.levels
            .iter()
            .filter(move |script| script.level == level)
            .flat_map(|script| &script.chests)
            .map(|chest| (chest.gatherable.as_str(), chest.position))
    }
}

/// The chests of the running instance.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct StandingChests {
    /// The chests of its level, each with the slot keys of its cards; none while it waits.
    chests: Vec<(Chest, Vec<u64>)>,
    /// What their ids are made from.
    namespace: u64,
}

/// The objects a player sees of `chest`, the `index`th of its level: the chest itself, then its
/// pictures.
fn cards(
    chest: &Chest,
    index: usize,
    namespace: u64,
) -> Vec<([u8; RAW_ID_LEN], Vec<BundleMember>)> {
    let half_yaw = chest.yaw_deg.to_radians() / 2.0;
    let own: Vec<[u8; 16]> = chest
        .pictures
        .iter()
        .filter_map(|asset| {
            let mut bytes = [0; 16];
            hex::decode_to_slice(asset, &mut bytes).ok()?;
            Some(bytes)
        })
        .collect();
    let (row, pictures) = if own.is_empty() {
        (ANCIENT_ROW, ANCIENT_PICTURES.to_vec())
    } else {
        (ABANDONED_ROW, own)
    };
    let id = |card: usize| dynamic_ref(namespace, index * CARDS_PER_CHEST + card);
    standing_cards(&id, row, pictures, (chest.position, half_yaw))
}

/// The open chest that takes the place of a locked one at `place` (position, half its yaw): the
/// chest itself (its gatherable state is component [`OPEN_CHEST_PARTS`].1), then its pictures.
/// `id` gives the id of each.
pub(super) fn open_chest(
    id: &dyn Fn(usize) -> [u8; RAW_ID_LEN],
    place: ([f32; 3], f32),
) -> Vec<([u8; RAW_ID_LEN], Vec<BundleMember>)> {
    standing_cards(id, ANCIENT_ROW, ANCIENT_PICTURES.to_vec(), place)
}

/// The components of an [`open_chest`]'s position and gatherable states.
pub(super) const OPEN_CHEST_PARTS: (u64, u64) = (POSITION, GATHERABLE);

/// The world's own chest with variant `row` and `pictures` at a place.
fn standing_cards(
    id: &dyn Fn(usize) -> [u8; RAW_ID_LEN],
    row: u8,
    pictures: Vec<[u8; 16]>,
    (position, half_yaw): ([f32; 3], f32),
) -> Vec<([u8; RAW_ID_LEN], Vec<BundleMember>)> {
    let itself = vec![
        card(OPEN_CHEST, id(0)),
        recorded(
            VARIATION,
            VARIATION_TYPE_INDEX,
            [&VARIATION_HEAD[..], &[row]].concat(),
        ),
        place_member(POSITION, position, half_yaw),
        gatherable_member(GATHERABLE, HEALTHY_GATHERABLE),
    ];
    let mut all = vec![(id(0), itself)];
    for (picture, asset) in (1..CARDS_PER_CHEST).zip(pictures) {
        let members = vec![
            card(asset, id(picture)),
            place_member(PICTURE_POSITION, position, half_yaw),
        ];
        all.push((id(picture), members));
    }
    all
}

impl SimWorld {
    /// The chests of level script `script_slice` in a new instance, their ids salted with `salt`:
    /// those without a condition stand.
    pub(super) fn start_chests(&mut self, script_slice: &str, salt: u64) {
        self.stop_chests();
        let content = std::sync::Arc::clone(&self.content);
        let mut levels = content.expedition_chests.levels.iter();
        let Some(level) = levels.find(|level| level.script_slice == script_slice) else {
            return;
        };
        self.expedition_chests = StandingChests {
            chests: level
                .chests
                .iter()
                .map(|chest| (chest.clone(), Vec::new()))
                .collect(),
            namespace: CHEST_NAMESPACE ^ self.me.generation ^ salt,
        };
        self.bring_chests(|opens| opens.is_none());
    }

    /// The instance is over: its chests go.
    pub(super) fn stop_chests(&mut self) {
        for (_, numbers) in std::mem::take(&mut self.expedition_chests).chests {
            for number in numbers {
                self.stations.remove_camp(number);
            }
        }
    }

    /// The chests come whose encounter of `run` succeeded, or whose switch is among `used`.
    pub(super) fn follow_chests(&mut self, run: &DungeonRun, used: &[String]) {
        let mut waits = self.expedition_chests.chests.iter();
        if waits.all(|(_, numbers)| !numbers.is_empty()) {
            return;
        }
        let succeeded: Vec<&str> = run
            .script()
            .encounters
            .iter()
            .enumerate()
            .filter(|(index, _)| {
                run.client_status(*index)
                    .is_some_and(|(manager, _)| manager == STATUS_SUCCEEDED)
            })
            .map(|(_, encounter)| encounter.name.as_str())
            .collect();
        self.bring_chests(|opens| match opens {
            Some(Opens::EncounterSucceeded(name)) => succeeded.contains(&name.as_str()),
            Some(Opens::SwitchUsed(name)) => used.contains(name),
            None => true,
        });
    }

    /// Each waiting chest whose condition `is_due` comes.
    fn bring_chests(&mut self, is_due: impl Fn(Option<&Opens>) -> bool) {
        let namespace = self.expedition_chests.namespace;
        for (index, (chest, numbers)) in self.expedition_chests.chests.iter_mut().enumerate() {
            if !numbers.is_empty() || !is_due(chest.opens.as_ref()) {
                continue;
            }
            let [x, y, z] = chest.position;
            for (gde_ref, members) in cards(chest, index, namespace) {
                numbers.push(self.stations.place_camp(|_| Station {
                    gde_ref,
                    position: Position { x, y, z },
                    station_type: String::new(),
                    name: Vec::new(),
                    members,
                }));
            }
            tracing::info!(chest = chest.name, "expedition chest stands");
        }
    }
}

/// Gives `add` the gatherable and place of each chest of `level`, for its gather point. Returns
/// how many it took.
pub fn add_gather_points(
    chests: &ExpeditionChests,
    level: &str,
    mut add: impl FnMut(u32, Position) -> bool,
) -> usize {
    chests
        .places(level)
        .filter(|(gatherable, [x, y, z])| {
            let at = Position {
                x: *x,
                y: *y,
                z: *z,
            };
            add(lowercase_crc32(gatherable), at)
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::tests::world_with_spawns;

    const SCRIPT: &str = "slices/dungeon/test.dynamicslice";

    fn world() -> SimWorld {
        let chest = |name: &str, x: f32, pictures: &[&str], opens| Chest {
            name: name.to_owned(),
            position: [x, 0.0, 0.0],
            yaw_deg: 0.0,
            gatherable: "LootLargeT3".to_owned(),
            pictures: pictures.iter().map(|asset| (*asset).to_owned()).collect(),
            opens,
        };
        let mut world = world_with_spawns(Vec::new());
        let content = std::sync::Arc::get_mut(&mut world.content).expect("one owner");
        content.expedition_chests = ExpeditionChests {
            levels: vec![LevelChests {
                script_slice: SCRIPT.to_owned(),
                level: "test".to_owned(),
                chests: vec![
                    chest(
                        "LockedChest_Entrance",
                        1.0,
                        &["e3d17dcc99785550b7e6952b8e40ea94"],
                        None,
                    ),
                    chest(
                        "LockedChest_Vestibule",
                        2.0,
                        &[],
                        Some(Opens::SwitchUsed("Orb".to_owned())),
                    ),
                    chest(
                        "LockedChest_Simon",
                        3.0,
                        &[],
                        Some(Opens::EncounterSucceeded("EncounterBoss".to_owned())),
                    ),
                ],
            }],
        };
        world
    }

    fn standing(world: &SimWorld) -> Vec<usize> {
        let chests = &world.expedition_chests.chests;
        chests.iter().map(|(_, numbers)| numbers.len()).collect()
    }

    /// The user, 2026-12-28: no chest stood in Amrine. Rules of 2026-12-26: the entrance chest is
    /// always open, the vestibule's comes with the orb.
    #[test]
    fn a_chest_stands_from_the_start_or_comes_with_its_switch() {
        let mut world = world();
        world.start_chests(SCRIPT, 1);
        assert_eq!(standing(&world), [2, 0, 0], "the chest and its picture");
        let run = DungeonRun::new(
            uuid::Uuid::nil(),
            nw_world::dungeon_scripts::LevelScript::default(),
        );
        world.follow_chests(&run, &["Pylon".to_owned()]);
        assert_eq!(standing(&world), [2, 0, 0], "another switch");
        world.follow_chests(&run, &["Orb".to_owned()]);
        assert_eq!(standing(&world), [2, 3, 0]);
        world.follow_chests(&run, &["Orb".to_owned()]);
        assert_eq!(standing(&world), [2, 3, 0], "one time");
        let number = world.expedition_chests.chests[0].1[0];
        world.stop_chests();
        assert!(
            world.stations.members(number).is_none(),
            "gone with the run"
        );
    }

    /// Every chest of our table names an encounter or a switch that its level has.
    #[cfg(feature = "local-data")]
    #[test]
    fn the_conditions_of_the_expedition_chests_are_in_their_levels() {
        let layout = nw_content::layout::repo_layout();
        let chests = ExpeditionChests::load(&layout.build_dir()).expect("chests");
        let gates = nw_content::dungeon_gates::DungeonGates::load(&layout).expect("gates");
        let amrine = chests.levels.iter().find(|level| {
            level.script_slice == "slices/dungeon/levelscripts/amrinedungeon.dynamicslice"
        });
        assert_eq!(amrine.expect("Amrine").chests.len(), 6);
        let level = gates.of_mode("DungeonAmrine").expect("gates of Amrine");
        for chest in &amrine.expect("Amrine").chests {
            if let Some(Opens::SwitchUsed(name)) = &chest.opens {
                assert!(level.gate(name).is_some(), "{name}");
            }
        }
    }
}
