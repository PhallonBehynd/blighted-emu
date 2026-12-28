// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: writes every attack of the ranged attack database (index, profile, name, shot
//! values) and the rows of each damage table in order. Args: <game dir> <content dir> <out.json>
use content_tool::error::ToolError;
use content_tool::player_attacks::{RANGED_ATTACK_DATABASE, ranged_attack_entries, ranged_attacks};
use content_tool::source::GameSource;
use nw_content::bundle::ContentBundle;
use nw_content::layout::ContentLayout;
use nw_formats::azcs::{decode_azcs, is_azcs};
use nw_formats::objectstream::parse_object_stream;
use serde_json::json;
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let source = GameSource::open(Path::new(&args[1]))?;
    let tables = ContentBundle::load(&ContentLayout::new(&args[2], "25810808"))?.tables;
    let mut attacks = Vec::new();
    source.for_each_entry(|path| path == RANGED_ATTACK_DATABASE, |_, bytes| {
        let bytes = if is_azcs(&bytes) { decode_azcs(&bytes).unwrap_or_default() } else { bytes };
        if let Ok(root) = parse_object_stream(&bytes) {
            let shots = ranged_attacks(&root);
            for entry in ranged_attack_entries(&root) {
                let shot = shots.get(&(entry.profile.clone(), entry.attack.clone()));
                attacks.push(json!({"index": entry.index, "profile": entry.profile, "attack": entry.attack,
                    "range_m": shot.map(|shot| shot.range_m), "radius_m": shot.map(|shot| shot.radius_m), "hit_scan": shot.map(|shot| shot.hit_scan)}));
            }
        }
        Ok::<(), ToolError>(())
    })?;
    let damage: Vec<_> = tables
        .damage_data
        .iter()
        .map(|table| {
            json!({"table": table.source_path,
        "rows": table.rows.iter().map(|row| row.damage_id.clone()).collect::<Vec<_>>()})
        })
        .collect();
    println!("{} attacks {} damage tables", attacks.len(), damage.len());
    std::fs::write(
        &args[3],
        serde_json::to_vec(&json!({"attacks": attacks, "damage": damage}))?,
    )?;
    Ok(())
}
