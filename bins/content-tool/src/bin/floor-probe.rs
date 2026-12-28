// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: the server's floor under logged body places. Args: <content dir> <file of "tag x y z" lines>.
//! Prints for each: the gap to the floor under it, the terrain there, and the floor 0.2 m around it.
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
        let gap = |x: f32, y: f32| ground.floor_at(x, y, at[2]).map(|floor| at[2] - floor);
        let show = |gap: Option<f32>| gap.map_or("none".to_owned(), |gap| format!("{gap:.2}"));
        let around: Vec<String> = [(0.2, 0.0), (-0.2, 0.0), (0.0, 0.2), (0.0, -0.2)]
            .iter()
            .map(|(x, y)| show(gap(at[0] + x, at[1] + y)))
            .collect();
        println!(
            "{} {:.2} {:.2} {:.2} gap {} terrain {} around {}",
            words[0],
            at[0],
            at[1],
            at[2],
            show(gap(at[0], at[1])),
            show(ground.height_at(at[0], at[1]).map(|height| at[2] - height)),
            around.join(" ")
        );
    }
    Ok(())
}
