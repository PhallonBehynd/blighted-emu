// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: builds combat/spell-slices.json (the entity a cast area spell shows) from the
//! game files. Args: <game dir> <content dir> <out.json>
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use content_tool::error::ToolError;
use content_tool::source::GameSource;
use nw_content::bundle::ContentBundle;
use nw_content::layout::ContentLayout;
use nw_formats::asset_catalog::{ASSET_CATALOG_ENTRY, slice_assets_in};
use nw_formats::azcs::{decode_azcs, is_azcs};
use nw_formats::objectstream::{Element, lowercase_crc32, parse_object_stream};
use nw_world::level_script::{NETWORK_POSITION_TYPE, REPLICA_INDEX_NAME};

type Kind = [u8; 16];
/// The retail slice of Sacred Ground: spell state on 1, ownership on 2 (Observed).
const SACRED: &str = "094588f7778354589543449b79e2a386";
/// The upgraded Flail Slam: position on 2, spell state on 4 (Observed).
const SLAM: &str = "spell_flail_slam_aoe_upgrade";
const OWNERSHIP: &str = "2a333c23a549bc111a9aae905170f2f6";
const PROJECTILE: &str = "5637158a9ae141a7a5c0d07a76116eaf";

fn stream(bytes: &[u8]) -> Option<Element> {
    if is_azcs(bytes) {
        parse_object_stream(&decode_azcs(bytes).ok()?).ok()
    } else {
        parse_object_stream(bytes).ok()
    }
}
fn replica_index(component: &Element) -> Option<u64> {
    let mut level = component;
    for _ in 0..3 {
        if let Some(index) = level.child(REPLICA_INDEX_NAME) {
            return index.as_u32().ok().map(u64::from);
        }
        level = level.child(lowercase_crc32("BaseClass1"))?;
    }
    None
}
/// Every replicated component of a slice: its number and type.
fn numbered(root: &Element, found: &mut BTreeSet<(u64, Kind)>) {
    // A component holds its index on itself or on a base class; the base classes themselves
    // (named elements) are not components.
    if root.name_crc != Some(lowercase_crc32("BaseClass1"))
        && let Some(index) = replica_index(root).filter(|index| *index > 0)
    {
        found.insert((index, root.type_id));
    }
    for child in &root.children {
        numbered(child, found);
    }
}
fn slice_path(prefab: &str) -> String {
    let prefab = prefab.trim().to_lowercase().replace('\\', "/");
    let prefab = prefab.strip_suffix(".dynamicslice").unwrap_or(&prefab);
    let prefab = prefab.strip_prefix("slices/").unwrap_or(prefab);
    format!("slices/{prefab}.dynamicslice")
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let source = GameSource::open(Path::new(&args[1]))?;
    let tables = ContentBundle::load(&ContentLayout::new(&args[2], "25810808"))?.tables;
    let mut spells: BTreeMap<String, String> = BTreeMap::new();
    for row in tables.spell_data.iter().flat_map(|table| &table.rows) {
        if let Some(prefab) = row
            .spell_prefab_path
            .as_deref()
            .filter(|path| !path.trim().is_empty())
        {
            spells.insert(row.spell_id.clone(), slice_path(prefab));
        }
    }
    let wanted: BTreeSet<String> = spells.values().cloned().collect();
    let mut assets: HashMap<String, Kind> = HashMap::new();
    let mut slices: BTreeMap<String, BTreeSet<(u64, Kind)>> = BTreeMap::new();
    source.for_each_entry(
        |path| path == ASSET_CATALOG_ENTRY || wanted.contains(path),
        |path, bytes| {
            if path == ASSET_CATALOG_ENTRY {
                assets = slice_assets_in(&bytes, "slices/")
                    .expect("catalog")
                    .into_iter()
                    .map(|(path, key)| (path.to_lowercase(), key.0))
                    .collect();
            } else if let Some(root) = stream(&bytes) {
                let mut found = BTreeSet::new();
                numbered(&root, &mut found);
                slices.insert(path.to_owned(), found);
            } else {
                println!("UNREAD {path}")
            }
            Ok::<(), ToolError>(())
        },
    )?;
    println!(
        "spells {} paths {} slices read {}",
        spells.len(),
        wanted.len(),
        slices.len()
    );
    let sacred = slices
        .iter()
        .find(|(path, _)| {
            assets
                .get(*path)
                .is_some_and(|id| hex::encode(id) == SACRED)
        })
        .ok_or("no sacred ground slice")?;
    let slam_path = spells
        .iter()
        .find(|(id, _)| id.eq_ignore_ascii_case(SLAM))
        .ok_or("no slam")?
        .1;
    let slam = slices.get(slam_path).ok_or("no slam slice")?;
    let show = |parts: &BTreeSet<(u64, Kind)>| {
        parts
            .iter()
            .map(|(n, kind)| format!("{n}:{}", &hex::encode(kind)[..8]))
            .collect::<Vec<_>>()
            .join(" ")
    };
    println!(
        "SACRED {} {}\nSLAM {slam_path} {}",
        sacred.0,
        show(sacred.1),
        show(slam)
    );
    let kinds: Vec<Kind> = sacred
        .1
        .iter()
        .filter(|(n, kind)| *n == 1 && slam.contains(&(4, *kind)))
        .map(|part| part.1)
        .collect();
    let [spell_kind] = kinds[..] else {
        return Err(format!("spell component not single: {}", kinds.len()).into());
    };
    println!("spell component {}", hex::encode(spell_kind));
    let mut census: BTreeMap<String, usize> = BTreeMap::new();
    let mut rows = Vec::new();
    for (id, path) in &spells {
        let Some(parts) = slices.get(path) else {
            println!("NO SLICE {id} {path}");
            continue;
        };
        let Some(asset) = assets.get(path) else {
            println!("NO ASSET {id} {path}");
            continue;
        };
        let on = |kind: &str| {
            parts
                .iter()
                .find(|(_, own)| hex::encode(own) == kind)
                .map(|part| part.0)
        };
        if on(PROJECTILE).is_some() {
            println!("SHOT {id}");
            continue;
        }
        let count = parts.iter().filter(|(_, own)| *own == spell_kind).count();
        let Some(spell) = on(&hex::encode(spell_kind)) else {
            println!("NO SPELL PART {id} {path} [{}]", show(parts));
            continue;
        };
        if count > 1 {
            println!("SEVERAL SPELL PARTS {id} {path}");
            continue;
        }
        let (owner, place) = (on(OWNERSHIP), on(&hex::encode(NETWORK_POSITION_TYPE)));
        let others: Vec<String> = parts
            .iter()
            .filter(|(n, _)| {
                ![Some(*n)]
                    .iter()
                    .any(|n| *n == Some(spell) || *n == owner || *n == place)
            })
            .map(|(n, kind)| format!("{n}:{}", hex::encode(kind)))
            .collect();
        for other in &others {
            *census
                .entry(other.split(':').nth(1).unwrap_or_default().to_owned())
                .or_default() += 1;
        }
        println!("ROW {id} {path} spell {spell} owner {owner:?} place {place:?} others {others:?}");
        rows.push(serde_json::json!({"spell": lowercase_crc32(id), "name": id, "asset": hex::encode(asset), "spell_component": spell,
            "ownership_component": owner, "position_component": place, "members": [], "unfilled": [], "others": others}));
    }
    for (kind, count) in &census {
        println!("OTHER {kind} {count}")
    }
    println!("rows {}", rows.len());
    std::fs::write(
        &args[3],
        serde_json::to_string_pretty(
            &serde_json::json!({"source": "make-spell-slices (local add-on, from the game files)", "spells": rows}),
        )?,
    )?;
    Ok(())
}
