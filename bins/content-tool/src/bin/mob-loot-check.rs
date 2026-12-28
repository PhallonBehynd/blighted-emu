// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: how many mob types have a loot table and what named types drop.
//! Args: <content dir> <vitals id>...; with NEAR="x,y,radius;..." it lists the spawns near each place.
use nw_content::bundle::ContentBundle;
use nw_content::layout::ContentLayout;
use nw_content::loot::MobLoot;
use nw_formats::objectstream::lowercase_crc32;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let layout = ContentLayout::new(&args[1], "25810808");
    let tables = ContentBundle::load(&layout)?.tables;
    let base: Vec<_> = tables
        .vitals_base_data
        .iter()
        .flat_map(|table| &table.rows)
        .collect();
    println!(
        "base rows {} with table {} with chance {}",
        base.len(),
        base.iter()
            .filter(|row| row.loot_table_id.is_some())
            .count(),
        base.iter()
            .filter(|row| row.loot_drop_chance.is_some())
            .count()
    );
    println!(
        "variants {}",
        tables
            .vitals_level_variant_data
            .iter()
            .map(|table| table.rows.len())
            .sum::<usize>()
    );
    let loot = MobLoot::from_tables(&tables);
    for name in &args[2..] {
        println!("{name}: {:?}", loot.of(lowercase_crc32(name)));
    }
    let Ok(near) = std::env::var("NEAR") else {
        return Ok(());
    };
    let names: std::collections::HashMap<u32, &str> = args[2..]
        .iter()
        .map(|name| (lowercase_crc32(name), name.as_str()))
        .collect();
    let world = nw_world::WorldFile::load(&layout, "newworld_vitaeeterna")?;
    for place in near.split(';') {
        let at: Vec<f32> = place
            .split(',')
            .filter_map(|cell| cell.parse().ok())
            .collect();
        let mut found: std::collections::BTreeMap<String, u32> = std::collections::BTreeMap::new();
        for spawn in &world.vitals {
            let (x, y) = (spawn.position[0] - at[0], spawn.position[1] - at[1]);
            if x.hypot(y) <= at[2] {
                let drop = loot
                    .of(spawn.vitals_id)
                    .map(|drop| format!("{} {:?}", drop.table, drop.chance));
                *found
                    .entry(format!(
                        "{} {} lv{} enc={} -> {drop:?}",
                        spawn.vitals_id,
                        names.get(&spawn.vitals_id).unwrap_or(&"?"),
                        spawn.level,
                        spawn.is_encounter
                    ))
                    .or_default() += 1;
            }
        }
        println!("== near {place}");
        for (row, count) in found {
            println!("{count} x {row}");
        }
    }
    // FAR="x,y,radius": the encounter spawns more than 2 m from that place, by kind and distance.
    if let Ok(far) = std::env::var("FAR") {
        let at: Vec<f32> = far
            .split(',')
            .filter_map(|cell| cell.parse().ok())
            .collect();
        let mut kinds: std::collections::BTreeMap<&str, (u32, f32, f32)> =
            std::collections::BTreeMap::new();
        for spawn in &world.vitals {
            let away = (spawn.position[0] - at[0]).hypot(spawn.position[1] - at[1]);
            if away > 2.0
                && away <= at[2]
                && (spawn.is_encounter
                    || names
                        .get(&spawn.vitals_id)
                        .is_some_and(|name| name.contains("BOSS") || name.contains("Season_")))
            {
                let kind = kinds
                    .entry(names.get(&spawn.vitals_id).unwrap_or(&"?"))
                    .or_insert((0, f32::MAX, 0.0));
                *kind = (kind.0 + 1, kind.1.min(away), kind.2.max(away));
            }
        }
        for (name, (count, near, most)) in kinds {
            println!("FAR {count} x {name} {near:.1} to {most:.1} m");
        }
    }
    let (with, all) = world.vitals.iter().fold((0, 0), |(with, all), spawn| {
        (
            with + usize::from(loot.of(spawn.vitals_id).is_some()),
            all + 1,
        )
    });
    for spawn in world
        .vitals
        .iter()
        .filter(|spawn| spawn.level <= 6 && !spawn.is_encounter)
    {
        if loot
            .of(spawn.vitals_id)
            .is_some_and(|drop| drop.table == "CreatureLootMaster")
        {
            println!(
                "LOW {} {} {} {} {}",
                spawn.position[0],
                spawn.position[1],
                spawn.position[2],
                spawn.level,
                names.get(&spawn.vitals_id).unwrap_or(&"?")
            );
        }
    }
    println!("spawns with loot {with} of {all}");
    Ok(())
}
