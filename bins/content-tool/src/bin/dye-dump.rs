// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: every dye color, dye item and mount dye item, one JSON line each. Args: <content dir>
use nw_content::bundle::ContentBundle;
use nw_content::layout::ContentLayout;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let tables = ContentBundle::load(&ContentLayout::new(&args[1], "25810808"))?.tables;
    for row in tables.dye_color_data.iter().flat_map(|table| &table.rows) {
        println!("color\t{}", serde_json::to_string(row)?);
    }
    for row in tables
        .dye_item_definitions
        .iter()
        .flat_map(|table| &table.rows)
    {
        println!("item\t{}", serde_json::to_string(row)?);
    }
    for row in tables
        .mount_dye_item_definitions
        .iter()
        .flat_map(|table| &table.rows)
    {
        println!("mount\t{}", serde_json::to_string(row)?);
    }
    for row in tables.emote_data.iter().flat_map(|table| &table.rows) {
        println!("emote\t{}", serde_json::to_string(row)?);
    }
    Ok(())
}
