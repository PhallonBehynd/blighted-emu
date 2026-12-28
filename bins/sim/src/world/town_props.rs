// SPDX-License-Identifier: AGPL-3.0-or-later
//! The spawn groups of the settlement and fort props ([`nw_content::town_props`]): each prop
//! is an entity with a card of its slice and the states retail sent with it, at the place its
//! place state names. A prop comes into a view as a crafting station does; it has no station
//! type, so no recipe names it.

use nw_content::town_props::{TownProp, TownProps};
use nw_messages::{
    AssetId, BundleMember, DYNAMIC_SLICE_SUB_ID, GdeMetadataReplicatedState, MemberState,
};
use nw_sim_core::Position;

use super::crafting::{CARD_COMPONENT, Station, dynamic_ref};

/// Names the ids this server makes for props.
const PROP_NAMESPACE: u64 = 0x746f_776e_7072_6f70;

/// The props of `props` as stations. A prop whose states do not read or name no place is left
/// out: without a place it is in no view.
pub(super) fn stations(props: &TownProps) -> Vec<Station> {
    props
        .iter()
        .enumerate()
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

/// The id of prop `index` of a table.
#[cfg(test)]
pub(super) fn prop_id(index: usize) -> [u8; nw_messages::wire::RAW_ID_LEN] {
    dynamic_ref(PROP_NAMESPACE, index)
}

fn station(index: usize, prop: &TownProp) -> Option<Station> {
    spawned_station(
        dynamic_ref(PROP_NAMESPACE, index),
        prop.asset,
        prop.members.iter().map(Vec::as_slice),
        String::new(),
        Vec::new(),
    )
}

/// The station that the server spawns as a card of the slice asset `asset` with the id
/// `gde_ref`, then the retail states `members` (each the bytes of one bundle member), with the
/// station type `station_type` and the interaction name `name`. It stands at the place its
/// place state names; `None` when a state does not read or none names a place (without a place
/// it is in no view).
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

    /// The carpentry building of a retail settlement and a prop without a place state.
    const TABLE: &str = r#"{"props": [
        {"asset": "007cf140474555d9aa1af9a817fc5443",
         "members": ["010d01034599065345d8bbc91f74037fff"]},
        {"asset": "007cf140474555d9aa1af9a817fc5443", "members": []}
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
    fn a_prop_is_a_card_of_its_slice_and_its_retail_states_at_its_place() {
        let props = TownProps::parse(TABLE).expect("table");
        let stations = stations(&props);
        assert_eq!(stations.len(), 1, "the prop without a place is left out");
        let prop = &stations[0];
        assert!((prop.position.x - 4896.79).abs() < 0.01);
        assert!((prop.position.y - 6935.47).abs() < 0.01);
        let hex: Vec<String> = prop
            .members
            .iter()
            .map(|member| hex::encode(member.encode().expect("encode")))
            .collect();
        assert!(hex[0].starts_with("000a0103007cf140474555d9aa1af9a817fc544300000002"));
        assert_eq!(hex[1], "010d01034599065345d8bbc91f74037fff");
        assert_eq!(nw_messages::as_dynamic_raw_id(prop.gde_ref), prop.gde_ref);
    }
}
