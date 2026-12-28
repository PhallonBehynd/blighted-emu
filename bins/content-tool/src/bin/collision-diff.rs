// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: what differs between two level collision files. Args: <old collision.bin> <new collision.bin>
use std::collections::HashMap;

use nw_world::collision::{Geometry, LevelCollision};

fn kind(shape: &Geometry) -> String {
    match shape {
        Geometry::Mesh { points, triangles } => {
            format!(
                "mesh of {} points, {} triangles",
                points.len(),
                triangles.len()
            )
        }
        other => format!("{other:?}").chars().take(90).collect(),
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let read = |path: &str| -> Result<LevelCollision, Box<dyn std::error::Error>> {
        Ok(LevelCollision::from_bytes(
            &std::fs::read(path)?,
            "25810808",
        )?)
    };
    let (old, new) = (read(&args[1])?, read(&args[2])?);
    println!(
        "bodies {} {} shapes {} {} ai {} {} player_only {} {} marks {} {} deferred {} {}",
        old.bodies.len(),
        new.bodies.len(),
        old.geometries.len(),
        new.geometries.len(),
        old.ai_bodies.len(),
        new.ai_bodies.len(),
        old.player_only.len(),
        new.player_only.len(),
        old.nav_marks.len(),
        new.nav_marks.len(),
        old.deferred.len(),
        new.deferred.len()
    );
    // By place and shape, whatever the order: what only one of the files has.
    let (a, b) = (bag_of(&old), bag_of(&new));
    let mut only: Vec<(char, [f32; 3], String, Option<u64>)> = Vec::new();
    for (sign, mine, other, level) in [('-', &a, &b, &old), ('+', &b, &a, &new)] {
        for (key, (count, index)) in mine {
            let theirs = other.get(key).map_or(0, |(count, _)| *count);
            for _ in theirs..*count {
                let body = &level.bodies[*index];
                #[allow(clippy::cast_possible_truncation)]
                let owner = level.entity_of(*index as u32);
                only.push((
                    sign,
                    body.place.map(|row| row[3]),
                    kind(&level.geometries[body.geometry as usize]),
                    owner,
                ));
            }
        }
    }
    only.sort_by(|a, b| {
        a.1.partial_cmp(&b.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(b.0.cmp(&a.0))
    });
    for (sign, [x, y, z], shape, owner) in &only {
        println!("{sign} {x:.1} {y:.1} {z:.1} {owner:?} {shape}");
    }
    println!(
        "only old {}, only new {}",
        only.iter().filter(|one| one.0 == '-').count(),
        only.iter().filter(|one| one.0 == '+').count()
    );
    let mut changed = 0;
    for (a, b) in old.deferred.iter().zip(&new.deferred) {
        let text = |level: &LevelCollision, slice: &nw_world::collision::DeferredSlice| {
            let mut all: Vec<String> = [&slice.bodies, &slice.healthy, &slice.depleted]
                .into_iter()
                .flatten()
                .map(|body| {
                    format!(
                        "{:?} {}",
                        body.place,
                        kind(&level.geometries[body.geometry as usize])
                    )
                })
                .collect();
            all.sort();
            all
        };
        let (was, is) = (text(&old, a), text(&new, b));
        if was != is {
            changed += 1;
            if changed <= 25 {
                println!(
                    "DEFERRED {:?}\n   was {}\n   is  {}",
                    (a.slice, a.sub_id),
                    was.join(" | ").chars().take(260).collect::<String>(),
                    is.join(" | ").chars().take(260).collect::<String>()
                );
            }
        }
    }
    println!("deferred slices that differ: {changed}");
    Ok(())
}

type Bag = HashMap<([[u32; 4]; 3], u64), (i64, usize)>;

/// The bodies of `level` counted by place and shape.
fn bag_of(level: &LevelCollision) -> Bag {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let hashes: Vec<u64> = level
        .geometries
        .iter()
        .map(|shape| {
            let mut hasher = DefaultHasher::new();
            format!("{shape:?}").hash(&mut hasher);
            hasher.finish()
        })
        .collect();
    let mut bag = Bag::new();
    for (index, body) in level.bodies.iter().enumerate() {
        bag.entry((
            body.place.map(|row| row.map(f32::to_bits)),
            hashes[body.geometry as usize],
        ))
        .or_insert((0, index))
        .0 += 1;
    }
    bag
}
