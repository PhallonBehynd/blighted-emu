// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: the filled cells of the store product, store category and entitlement rows, one
//! JSON line each, after its table's name. Args: <content dir>
use nw_content::bundle::ContentBundle;
use nw_content::layout::ContentLayout;

fn show<T: serde::Serialize>(table: &str, row: &T) -> Result<(), serde_json::Error> {
    let mut row = serde_json::to_value(row)?;
    if let Some(cells) = row.as_object_mut() {
        cells.retain(|name, cell| {
            !cell.is_null() && cell.as_str() != Some("") && !name.ends_with("_image")
        });
    }
    println!("{table}\t{row}");
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let tables = ContentBundle::load(&ContentLayout::new(&args[1], "25810808"))?.tables;
    for row in tables
        .store_product_data
        .iter()
        .flat_map(|table| &table.rows)
    {
        show("product", row)?;
    }
    for row in tables
        .store_category_properties
        .iter()
        .flat_map(|table| &table.rows)
    {
        show("category", row)?;
    }
    for row in tables.entitlement_data.iter().flat_map(|table| &table.rows) {
        show("entitlement", row)?;
    }
    Ok(())
}
