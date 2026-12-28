// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: the solids of the level's trees and stones at their gatherable points.
//! Args: <content dir> [x y]: how many points have solids near; with a place, its points and the floor there with them harvested.
use nw_content::layout::ContentLayout;
use nw_world::collision::LevelCollision;
use nw_world::collision_index::CollisionIndex;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let layout = ContentLayout::new(&args[0], "25810808");
    let level = "newworld_vitaeeterna";
    let index = CollisionIndex::new(LevelCollision::load(&layout, level)?);
    let world = nw_world::WorldFile::load(&layout, level)?;
    let points = || world.gatherables.iter();
    if args.len() > 2 {
        let (x, y): (f32, f32) = (args[1].parse()?, args[2].parse()?);
        let near =
            || points().filter(|point| (point.position[0] - x).hypot(point.position[1] - y) < 3.0);
        println!("floor {:?}", index.floor_at(x, y, 82.0));
        for point in near() {
            let at = point.position;
            println!(
                "{:08x} {:.2} {:.2} {:.2} solids {:?} within 1 m {:?}",
                point.gatherable_id,
                at[0],
                at[1],
                at[2],
                index.plants_at(at[0], at[1], 0.05),
                index.plants_at(at[0], at[1], 1.0)
            );
            index.set_plant(at[0], at[1], false);
        }
        println!("harvested: floor {:?}", index.floor_at(x, y, 82.0));
        return Ok(());
    }
    let mut kinds = std::collections::HashMap::<u32, [usize; 4]>::new();
    for point in points() {
        let at = point.position;
        let count = kinds.entry(point.gatherable_id).or_default();
        count[0] += 1;
        for (slot, reach) in [(1, 0.05), (2, 0.3), (3, 1.0)] {
            count[slot] += usize::from(!index.plants_at(at[0], at[1], reach).is_empty());
        }
    }
    let mut kinds: Vec<_> = kinds.into_iter().collect();
    kinds.sort_by_key(|(_, count)| std::cmp::Reverse(count[0]));
    for (kind, count) in kinds.iter().take(40) {
        println!(
            "{kind:08x} points {} with solids at 0.05 m {} 0.3 m {} 1 m {}",
            count[0], count[1], count[2], count[3]
        );
    }
    Ok(())
}
