// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: prints the filled cells of variation rows, and the capitals near a place.
//! Args: <content dir> <variant id part> [<x> <y> <metres>]
use nw_content::bundle::ContentBundle;
use nw_content::layout::ContentLayout;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let part = args[2].to_lowercase();
    let tables = ContentBundle::load(&ContentLayout::new(&args[1], "25810808"))?.tables;
    for row in tables.variation_data.iter().flat_map(|table| &table.rows) {
        let id = row.variant_id.as_deref().unwrap_or_default().to_lowercase();
        if id.contains(&part) {
            let text = format!("{row:?}");
            let shown: Vec<&str> = text
                .split(", ")
                .filter(|cell| !cell.ends_with(": None"))
                .collect();
            println!("{}\n", shown.join(", "));
        }
    }
    Ok(())
}
