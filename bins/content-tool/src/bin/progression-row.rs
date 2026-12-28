// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: prints the categorical progressions the server leaves out (no rank table found) and the known rank tables.
//! Args: <content dir> [<experience>]...: also the level of each experience
use nw_content::bundle::ContentBundle;
use nw_content::layout::ContentLayout;
use nw_content::progression::Progression;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let tables = ContentBundle::load(&ContentLayout::new(&args[1], "25810808"))?.tables;
    let known = Progression::of_tables(&tables);
    for row in tables
        .categorical_progression_data
        .iter()
        .flat_map(|table| &table.rows)
    {
        if known.categorical(&row.categorical_progression_id).is_none() {
            println!(
                "LEFT OUT {} table={:?} type={:?} max={} auto={:?}",
                row.categorical_progression_id,
                row.rank_table_id,
                row.progression_type,
                row.max_level,
                row.auto_rank_up
            );
        }
    }
    for table in &tables.categorical_progression_rank_data {
        println!("RANKS {} rows={}", table.unique_id, table.rows.len());
    }
    for table in &tables.pv_p_rank_data {
        println!("PVP RANKS {} rows={}", table.unique_id, table.rows.len());
        for row in table.rows.iter().take(4).chain(table.rows.last()) {
            println!("  {row:?}");
        }
    }
    for experience in args[2..].iter().filter_map(|text| text.parse().ok()) {
        println!(
            "LEVEL {experience} = {} (zero-based)",
            known.level_of(experience)
        );
    }
    Ok(())
}
