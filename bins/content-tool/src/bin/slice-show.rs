// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: like `slice-tree`, for one slice and at once; names the slices of asset ids.
//! Args: <game dir> <slice path> <word, or - for every entity> <max entities>
use content_tool::collision::PakIndex;
use nw_formats::asset_catalog::{ASSET_CATALOG_ENTRY, slice_assets_in};
use nw_formats::azcs::{decode_azcs, is_azcs};
use nw_formats::objectstream::{Element, lowercase_crc32, parse_object_stream};
use std::collections::HashMap;
use std::path::Path;

type Names = HashMap<[u8; 16], String>;
fn text(element: &Element, names: &Names) -> String {
    if element.value.len() >= 16 {
        if let Some(name) = element.value.windows(16).find_map(|part| names.get(part)) {
            return format!("=> {name}");
        }
    }
    element
        .value
        .iter()
        .map(|c| {
            if c.is_ascii_graphic() || *c == b' ' {
                *c as char
            } else {
                '.'
            }
        })
        .take(110)
        .collect()
}
fn holds(element: &Element, word: &str, names: &Names) -> bool {
    text(element, names).to_lowercase().contains(word)
        || hex::encode(&element.value).contains(word)
        || element
            .children
            .iter()
            .any(|child| holds(child, word, names))
}
fn show(element: &Element, depth: usize, names: &Names) {
    println!(
        "{}{:08x} type={} len={} hex={} {}",
        "  ".repeat(depth),
        element.name_crc.unwrap_or(0),
        &hex::encode(element.type_id)[..8],
        element.value.len(),
        hex::encode(&element.value[..element.value.len().min(48)]),
        text(element, names)
    );
    for child in &element.children {
        show(child, depth + 1, names);
    }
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
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let index = PakIndex::open(Path::new(&args[1]))?;
    let read = |path: &str| -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        Ok(index
            .read_each(&[path.to_owned()], |_, bytes| bytes)
            .remove(0)
            .1?)
    };
    let names: Names = slice_assets_in(&read(ASSET_CATALOG_ENTRY)?, "slices/")?
        .into_iter()
        .map(|(path, (asset, _))| (asset, path))
        .collect();
    let bytes = read(&args[2])?;
    let bytes = if is_azcs(&bytes) {
        decode_azcs(&bytes)?
    } else {
        bytes
    };
    let root = parse_object_stream(&bytes)?;
    let mut found = Vec::new();
    entities(&root, lowercase_crc32("Components"), &mut found);
    println!("{} entities", found.len());
    let word = args[3].to_lowercase();
    for entity in found
        .into_iter()
        .filter(|entity| word == "-" || holds(entity, &word, &names))
        .take(args[4].parse()?)
    {
        println!("-----");
        show(entity, 0, &names);
    }
    Ok(())
}
