// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: prints crafting recipe rows. Args: <content dir> <recipe id part>...
use nw_content::bundle::ContentBundle;
use nw_content::layout::ContentLayout;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let tables = ContentBundle::load(&ContentLayout::new(&args[1], "25810808"))?.tables;
    for row in tables
        .crafting_recipe_data
        .iter()
        .flat_map(|table| &table.rows)
    {
        let text = format!("{row:?}");
        if args[2..]
            .iter()
            .any(|part| row.recipe_id.eq_ignore_ascii_case(part))
        {
            let shown: Vec<&str> = text
                .split(", ")
                .filter(|cell| !cell.ends_with(": None"))
                .collect();
            println!("{}\n", shown.join(", "));
        }
    }
    Ok(())
}
