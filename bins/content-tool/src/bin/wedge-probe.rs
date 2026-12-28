// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: vaults toward a place from all round it, holds the keys, and tells where the body
//! ends and whether it can still move. Args: <content dir> <x,y,top z> ...
use nw_formats::mannequin_motion::Traversal;
use nw_sim_core::traversal::TraversalFacts;
use nw_sim_core::{
    Character, CharacterInput, Ground, Intent, Position, TraversalClip, player_level_ground,
};

const DT: f32 = 1.0 / 30.0;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (ground, sea) = player_level_ground(
        &nw_content::layout::ContentLayout::new(&args[0], "25810808"),
        "newworld_vitaeeterna",
    )?;
    for place in &args[1..] {
        let at: Vec<f32> = place.split(',').map(str::parse).collect::<Result<_, _>>()?;
        if at.len() == 6 {
            // A walked place, then a logged stuck place: the body walks, is put there, holds a key.
            let free = Position {
                x: at[0],
                y: at[1],
                z: ground.floor_at(at[0], at[1], at[2]).unwrap_or(at[2]),
            };
            for turn in 0u8..8 {
                let yaw = f32::from(turn) * std::f32::consts::FRAC_PI_4;
                let input = CharacterInput {
                    intent: Intent {
                        forward: 1,
                        ..Intent::default()
                    },
                    yaw,
                    dt_s: DT,
                };
                let mut body = Character::new(free);
                for _ in 0..6 {
                    body.step(input, &ground, sea);
                }
                let walked = body.position();
                let spot = Position {
                    x: at[3],
                    y: at[4],
                    z: at[5],
                };
                body.land_at(spot);
                let mut out = None;
                for record in 0..90 {
                    body.step(input, &ground, sea);
                    if out.is_none() && body.position().horizontal_distance(spot) > 0.5 {
                        out = Some(record);
                    }
                }
                let end = body.position();
                println!(
                    "yaw {yaw:.2} walked to {:.1} {:.1} {:.1}: out after {out:?} records, ends {:.1} {:.1} {:.1}",
                    walked.x, walked.y, walked.z, end.x, end.y, end.z
                );
            }
            continue;
        }
        if at.len() == 4 {
            // x,y,low z,high z: the ways and heights of a jump at which a vault shows, on the
            // level's floors and on those of a round bottom.
            let round = nw_sim_core::round_bottom::RoundBottom::new(&ground, 0.41, 0.376);
            for turn in 0u8..32 {
                let yaw = f32::from(turn) * std::f32::consts::TAU / 32.0 - std::f32::consts::PI;
                let seen = |ground: &dyn Ground| {
                    (0u8..=20)
                        .filter(|step| {
                            let z = at[2] + (at[3] - at[2]) * f32::from(*step) / 20.0;
                            TraversalFacts::ahead(
                                ground,
                                Position {
                                    x: at[0],
                                    y: at[1],
                                    z,
                                },
                                [-yaw.sin(), yaw.cos()],
                            )
                            .vault
                            .is_some()
                        })
                        .count()
                };
                println!(
                    "yaw {yaw:.2}: level {} round {}",
                    seen(&ground),
                    seen(&round)
                );
            }
            continue;
        }
        let round = nw_sim_core::round_bottom::RoundBottom::new(&ground, 0.41, 0.376);
        let mut unseen = 0;
        let (mut vaults, mut stuck, mut out) = (0, 0, Vec::new());
        for ix in -8i8..=8 {
            for iy in -8i8..=8 {
                for turn in 0u8..16 {
                    let (x, y) = (at[0] + f32::from(ix) * 0.25, at[1] + f32::from(iy) * 0.25);
                    let Some(z) = ground.floor_at(x, y, at[2]) else {
                        continue;
                    };
                    let from = Position { x, y, z };
                    let angle = f32::from(turn) * std::f32::consts::TAU / 16.0;
                    let way = [angle.cos(), angle.sin()];
                    if ground.inside_solid(Position { z: z + 0.8, ..from })
                        || TraversalFacts::ahead(&ground, from, way).vault.is_none()
                    {
                        continue;
                    }
                    // A start in a crevice itself says nothing of the vault.
                    let free = (0u8..8).any(|turn| {
                        let mut walker = Character::new(from);
                        let yaw = f32::from(turn) * std::f32::consts::FRAC_PI_4;
                        for _ in 0..30 {
                            walker.step(
                                CharacterInput {
                                    intent: Intent {
                                        forward: 1,
                                        ..Intent::default()
                                    },
                                    yaw,
                                    dt_s: DT,
                                },
                                &ground,
                                sea,
                            );
                        }
                        walker.position().horizontal_distance(from) > 1.0
                    });
                    if !free {
                        continue;
                    }
                    unseen += i32::from(TraversalFacts::ahead(&round, from, way).vault.is_none());
                    let mut body = Character::new(from);
                    let yaw = (-way[0]).atan2(way[1]);
                    let input = |forward, jump| CharacterInput {
                        intent: Intent {
                            forward,
                            jump,
                            ..Intent::default()
                        },
                        yaw,
                        dt_s: DT,
                    };
                    body.step(input(1, false), &ground, sea);
                    body.set_traversal(Some(Traversal::Vault), TraversalClip::VaultLow);
                    body.step(input(1, true), &ground, sea);
                    if !body.is_stepping_up() {
                        continue;
                    }
                    vaults += 1;
                    while body.is_stepping_up() {
                        body.step(input(1, false), &ground, sea);
                    }
                    body.set_traversal(None, TraversalClip::VaultLow);
                    let end = body.position();
                    for _ in 0..90 {
                        body.step(input(0, false), &ground, sea);
                    }
                    let rest = body.position();
                    // Every way for half a second each: a held body goes nowhere.
                    let mut far = 0.0f32;
                    for turn in 0u8..8 {
                        let mut try_body = body;
                        let yaw = f32::from(turn) * std::f32::consts::FRAC_PI_4;
                        for _ in 0..45 {
                            try_body.step(
                                CharacterInput {
                                    intent: Intent {
                                        forward: 1,
                                        ..Intent::default()
                                    },
                                    yaw,
                                    dt_s: DT,
                                },
                                &ground,
                                sea,
                            );
                        }
                        far = far.max(try_body.position().horizontal_distance(rest));
                    }
                    if far < 0.1 {
                        stuck += 1;
                        if out.len() < 4 {
                            out.push(format!("  from {x:.2} {y:.2} {z:.2} way {:.2} {:.2} end {:.2} {:.2} {:.2} rest {:.2} {:.2} {:.2}", way[0], way[1], end.x, end.y, end.z, rest.x, rest.y, rest.z));
                        }
                    }
                }
            }
        }
        println!(
            "{place}: vaults {vaults}, held fast {stuck}, seen by the runner but not by a round bottom {unseen}"
        );
        for line in out {
            println!("{line}");
        }
    }
    Ok(())
}
