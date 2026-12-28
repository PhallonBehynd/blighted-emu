// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: runs a player's body, on foot and on a horse, at the real low obstacles around a
//! place and jumps at them, and counts what gets over. Args: <content dir> <x> <y> <half m> [<x> <y> <half m>]...
use nw_formats::mannequin_motion::Traversal;
use nw_sim_core::traversal::TraversalFacts;
use nw_sim_core::{
    Character, CharacterInput, Ground, Intent, MountPaces, Position, TraversalClip,
    player_level_ground,
};
use std::collections::BTreeMap;

const DT: f32 = 1.0 / 30.0;
const RUN_UP_M: f32 = 3.0;
const PAST_M: f32 = 1.2;

struct End {
    past: bool,
    climb: &'static str,
    at: Position,
    jumped: bool,
}

fn drive(
    ground: &impl Ground,
    sea: f32,
    from: Position,
    way: [f32; 2],
    horse: Option<MountPaces>,
) -> End {
    let mut body = Character::new(from);
    if let Some(paces) = horse {
        body.mount(paces);
    }
    // The body's forward is (-sin yaw, cos yaw).
    let yaw = (-way[0]).atan2(way[1]);
    let along = |at: Position| (at.x - from.x) * way[0] + (at.y - from.y) * way[1];
    let (mut climb, mut jumped) = ("none", false);
    for _ in 0..100 {
        let at = body.position();
        if along(at) > RUN_UP_M + PAST_M {
            break;
        }
        let near = along(at) > RUN_UP_M - if horse.is_some() { 2.2 } else { 1.0 };
        let press = near && !jumped;
        if press && horse.is_none() {
            let facts = TraversalFacts::ahead(ground, at, way);
            let pick = if facts.vault.is_some() {
                Some((Traversal::Vault, "vault"))
            } else if facts.mantle.is_some() {
                Some((Traversal::Mantle, "mantle"))
            } else if facts.step_up.is_some() {
                Some((Traversal::StepUp, "stepup"))
            } else {
                None
            };
            if let Some((kind, name)) = pick {
                body.set_traversal(
                    Some(kind),
                    if name == "mantle" {
                        TraversalClip::MantleLow
                    } else {
                        TraversalClip::VaultLow
                    },
                );
                climb = name;
            }
        }
        jumped |= press;
        let intent = Intent {
            forward: 1,
            jump: press,
            ..Intent::default()
        };
        body.step(
            CharacterInput {
                intent,
                yaw,
                dt_s: DT,
            },
            ground,
            sea,
        );
        if climb != "none" && !body.is_stepping_up() {
            body.set_traversal(None, TraversalClip::VaultLow);
        }
    }
    let at = body.position();
    End {
        past: along(at) > RUN_UP_M + PAST_M - 0.2,
        climb,
        at,
        jumped,
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (ground, sea) = player_level_ground(
        &nw_content::layout::ContentLayout::new(&args[0], "25810808"),
        "newworld_vitaeeterna",
    )?;
    let mut paces = MountPaces {
        dash_speed_scale: 1.12,
        dash_acceleration_scale: 1.15,
        ..MountPaces::default()
    };
    for pace in [&mut paces.on_road, &mut paces.off_road] {
        (pace.run_mps, pace.walk_mps, pace.slow_walk_mps) = (7.0, 5.5, 2.0);
        (pace.acceleration_mps2, pace.deceleration_mps2) = (13.5, 12.0);
        (pace.turn.speeds_mps, pace.turn.rates) = ([0.0, 5.0, 15.0], [0.11, 0.1, 0.09]);
    }
    let numbers: Vec<f32> = args[1..]
        .iter()
        .map(|text| text.parse())
        .collect::<Result<_, _>>()?;
    let started = std::time::Instant::now();
    let mut sums: BTreeMap<String, [u32; 2]> = BTreeMap::new();
    let mut shown = 0;
    'places: for place in numbers.chunks_exact(3) {
        let steps = place[2] as i32;
        for ix in -steps..=steps {
            for iy in -steps..=steps {
                if started.elapsed().as_secs() > 45 {
                    println!("time is up");
                    break 'places;
                }
                let (x, y) = (place[0] + ix as f32, place[1] + iy as f32);
                let Some(z) = ground.height_at(x, y) else {
                    continue;
                };
                let feet = Position { x, y, z };
                for turn in 0..8 {
                    let angle = turn as f32 * std::f32::consts::FRAC_PI_4;
                    let way = [angle.cos(), angle.sin()];
                    // The obstacle's edge, 3 to 4 m ahead, on a clear and nearly level run-up.
                    let to = |reach: f32, up: f32| Position {
                        x: x + way[0] * reach,
                        y: y + way[1] * reach,
                        z: z + up,
                    };
                    if ground
                        .first_solid(to(0.0, 0.5), to(RUN_UP_M - 0.3, 0.5))
                        .is_some()
                    {
                        continue;
                    }
                    let Some((face, _)) = ground.first_solid(to(0.0, 0.3), to(RUN_UP_M + 0.7, 0.3))
                    else {
                        continue;
                    };
                    let rise = (3..=30).map(|n| n as f32 * 0.1).find(|up| {
                        ground
                            .first_solid(to(0.0, *up), to(RUN_UP_M + 1.0, *up))
                            .is_none()
                    });
                    let Some(rise) = rise.filter(|rise| *rise <= 1.6) else {
                        continue;
                    };
                    // A flat landing right behind it: a fence or a small rock, not a terrace.
                    let behind = ground.floor_at(
                        to(RUN_UP_M + 2.5, 0.0).x,
                        to(RUN_UP_M + 2.5, 0.0).y,
                        z + 0.5,
                    );
                    let level = behind.is_some_and(|floor| (floor - z).abs() < 0.8);
                    let from_face = ((face.x - x).hypot(face.y - y) - RUN_UP_M).clamp(-0.3, 0.7);
                    let start = Position {
                        x: x + way[0] * from_face,
                        y: y + way[1] * from_face,
                        z,
                    };
                    for (who, horse) in [("foot", None), ("horse", Some(paces))] {
                        let end = drive(&ground, sea, start, way, horse);
                        let key = format!(
                            "{who} rise {} {} {}",
                            if rise < 0.6 {
                                "0.3-0.5"
                            } else if rise < 1.1 {
                                "0.6-1.0"
                            } else {
                                "1.1-1.6"
                            },
                            if level {
                                "level behind"
                            } else {
                                "other behind"
                            },
                            end.climb
                        );
                        sums.entry(key).or_default()[usize::from(end.past)] += 1;
                        if !end.past && level && rise < 1.1 && shown < 25 {
                            shown += 1;
                            println!(
                                "STUCK {who} at {:.1} {:.1} {:.1} way {:.2} {:.2} rise {rise:.1} climb {} jumped {} end {:.1} {:.1} {:.1}",
                                start.x,
                                start.y,
                                z,
                                way[0],
                                way[1],
                                end.climb,
                                end.jumped,
                                end.at.x,
                                end.at.y,
                                end.at.z
                            );
                        }
                    }
                }
            }
        }
    }
    for (key, [stuck, past]) in sums {
        println!("{key}: over {past}, stuck {stuck}");
    }
    Ok(())
}
