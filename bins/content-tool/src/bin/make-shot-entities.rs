// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: builds combat/shot-entities.json (the projectile a player's shot shows) from the
//! game files. Args: <game dir> <content dir> <out.json>
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use content_tool::error::ToolError;
use content_tool::player_attacks::{RANGED_ATTACK_DATABASE, ranged_attack_entries};
use content_tool::source::GameSource;
use nw_content::bundle::ContentBundle;
use nw_content::layout::ContentLayout;
use nw_formats::asset_catalog::{ASSET_CATALOG_ENTRY, slice_assets_in};
use nw_formats::azcs::{decode_azcs, is_azcs};
use nw_formats::mannequin::AnimDatabase;
use nw_formats::objectstream::{Element, lowercase_crc32, parse_object_stream};
use nw_world::level_script::{NETWORK_POSITION_TYPE, REPLICA_INDEX_NAME};

const PROJECTILE: [u8; 16] = [
    0x56, 0x37, 0x15, 0x8a, 0x9a, 0xe1, 0x41, 0xa7, 0xa5, 0xc0, 0xd0, 0x7a, 0x76, 0x11, 0x6e, 0xaf,
];

fn stream(bytes: &[u8]) -> Option<Element> {
    if is_azcs(bytes) {
        parse_object_stream(&decode_azcs(bytes).ok()?).ok()
    } else {
        parse_object_stream(bytes).ok()
    }
}
fn find_float(root: &Element, field: &str) -> Option<f32> {
    if root.name_crc == Some(lowercase_crc32(field)) {
        return root.as_f32().ok();
    }
    root.children
        .iter()
        .find_map(|child| find_float(child, field))
}
/// `m_replicationIndex` of a component, on it or on its base classes.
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
fn of_type<'a>(root: &'a Element, id: &[u8; 16], found: &mut Vec<&'a Element>) {
    if &root.type_id == id {
        found.push(root);
    }
    for child in &root.children {
        of_type(child, id, found);
    }
}
fn replica(root: &Element, id: &[u8; 16]) -> Option<u64> {
    let mut found = Vec::new();
    of_type(root, id, &mut found);
    found
        .into_iter()
        .find_map(|part| replica_index(part).filter(|index| *index > 0))
}
fn slice_path(prefab: &str) -> String {
    let prefab = prefab.to_lowercase().replace('\\', "/");
    let prefab = prefab.strip_suffix(".dynamicslice").unwrap_or(&prefab);
    let prefab = prefab.strip_prefix("slices/").unwrap_or(prefab);
    format!("slices/{prefab}.dynamicslice")
}

/// What one damage row fires: its ranged attack, slice, and whether it is a weapon's own ammo.
type Shot = (u64, String, bool);

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let source = GameSource::open(Path::new(&args[1]))?;
    let tables = ContentBundle::load(&ContentLayout::new(&args[2], "25810808"))?.tables;
    let ammo: HashMap<String, String> = tables
        .ammo_item_definitions
        .iter()
        .flat_map(|table| &table.rows)
        .map(|row| (row.ammo_id.clone(), row.ammo_prefab_path.clone()))
        .collect();
    // Profile -> (ammo slice, the weapon's stance tags).
    let mut weapons: BTreeMap<String, (String, BTreeSet<String>)> = BTreeMap::new();
    for row in tables
        .weapon_item_definitions
        .iter()
        .flat_map(|table| &table.rows)
    {
        if !row
            .anim_db_path
            .as_deref()
            .is_some_and(|path| path.to_lowercase().contains("player"))
        {
            continue;
        }
        let Some(profile) = row.ranged_attack_profile.clone() else {
            continue;
        };
        let prefab = row
            .ammo_type
            .as_ref()
            .and_then(|kind| ammo.get(&format!("Default{kind}")))
            .or_else(|| ammo.get(&format!("Base{profile}Ammo")));
        let Some(prefab) = prefab else { continue };
        let weapon = weapons
            .entry(profile)
            .or_insert_with(|| (prefab.clone(), BTreeSet::new()));
        weapon.1.extend(
            row.mannequin_tag
                .iter()
                .flat_map(|tags| tags.split([',', '+']))
                .map(|tag| tag.trim().to_lowercase()),
        );
    }
    println!("weapons {weapons:?}");
    let mut attacks: HashMap<(String, String), u64> = HashMap::new();
    let mut hit_scans: BTreeSet<u64> = BTreeSet::new();
    let mut clips: Vec<(String, Vec<String>, String, String, Option<String>)> = Vec::new();
    let mut assets: HashMap<String, [u8; 16]> = HashMap::new();
    source.for_each_entry(
        |path| {
            path == RANGED_ATTACK_DATABASE
                || path == ASSET_CATALOG_ENTRY
                || (path.ends_with(".adb") && path.contains("player"))
        },
        |path, bytes| {
            if path == RANGED_ATTACK_DATABASE {
                let root = stream(&bytes).expect("ranged attack database");
                for entry in ranged_attack_entries(&root) {
                    if entry
                        .data
                        .child(lowercase_crc32("m_isHitScan"))
                        .and_then(|value| value.as_bool().ok())
                        == Some(true)
                    {
                        hit_scans.insert(entry.index);
                    }
                    attacks.insert((entry.profile, entry.attack), entry.index);
                }
            } else if path == ASSET_CATALOG_ENTRY {
                assets = slice_assets_in(&bytes, "slices/")
                    .expect("catalog")
                    .into_iter()
                    .map(|(path, key)| (path.to_lowercase(), key.0))
                    .collect();
            } else if let Some(adb) = std::str::from_utf8(&bytes)
                .ok()
                .and_then(|text| AnimDatabase::parse(text).ok())
            {
                for fragment in &adb.fragments {
                    for clip in fragment
                        .clips
                        .iter()
                        .filter(|clip| clip.kind == "CAGE-RangedAttack")
                    {
                        let (Some(row), Some(name)) =
                            (clip.param("DamageTableRow"), clip.param("RangedAttackName"))
                        else {
                            continue;
                        };
                        clips.push((
                            path.to_owned(),
                            fragment.tags.iter().map(|tag| tag.to_lowercase()).collect(),
                            row.to_owned(),
                            name.to_owned(),
                            clip.param("SliceOverride")
                                .filter(|slice| !slice.trim().is_empty())
                                .map(str::to_owned),
                        ));
                    }
                }
            }
            Ok::<(), ToolError>(())
        },
    )?;
    println!(
        "attacks {} clips {} assets {}",
        attacks.len(),
        clips.len(),
        assets.len()
    );
    let mut votes: BTreeMap<String, BTreeMap<Shot, usize>> = BTreeMap::new();
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    for (path, tags, row, name, slice) in &clips {
        let mut fits: Vec<_> = weapons
            .iter()
            .filter(|(profile, _)| attacks.contains_key(&((*profile).clone(), name.clone())))
            .collect();
        if fits.len() > 1 {
            let tagged: Vec<_> = fits
                .iter()
                .copied()
                .filter(|(profile, (_, own))| {
                    tags.iter()
                        .any(|tag| own.contains(tag) && !tag.contains('_'))
                        || path.contains(&profile.to_lowercase())
                })
                .collect();
            if !tagged.is_empty() {
                fits = tagged
            }
        }
        if fits.len() != 1 {
            println!(
                "UNSURE {path} {tags:?} {row} {name}: {:?}",
                fits.iter().map(|fit| fit.0).collect::<Vec<_>>()
            )
        }
        let Some((profile, (prefab, _))) = fits.first() else {
            continue;
        };
        let index = attacks[&((*profile).clone(), name.clone())];
        if hit_scans.contains(&index) {
            continue;
        }
        names.insert(row.to_lowercase(), row.clone());
        *votes
            .entry(row.to_lowercase())
            .or_default()
            .entry((index, slice_path(slice.as_ref().unwrap_or(prefab)), true))
            .or_default() += 1;
    }
    for row in tables.spell_data.iter().flat_map(|table| &table.rows) {
        let (Some(damage), Some(profile), Some(attack), Some(prefab)) = (
            &row.damage_table_row,
            &row.ranged_attack_profile,
            &row.ranged_attack_name,
            &row.spell_prefab_path,
        ) else {
            continue;
        };
        let Some(index) = attacks.get(&(profile.clone(), attack.clone())) else {
            continue;
        };
        if hit_scans.contains(index) || damage.is_empty() {
            continue;
        }
        names.insert(damage.to_lowercase(), damage.clone());
        *votes
            .entry(damage.to_lowercase())
            .or_default()
            .entry((*index, slice_path(prefab), false))
            .or_default() += 1;
    }
    // The player's damage table: the one that holds the bow's row.
    let damage = tables
        .damage_data
        .iter()
        .find(|table| {
            table
                .rows
                .iter()
                .any(|row| row.damage_id.eq_ignore_ascii_case("BowAttack_Hipshot"))
        })
        .ok_or("no player damage table")?;
    println!(
        "damage table {} rows {}",
        damage.source_path,
        damage.rows.len()
    );
    let wanted: BTreeSet<String> = votes
        .values()
        .flat_map(|shots| shots.keys().map(|shot| shot.1.clone()))
        .collect();
    let mut slices: HashMap<String, (u64, Option<u64>, [f32; 3])> = HashMap::new();
    source.for_each_entry(
        |path| wanted.contains(path),
        |path, bytes| {
            if let Some(root) = stream(&bytes)
                && let Some(component) = replica(&root, &PROJECTILE)
            {
                let value = |field| find_float(&root, field).unwrap_or(0.0);
                slices.insert(
                    path.to_owned(),
                    (
                        component,
                        replica(&root, &NETWORK_POSITION_TYPE),
                        [
                            value("m_basespeed"),
                            value("m_flyinglifetime"),
                            value("m_stucklifetime"),
                        ],
                    ),
                );
            } else {
                println!("NO PROJECTILE {path}")
            }
            Ok::<(), ToolError>(())
        },
    )?;
    let mut shots = Vec::new();
    for (key, choices) in &votes {
        let mut choices: Vec<_> = choices.iter().collect();
        choices.sort_by_key(|(shot, seen)| (std::cmp::Reverse(**seen), shot.0));
        if choices.len() > 1 {
            println!("SEVERAL {key}: {choices:?}")
        }
        let Some(row_index) = damage
            .rows
            .iter()
            .position(|row| row.damage_id.eq_ignore_ascii_case(key))
        else {
            println!("NO ROW {key}");
            continue;
        };
        let Some(((attack, path, weapon), (component, place, [speed, flying, stuck]), asset)) =
            choices
                .iter()
                .find_map(|(shot, _)| Some((*shot, *slices.get(&shot.1)?, assets.get(&shot.1)?)))
        else {
            println!("NO SLICE {key} {choices:?}");
            continue;
        };
        println!(
            "{key} #{row_index} attack {attack} {path} component {component} place {place:?} speed {speed} flying {flying} stuck {stuck}"
        );
        shots.push(serde_json::json!({"damage_row": names[key], "row_index": row_index, "asset": hex::encode(asset), "component": component,
            "position_component": place, "ranged_attack": attack, "weapon_effect": weapon, "base_speed_mps": speed, "flying_lifetime_s": flying, "stuck_lifetime_s": stuck}));
    }
    println!("shots {}", shots.len());
    std::fs::write(
        &args[3],
        serde_json::to_string_pretty(
            &serde_json::json!({"source": "make-shot-entities (local add-on, from the game files)", "shots": shots}),
        )?,
    )?;
    Ok(())
}
