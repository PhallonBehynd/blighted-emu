// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: the damage rows whose id holds a text. Args: <content dir> <text>.
use nw_content::bundle::ContentBundle;
use nw_content::layout::ContentLayout;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let bundle = ContentBundle::load(&ContentLayout::new(&args[1], "25810808"))?;
    let word = args[2].to_lowercase();
    for table in &bundle.tables.damage_data {
        for row in &table.rows {
            if row.damage_id.to_lowercase().contains(&word) {
                println!("{}|{row:?}", table.unique_id);
            }
        }
    }
    Ok(())
}
