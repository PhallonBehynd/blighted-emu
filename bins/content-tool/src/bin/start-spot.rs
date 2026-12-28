// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: clear, level standing places around a point. Args: <content dir> <x> <y> <z>
use nw_content::layout::ContentLayout;
use nw_world::WorldFile;
use nw_world::collision::LevelCollision;
use nw_world::collision_index::CollisionIndex;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let layout = ContentLayout::new(&args[1], "25810808");
    let at: Vec<f32> = args[2..5]
        .iter()
        .map(|cell| cell.parse())
        .collect::<Result<_, _>>()?;
    let level = "newworld_vitaeeterna";
    let world = WorldFile::load(&layout, level)?;
    let solid = CollisionIndex::new(LevelCollision::load(&layout, level)?);
    println!(
        "giver ground {:?} floor {:?}",
        world.height_at(at[0], at[1]),
        solid.floor_at(at[0], at[1], at[2] + 0.5)
    );
    for radius in [3.0_f32, 4.0, 5.0, 7.0, 9.0] {
        for step in 0..16_u8 {
            let angle = f32::from(step) * std::f32::consts::TAU / 16.0;
            let (x, y) = (at[0] + radius * angle.cos(), at[1] + radius * angle.sin());
            let Some(z) = world.height_at(x, y) else {
                continue;
            };
            let open = (0..16_u8)
                .map(|side| {
                    let way = f32::from(side) * std::f32::consts::TAU / 16.0;
                    [0.5_f32, 1.0, 1.7]
                        .iter()
                        .map(|up| {
                            let from = [x, y, z + up];
                            let to = [x + 6.0 * way.cos(), y + 6.0 * way.sin(), z + up];
                            solid.raycast(from, to).map_or(6.0, |hit| hit.share * 6.0)
                        })
                        .fold(6.0_f32, f32::min)
                })
                .fold(6.0_f32, f32::min);
            let sees = solid
                .raycast([x, y, z + 1.6], [at[0], at[1], at[2] + 1.4])
                .is_none();
            let roof = solid.raycast([x, y, z + 0.3], [x, y, z + 30.0]).is_some();
            println!(
                "r{radius} x={x:.1} y={y:.1} ground={z:.2} floor={:?} clear={open:.1} sees={sees} roof={roof}",
                solid.floor_at(x, y, z + 0.5)
            );
        }
    }
    Ok(())
}
