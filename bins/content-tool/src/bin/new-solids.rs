// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: which places where players stood lie inside a solid that only the new collision file has.
//! Args: <old collision.bin> <new collision.bin> <file of "x y z" lines>
use std::collections::HashSet;

use nw_world::collision::{Body, Geometry, LevelCollision};
use nw_world::effect_areas::mesh_contains;

/// `point` in the space of `body`.
fn local(body: &Body, point: [f32; 3]) -> Option<[f32; 3]> {
    let m = body.place.map(|row| row.map(f64::from));
    let d = [0, 1, 2].map(|axis| f64::from(point[axis]) - m[axis][3]);
    let det = |a: [f64; 3], b: [f64; 3], c: [f64; 3]| {
        a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
            + a[2] * (b[0] * c[1] - b[1] * c[0])
    };
    let column = |axis: usize| [m[0][axis], m[1][axis], m[2][axis]];
    let (x, y, z) = (column(0), column(1), column(2));
    let whole = det(x, y, z);
    #[allow(clippy::cast_possible_truncation)]
    (whole.abs() > 1e-9).then(|| {
        [
            (det(d, y, z) / whole) as f32,
            (det(x, d, z) / whole) as f32,
            (det(x, y, d) / whole) as f32,
        ]
    })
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
    let points: Vec<[f32; 3]> = std::fs::read_to_string(&args[3])?
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace().map(|part| part.parse::<f32>().ok());
            Some([parts.next()??, parts.next()??, parts.next()??])
        })
        .collect();
    let places = |level: &LevelCollision| -> HashSet<([[u32; 4]; 3], String)> {
        level
            .bodies
            .iter()
            .map(|body| {
                (
                    body.place.map(|row| row.map(f32::to_bits)),
                    format!("{:?}", level.geometries[body.geometry as usize])
                        .chars()
                        .take(60)
                        .collect(),
                )
            })
            .collect()
    };
    let known = places(&old);
    let mut news = 0;
    for body in &new.bodies {
        let shape = &new.geometries[body.geometry as usize];
        let key = (
            body.place.map(|row| row.map(f32::to_bits)),
            format!("{shape:?}").chars().take(60).collect::<String>(),
        );
        if known.contains(&key) {
            continue;
        }
        news += 1;
        let [[.., x], [.., y], [.., z]] = body.place;
        let (mut inside, mut near) = (0, 0);
        let mut first = None;
        for point in &points {
            if (point[0] - x).hypot(point[1] - y) > 120.0 {
                continue;
            }
            near += 1;
            // Half a metre above the feet: inside the body, off the floor.
            let Some(at) = local(body, [point[0], point[1], point[2] + 0.5]) else {
                continue;
            };
            let holds = match shape {
                Geometry::Mesh { points, triangles } => mesh_contains(points, triangles, at),
                Geometry::Box { half_extents } => {
                    (0..3).all(|axis| at[axis].abs() < half_extents[axis])
                }
                _ => false,
            };
            if holds {
                inside += 1;
                first = first.or(Some(*point));
            }
        }
        let size = match shape {
            Geometry::Mesh { points, .. } => {
                let span = |axis: usize| {
                    points.iter().map(|p| p[axis]).fold(f32::MIN, f32::max)
                        - points.iter().map(|p| p[axis]).fold(f32::MAX, f32::min)
                };
                format!(
                    "mesh {} points {:.1} x {:.1} x {:.1} m",
                    points.len(),
                    span(0),
                    span(1),
                    span(2)
                )
            }
            other => format!("{other:?}"),
        };
        println!(
            "{} at {x:.1} {y:.1} {z:.1} {size}: {near} places near, {inside} inside {first:?}",
            if inside > 0 { "HIT" } else { "ok" }
        );
    }
    println!("{news} new solids, {} places", points.len());
    Ok(())
}
