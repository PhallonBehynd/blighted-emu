// SPDX-License-Identifier: AGPL-3.0-or-later
//! The gatherables among the plants a level's regions place (`region.distribution`,
//! [`crate::distribution`]): the trees, bushes and stones a player chops, picks and mines.
//!
//! Observed (live 2026-11-15): every bush near a player in Monarch's Bluffs was refused as out of
//! reach, the region metadata holds no point there, and the region's distribution places 37
//! bushes, 2 boulders and about 20 trees within 25 m of the player; the open world's
//! distributions place 2,479,886 rows of slices under `gatherables/` (build 25810808).
//!
//! A row's gatherable is its variant's: the slice's `VariationDataComponent` names its variation
//! table (`Gatherable_Bushes`), whose row of the variant holds the `GatherableEntryID`
//! (`Bush_SupPawPaw_b` gives `BushMedium`, the kind the client named in its gather). A row with
//! no variant, or whose variant has no row there, has the slice's own `m_gatherableEntryId`
//! (`gatherables/master_bush`: `BushLarge`). A slice with neither places no gatherable. The point
//! stands on the terrain (Inferred for the rows on water: the gather reach counts across the
//! ground).
//!
//! A group slice (`gatherables/beechtree_c_all`) has no gatherable of its own: its spawners each
//! place one plant slice with a variant (`BeechTree_ca`, `_cb`, `_cc`, `_cd`) beside its place.
//! Report 2026-12-31: every tree of such a group was refused as out of reach (22 gathers at three
//! groups), as the level had no point for them; the open world places about 12,000 groups. Some
//! of the spawners stand under a randomizer, so a point may have no tree: nothing names it then.

use std::collections::{BTreeSet, HashMap};

use nw_content::Tables;
use nw_content::gathering::GatherRadii;
use nw_formats::objectstream::{Element, lowercase_crc32};
use nw_world::WorldFile;
use nw_world::level_script::{
    GATHERABLE_CONTROLLER_TYPE, GATHERABLE_ENTRY_NAME, Transform, VARIATION_TABLE_NAME,
    slice_script,
};
use nw_world::records::GatherablePoint;

use crate::collision::types::VARIATION_DATA;
use crate::distribution::{Distribution, region_origin};
use crate::slice_meta::slice_key;

/// The field of a gatherable controller that holds its gather radius (reflection
/// `FUN_143379560`), m.
const GATHER_RADIUS_FIELD: &str = "m_gatherableRadius";

/// What a plant slice gives: its own gatherable and its variation table.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlantSlice {
    /// `m_gatherableEntryId` of its gatherable controller.
    pub gatherable: Option<String>,
    /// The variation table its `VariationDataComponent` names.
    pub table: Option<String>,
    /// `m_gatherableRadius` of its gatherable controller, m.
    pub radius_m: Option<f32>,
    /// The plants its spawners place, when it has no gatherable of its own.
    pub group: Vec<GroupPlant>,
}

/// One plant that a group slice places.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupPlant {
    /// The plant's slice key ([`slice_key`]).
    pub slice: String,
    /// Its variant (empty: none).
    pub variant: String,
    /// Its place in the group.
    pub place: Transform,
}

impl PlantSlice {
    /// The gatherable controller and variation table of the slice whose ObjectStream is `root`.
    pub fn of(root: &Element) -> Self {
        let mut slice = Self::default();
        let mut pending = vec![root];
        while let Some(element) = pending.pop() {
            let text = |field: u32| {
                element
                    .child(field)
                    .and_then(|value| value.as_string().ok())
                    .filter(|text| !text.is_empty())
                    .map(str::to_owned)
            };
            if element.type_id == GATHERABLE_CONTROLLER_TYPE && slice.gatherable.is_none() {
                slice.gatherable = text(GATHERABLE_ENTRY_NAME);
                slice.radius_m = element
                    .child(lowercase_crc32(GATHER_RADIUS_FIELD))
                    .and_then(|radius| radius.as_f32().ok());
            }
            if element.type_id == VARIATION_DATA && slice.table.is_none() {
                slice.table = text(VARIATION_TABLE_NAME);
            }
            pending.extend(element.children.iter().rev());
        }
        if slice.gatherable.is_none() {
            slice.group = group_of(root);
        }
        slice
    }
}

/// The plants that the spawners of the slice whose ObjectStream is `root` place; none for a slice
/// the script reader cannot read.
fn group_of(root: &Element) -> Vec<GroupPlant> {
    let Ok(script) = slice_script(root) else {
        return Vec::new();
    };
    script
        .entities
        .iter()
        .filter_map(|entity| {
            let spawner = entity.spawner.as_ref()?;
            Some(GroupPlant {
                slice: slice_key(&spawner.slice.as_ref()?.path),
                variant: spawner.variant.clone().unwrap_or_default(),
                place: script.placement_of(entity.id),
            })
        })
        .collect()
}

/// The gatherables of the plant slices and of their variants.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlantGatherables {
    /// The plant slices, by slice key ([`slice_key`]).
    slices: HashMap<String, PlantSlice>,
    /// The `GatherableEntryID` of each variation row, by lowercase table id and variant id.
    variants: HashMap<(String, String), String>,
    /// The gather radii of the variants.
    radii: GatherRadii,
}

/// The variation rows of `tables` that name a gatherable: table id, variant id and
/// `GatherableEntryID`.
pub fn variation_gatherables(tables: &Tables) -> impl Iterator<Item = (&str, &str, &str)> {
    tables.variation_data.iter().flat_map(|table| {
        table.rows.iter().filter_map(|row| {
            let entry = row
                .gatherable_entry_id
                .as_deref()
                .or(row.gatherable_entry_id_2.as_deref())
                .filter(|entry| !entry.is_empty())?;
            Some((table.unique_id.as_str(), row.variant_id.as_deref()?, entry))
        })
    })
}

impl PlantGatherables {
    /// The plant `slices` (by slice key) with the variation `rows` (table id, variant id,
    /// gatherable; [`variation_gatherables`]) and the gather `radii` of the variants.
    pub fn build<'a>(
        slices: HashMap<String, PlantSlice>,
        rows: impl IntoIterator<Item = (&'a str, &'a str, &'a str)>,
        radii: GatherRadii,
    ) -> Self {
        let variants = rows
            .into_iter()
            .map(|(table, variant, entry)| {
                (
                    (table.to_lowercase(), variant.to_lowercase()),
                    entry.to_owned(),
                )
            })
            .collect();
        Self {
            slices,
            variants,
            radii,
        }
    }

    /// The gather radius of a plant of slice `slice` and variant `variant`, m: its variant's, or
    /// else its slice's.
    pub fn radius_m(&self, slice: &str, variant: &str) -> Option<f32> {
        self.radii
            .of_variant(variant)
            .or_else(|| self.slices.get(&slice_key(slice))?.radius_m)
    }

    /// The gatherable of a plant of slice `slice` and variant `variant` (empty: none).
    pub fn gatherable(&self, slice: &str, variant: &str) -> Option<&str> {
        let plant = self.slices.get(&slice_key(slice))?;
        plant
            .table
            .as_ref()
            .filter(|_| !variant.is_empty())
            .and_then(|table| {
                self.variants
                    .get(&(table.to_lowercase(), variant.to_lowercase()))
            })
            .or(plant.gatherable.as_ref())
            .map(String::as_str)
    }
}

/// The slice keys of the plants that the groups among `slices` place and `slices` does not have.
pub fn group_slice_keys(slices: &HashMap<String, PlantSlice>) -> BTreeSet<String> {
    slices
        .values()
        .flat_map(|slice| &slice.group)
        .map(|plant| plant.slice.clone())
        .filter(|key| !slices.contains_key(key))
        .collect()
}

/// The slice keys of the plants of `distributions`.
pub fn plant_slice_keys<'a>(
    distributions: impl IntoIterator<Item = &'a Distribution>,
) -> BTreeSet<String> {
    distributions
        .into_iter()
        .flat_map(|distribution| distribution.slices.iter().map(|slice| slice_key(slice)))
        .collect()
}

/// The gatherable points of the plants that `distribution` (of region folder `region`) places
/// on the terrain of `world`; a row off the terrain is left out.
pub fn plant_points(
    region: &str,
    distribution: &Distribution,
    world: &WorldFile,
    plants: &PlantGatherables,
) -> Vec<GatherablePoint> {
    let Some(origin) = region_origin(region) else {
        return Vec::new();
    };
    let kinds: Vec<Option<(u32, Option<f32>)>> = distribution
        .slices
        .iter()
        .zip(&distribution.variants)
        .map(|(slice, variant)| {
            let kind = lowercase_crc32(plants.gatherable(slice, variant)?);
            Some((kind, plants.radius_m(slice, variant)))
        })
        .collect();
    distribution
        .rows
        .iter()
        .filter_map(|row| {
            let (gatherable_id, radius_m) = kinds.get(usize::from(row.slice)).copied().flatten()?;
            let [x, y] = [origin[0] + row.at[0], origin[1] + row.at[1]];
            Some(GatherablePoint {
                gatherable_id,
                position: [x, y, world.height_at(x, y)?],
                radius_m,
                ..GatherablePoint::default()
            })
        })
        .collect()
}

/// The gatherable points of the plants in the groups that `distribution` (of region folder
/// `region`) places, turned and scaled with their group.
#[allow(clippy::cast_possible_truncation, reason = "a place in metres")]
pub fn group_points(
    region: &str,
    distribution: &Distribution,
    world: &WorldFile,
    plants: &PlantGatherables,
) -> Vec<GatherablePoint> {
    let Some(origin) = region_origin(region) else {
        return Vec::new();
    };
    let groups: Vec<Vec<(u32, Option<f32>, Transform)>> = distribution
        .slices
        .iter()
        .map(|slice| {
            plants
                .slices
                .get(&slice_key(slice))
                .into_iter()
                .flat_map(|slice| &slice.group)
                .filter_map(|plant| {
                    let kind = plants.gatherable(&plant.slice, &plant.variant)?;
                    let radius_m = plants.radius_m(&plant.slice, &plant.variant);
                    Some((lowercase_crc32(kind), radius_m, plant.place))
                })
                .collect()
        })
        .collect();
    let mut points = Vec::new();
    for row in &distribution.rows {
        let Some(group) = groups.get(usize::from(row.slice)) else {
            continue;
        };
        let at = [origin[0] + row.at[0], origin[1] + row.at[1], 0.0];
        let placed = Transform::placed(at, row.rotation, row.scale);
        points.extend(group.iter().filter_map(|(gatherable_id, radius_m, place)| {
            let [x, y, _] = placed.then(place).translation.map(|axis| axis as f32);
            Some(GatherablePoint {
                gatherable_id: *gatherable_id,
                position: [x, y, world.height_at(x, y)?],
                radius_m: *radius_m,
                ..GatherablePoint::default()
            })
        }));
    }
    points
}

#[cfg(test)]
mod tests {
    use nw_world::records::{HeightGrid, LevelInfo, Region};

    use super::*;
    use crate::distribution::{HeightSource, Row};

    const BUSH: &str = "gatherables/master_bush";
    const BEECH: &str = "gatherables/beechtree_b_all";
    const ROCK: &str = "props/rock_a";
    const BUSH_TABLE: &str = "Gatherable_Bushes";
    /// `Gatherable_Bushes` `Bush_SupPawPaw_b` (content bundle 25810808).
    const PAWPAW: (&str, &str, &str) = (BUSH_TABLE, "Bush_SupPawPaw_b", "BushMedium");
    const PAWPAW_RADIUS_M: f32 = 0.5;
    const SLICE_RADIUS_M: f32 = 0.25;
    const REGION_SIDE: u32 = 2048;
    /// A flat height grid's raw sample.
    const FLAT_SAMPLE: u16 = 4_000;

    fn plants() -> PlantGatherables {
        let slices = HashMap::from([
            (
                slice_key(BUSH),
                PlantSlice {
                    gatherable: Some("BushLarge".to_owned()),
                    table: Some(BUSH_TABLE.to_owned()),
                    ..PlantSlice::default()
                },
            ),
            (
                slice_key(BEECH),
                PlantSlice {
                    gatherable: Some("TreeHardwoodMedium".to_owned()),
                    radius_m: Some(SLICE_RADIUS_M),
                    ..PlantSlice::default()
                },
            ),
        ]);
        let radii = GatherRadii::build([(PAWPAW.1, PAWPAW.2, PAWPAW_RADIUS_M)]);
        PlantGatherables::build(slices, [PAWPAW], radii)
    }

    #[test]
    fn a_plant_s_gatherable_is_its_variant_s_or_else_its_slice_s() {
        let plants = plants();
        assert_eq!(
            plants.gatherable(BUSH, "bush_suppawpaw_b"),
            Some("BushMedium")
        );
        assert_eq!(
            plants.gatherable("Slices\\Gatherables\\Master_Bush.dynamicslice", PAWPAW.1),
            Some("BushMedium"),
            "the slice name in any form"
        );
        assert_eq!(
            plants.gatherable(BUSH, "Bush_WaxMyrtle_a"),
            Some("BushLarge"),
            "a variant of no row: the slice's own"
        );
        assert_eq!(plants.gatherable(BEECH, ""), Some("TreeHardwoodMedium"));
        assert_eq!(plants.gatherable(ROCK, ""), None, "no gatherable slice");
    }

    #[test]
    fn a_slice_names_its_gatherable_and_variation_table_in_its_components() {
        let text = |name: u32, text: &str| Element {
            name_crc: Some(name),
            value: text.as_bytes().to_vec(),
            ..Element::default()
        };
        let component = |type_id: [u8; 16], field: Element| Element {
            type_id,
            children: vec![field],
            ..Element::default()
        };
        let root = Element {
            children: vec![Element {
                children: vec![
                    component(
                        GATHERABLE_CONTROLLER_TYPE,
                        text(GATHERABLE_ENTRY_NAME, "BushLarge"),
                    ),
                    component(VARIATION_DATA, text(VARIATION_TABLE_NAME, BUSH_TABLE)),
                ],
                ..Element::default()
            }],
            ..Element::default()
        };
        assert_eq!(
            PlantSlice::of(&root),
            PlantSlice {
                gatherable: Some("BushLarge".to_owned()),
                table: Some(BUSH_TABLE.to_owned()),
                ..PlantSlice::default()
            }
        );
        assert_eq!(PlantSlice::of(&Element::default()), PlantSlice::default());
    }

    fn flat_world() -> WorldFile {
        WorldFile {
            level: LevelInfo {
                region_size: REGION_SIDE,
                has_terrain: true,
                ..LevelInfo::default()
            },
            regions: vec![Region {
                x: 1,
                y: 0,
                heights: Some(HeightGrid {
                    samples: vec![FLAT_SAMPLE; 4],
                }),
            }],
            ..WorldFile::default()
        }
    }

    /// Report 2026-12-31: a group slice places its trees by spawners, a metre beside its place.
    #[test]
    fn each_plant_of_a_group_gets_its_own_point_turned_with_the_group() {
        const GROUP: &str = "gatherables/bushes_all";
        const HALF: f32 = std::f32::consts::FRAC_1_SQRT_2;
        let beside = |x: f32| GroupPlant {
            slice: slice_key(BUSH),
            variant: PAWPAW.1.to_owned(),
            place: Transform::placed([x, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], 1.0),
        };
        let mut plants = plants();
        plants.slices.insert(
            slice_key(GROUP),
            PlantSlice {
                group: vec![beside(1.0), beside(-1.0)],
                ..PlantSlice::default()
            },
        );
        assert!(
            group_slice_keys(&plants.slices).is_empty(),
            "the bush is read"
        );
        let distribution = Distribution {
            slices: vec![GROUP.to_owned(), BUSH.to_owned()],
            variants: vec![String::new(), PAWPAW.1.to_owned()],
            rows: [0, 1]
                .map(|slice| Row {
                    slice,
                    at: [10.0, 20.0],
                    // a quarter turn to the left
                    rotation: [0.0, 0.0, HALF, HALF],
                    scale: 2.0,
                    height: HeightSource::Terrain,
                })
                .to_vec(),
        };
        let points = group_points("r_+01_+00", &distribution, &flat_world(), &plants);
        let places: Vec<_> = points.iter().map(|point| point.position).collect();
        assert_eq!(places.len(), 2, "a single plant is no group");
        for (place, y) in places.iter().zip([22.0, 18.0]) {
            assert!((place[0] - 2058.0).abs() < 0.01, "{place:?}");
            assert!((place[1] - y).abs() < 0.01, "{place:?}");
        }
        assert!(
            points
                .iter()
                .all(|point| point.gatherable_id == lowercase_crc32("BushMedium")
                    && point.radius_m == Some(PAWPAW_RADIUS_M))
        );
        assert_eq!(
            plant_points("r_+01_+00", &distribution, &flat_world(), &plants).len(),
            1,
            "the group has no gatherable of its own"
        );
    }

    #[test]
    fn the_gatherable_plants_of_a_distribution_stand_on_the_terrain() {
        let world = flat_world();
        let row = |slice: u16, at: [f32; 2]| Row {
            slice,
            at,
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: 1.0,
            height: HeightSource::Terrain,
        };
        let distribution = Distribution {
            slices: vec![BUSH.to_owned(), ROCK.to_owned(), BEECH.to_owned()],
            variants: vec![PAWPAW.1.to_owned(), String::new(), String::new()],
            rows: vec![
                row(0, [10.0, 20.0]),
                row(1, [11.0, 21.0]),
                row(2, [100.0, 200.0]),
            ],
        };
        let points = plant_points("r_+01_+00", &distribution, &world, &plants());
        let height = world.height_at(2058.0, 20.0).expect("terrain");
        assert_eq!(
            points
                .iter()
                .map(|point| (point.gatherable_id, point.position))
                .collect::<Vec<_>>(),
            [
                (lowercase_crc32("BushMedium"), [2058.0, 20.0, height]),
                (
                    lowercase_crc32("TreeHardwoodMedium"),
                    [2148.0, 200.0, height]
                ),
            ],
            "the rock is no gatherable"
        );
        assert_eq!(
            points
                .iter()
                .map(|point| point.radius_m)
                .collect::<Vec<_>>(),
            [Some(PAWPAW_RADIUS_M), Some(SLICE_RADIUS_M)],
            "the variant's radius, else the slice's"
        );
        assert!(
            plant_points("r_+05_+05", &distribution, &world, &plants()).is_empty(),
            "no terrain there"
        );
    }
}
