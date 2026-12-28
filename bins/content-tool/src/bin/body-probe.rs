// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: what a player's body does in the open world. Args: <content dir> <x,y,z,yaw degrees,seconds>...
//! Each: the landing place of a teleport there, then the body dropped there with the forward key held.
use nw_content::layout::ContentLayout;
use nw_sim_core::{
    Character, CharacterInput, Ground, Intent, Position, landing_place, player_level_ground,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let (ground, sea) = player_level_ground(
        &ContentLayout::new(&args[1], "25810808"),
        "newworld_vitaeeterna",
    )?;
    // `way <x,y,z> <x,y,z,r> <bound m>`: a way of a real player's body (walk, swim and jump) between two places.
    if args[2] == "way" {
        let place =
            |text: &str| -> Vec<f32> { text.split(',').filter_map(|n| n.parse().ok()).collect() };
        let (from, to, bound) = (place(&args[3]), place(&args[4]), args[5].parse::<f32>()?);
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
        return Ok(());
    }
    for probe in &args[2..] {
        let n: Vec<f32> = probe.split(',').filter_map(|n| n.parse().ok()).collect();
        let [x, y, z, yaw, seconds] = n[..] else {
            return Err("x,y,z,yaw,seconds".into());
        };
        let asked = Position { x, y, z };
        let landed = landing_place(&ground, asked, sea);
        println!(
            "== {probe}: floor {:?} terrain {:?} water {:?} solid knee {} middle {} lands {landed:?}",
            ground.floor_at(x, y, z + 1.0),
            ground.height_at(x, y),
            ground.water_surface(x, y, sea),
            ground.inside_solid(Position {
                z: z + 0.4,
                ..asked
            }),
            ground.inside_solid(Position {
                z: z + 0.9,
                ..asked
            })
        );
        for (what, start, forward) in [
            ("dropped, still", landed.unwrap_or(asked), 0),
            (
                "dropped 1 m higher",
                Position {
                    z: z + 1.0,
                    ..asked
                },
                0,
            ),
            ("walks", landed.unwrap_or(asked), 1),
            ("goes on from there", asked, 1),
        ] {
            let mut body = Character::new(start);
            body.drop_at(start);
            let mut track = Vec::new();
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            for frame in 0..(seconds * 30.0) as u32 {
                let intent = Intent {
                    forward,
                    ..Intent::default()
                };
                body.step(
                    CharacterInput {
                        intent,
                        yaw: yaw.to_radians(),
                        dt_s: 1.0 / 30.0,
                    },
                    &ground,
                    sea,
                );
                if frame % 15 == 0 {
                    let at = body.position();
                    track.push(format!("{:.1} {:.1} {:.1}", at.x, at.y, at.z));
                }
            }
            println!("  {what}: {}", track.join(" | "));
        }
    }
    Ok(())
}
