// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: which capsule sizes fit at logged places and what reaches into them.
//! Args: <content dir> <file of "tag x y z" lines>.
use nw_sim_core::cage_body::ControllerFits;
use nw_sim_core::{Ground, Position, player_level_ground};

const RADIUS_M: f32 = 0.41;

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
        let feet = Position {
            x: at[0],
            y: at[1],
            z: at[2],
        };
        let fits = ControllerFits::at(&ground, feet);
        let bits: String = [fits.default, fits.crouch, fits.prone, fits.mount]
            .iter()
            .map(|fit| if *fit { 'y' } else { 'n' })
            .collect();
        let mut contacts = Vec::new();
        ground.capsule_contacts(
            [
                Position {
                    z: at[2] + RADIUS_M,
                    ..feet
                },
                Position {
                    z: at[2] + RADIUS_M + 0.8,
                    ..feet
                },
            ],
            RADIUS_M,
            0.0,
            &mut contacts,
        );
        let mut list: Vec<String> = contacts
            .iter()
            .map(|contact| {
                format!(
                    "gap {:.3} up {:.2} over-feet {:.2}",
                    contact.gap_m,
                    contact.face[2],
                    contact.point[2] - at[2]
                )
            })
            .collect();
        list.sort();
        println!(
            "{} {bits} floor-gap {:.3} | {}",
            words[0],
            ground
                .floor_at(at[0], at[1], at[2])
                .map_or(99.0, |floor| at[2] - floor),
            list.join(" ; ")
        );
    }
    Ok(())
}
