// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: finds window-like openings in the level collision and asks the traversal
//! detection of the sim what a player that runs at each of them may do.
//! Args: <content root> <x> <y> <half size m> [more x y half]...
use nw_sim_core::movement::{Ground, Position};
use nw_sim_core::traversal::TraversalFacts;
use std::collections::BTreeMap;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let layout = nw_content::layout::ContentLayout::new(&args[0], "25810808");
    let (ground, _) = nw_sim_core::player_level_ground(&layout, "newworld_vitaeeterna")?;
    let numbers: Vec<f32> = args[1..]
        .iter()
        .map(|text| text.parse())
        .collect::<Result<_, _>>()?;
    for place in numbers.chunks_exact(3) {
        let (cx, cy, half) = (place[0], place[1], place[2]);
        let mut found: Vec<(Position, [f32; 2], f32, TraversalFacts)> = Vec::new();
        let steps = (half * 2.0 / 0.5) as i32;
        for ix in 0..steps {
            for iy in 0..steps {
                let (x, y) = (cx - half + ix as f32 * 0.5, cy - half + iy as f32 * 0.5);
                let mut top = 1000.0;
                for _ in 0..8 {
                    let Some(z) = ground.floor_at(x, y, top) else {
                        break;
                    };
                    top = z - 1.5;
                    let feet = Position { x, y, z };
                    let at = |d: [f32; 2], along: f32, side: f32, up: f32| Position {
                        x: x + d[0] * along - d[1] * side,
                        y: y + d[1] * along + d[0] * side,
                        z: z + up,
                    };
                    let still = [1.0, 0.0];
                    if ground
                        .first_solid(at(still, 0.0, 0.0, 1.0), at(still, 0.0, 0.0, 9.0))
                        .is_none()
                    {
                        continue;
                    }
                    for turn in 0..16 {
                        let angle = turn as f32 * std::f32::consts::TAU / 16.0;
                        let d = [angle.cos(), angle.sin()];
                        let hits = |side: f32, up: f32, reach: f32| {
                            ground
                                .first_solid(at(d, 0.0, side, up), at(d, reach, side, up))
                                .is_some()
                        };
                        // A sill below, an opening at the chest and head, a wall above it and on both sides, the open air behind.
                        if hits(0.0, 0.4, 0.9)
                            && !hits(0.0, 1.5, 2.5)
                            && !hits(0.0, 1.9, 2.5)
                            && hits(0.0, 3.4, 1.4)
                            && hits(1.4, 1.5, 1.4)
                            && hits(-1.4, 1.5, 1.4)
                            && ground
                                .first_solid(at(d, 2.6, 0.0, 1.5), at(d, 2.6, 0.0, 12.0))
                                .is_none()
                        {
                            let sill = (4..15)
                                .map(|up| up as f32 * 0.1)
                                .find(|up| !hits(0.0, *up, 0.9))
                                .unwrap_or(9.9);
                            if found.iter().any(|(old, _, _, _)| {
                                (old.x - x).hypot(old.y - y) < 1.6 && (old.z - z).abs() < 1.0
                            }) {
                                continue;
                            }
                            found.push((feet, d, sill, TraversalFacts::ahead(&ground, feet, d)));
                        }
                    }
                }
            }
        }
        // The size of each opening over its sill, and whether a standing body (0.82 x 1.62 m) fits.
        let mut sizes: Vec<(f32, f32)> = Vec::new();
        for (feet, d, sill, _) in &found {
            let at = |along: f32, side: f32, up: f32| Position {
                x: feet.x + d[0] * along - d[1] * side,
                y: feet.y + d[1] * along + d[0] * side,
                z: feet.z + up,
            };
            let free = |side: f32, up: f32| {
                ground
                    .first_solid(at(0.0, side, up), at(1.6, side, up))
                    .is_none()
            };
            let mut best = (0.0_f32, 0.0_f32);
            let (mut left, mut right) = (0.0_f32, 0.0_f32);
            while right < 2.0 && free(right + 0.05, 1.5) {
                right += 0.05;
            }
            while left < 2.0 && free(-left - 0.05, 1.5) {
                left += 0.05;
            }
            best.0 = left + right;
            let middle = (right - left) / 2.0;
            let mut top = 1.5_f32;
            while top < 4.0 && free(middle, top + 0.05) {
                top += 0.05;
            }
            best.1 = top - sill;
            sizes.push(best);
        }
        let fit = sizes
            .iter()
            .filter(|(wide, tall)| *wide >= 0.82 && *tall >= 1.62)
            .count();
        println!(
            "== {cx} {cy}: a standing body fits {fit} of {}",
            sizes.len()
        );
        for ((feet, d, sill, _), (wide, tall)) in found.iter().zip(&sizes) {
            println!(
                "W {:.2} {:.2} {:.2} {:.3} {:.3} sill {sill:.1} wide {wide:.2} tall {tall:.2}",
                feet.x, feet.y, feet.z, d[0], d[1]
            );
        }
        let mut sums: BTreeMap<String, u32> = BTreeMap::new();
        for (_, _, _, facts) in &found {
            *sums
                .entry(format!(
                    "step_up {} vault {} mantle {}",
                    facts.step_up.is_some(),
                    facts.vault.is_some(),
                    facts.mantle.is_some()
                ))
                .or_default() += 1;
        }
        println!("== {cx} {cy}: {} windows {sums:?}", found.len());
        for (feet, d, sill, facts) in found.iter().take(14) {
            println!(
                "{:.1} {:.1} {:.1} way {:.2} {:.2} sill {sill:.1} {facts:?}",
                feet.x, feet.y, feet.z, d[0], d[1]
            );
        }
    }
    Ok(())
}
