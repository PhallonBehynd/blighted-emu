// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: the enemies of every expedition, raid and trial, one tab-separated line each:
//! MODE lines (id, kind, level, capacity, least group, required level), then MOB lines (mode,
//! source, vitals id, category, creature type, level, count, health, base hit). Arg: <content dir>.
use std::collections::BTreeMap;

use nw_content::bundle::ContentBundle;
use nw_content::combat::{CombatData, CombatRows};
use nw_content::instances::{InstanceCatalog, InstanceKind};
use nw_content::layout::ContentLayout;
use nw_formats::objectstream::lowercase_crc32;
use nw_sim_core::combat::{mob_base_hit, mob_max_health};
use nw_world::dungeon_scripts::DungeonScripts;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let layout = ContentLayout::new(&args[1], "25810808");
    let tables = ContentBundle::load(&layout)?.tables;
    let combat = CombatData::from_tables(&tables, &CombatRows::default())?;
    let scripts = DungeonScripts::load(&layout)?;
    let names: BTreeMap<u32, String> = tables
        .vitals_base_data
        .iter()
        .flat_map(|table| &table.rows)
        .map(|row| (lowercase_crc32(&row.vitals_id), row.vitals_id.clone()))
        .collect();
    let catalog = InstanceCatalog::from_tables(&tables);
    for mode in catalog.modes().filter(|mode| {
        matches!(
            mode.kind,
            InstanceKind::Expedition | InstanceKind::RaidTrial | InstanceKind::SoloTrial
        )
    }) {
        println!(
            "MODE\t{}\t{:?}\t{}\t{}\t{}\t{:?}\t{:?}",
            mode.id,
            mode.kind,
            mode.map.folder,
            mode.capacity,
            mode.min_group,
            mode.required_level,
            mode.timeout_seconds
        );
        let mut mobs: BTreeMap<(String, u32, u32), u32> = BTreeMap::new();
        match nw_world::WorldFile::load(&layout, &mode.map.folder) {
            Ok(world) => {
                for spawn in &world.vitals {
                    *mobs
                        .entry(("placed".into(), spawn.vitals_id, spawn.level))
                        .or_default() += 1;
                }
            }
            Err(error) => println!("ERROR\t{}\tno world: {error}", mode.id),
        }
        if let Some(script) = scripts.game_mode(&mode.id) {
            for encounter in &script.encounters {
                for stage in &encounter.stages {
                    for spawn in &stage.spawns {
                        let Some(target) = encounter.targets.get(spawn.target) else {
                            continue;
                        };
                        if let Some(mob) =
                            target.slices.first().and_then(|slice| slice.mobs().next())
                        {
                            *mobs
                                .entry((
                                    format!("enc:{}", encounter.name),
                                    lowercase_crc32(&mob.vitals_id),
                                    mob.level,
                                ))
                                .or_default() += spawn.count.max(1);
                        }
                    }
                }
            }
        } else {
            println!("ERROR\t{}\tno encounter script", mode.id);
        }
        for ((source, vitals, level), count) in mobs {
            let (Some(kind), Some(row)) = (combat.mob_type(vitals), combat.level(level)) else {
                continue;
            };
            println!(
                "MOB\t{}\t{source}\t{}\t{}\t{level}\t{count}\t{}\t{}",
                mode.id,
                names.get(&vitals).map_or("?", String::as_str),
                kind.creature_type.as_deref().unwrap_or("-"),
                mob_max_health(
                    row.base_max_health,
                    kind.health_mod,
                    kind.category_health_mod
                ),
                mob_base_hit(row.base_damage, kind.damage_mod, kind.category_damage_mod),
            );
        }
    }
    Ok(())
}
