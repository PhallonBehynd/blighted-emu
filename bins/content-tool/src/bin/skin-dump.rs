// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: every skin and appearance, one JSON line each. Args: <content dir>
use nw_content::bundle::ContentBundle;
use nw_content::layout::ContentLayout;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let tables = ContentBundle::load(&ContentLayout::new(&args[1], "25810808"))?.tables;
    for table in &tables.item_skin_data {
        for row in &table.rows {
            println!("item_skin_data\t{}", serde_json::to_string(row)?);
        }
    }
    for table in &tables.armor_appearance_definitions {
        for row in &table.rows {
            println!(
                "armor_appearance_definitions\t{}",
                serde_json::to_string(row)?
            );
        }
    }
    for table in &tables.weapon_appearance_definitions {
        for row in &table.rows {
            println!(
                "weapon_appearance_definitions\t{}",
                serde_json::to_string(row)?
            );
        }
    }
    Ok(())
}
