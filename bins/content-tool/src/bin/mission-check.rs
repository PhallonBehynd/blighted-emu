// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: the rows of the missions whose id holds a word. Args: <content dir> <word>
use nw_content::bundle::ContentBundle;
use nw_content::layout::ContentLayout;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let bundle = ContentBundle::load(&ContentLayout::new(&args[1], "25810808"))?;
    let word = args[2].to_lowercase();
    for table in &bundle.tables.mission_data {
        for row in &table.rows {
            let text = format!("{row:?}");
            if text.to_lowercase().contains(&word) {
                println!(
                    "{}",
                    text.split(", ")
                        .filter(|part| !part.ends_with("None"))
                        .collect::<Vec<_>>()
                        .join(", ")
                );
            }
        }
    }
    Ok(())
}
