// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: lists each creature slice of the install with its vitals rows and the
//! replication index of each of its components. Args: <game dir> <alias-spawners.json> <out.json>
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

use content_tool::creature_animations::spawned_vitals;
use content_tool::error::ToolError;
use content_tool::source::GameSource;
use nw_formats::asset_catalog::{ASSET_CATALOG_ENTRY, SLICE_SUB_ID, paths_of, slice_assets_in};
use nw_formats::azcs::{decode_azcs, is_azcs};
use nw_formats::objectstream::{Element, lowercase_crc32, parse_object_stream};
use nw_world::level_script::{CREATURE_VITALS_NAME, CREATURE_VITALS_TYPE};

/// Every component below `element` that holds its own replication index.
fn walk(
    element: &Element,
    index_name: u32,
    found: &mut Vec<(String, u32)>,
    vitals: &mut BTreeSet<String>,
) {
    for child in &element.children {
        if child.type_id == CREATURE_VITALS_TYPE {
            deep(child, &mut |field| {
                if field.name_crc == Some(CREATURE_VITALS_NAME)
                    && let Ok(name) = field.as_string()
                    && !name.is_empty()
                {
                    vitals.insert(name.to_owned());
                }
            });
        }
        if child.name_crc == Some(lowercase_crc32("Components")) {
            for component in &child.children {
                let mut index = None;
                deep(component, &mut |field| {
                    if field.name_crc == Some(index_name) && index.is_none() {
                        index = field.as_u32().ok();
                    }
                });
                if let Some(index) = index {
                    found.push((hex::encode(component.type_id), index));
                }
            }
        }
        walk(child, index_name, found, vitals);
    }
}

fn deep<'a>(element: &'a Element, visit: &mut impl FnMut(&'a Element)) {
    for child in &element.children {
        visit(child);
        deep(child, visit);
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let source = GameSource::open(Path::new(&args[1]))?;
    let aliases: serde_json::Value = serde_json::from_slice(&std::fs::read(&args[2])?)?;
    let mut rows: HashMap<[u8; 16], BTreeSet<String>> = HashMap::new();
    for (asset, vitals) in spawned_vitals(&source)? {
        rows.entry(asset).or_default().extend(vitals);
    }
    for spawner in aliases["spawners"].as_array().into_iter().flatten() {
        let Some(vitals) = spawner["vitals_id"].as_str() else {
            continue;
        };
        for look in spawner["looks"].as_array().into_iter().flatten() {
            let bytes: Vec<u8> = look["asset"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|byte| byte.as_u64()?.try_into().ok())
                .collect();
            if let Ok(asset) = <[u8; 16]>::try_from(bytes) {
                rows.entry(asset).or_default().insert(vitals.to_owned());
            }
        }
    }
    let wanted: HashSet<_> = rows.keys().map(|asset| (*asset, SLICE_SUB_ID)).collect();
    let mut paths: HashMap<String, [u8; 16]> = HashMap::new();
    source.for_each_entry(
        |path| path == ASSET_CATALOG_ENTRY,
        |_, bytes| {
            for (path, key) in slice_assets_in(&bytes, "slices/").expect("catalog") {
                paths.insert(path.to_lowercase(), key.0);
            }
            for (key, path) in paths_of(&bytes, &wanted).expect("catalog") {
                paths.insert(path.to_lowercase(), key.0);
            }
            Ok::<(), ToolError>(())
        },
    )?;
    let index_name = lowercase_crc32("m_replicationIndex");
    let mut out: BTreeMap<String, serde_json::Value> = BTreeMap::new();
    source.for_each_entry_read(
        |path| paths.contains_key(&path.to_lowercase()),
        |path, bytes| {
            let Ok(bytes) = bytes else {
                return Ok::<(), ToolError>(());
            };
            let stream = if is_azcs(&bytes) {
                decode_azcs(&bytes).ok()
            } else {
                Some(bytes)
            };
            let Some(root) = stream.and_then(|bytes| parse_object_stream(&bytes).ok()) else {
                return Ok(());
            };
            let (mut components, mut own) = (Vec::new(), BTreeSet::new());
            walk(&root, index_name, &mut components, &mut own);
            let asset = paths[&path.to_lowercase()];
            let spawned = rows.get(&asset).cloned().unwrap_or_default();
            // Outside the creature folder most slices are buildings and props: only the ones that hold
            // a creature's vitals count (bosses in `slices/encounters/`, `slices/worldevents/`, ...).
            if own.is_empty()
                && spawned.is_empty()
                && !path.to_lowercase().starts_with("slices/characters/")
            {
                return Ok(());
            }
            out.insert(
                hex::encode(asset),
                serde_json::json!({
            "path": path, "own_vitals": own, "spawned_vitals": spawned, "components": components }),
            );
            Ok(())
        },
    )?;
    std::fs::write(&args[3], serde_json::to_vec(&out)?)?;
    println!("{} creature slices", out.len());
    Ok(())
}
