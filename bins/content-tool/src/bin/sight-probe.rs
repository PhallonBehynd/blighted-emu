// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: from how many bearings and distances an enemy at a place sees a standing player, and what is in the way.
//! Args: <content dir> <x,y,z>...
use nw_content::layout::ContentLayout;
use nw_sim_core::{Ground, Position, clear_between, player_level_ground};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let (ground, _) = player_level_ground(
        &ContentLayout::new(&args[1], "25810808"),
        "newworld_vitaeeterna",
    )?;
    for pair in args[2..].iter().filter(|arg| arg.contains('>')) {
        let ends: Vec<Vec<f32>> = pair
            .split('>')
            .map(|end| end.split(',').filter_map(|n| n.parse().ok()).collect())
            .collect();
        let [a, b] = [&ends[0], &ends[1]].map(|n| Position {
            x: n[0],
            y: n[1],
            z: n[2],
        });
        println!("## {pair} clear {}", clear_between(&ground, a, 1.7, b));
        for (from_m, to_m) in [
            (1.0_f32, 1.0_f32),
            (1.7, 1.7),
            (2.2, 1.7),
            (3.0, 1.7),
            (3.0, 3.0),
        ] {
            let (mut from, to) = (
                Position {
                    z: a.z + from_m,
                    ..a
                },
                Position { z: b.z + to_m, ..b },
            );
            print!("  {from_m} -> {to_m}:");
            for _ in 0..8 {
                let Some((hit, id)) = ground.first_solid(from, to) else {
                    break;
                };
                print!(
                    " [{:.2} m z {:.2} ground {:?} id {id:?}]",
                    (hit.x - a.x).hypot(hit.y - a.y),
                    hit.z,
                    ground.height_at(hit.x, hit.y)
                );
                let left = (to.x - hit.x).hypot(to.y - hit.y);
                if left < 0.1 {
                    break;
                }
                let t = 0.05 / left;
                from = Position {
                    x: hit.x + (to.x - hit.x) * t,
                    y: hit.y + (to.y - hit.y) * t,
                    z: hit.z + (to.z - hit.z) * t,
                };
            }
            println!();
        }
    }
    for place in args[2..].iter().filter(|arg| !arg.contains('>')) {
        let n: Vec<f32> = place.split(',').filter_map(|n| n.parse().ok()).collect();
        let z = ground.floor_at(n[0], n[1], n[2] + 0.5).unwrap_or(n[2]);
        let at = Position {
            x: n[0],
            y: n[1],
            z,
        };
        println!("## {place} floor {z:.2}");
        for metres in [1.5_f32, 2.0, 3.0, 5.0, 7.0, 10.0] {
            let line: String = (0..16_u8)
                .map(|turn| {
                    let bearing = f32::from(turn) * std::f32::consts::TAU / 16.0;
                    let (x, y) = (at.x + metres * bearing.cos(), at.y + metres * bearing.sin());
                    let to = Position {
                        x,
                        y,
                        z: ground.floor_at(x, y, z + 1.0).unwrap_or(z),
                    };
                    if clear_between(&ground, at, 1.7, to) {
                        'o'
                    } else {
                        'X'
                    }
                })
                .collect();
            println!("{metres:4.1} m {line}");
        }
        for turn in 0..16_u8 {
            let bearing = f32::from(turn) * std::f32::consts::TAU / 16.0;
            let up = |p: Position, h: f32| Position { z: p.z + h, ..p };
            let to = Position {
                x: at.x + 3.0 * bearing.cos(),
                y: at.y + 3.0 * bearing.sin(),
                z,
            };
            println!(
                "bearing {:5.1}: {:?}",
                bearing.to_degrees(),
                [0.9_f32, 1.5, 1.7].map(|h| ground
                    .first_solid(up(at, h), up(to, h))
                    .map(|(p, id)| (((p.x - at.x).hypot(p.y - at.y) * 100.0).round() / 100.0, id)))
            );
        }
    }
    Ok(())
}
