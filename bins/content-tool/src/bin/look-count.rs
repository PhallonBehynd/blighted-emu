// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: counts the rows of the appearance tables. Args: <content dir>
use nw_content::bundle::ContentBundle;
use nw_content::layout::ContentLayout;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::args().nth(1).ok_or("content dir")?;
    let tables = ContentBundle::load(&ContentLayout::new(&dir, "25810808"))?.tables;
    let armor: usize = tables
        .armor_appearance_definitions
        .iter()
        .map(|table| table.rows.len())
        .sum();
    let weapon: usize = tables
        .weapon_appearance_definitions
        .iter()
        .map(|table| table.rows.len())
        .sum();
    println!("armor {armor} weapon {weapon}");
    Ok(())
}
