// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: writes, as JSON, the slice spawners of every fort and war camp layout (name, transforms,
//! slice) and the asset, station data and replicated components of every siege slice.
//! Args: <game dir> <out file>
use content_tool::error::ToolError;
use content_tool::source::GameSource;
use nw_formats::asset_catalog::{ASSET_CATALOG_ENTRY, slice_assets_in};
use nw_formats::azcs::{decode_azcs, is_azcs};
use nw_formats::objectstream::{Element, lowercase_crc32, parse_object_stream};
use nw_world::stations::StationSlice;
use serde_json::{Value, json};
use std::path::Path;

const FOLDER: &str = "slices/structures/siege/";

fn all<'a>(element: &'a Element, found: &mut Vec<&'a Element>) {
    found.push(element);
    for child in &element.children {
        all(child, found);
    }
}
fn under(element: &Element) -> Vec<&Element> {
    let mut found = Vec::new();
    all(element, &mut found);
    found
}
fn printable(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| {
            if byte.is_ascii_graphic() || *byte == b' ' {
                char::from(*byte)
            } else {
                '\n'
            }
        })
        .collect()
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let source = GameSource::open(Path::new(&args[1]))?;
    let (components, name, index) = (
        lowercase_crc32("Components"),
        lowercase_crc32("Name"),
        lowercase_crc32("m_replicationIndex"),
    );
    let mut catalog = Vec::new();
    let mut layouts = serde_json::Map::new();
    let mut slices = serde_json::Map::new();
    source.for_each_entry_read(|path| path == ASSET_CATALOG_ENTRY
        || path.ends_with(".dynamicslice") && (path.starts_with(FOLDER) && !path.contains("/invasion/") || path.starts_with("slices/structures/faction_control/") || path.starts_with("slices/coatgen/") && (path.contains("/siege_fort") || path.contains("/siege_warcamp"))), |path, bytes| {
        let Ok(bytes) = bytes else { println!("unread {path}"); return Ok::<(), ToolError>(()) };
        if path == ASSET_CATALOG_ENTRY { catalog = bytes; return Ok(()) }
        let bytes = if is_azcs(&bytes) { decode_azcs(&bytes).unwrap_or_default() } else { bytes };
        let Ok(root) = parse_object_stream(&bytes) else { println!("no parse {path}"); return Ok(()) };
        let every = under(&root);
        let rows: Vec<Value> = every.iter().filter(|element| element.child(components).is_some()).filter_map(|entity| {
                // An entity holds no other entity's components but the root's, which holds them all.
                let own = under(entity);
                if own.iter().filter(|element| element.name_crc == Some(components)).count() != 1 { return None; }
                let transforms: Vec<Vec<f32>> = own.iter().filter(|element| element.type_id[..4] == [0x5d, 0x99, 0x58, 0xe9] && element.value.len() == 48)
                    .map(|element| element.value.chunks(4).map(|part| f32::from_be_bytes([part[0], part[1], part[2], part[3]])).collect()).collect();
                // Its id and its parents' ids: the 8-byte entity ids it holds, in order.
                let ids: Vec<String> = own.iter().filter(|element| element.type_id[..4] == [0xd6, 0x59, 0x79, 0x33] && element.value.len() == 8).map(|element| hex::encode(&element.value)).collect();
                let refs: Vec<String> = own.iter().filter(|element| element.type_id[..4] == [0x77, 0xa1, 0x9d, 0x40])
                    .flat_map(|element| printable(&element.value).split('\n').filter(|part| part.to_lowercase().contains("slices/")).map(str::to_lowercase).collect::<Vec<_>>()).collect();
                let texts: Vec<String> = own.iter().filter(|element| element.type_id[..4] == [0x03, 0xaa, 0xab, 0x3f] && !element.value.is_empty()).map(|element| printable(&element.value)).collect();
                Some(json!({"name": entity.child(name).map(|text| printable(&text.value)), "transforms": transforms, "refs": refs, "ids": ids, "raw": own.iter().filter(|element| element.type_id[..4] == [0x77, 0xa1, 0x9d, 0x40]).map(|element| hex::encode(&element.value)).collect::<Vec<_>>(), "texts": texts}))
            }).collect();
        if path.contains("/siege_fort_") || path.contains("/siege_warcamp_v3") {
            layouts.insert(path.to_owned(), Value::from(rows));
        } else {
            let parts: Vec<Value> = every.iter().filter(|element| element.name_crc == Some(components)).flat_map(|list| &list.children).filter_map(|component| {
                let number = under(component).into_iter().find(|element| element.name_crc == Some(index))?.as_u32().ok()?;
                Some(json!([hex::encode(component.type_id), number]))
            }).collect();
            slices.insert(path.to_owned(), json!({"station": StationSlice::of(&root), "components": parts, "entities": rows}));
        }
        Ok(())
    })?;
    for (path, (asset, sub_id)) in slice_assets_in(&catalog, "slices/")? {
        if let Some(Value::Object(row)) = slices.get_mut(&path) {
            row.insert("asset".to_owned(), json!(hex::encode(asset)));
            row.insert("sub_id".to_owned(), json!(sub_id));
        }
    }
    println!("layouts {} slices {}", layouts.len(), slices.len());
    std::fs::write(
        &args[2],
        serde_json::to_vec(&json!({"layouts": layouts, "slices": slices}))?,
    )?;
    Ok(())
}
