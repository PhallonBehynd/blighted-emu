// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: the paperdoll items of each creature slice, with the client's item index.
//! Args: <game dir> <content dir> <creatures.json> <out.json>
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use content_tool::error::ToolError;
use content_tool::source::GameSource;
use nw_content::bundle::ContentBundle;
use nw_content::layout::ContentLayout;
use nw_content::starter::StarterKits;
use nw_formats::azcs::{decode_azcs, is_azcs};
use nw_formats::objectstream::{Element, lowercase_crc32, parse_object_stream};

const SLOT_FIELD: u32 = 0x5cdb_aa46;

fn items(element: &Element, name: u32, found: &mut Vec<(u32, String)>) {
    let field = |crc| {
        element
            .children
            .iter()
            .find(|child| child.name_crc == Some(crc))
    };
    if let (Some(slot), Some(item)) = (field(SLOT_FIELD), field(name))
        && let (Ok(slot), Some(item)) = (slot.as_u32(), text(item))
    {
        found.push((slot, item));
    }
    for child in &element.children {
        items(child, name, found);
    }
}

/// The first text at or below `element`.
fn text(element: &Element) -> Option<String> {
    if let Ok(value) = element.as_string()
        && !value.is_empty()
    {
        return Some(value.to_owned());
    }
    element.children.iter().find_map(text)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let source = GameSource::open(Path::new(&args[1]))?;
    let kits = StarterKits::from_tables(
        &ContentBundle::load(&ContentLayout::new(&args[2], "25810808"))?.tables,
    );
    let creatures: BTreeMap<String, serde_json::Value> =
        serde_json::from_slice(&std::fs::read(&args[3])?)?;
    let paths: HashMap<String, &String> = creatures
        .iter()
        .filter_map(|(asset, row)| Some((row["path"].as_str()?.to_lowercase(), asset)))
        .collect();
    let name = lowercase_crc32("m_itemname");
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
            let mut found = Vec::new();
            items(&root, name, &mut found);
            let rows: Vec<_> = found
                .into_iter()
                .map(|(slot, item)| {
                    let index = kits.item(&item).map(|kit| kit.item_index);
                    serde_json::json!({ "slot": slot, "item": item, "index": index })
                })
                .collect();
            out.insert(paths[&path.to_lowercase()].clone(), serde_json::json!(rows));
            Ok(())
        },
    )?;
    std::fs::write(&args[4], serde_json::to_vec(&out)?)?;
    println!("{} creature slices", out.len());
    Ok(())
}
