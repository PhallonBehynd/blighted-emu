// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: the enemy spawns of a level in a box, with id (crc32) and level. Args: <world.bin> <build> <x> <y> <reach>.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let world = nw_world::WorldFile::from_bytes(&std::fs::read(&args[1])?, &args[2])?; // build number
    let [x, y, reach] =
        [&args[3], &args[4], &args[5]].map(|text| text.parse::<f32>().unwrap_or_default());
    for spawn in &world.vitals {
        let at = spawn.position;
        if (at[0] - x).abs() <= reach && (at[1] - y).abs() <= reach {
            println!(
                "{}\t{}\tL{}\t{:.1} {:.1} {:.1}\tencounter={}\t{:?}",
                spawn.vitals_id,
                spawn.category_id,
                spawn.level,
                at[0],
                at[1],
                at[2],
                spawn.is_encounter,
                spawn.territory_ids
            );
        }
    }
    // Encounter spawns on one spot whose levels are far apart: `PAIR x y z id:level ...`.
    let mut spots = std::collections::BTreeMap::<[i64; 3], Vec<(u32, u32)>>::new();
    for spawn in world.vitals.iter().filter(|spawn| spawn.is_encounter) {
        #[allow(clippy::cast_possible_truncation)]
        let key = spawn.position.map(|value| (value * 10.0).round() as i64);
        spots
            .entry(key)
            .or_default()
            .push((spawn.vitals_id, spawn.level));
    }
    for (at, mut mobs) in spots {
        mobs.sort_unstable();
        mobs.dedup();
        let levels = mobs.iter().map(|mob| mob.1);
        if levels.clone().max().unwrap_or(0) > levels.min().unwrap_or(0) + 5 {
            println!("PAIR\t{at:?}\t{mobs:?}");
        }
    }
    Ok(())
}
