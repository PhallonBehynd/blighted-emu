// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: prints the level table's sight column and the game modes that use it.
//! Args: <content dir>
use nw_content::bundle::ContentBundle;
use nw_content::layout::ContentLayout;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let tables = ContentBundle::load(&ContentLayout::new(&args[1], "25810808"))?.tables;
    for row in tables.level_disparity_data.iter().flat_map(|t| &t.rows) {
        println!(
            "LEVEL {} sight {}",
            row.level_disparity, row.vision_distance_adjustment
        );
    }
    for row in tables.game_mode_data.iter().flat_map(|t| &t.rows) {
        if let Some(on) = row.ai_level_adjusted_perception_enabled {
            println!("MODE {} {on}", row.game_mode_id);
        }
    }
    Ok(())
}
