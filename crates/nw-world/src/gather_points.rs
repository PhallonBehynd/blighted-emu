// SPDX-License-Identifier: AGPL-3.0-or-later
//! The gather points of a level: its gatherable points and the gatherables its cyclic capitals
//! show.

use nw_content::gathering::CyclicGatherables;
use nw_formats::objectstream::lowercase_crc32;

use crate::capitals::capital_id;
use crate::records::{GatherablePoint, WorldFile};

/// How near a world gatherable point of a cyclic's gatherable stands to the capital of that
/// cyclic for it to be the capital's own point, metres.
const CYCLIC_ON_POINT_M: f32 = 0.5;

/// The gather points of `level`: its gatherable points, then one point for each gatherable that
/// a cyclic capital shows (a `Master_Cyclic_Gatherable_Instanced` capital whose variant is a
/// cyclic of `cyclics`) where the level has no point of it. Observed: the world file holds no
/// point for the Sirius puzzle stones of `06A_MSQ_18_ReturnSiriusJewel` or the cart of
/// `99D_MSQ_01_RescueWarden`, only their capitals; retail gathered stone 1 by its gatherable
/// `Cyclic_06A_MSQ_puzzle2_stone1` (capture `06a_msq_18_returnsiriusjewel`, 100.788 s). The
/// sim and the play bot both index the level's gather nodes in this order.
pub fn level_gather_points(level: &WorldFile, cyclics: &CyclicGatherables) -> Vec<GatherablePoint> {
    let near = |point: &GatherablePoint, crc: u32, at: [f32; 3]| {
        point.gatherable_id == crc
            && point
                .position
                .iter()
                .zip(at)
                .all(|(axis, other)| (axis - other).abs() <= CYCLIC_ON_POINT_M)
    };
    let mut points = level.gatherables.clone();
    for capital in &level.capitals {
        let Some(variant) = &capital.variant_name else {
            continue;
        };
        for gatherable in cyclics.gatherables_of(variant) {
            let crc = lowercase_crc32(gatherable);
            if !points
                .iter()
                .any(|point| near(point, crc, capital.position))
            {
                points.push(GatherablePoint {
                    gatherable_id: crc,
                    position: capital.position,
                    ..GatherablePoint::default()
                });
            }
        }
    }
    points
}

/// The start of the file name of a fishing hotspot's slice, lowercase.
const HOTSPOT_FILE: &str = "fishing_hotspot_";

/// The fishing hotspots of `level`: the entity id, the slice path and the place of each capital
/// of a hotspot slice (`CoatGen\\615faa04\fishing_hotspot_rare_1287279073.dynamicslice`, some
/// with capital letters). Observed: they are capitals, none is among the spawned slices; the open
/// world of build 25810808 has 87, each on a gatherable point of its kind.
pub fn level_fishing_hotspots(level: &WorldFile) -> impl Iterator<Item = (u64, &str, [f32; 3])> {
    level.capitals.iter().filter_map(|capital| {
        let file = capital.slice_name.rsplit(['/', '\\']).next()?;
        file.to_lowercase()
            .starts_with(HOTSPOT_FILE)
            .then_some(())?;
        Some((
            capital_id(&capital.id)?,
            capital.slice_name.as_str(),
            capital.position,
        ))
    })
}

#[cfg(test)]
mod tests {
    use crate::records::Capital;

    use super::*;

    /// Report 2026-12-29: the server knew no hotspot at all; it looked among the spawned slices.
    #[test]
    fn the_hotspots_are_capitals_in_either_letter_case() {
        const PLACE: [f32; 3] = [10006.579, 2838.4192, 40.0];
        let capital = |slice: &str| Capital {
            id: "aef3b82e-3725-bbd5-de98-d6cd829bf593".to_owned(),
            slice_name: slice.to_owned(),
            position: PLACE,
            ..Capital::default()
        };
        let slices = [
            "CoatGen\\\\615faa04\\fishing_hotspot_rare_1287279073.dynamicslice",
            "CoatGen\\\\4d220314\\Fishing_Hotspot_Broad_287951831.dynamicslice",
            "<PLOT>",
        ];
        let level = WorldFile {
            capitals: slices.map(capital).to_vec(),
            ..WorldFile::default()
        };
        let id = capital_id(&level.capitals[0].id).expect("id");
        let found: Vec<_> = level_fishing_hotspots(&level).collect();
        assert_eq!(found, [(id, slices[0], PLACE), (id, slices[1], PLACE)]);
    }

    /// Every hotspot of the open world stands on a gather point of the kind its table names, and
    /// a cast on its centre finds it.
    #[cfg(feature = "local-data")]
    #[test]
    fn a_cast_on_each_installed_hotspot_finds_it() {
        let layout = nw_content::layout::repo_layout();
        let level = WorldFile::load(&layout, "newworld_vitaeeterna").expect("world");
        let bundle = nw_content::ContentBundle::load(&layout).expect("bundle");
        let rules = nw_content::fishing::FishingRules::from_tables(&bundle.tables)
            .with_hotspots(level_fishing_hotspots(&level));
        assert_eq!(rules.hotspot_places().len(), 87);
        for (number, place) in rules.hotspot_places().iter().enumerate() {
            let [x, y, _] = place.position;
            let kind = lowercase_crc32(&place.gatherable);
            assert!(
                level.gatherables.iter().any(|point| {
                    let [px, py, _] = point.position;
                    point.gatherable_id == kind && (px - x).hypot(py - y) < CYCLIC_ON_POINT_M
                }),
                "{place:?}"
            );
            let hit = rules.hotspot_at(x, y, 250, |_| true);
            assert!(
                hit.is_some_and(|(found, hotspot)| found == number && hotspot.crc != 0),
                "{place:?}"
            );
        }
        // The report's: Windsward, a rare one.
        let (_, rare) = rules
            .hotspot_at(10006.327, 2838.406, 7, |_| true)
            .expect("the reported hotspot");
        assert_eq!(rare.id.to_lowercase(), "hotspot_rare_28");
    }

    #[test]
    fn a_cyclic_capital_without_a_point_gets_one_point_per_gatherable_it_shows() {
        // The world file of build 25810808: the Sirius stone 1 of `06A_MSQ_18` is a capital
        // (`Master_Cyclic_Gatherable_Instanced`, variant `Cyclic_06A_MSQ_puzzle2_stone1`) with
        // no gatherable point; the 99C stone here has its point already.
        const STONE: &str = "Cyclic_06A_MSQ_puzzle2_stone1";
        const STONE_AT: [f32; 3] = [9796.031, 3202.2456, 134.8833];
        const POINTED: &str = "Cyclic_99C_MSQ_puzzle1_stone1";
        const POINTED_AT: [f32; 3] = [11372.986, 5554.2817, 108.72286];
        const RITUAL: &str = "Cyclic_09A_M13_ArcaneRitual";
        const RITUAL_AT: [f32; 3] = [100.0, 200.0, 30.0];
        let capital = |variant: &str, position| Capital {
            variant_name: Some(variant.to_owned()),
            position,
            ..Capital::default()
        };
        let level = WorldFile {
            capitals: vec![
                capital(STONE, STONE_AT),
                capital(POINTED, POINTED_AT),
                capital(RITUAL, RITUAL_AT),
                capital("NoCyclic", [0.0, 0.0, 0.0]),
            ],
            gatherables: vec![GatherablePoint {
                gatherable_id: lowercase_crc32(POINTED),
                position: [11372.9, 5554.3, 108.7],
                ..GatherablePoint::default()
            }],
            ..WorldFile::default()
        };
        let cyclics = CyclicGatherables::build([
            (STONE.to_owned(), vec![Some(STONE.to_owned()); 4]),
            (POINTED.to_owned(), vec![Some(POINTED.to_owned()); 4]),
            (
                RITUAL.to_owned(),
                vec![
                    Some("09A_M13_ArcaneRitual_0".to_owned()),
                    Some("09A_M13_ArcaneRitual_1".to_owned()),
                ],
            ),
        ]);
        let points: Vec<(u32, [f32; 3])> = level_gather_points(&level, &cyclics)
            .into_iter()
            .map(|point| (point.gatherable_id, point.position))
            .collect();
        assert_eq!(
            points,
            [
                (lowercase_crc32(POINTED), [11372.9, 5554.3, 108.7]),
                (lowercase_crc32(STONE), STONE_AT),
                (lowercase_crc32("09A_M13_ArcaneRitual_0"), RITUAL_AT),
                (lowercase_crc32("09A_M13_ArcaneRitual_1"), RITUAL_AT),
            ],
            "the world's points first, in their order; a stone with its own point gets none"
        );
    }
}
