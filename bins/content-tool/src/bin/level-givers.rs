// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: the NPCs that the level scripts of instance levels spawn, as JSON lines.
//! Args: <game dir> <content dir> <level>...
use content_tool::collision::{PakIndex, level_slice_places};
use nw_content::bundle::ContentBundle;
use nw_content::layout::ContentLayout;
use nw_content::variation_rows::VariationRows;
use nw_formats::asset_catalog::{ASSET_CATALOG_ENTRY, slice_assets_in};
use nw_formats::azcs::{decode_azcs, is_azcs};
use nw_formats::objectstream::{Element, lowercase_crc32, parse_object_stream};
use nw_world::collision::{Affine, compose};
use serde_json::json;
use std::collections::HashMap;
use std::path::Path;

const VARIANT: u32 = 0x7144_6fdd;
const NUMBER: u32 = 0x81e5_98c5;
const VARIATION: [u8; 4] = [0x4a, 0x2d, 0x9c, 0x0a];
const PLACE: [u8; 4] = [0x6c, 0x2f, 0xc8, 0x42];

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
fn entities<'a>(element: &'a Element, components: u32, found: &mut Vec<&'a Element>) {
    let inner = found.len();
    for child in &element.children {
        entities(child, components, found);
    }
    if found.len() == inner
        && element
            .children
            .iter()
            .any(|child| child.name_crc == Some(components))
    {
        found.push(element);
    }
}
fn text(entity: &[&Element], name: u32) -> Option<String> {
    entity
        .iter()
        .find(|e| e.name_crc == Some(name) && !e.value.is_empty())
        .map(|e| String::from_utf8_lossy(&e.value).into_owned())
}
fn place(entity: &[&Element]) -> Option<Affine> {
    let value = &entity
        .iter()
        .find(|e| e.name_crc == Some(lowercase_crc32("m_worldTM")) && e.value.len() == 48)?
        .value;
    let f: Vec<f32> = value
        .chunks(4)
        .map(|p| f32::from_be_bytes([p[0], p[1], p[2], p[3]]))
        .collect();
    Some([
        [f[0], f[3], f[6], f[9]],
        [f[1], f[4], f[7], f[10]],
        [f[2], f[5], f[8], f[11]],
    ])
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let index = PakIndex::open(Path::new(&args[1]))?;
    let rows = VariationRows::from_tables(
        &ContentBundle::load(&ContentLayout::new(&args[2], "25810808"))?.tables,
    );
    let read = |path: &str| -> Option<Element> {
        let bytes = index
            .read_each(&[path.to_owned()], |_, bytes| bytes)
            .into_iter()
            .next()?
            .1
            .ok()?;
        parse_object_stream(&if is_azcs(&bytes) {
            decode_azcs(&bytes).ok()?
        } else {
            bytes
        })
        .ok()
    };
    let catalog = index
        .read_each(&[ASSET_CATALOG_ENTRY.to_owned()], |_, bytes| bytes)
        .remove(0)
        .1?;
    let assets: HashMap<String, ([u8; 16], u32)> = slice_assets_in(&catalog, "slices/")?
        .into_iter()
        .map(|(path, asset)| (path, (asset.0, asset.1)))
        .collect();
    let names: HashMap<[u8; 16], &String> = assets
        .iter()
        .filter(|(path, _)| path.ends_with(".dynamicslice"))
        .map(|(path, asset)| (asset.0, path))
        .collect();
    let (components, sliced, entity_name) = (
        lowercase_crc32("Components"),
        lowercase_crc32("m_sliceAsset"),
        lowercase_crc32("Name"),
    );
    let target = |entity: &[&Element]| {
        entity
            .iter()
            .filter(|e| e.name_crc == Some(sliced))
            .find_map(|e| e.value.windows(16).find_map(|part| names.get(part)))
            .map(|path| (*path).clone())
    };
    // The spawners of a slice: name, target slice, variant, place in the slice.
    let spawners = |root: &Element| -> Vec<(String, String, Option<String>, Affine)> {
        let mut found = Vec::new();
        entities(root, components, &mut found);
        found
            .into_iter()
            .filter_map(|entity| {
                let own = under(entity);
                Some((
                    text(&own, entity_name).unwrap_or_default(),
                    target(&own)?,
                    text(&own, VARIANT),
                    place(&own)?,
                ))
            })
            .collect()
    };
    let numbers = |root: &Element| -> (Option<u32>, Option<u32>, Option<String>, Option<String>) {
        let every = under(root);
        let number = |kind: [u8; 4]| {
            every
                .iter()
                .filter(|e| e.type_id[..4] == kind)
                .find_map(|e| {
                    under(e)
                        .into_iter()
                        .find(|n| n.name_crc == Some(NUMBER))
                        .and_then(|n| n.as_u32().ok())
                })
                .filter(|n| *n > 0)
        };
        let variation = every
            .iter()
            .find(|e| e.type_id[..4] == VARIATION)
            .map(|e| under(e));
        (
            number(PLACE),
            number(VARIATION),
            variation.as_ref().and_then(|v| text(v, 0x095a_1d04)),
            variation.as_ref().and_then(|v| text(v, 0xcd0e_5c71)),
        )
    };
    for level in &args[3..] {
        let Ok(places) = level_slice_places(&index, level) else {
            eprintln!("no level {level}");
            continue;
        };
        for (asset, at) in &places {
            let Some(path) = names.get(&asset.0) else {
                continue;
            };
            if !path.contains("levelscripts") {
                continue;
            }
            let Some(root) = read(path) else {
                eprintln!("unread {path}");
                continue;
            };
            for (name, wrapper, own_variant, offset) in spawners(&root) {
                if !(wrapper.contains("characters/")
                    && (wrapper.contains("mission")
                        || wrapper.contains("quest")
                        || wrapper.contains("npc")))
                {
                    continue;
                }
                let Some(inner) = read(&wrapper) else {
                    continue;
                };
                let here = compose(at, &offset);
                let mut out = Vec::new();
                if let (Some(place_c), Some(var_c), Some(table), selected) = numbers(&inner) {
                    out.push((
                        wrapper.clone(),
                        own_variant.or(selected).unwrap_or_default(),
                        here,
                        place_c,
                        var_c,
                        table,
                    ));
                }
                for (_, master, variant, inside) in spawners(&inner) {
                    let Some(variant) = variant else { continue };
                    let Some(body) = read(&master) else { continue };
                    if let (Some(place_c), Some(var_c), Some(table), _) = numbers(&body) {
                        out.push((
                            master,
                            variant,
                            compose(&here, &inside),
                            place_c,
                            var_c,
                            table,
                        ));
                    } else {
                        eprintln!(
                            "{level} {name}: {master} has no numbers {:?}",
                            numbers(&body)
                        );
                    }
                }
                // A character with a slice of its own: no variant.
                if out.is_empty()
                    && let (Some(place_c), None, _, _) = numbers(&inner)
                {
                    out.push((
                        wrapper.clone(),
                        String::new(),
                        here,
                        place_c,
                        0,
                        String::new(),
                    ));
                }
                if out.is_empty() {
                    eprintln!("{level} {name}: nothing in {wrapper}");
                }
                for (slice, variant, at, place_c, var_c, table) in out {
                    println!(
                        "{}",
                        json!({"level": level, "entity": name, "wrapper": wrapper, "slice": slice, "asset": hex::encode(assets[&slice].0), "sub_id": assets[&slice].1, "variant": variant, "table": table, "row": rows.row(&table, &variant), "place": at, "place_component": place_c, "variation_component": var_c})
                    );
                }
            }
        }
    }
    Ok(())
}
