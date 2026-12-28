// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: whether a player's body gets from one place to another in the open world, on foot, by jumps and through
//! the walk-through doors and the teleporting doors. Args: <content dir> <x,y,z> <x,y,z,r> <bound m>.
use nw_content::layout::ContentLayout;
use nw_content::level_doors::LevelDoors;
use nw_sim_core::{Character, CharacterInput, Ground, Intent, Position, player_level_ground};
use nw_world::WorldFile;
use nw_world::door_frames::{DoorFrame, DoorFrames};

enum Pass {
    Door(DoorFrame),
    Far([f32; 3]),
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let layout = ContentLayout::new(&args[1], "25810808");
    let (ground, sea) = player_level_ground(&layout, "newworld_vitaeeterna")?;
    let world = WorldFile::load(&layout, "newworld_vitaeeterna")?;
    let doors = LevelDoors::load(&layout, "newworld_vitaeeterna")?;
    let frames = DoorFrames::of_level(&doors, &world.capitals);
    let mut passes: Vec<(String, [f32; 3], Pass)> = doors
        .doors
        .iter()
        .filter_map(|door| {
            Some((
                format!("door {}", door.capital),
                door.position,
                Pass::Door(frames.of(&nw_messages::entity_ids::gde_ref_of(door.capital))?),
            ))
        })
        .collect();
    for door in &world.teleporters {
        if let Some(capital) = world
            .capitals
            .iter()
            .find(|capital| capital.id == door.capital)
        {
            passes.push((
                format!("teleporter {}", capital.slice_name),
                capital.position,
                Pass::Far(door.destination),
            ));
        }
    }
    println!("{} passes", passes.len());
    {
        let place =
            |text: &str| -> Vec<f32> { text.split(',').filter_map(|n| n.parse().ok()).collect() };
        let (from, to, bound) = (place(&args[2]), place(&args[3]), args[4].parse::<f32>()?);
        let start = Position {
            x: from[0],
            y: from[1],
            z: from[2],
        };
        #[allow(clippy::cast_possible_truncation)]
        let key = |at: Position| {
            (
                (at.x / 0.6) as i32,
                (at.y / 0.6) as i32,
                (at.z / 1.0) as i32,
            )
        };
        let mut body = Character::new(start);
        body.drop_at(Position {
            z: start.z + 0.5,
            ..start
        });
        for _ in 0..30 {
            body.step(
                CharacterInput {
                    intent: Intent::default(),
                    yaw: 0.0,
                    dt_s: 1.0 / 30.0,
                },
                &ground,
                sea,
            );
        }
        let mut nodes = vec![(body.clone(), usize::MAX)];
        let mut seen = std::collections::HashSet::from([key(body.position())]);
        let (mut near, started) = ((f32::MAX, 0_usize), std::time::Instant::now());
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let cost =
            |at: Position| ((at.x - to[0]).hypot(at.y - to[1]).hypot(at.z - to[2]) * 100.0) as u32;
        let mut open =
            std::collections::BinaryHeap::from([(std::cmp::Reverse(cost(start)), 0_usize)]);
        let print = |nodes: &[(Character, usize)], mut at: usize| {
            let mut path = Vec::new();
            while at != usize::MAX {
                let p = nodes[at].0.position();
                path.push(format!("{:.1} {:.1} {:.1}", p.x, p.y, p.z));
                at = nodes[at].1;
            }
            path.reverse();
            println!(
                "{}",
                path.iter()
                    .step_by(4)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(" | ")
            );
        };
        while let Some((_, at)) = open.pop() {
            if started.elapsed().as_secs() > 220 {
                println!("time is up");
                break;
            }
            let here = nodes[at].0.position();
            let away = (here.x - to[0]).hypot(here.y - to[1]).hypot(here.z - to[2]);
            if away < near.0 {
                near = (away, at);
            }
            if away <= to[3] {
                println!("REACHED, {} places seen", nodes.len());
                print(&nodes, at);
                return Ok(());
            }
            for (name, use_at, to_place) in &passes {
                let gap = (use_at[0] - here.x).hypot(use_at[1] - here.y);
                if gap > 2.5 || (use_at[2] - here.z).abs() > 3.0 {
                    continue;
                }
                let landed = match to_place {
                    Pass::Door(frame) => frame.other_side(here),
                    Pass::Far([x, y, z]) => Position {
                        x: *x,
                        y: *y,
                        z: *z,
                    },
                };
                let floor = ground.floor_at(landed.x, landed.y, landed.z + 0.5);
                let mut body = Character::new(landed);
                body.drop_at(Position {
                    z: floor.unwrap_or(landed.z).max(landed.z - 1.0),
                    ..landed
                });
                body.step(
                    CharacterInput {
                        intent: Intent::default(),
                        yaw: 0.0,
                        dt_s: 1.0 / 30.0,
                    },
                    &ground,
                    sea,
                );
                let place = body.position();
                if seen.insert(key(place)) {
                    println!(
                        "USES {name} at {:.1} {:.1} {:.1} -> {:.1} {:.1} {:.1} (floor {floor:?})",
                        here.x, here.y, here.z, place.x, place.y, place.z
                    );
                    open.push((std::cmp::Reverse(cost(place)), nodes.len()));
                    nodes.push((body, at));
                }
            }
            for jump in [false, true] {
                for turn in 0..8_u8 {
                    let yaw = f32::from(turn) * std::f32::consts::FRAC_PI_4;
                    let mut body = nodes[at].0.clone();
                    for frame in 0..if jump { 30 } else { 8 } {
                        let intent = Intent {
                            forward: 1,
                            jump: jump && frame < 3,
                            ..Intent::default()
                        };
                        body.step(
                            CharacterInput {
                                intent,
                                yaw,
                                dt_s: 1.0 / 30.0,
                            },
                            &ground,
                            sea,
                        );
                    }
                    let place = body.position();
                    if (place.x - start.x).hypot(place.y - start.y) <= bound
                        && seen.insert(key(place))
                    {
                        open.push((std::cmp::Reverse(cost(place)), nodes.len()));
                        nodes.push((body, at));
                    }
                }
            }
        }
        println!(
            "NOT REACHED: {} places seen, nearest {:.1} m away",
            nodes.len(),
            near.0
        );
        print(&nodes, near.1);
        Ok(())
    }
}
