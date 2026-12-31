// SPDX-License-Identifier: AGPL-3.0-or-later
//! Which zones, areas and points of interest a body stands in, and which discovery circles hold
//! it, from the level's territory area file ([`nw_world::territory_areas`]; findings
//! `2026-12-14-territory-area-entry.md`).
//!
//! **Observed** (retail ledgers): the client names an area (2297) only while the area has
//! something left to unlock, and after its chart it names only exits; 61 counted area-bound kills
//! had no entry call first, all with the player inside the polygon. So the server finds the
//! areas of a player from its body place ([`TerritoryMap::territories_at`]), not from the client's
//! calls.
//!
//! **Observed**: a discoverable place's first entry call fires at its `DiscoveryRadius` around
//! the place's entity (60 of 67 entries outside the polygon had the player within the radius
//! plus 10 m), the next one at the polygon. So the discovery circle of a place is its radius
//! around the centre of each of its shapes ([`TerritoryMap::discoveries_at`]).

use std::collections::{HashMap, HashSet};

use nw_content::Tables;
use nw_world::territory_areas::TerritoryArea;

/// How far beyond a territory's polygons [`TerritoryMap::outside`] puts a point, metres.
const OUTSIDE_MARGIN_M: f32 = 1.0;

/// Whether the place of entity name `name` is a town or an outpost of the players: the level's
/// `poi_30155_Settlement`, `poi_40352_Brightwood_Settlement`, `poi_10330_outpost`, ... and not
/// the ruins that share the word (`poi_60338_corruptedsettlement`, `poi_40324_outpost_lawless`,
/// `poi_60340_small_outpost`, `poi_40151_nettlerestgrave_1`).
fn is_town(name: &str) -> bool {
    /// The outposts whose shape is named so: Brimstone Sands, Dunwood, Elysian Wilds.
    const OUTPOSTS: [&str; 5] = [
        "poi_10330_outpost",
        "poi_20426_outpost_caravan",
        "poi_30326_outpost_caravan",
        "poi_40325_outpost_cleaveshold",
        "poi_50401_outpost1",
    ];
    let name = name.to_ascii_lowercase();
    name.ends_with("_settlement")
        || name == "poi_20333_dunwoodsettlement01"
        || OUTPOSTS.contains(&name.as_str())
}

/// One shape with its bounds on the ground.
#[derive(Debug, Clone, PartialEq)]
struct Shape {
    area: TerritoryArea,
    /// The least and the greatest x and y of its corners.
    bounds: [[f32; 2]; 2],
}

impl Shape {
    fn holds(&self, x: f32, y: f32) -> bool {
        let [[min_x, min_y], [max_x, max_y]] = self.bounds;
        (min_x..=max_x).contains(&x) && (min_y..=max_y).contains(&y) && self.area.holds(x, y)
    }
}

/// The discovery circle of one shape of a discoverable place.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Circle {
    territory: u16,
    /// The shape's index in [`TerritoryMap::shapes`].
    shape: usize,
    radius_m: f32,
}

/// The territory shapes of a level and the discovery circles of its discoverable places.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TerritoryMap {
    shapes: Vec<Shape>,
    circles: Vec<Circle>,
    /// The territories with a shape.
    shaped: HashSet<u16>,
}

impl TerritoryMap {
    /// The map of the shapes `areas`, with the `DiscoveryRadius` of each `TerritoryDefinitions`
    /// row of `tables`.
    pub fn of(areas: Vec<TerritoryArea>, tables: &Tables) -> Self {
        let radii = tables
            .territory_definition
            .iter()
            .flat_map(|table| &table.rows)
            .filter_map(|row| {
                let territory = u16::try_from(row.territory_id).ok()?;
                let radius = u16::try_from(row.discovery_radius?).ok()?;
                Some((territory, f32::from(radius)))
            });
        Self::build(areas, radii)
    }

    /// The map of the shapes `areas` and the discovery radii `radii` (territory, metres); a
    /// radius of a territory with no shape, or of 0, gives no circle. A shape with no corners is
    /// left out.
    pub fn build(areas: Vec<TerritoryArea>, radii: impl IntoIterator<Item = (u16, f32)>) -> Self {
        let radii: HashMap<u16, f32> = radii
            .into_iter()
            .filter(|(_, radius)| *radius > 0.0)
            .collect();
        let shapes: Vec<Shape> = areas
            .into_iter()
            .filter_map(|area| {
                Some(Shape {
                    bounds: area.bounds()?,
                    area,
                })
            })
            .collect();
        let circles = shapes
            .iter()
            .enumerate()
            .filter_map(|(shape, Shape { area, .. })| {
                Some(Circle {
                    territory: area.territory,
                    shape,
                    radius_m: *radii.get(&area.territory)?,
                })
            })
            .collect();
        let shaped = shapes.iter().map(|shape| shape.area.territory).collect();
        Self {
            shapes,
            circles,
            shaped,
        }
    }

    /// Whether the map has no shape.
    pub fn is_empty(&self) -> bool {
        self.shapes.is_empty()
    }

    /// Whether `territory` has a shape: only such a territory is entered and left by place.
    pub fn has_shape(&self, territory: u16) -> bool {
        self.shaped.contains(&territory)
    }

    /// The territories whose polygon holds the ground point (`x`, `y`), each once, in the
    /// file's order.
    pub fn territories_at(&self, x: f32, y: f32) -> Vec<u16> {
        let mut inside = Vec::new();
        for shape in self.shapes.iter().filter(|shape| shape.holds(x, y)) {
            if !inside.contains(&shape.area.territory) {
                inside.push(shape.area.territory);
            }
        }
        inside
    }

    /// The corners of each polygon of `territory`.
    pub fn corners_of(&self, territory: u16) -> Vec<Vec<[f32; 2]>> {
        let shapes = self.shapes.iter().map(|shape| &shape.area);
        shapes
            .filter(|area| area.territory == territory)
            .map(|area| area.corners.clone())
            .collect()
    }

    /// Whether the ground point (`x`, `y`) is inside the outline of a town or an outpost
    /// ([`is_town`]).
    pub fn in_town(&self, x: f32, y: f32) -> bool {
        self.shapes
            .iter()
            .any(|shape| is_town(&shape.area.name) && shape.holds(x, y))
    }

    /// The territories whose discovery circle holds the ground point (`x`, `y`), each once.
    pub fn discoveries_at(&self, x: f32, y: f32) -> Vec<u16> {
        let mut inside = Vec::new();
        for circle in &self.circles {
            if !inside.contains(&circle.territory)
                && self.shapes[circle.shape].area.centre_distance(x, y) <= circle.radius_m
            {
                inside.push(circle.territory);
            }
        }
        inside
    }

    /// A ground point east of every polygon of `territory`, on the line of (`x`, `y`): a place
    /// that leaves the territory; `None` for a territory with no shape.
    pub fn outside(&self, territory: u16, x: f32, y: f32) -> Option<[f32; 2]> {
        let east = self
            .shapes
            .iter()
            .filter(|shape| shape.area.territory == territory)
            .map(|shape| shape.bounds[1][0])
            .reduce(f32::max)?;
        Some([east.max(x) + OUTSIDE_MARGIN_M, y])
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A made-up discoverable glen: a square of 100 m with a discovery radius of 150 m.
    pub(crate) const GLEN: u16 = 40_911;
    pub(crate) const GLEN_CENTRE: [f32; 3] = [5_000.0, 6_000.0, 40.0];
    pub(crate) const GLEN_HALF_M: f32 = 50.0;
    pub(crate) const GLEN_RADIUS_M: f32 = 150.0;
    /// A made-up zone around the glen, with no radius.
    pub(crate) const VALE: u16 = 9;
    const VALE_HALF_M: f32 = 2_000.0;

    /// A square shape of `territory` with sides of 2 x `half` around `centre`.
    pub(crate) fn square(territory: u16, centre: [f32; 3], half: f32) -> TerritoryArea {
        let [x, y, _] = centre;
        TerritoryArea {
            territory,
            name: format!("poi_{territory}_made_up"),
            corners: vec![
                [x - half, y - half],
                [x + half, y - half],
                [x + half, y + half],
                [x - half, y + half],
            ],
            centre,
        }
    }

    /// The glen inside the vale.
    pub(crate) fn glen_map() -> TerritoryMap {
        TerritoryMap::build(
            vec![
                square(VALE, GLEN_CENTRE, VALE_HALF_M),
                square(GLEN, GLEN_CENTRE, GLEN_HALF_M),
            ],
            [(GLEN, GLEN_RADIUS_M), (VALE, 0.0)],
        )
    }

    #[test]
    fn a_place_lies_in_every_polygon_that_holds_it() {
        let map = glen_map();
        let [x, y, _] = GLEN_CENTRE;
        assert_eq!(map.territories_at(x, y), [VALE, GLEN]);
        assert_eq!(map.territories_at(x + GLEN_HALF_M + 1.0, y), [VALE]);
        assert!(map.territories_at(x + VALE_HALF_M + 1.0, y).is_empty());
        assert!(map.has_shape(GLEN) && !map.has_shape(GLEN + 1));
    }

    #[test]
    fn a_place_is_discovered_within_its_radius_and_not_beyond_it() {
        let map = glen_map();
        let [x, y, _] = GLEN_CENTRE;
        assert_eq!(map.discoveries_at(x + GLEN_RADIUS_M - 1.0, y), [GLEN]);
        assert!(
            map.discoveries_at(x + GLEN_RADIUS_M + 1.0, y).is_empty(),
            "the vale has no radius"
        );
    }

    #[test]
    fn a_point_outside_a_territory_lies_east_of_its_polygons() {
        let map = glen_map();
        let [x, y, _] = GLEN_CENTRE;
        let [east, north] = map.outside(GLEN, x, y).expect("a shape");
        assert!(map.territories_at(east, north) == [VALE]);
        assert_eq!(map.outside(GLEN + 1, x, y), None);
    }

    #[test]
    fn a_town_is_safe_inside_its_outline_and_a_ruin_is_not() {
        let square = |name: &str, east: f32| TerritoryArea {
            territory: 1,
            name: name.to_owned(),
            corners: vec![
                [east, 0.0],
                [east + 200.0, 0.0],
                [east + 200.0, 200.0],
                [east, 200.0],
            ],
            centre: [east + 100.0, 100.0, 0.0],
        };
        let map = TerritoryMap::build(
            vec![
                square("poi_40186_Settlement", 0.0),
                square("poi_60338_corruptedsettlement", 1_000.0),
                square("poi_50401_outpost1", 2_000.0),
            ],
            [],
        );
        assert!(map.in_town(195.0, 195.0) && map.in_town(2_005.0, 5.0));
        assert!(!map.in_town(1_100.0, 100.0) && !map.in_town(205.0, 100.0));
    }
}
