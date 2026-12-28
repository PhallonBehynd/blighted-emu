// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: every ability and status effect row with its filled cells, and what the passive reader makes of it.
//! Args: <content dir>. Lines: `A|sheet|reader's answer|row` and `S|sheet|row`.
use nw_content::bundle::ContentBundle;
use nw_content::layout::ContentLayout;
use nw_content::passive_abilities::PassiveAbility;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let bundle = ContentBundle::load(&ContentLayout::new(&args[1], "25810808"))?;
    let tables = &bundle.tables;
    for table in &tables.ability_data {
        for row in &table.rows {
            let read = PassiveAbility::of_row(row).map_or("NOT_AN_EVENT".to_owned(), |read| {
                format!(
                    "fires={} triggers={:?} unread_conditions={:?} unread_effects={:?}",
                    read.fires(),
                    read.triggers,
                    read.unread_conditions,
                    read.unread_effects
                )
            });
            println!("A|{}|{read}|{row:?}", table.unique_id);
        }
    }
    for table in &tables.status_effect_data {
        for row in &table.rows {
            println!("S|{}||{row:?}", table.unique_id);
        }
    }
    for table in &tables.perk_data {
        for row in &table.rows {
            println!("P|{}||{row:?}", table.unique_id);
        }
    }
    for table in &tables.affix_stat_data {
        for row in &table.rows {
            println!("X|{}||{row:?}", table.unique_id);
        }
    }
    Ok(())
}
