// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: a body on the level's real ground runs 3 s in each of 16 directions from logged
//! places, as the player script moves it. Args: <content dir> <file of "tag x y z" lines> [level].
//! Prints per place whether anything holds it and how far it comes each way (m, and up).
use nw_sim_core::character::ScriptedStep;
use nw_sim_core::{Character, CharacterInput, Ground, Intent, Position, player_level_ground};

const WAYS: u8 = 16;
const RECORDS: u16 = 90;
const DT_S: f32 = 1.0 / 30.0;
const RUN_MPS: f32 = 5.0;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let level = args.get(2).map_or("newworld_vitaeeterna", String::as_str);
    let (ground, sea) = player_level_ground(
        &nw_content::layout::ContentLayout::new(&args[0], "25810808"),
        level,
    )?;
    for line in std::fs::read_to_string(&args[1])?.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        let (x, y, z) = (words[1].parse()?, words[2].parse()?, words[3].parse()?);
        let from = Position { x, y, z };
        println!(
            "{} {x:.2} {y:.2} {z:.2} floor {:?} inside {}",
            words[0],
            ground.floor_at(x, y, z + 0.1),
            ground.inside_solid(Position { z: z + 0.4, ..from }),
        );
        for way in 0..WAYS {
            let yaw = f32::from(way) * std::f32::consts::TAU / f32::from(WAYS);
            let ahead = [-yaw.sin(), yaw.cos()];
            let mut body = Character::new(from);
            for _ in 0..RECORDS {
                let input = CharacterInput {
                    intent: Intent {
                        forward: 1,
                        ..Intent::default()
                    },
                    yaw,
                    dt_s: DT_S,
                };
                let step = ScriptedStep {
                    move_m: ahead.map(|part| part * RUN_MPS * DT_S),
                    yaw,
                    lift_m: 0.0,
                    gravity: 1.0,
                };
                body.step_scripted(input, step, &ground, sea);
            }
            let end = body.position();
            println!(
                "   {:>4.0} deg: {:>5.2} m, up {:>6.2}, ends {:.1} {:.1} {:.1}",
                yaw.to_degrees(),
                from.horizontal_distance(end),
                end.z - z,
                end.x,
                end.y,
                end.z
            );
        }
    }
    Ok(())
}
