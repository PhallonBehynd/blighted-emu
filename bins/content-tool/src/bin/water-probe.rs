// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: the water surface, its flags and the floor at places. Args: <content dir> <file of "tag x y z" lines>.
use nw_sim_core::{Ground, player_level_ground};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (ground, _) = player_level_ground(
        &nw_content::layout::ContentLayout::new(&args[0], "25810808"),
        "newworld_vitaeeterna",
    )?;
    for line in std::fs::read_to_string(&args[1])?.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        let at: Vec<f32> = words[1..]
            .iter()
            .map(|word| word.parse())
            .collect::<Result<_, _>>()?;
        println!(
            "{} {:.2} {:.2} {:.2} water {:?} flags {:?} floor {:?}",
            words[0],
            at[0],
            at[1],
            at[2],
            ground.water_surface(at[0], at[1], 30.0),
            ground.water_flags(at[0], at[1]),
            ground.floor_at(at[0], at[1], at[2])
        );
    }
    Ok(())
}
