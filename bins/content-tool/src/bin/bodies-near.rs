// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: the solids of a level collision file whose box holds a point. Args: <collision.bin> <x,y,z,reach> ...
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let mut level =
        nw_world::collision::LevelCollision::from_bytes(&std::fs::read(&args[1])?, "25810808")?;
    // With `origins <game dir> <content dir>` after the file: rebuilt from the game's own files, each body with its slice.
    let mut from = None;
    if args[2] == "origins" {
        let index = content_tool::collision::PakIndex::open(std::path::Path::new(&args[3]))?;
        let layout = nw_content::layout::ContentLayout::new(&args[4], "25810808");
        let (built, origins) = content_tool::collision::level_collision_with_origins(
            &index,
            "newworld_vitaeeterna",
            &layout,
        )?;
        level = built;
        // Every body of a slice whose path holds the word after the content dir (`word:...`).
        for word in args.iter().filter_map(|word| word.strip_prefix("word:")) {
            for (index, body) in origins.bodies.iter().enumerate() {
                let placed = &origins.placements[body.placement as usize];
                let path = origins
                    .slice_paths
                    .get(&placed.slice)
                    .map_or("?", String::as_str);
                if path.contains(word) {
                    let [[.., x], [.., y], [.., z]] = level.bodies[index].place;
                    let shape: String = format!(
                        "{:?}",
                        level.geometries[level.bodies[index].geometry as usize]
                    )
                    .chars()
                    .take(70)
                    .collect();
                    #[allow(clippy::cast_possible_truncation)]
                    let owner = level.entity_of(index as u32);
                    println!(
                        "{index} owner {owner:?} part {} at {x:.1} {y:.1} {z:.1} variant {:?} {path} {shape}",
                        body.entity, placed.variant
                    );
                }
            }
        }
        from = Some(origins);
    }
    for asked in args[2..].iter().filter(|word| word.contains(',')) {
        let n: Vec<f32> = asked.split(',').filter_map(|n| n.parse().ok()).collect();
        println!("== {asked}");
        for (index, body) in level.bodies.iter().enumerate() {
            let shape = &level.geometries[body.geometry as usize];
            let [[.., x], [.., y], [.., z]] = body.place;
            let (mut low, mut high) = ([x, y, z], [x, y, z]);
            if let nw_world::collision::Geometry::Mesh { points, .. } = shape {
                (low, high) = ([f32::MAX; 3], [f32::MIN; 3]);
                for point in points {
                    for (axis, row) in body.place.iter().enumerate() {
                        let value =
                            row[0] * point[0] + row[1] * point[1] + row[2] * point[2] + row[3];
                        low[axis] = low[axis].min(value);
                        high[axis] = high[axis].max(value);
                    }
                }
            }
            if (x - n[0]).hypot(y - n[1]) < 60.0 {
                let kind: String = format!("{shape:?}").chars().take(40).collect();
                #[allow(clippy::cast_possible_truncation)]
                let entity = level.entity_of(index as u32);
                // The body alone: does it hold the point, and does it bar a body's way through it?
                let alone = nw_world::collision_index::CollisionIndex::new(
                    nw_world::collision::LevelCollision {
                        geometries: vec![shape.clone()],
                        bodies: vec![nw_world::collision::Body {
                            geometry: 0,
                            ..*body
                        }],
                        ..Default::default()
                    },
                );
                if !alone.contains([n[0], n[1], n[2]]) {
                    continue;
                }
                println!(
                    "holds {} closed {} from {:?}",
                    alone.contains([n[0], n[1], n[2]]),
                    alone.closed_mesh_count(),
                    from.as_ref()
                        .map(|from| format!("{:?}", from.bodies[index]))
                );
                println!(
                    "body {index} entity {entity:?} at {x:.2} {y:.2} {z:.2} box {low:.1?} to {high:.1?} {kind}"
                );
            }
        }
    }
    Ok(())
}
