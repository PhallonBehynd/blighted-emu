// SPDX-License-Identifier: AGPL-3.0-or-later
//! The spawn groups of the settlement and fort props ([`nw_content::town_props`]): each prop
//! is an entity with a card of its slice and the first states of the slice, at the place its
//! place state names. A prop comes into a view as a crafting station does; it has no station
//! type, so no recipe names it. A prop that hangs under one tier of a crafting station
//! ([`TownProp::station`]) comes and goes with that station ([`super::town_stations`]).

use nw_content::town_props::{TownProp, TownProps};
use nw_messages::{
    AssetId, BundleMember, DYNAMIC_SLICE_SUB_ID, GdeMetadataReplicatedState, MemberState,
};
use nw_sim_core::Position;

use super::crafting::{CARD_COMPONENT, Station, dynamic_ref};

/// Names the ids this server makes for props.
const PROP_NAMESPACE: u64 = 0x746f_776e_7072_6f70;

/// The props of `props` that always stand, as stations. A prop whose states do not read or name
/// no place is left out: without a place it is in no view.
pub(super) fn stations(props: &TownProps) -> Vec<Station> {
    standing(props)
        .filter_map(|(index, prop)| station(index, prop))
        .collect()
}

/// Where a player stands that enters the house on plot `plot` and that leaves it: the places of
/// the plot slice's own `EnterTransform` and `ExitTransform`. `None` for a plot that is no prop
/// of `props` or whose row names none.
pub(super) fn house_spots(
    props: &TownProps,
    plot: &[u8; nw_messages::wire::RAW_ID_LEN],
) -> Option<([f32; 3], [f32; 3])> {
    let (_, prop) = props
        .iter()
        .enumerate()
        .find(|(index, _)| dynamic_ref(PROP_NAMESPACE, *index) == *plot)?;
    prop.enter.zip(prop.exit)
}

/// The folder of the house plot slices.
const PLOT_FOLDER: &str = "/housing/plots/";

/// The id and the place of each house plot card of `props`, whose places `place_of` knows.
pub(super) fn plot_cards(
    props: &TownProps,
    place_of: impl Fn(&[u8; nw_messages::wire::RAW_ID_LEN]) -> Option<nw_sim_core::Position>,
) -> Vec<([u8; nw_messages::wire::RAW_ID_LEN], nw_sim_core::Position)> {
    standing(props)
        .filter(|(_, prop)| {
            prop.slice
                .as_ref()
                .is_some_and(|slice| slice.to_lowercase().contains(PLOT_FOLDER))
        })
        .filter_map(|(index, _)| {
            let id = dynamic_ref(PROP_NAMESPACE, index);
            Some((id, place_of(&id)?))
        })
        .collect()
}

/// The id of prop `index` of a table.
#[cfg(test)]
pub(super) fn prop_id(index: usize) -> [u8; nw_messages::wire::RAW_ID_LEN] {
    dynamic_ref(PROP_NAMESPACE, index)
}

/// The props of `props` that always stand, with their place in the table: all that hang under
/// no station tier.
pub(super) fn standing(props: &TownProps) -> impl Iterator<Item = (usize, &TownProp)> {
    props
        .iter()
        .enumerate()
        .filter(|(_, prop)| prop.station.is_none())
}

/// The prop `prop`, at `index` of its table, as a station; `None` when its states do not read
/// or name no place.
pub(super) fn station(index: usize, prop: &TownProp) -> Option<Station> {
    spawned_station(
        dynamic_ref(PROP_NAMESPACE, index),
        prop.asset,
        prop.members.iter().map(Vec::as_slice),
        String::new(),
        Vec::new(),
    )
}

/// The station that the server spawns as a card of the slice asset `asset` with the id
/// `gde_ref`, then the states `members` (each the bytes of one bundle member), with the
/// station type `station_type` and the interaction name `name` ([`station_of`]); `None` when a
/// state does not read or none names a place.
pub(super) fn spawned_station<'a>(
    gde_ref: [u8; nw_messages::wire::RAW_ID_LEN],
    asset: [u8; nw_content::town_props::ASSET_ID_LEN],
    members: impl IntoIterator<Item = &'a [u8]>,
    station_type: String,
    name: Vec<u8>,
) -> Option<Station> {
    let states = members
        .into_iter()
        .map(|bytes| BundleMember::read_from(bytes).map(|(member, _)| member))
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    station_of(gde_ref, asset, states, station_type, name)
}

/// The station that the server spawns as a card of the slice asset `asset` with the id
/// `gde_ref`, then the states `states`, with the station type `station_type` and the
/// interaction name `name`. It stands at the place its place state names; `None` when none
/// names a place (without a place it is in no view).
pub(super) fn station_of(
    gde_ref: [u8; nw_messages::wire::RAW_ID_LEN],
    asset: [u8; nw_content::town_props::ASSET_ID_LEN],
    states: Vec<BundleMember>,
    station_type: String,
    name: Vec<u8>,
) -> Option<Station> {
    let position = states.iter().find_map(|member| match &member.state {
        MemberState::Position(place) => place.position.map(|at| Position {
            x: at.x,
            y: at.y,
            z: at.z(),
        }),
        _ => None,
    })?;
    let card = BundleMember {
        component: CARD_COMPONENT,
        state: MemberState::GdeMetadata(GdeMetadataReplicatedState {
            asset: Some(AssetId {
                id: asset,
                sub_id: DYNAMIC_SLICE_SUB_ID,
            }),
            gde_ref: Some(gde_ref),
        }),
    };
    Some(Station {
        gde_ref,
        position,
        station_type,
        name,
        members: std::iter::once(card).chain(states).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A prop, one without a place state, and one under a station tier.
    const TABLE: &str = r#"{"props": [
        {"asset": "0011223344556677889900aabbccddee",
         "members": ["010d010344fa0000457a00008000037fff"]},
        {"asset": "0011223344556677889900aabbccddee", "members": []},
        {"asset": "0011223344556677889900aabbccddee",
         "station": {"territory": 6, "upgrade": 9, "tier": 4},
         "members": ["010d010344fa0000457a00008000037fff"]}
    ]}"#;

    #[test]
    fn a_house_plot_names_where_its_players_enter_and_leave() {
        let props = TownProps::parse(
            r#"{"props": [
                {"asset": "007cf140474555d9aa1af9a817fc5443", "members": []},
                {"asset": "007cf140474555d9aa1af9a817fc5443", "members": [],
                 "enter": [1.0, 2.0, 3.5], "exit": [4.0, 5.0, 1.5]}
            ]}"#,
        )
        .expect("table");
        let spots = |index| house_spots(&props, &dynamic_ref(PROP_NAMESPACE, index));
        assert_eq!(spots(1), Some(([1.0, 2.0, 3.5], [4.0, 5.0, 1.5])));
        assert_eq!(spots(0), None, "a prop without the places");
        assert_eq!(spots(2), None, "no prop");
    }

    #[test]
    fn a_prop_is_a_card_of_its_slice_and_its_states_at_its_place() {
        let props = TownProps::parse(TABLE).expect("table");
        let stations = stations(&props);
        assert_eq!(
            stations.len(),
            1,
            "the prop without a place and the one of a station are left out"
        );
        let prop = &stations[0];
        assert!((prop.position.x - 2000.0).abs() < 0.01);
        assert!((prop.position.y - 4000.0).abs() < 0.01);
        let hex: Vec<String> = prop
            .members
            .iter()
            .map(|member| hex::encode(member.encode().expect("encode")))
            .collect();
        assert!(hex[0].starts_with("000a01030011223344556677889900aabbccddee00000002"));
        assert_eq!(hex[1], "010d010344fa0000457a00008000037fff");
        assert_eq!(nw_messages::as_dynamic_raw_id(prop.gde_ref), prop.gde_ref);
    }
}
