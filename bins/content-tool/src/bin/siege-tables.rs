// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: prints the set fields of the siege rows of the blueprint, vitals and structure
//! tables. Args: <content dir> <word>...
use nw_content::bundle::ContentBundle;
use nw_content::layout::ContentLayout;

fn line(kind: &str, text: &str, words: &[String]) {
    if words.iter().any(|word| text.contains(word.as_str())) {
        let kept: Vec<&str> = text
            .split(", ")
            .filter(|part| !part.ends_with(": None"))
            .collect();
        println!("{kind}\t{}", kept.join(", "));
    }
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let tables = ContentBundle::load(&ContentLayout::new(&args[1], "25810808"))?.tables;
    let words = &args[2..];
    for row in tables
        .blueprint_item_definitions
        .iter()
        .flat_map(|table| &table.rows)
    {
        line("B", &format!("{row:?}"), words);
    }
    for row in tables.vitals_data.iter().flat_map(|table| &table.rows) {
        line("V", &format!("{row:?}"), words);
    }
    for row in tables.vitals_base_data.iter().flat_map(|table| &table.rows) {
        line("VB", &format!("{row:?}"), words);
    }
    for row in tables
        .structure_piece_data
        .iter()
        .flat_map(|table| &table.rows)
    {
        line("P", &format!("{row:?}"), words);
    }
    for row in tables.war_balance_data.iter().flat_map(|table| &table.rows) {
        line("W", &format!("{row:?}"), words);
    }
    Ok(())
}
