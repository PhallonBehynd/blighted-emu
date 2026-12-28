// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: the deferred slices of a level collision file that hold given assets.
//! Args: <collision.bin> <asset hex>...
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let level =
        nw_world::collision::LevelCollision::from_bytes(&std::fs::read(&args[1])?, "25810808")?;
    for asset in &args[2..] {
        let found: Vec<String> = level
            .deferred
            .iter()
            .filter(|slice| hex::encode(slice.slice) == *asset)
            .map(|slice| format!("{:?}x{}b", slice.origin, slice.bodies.len()))
            .collect();
        println!(
            "{asset} {} {:?}",
            found.len(),
            found.iter().take(4).collect::<Vec<_>>()
        );
        // The box of each shape of the first four, by the state it stands in.
        for slice in level
            .deferred
            .iter()
            .filter(|slice| hex::encode(slice.slice) == *asset)
            .take(if args[1] == "all" { 4 } else { 40 })
        {
            println!(" at {:?}", slice.origin);
            for (state, bodies) in [
                ("always", &slice.bodies),
                ("healthy", &slice.healthy),
                ("depleted", &slice.depleted),
            ] {
                for body in bodies {
                    let shape = &level.geometries[body.geometry as usize];
                    let nw_world::collision::Geometry::Mesh { points, .. } = shape else {
                        println!("  {state} {shape:?} at {:?}", body.place);
                        continue;
                    };
                    let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
                    for point in points {
                        for (axis, row) in body.place.iter().enumerate() {
                            let value =
                                row[0] * point[0] + row[1] * point[1] + row[2] * point[2] + row[3];
                            low[axis] = low[axis].min(value);
                            high[axis] = high[axis].max(value);
                        }
                    }
                    println!(
                        "  {state} mesh {low:.1?} to {high:.1?} place {:?}",
                        body.place
                    );
                }
            }
        }
    }
    Ok(())
}
