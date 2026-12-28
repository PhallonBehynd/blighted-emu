// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: the filled cells of every perk, affix, status effect and housing item row, one
//! JSON line each, after its table's name. Args: <content dir>
use nw_content::bundle::ContentBundle;
use nw_content::layout::ContentLayout;

fn show<T: serde::Serialize>(table: &str, row: &T) -> Result<(), serde_json::Error> {
    let mut row = serde_json::to_value(row)?;
    if let Some(cells) = row.as_object_mut() {
        cells.retain(|_, cell| {
            !cell.is_null() && cell.as_str() != Some("") && cell.as_f64() != Some(0.0)
        });
    }
    println!("{table}\t{row}");
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let tables = ContentBundle::load(&ContentLayout::new(&args[1], "25810808"))?.tables;
    for row in tables.perk_data.iter().flat_map(|table| &table.rows) {
        show("perk", row)?;
    }
    for row in tables.affix_stat_data.iter().flat_map(|table| &table.rows) {
        show("affix", row)?;
    }
    for row in tables
        .status_effect_data
        .iter()
        .flat_map(|table| &table.rows)
    {
        show("effect", row)?;
    }
    for row in tables
        .variation_data
        .iter()
        .flat_map(|table| &table.rows)
        .filter(|row| row.housing_status_effect.is_some())
    {
        show("house", row)?;
    }
    Ok(())
}
