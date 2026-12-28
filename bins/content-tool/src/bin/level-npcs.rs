// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: the quest NPC spawners of levels. Args: <game dir> <level>...
//! PLACED lines: a placed slice whose data holds an NPC spawner. USES lines: the slices that name
//! a slice of `slices/characters/mission/` by asset id.
use content_tool::collision::{PakIndex, level_slice_places};
use nw_formats::asset_catalog::{ASSET_CATALOG_ENTRY, slice_assets_in};
use nw_formats::azcs::{decode_azcs, is_azcs};
use nw_formats::objectstream::{Element, parse_object_stream};
use std::collections::{BTreeSet, HashMap};
use std::path::Path;

const VARIANT: u32 = 0x7144_6fdd;
fn variants(element: &Element, found: &mut Vec<String>) {
    if element.name_crc == Some(VARIANT) && element.value.len() > 3 {
        found.push(String::from_utf8_lossy(&element.value).into_owned());
    }
    for child in &element.children {
        variants(child, found);
    }
}
fn plain(bytes: Vec<u8>) -> Vec<u8> {
    if is_azcs(&bytes) {
        decode_azcs(&bytes).unwrap_or_default()
    } else {
        bytes
    }
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let index = PakIndex::open(Path::new(&args[1]))?;
    let mut catalog = index.read_each(&[ASSET_CATALOG_ENTRY.to_owned()], |_, bytes| bytes);
    let catalog = catalog.remove(0).1?;
    let assets: HashMap<String, [u8; 16]> = slice_assets_in(&catalog, "slices/")?
        .into_iter()
        .map(|(path, (asset, _))| (path, asset))
        .collect();
    let all: HashMap<[u8; 16], String> = slice_assets_in(&catalog, "")?
        .into_iter()
        .map(|(path, (asset, _))| (asset, path))
        .collect();
    let mission: HashMap<[u8; 16], &String> = assets
        .iter()
        .filter(|(path, _)| path.contains("characters/mission/"))
        .map(|(path, asset)| (*asset, path))
        .collect();
    println!("{} slices, {} mission slices", all.len(), mission.len());
    for level in &args[2..] {
        let Ok(places) = level_slice_places(&index, level) else {
            println!("no level {level}");
            continue;
        };
        let mut at: HashMap<&String, Vec<[f32; 3]>> = HashMap::new();
        let mut unknown = 0;
        for (slice, place) in &places {
            match all.get(&slice.0) {
                Some(path) => {
                    at.entry(path)
                        .or_default()
                        .push([place[0][3], place[1][3], place[2][3]])
                }
                None => unknown += 1,
            }
        }
        let mut open: BTreeSet<String> = at.keys().map(|path| (*path).clone()).collect();
        let mut seen: BTreeSet<String> = BTreeSet::new();
        println!(
            "LEVEL {level}: {} places, {} slices, {unknown} unknown",
            places.len(),
            open.len()
        );
        let mut depth = 0;
        while !open.is_empty() && depth < 4 {
            let paths: Vec<String> = open.iter().cloned().collect();
            seen.extend(open.clone());
            let mut next = BTreeSet::new();
            for (path, read) in index.read_each(&paths, |_, bytes| {
                let bytes = plain(bytes);
                let mut found = Vec::new();
                if let Ok(root) = parse_object_stream(&bytes) {
                    variants(&root, &mut found);
                }
                let mut refs = BTreeSet::new();
                for window in bytes.windows(16) {
                    if let Some(name) = all.get(window) {
                        if name.ends_with(".dynamicslice") {
                            refs.insert(name.clone());
                        }
                    }
                }
                (found, refs)
            }) {
                let Ok((found, refs)) = read else { continue };
                if !found.is_empty() {
                    println!(
                        "NPC\t{level}\td{depth}\t{path}\t{found:?}\t{:?}",
                        at.get(&path)
                    );
                }
                for name in refs {
                    if name.contains("characters/mission/") {
                        println!(
                            "REF\t{level}\td{depth}\t{path}\t{name}\t{:?}",
                            at.get(&path)
                        );
                    }
                    if !seen.contains(&name) && !name.contains("/npc_variantmaster") {
                        next.insert(name);
                    }
                }
            }
            open = next;
            depth += 1;
        }
    }
    Ok(())
}
