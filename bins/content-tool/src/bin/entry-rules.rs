// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: prints what entering an expedition, buying a house and `!give`/`!mastery` need:
//! expedition entry rules, house types, Azoth staffs and territory standings. Arg: <content dir>.
use nw_content::bundle::ContentBundle;
use nw_content::instances::{InstanceCatalog, InstanceKind};
use nw_content::layout::ContentLayout;
use nw_content::progression::Progression;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::args().nth(1).ok_or("content dir")?;
    let layout = ContentLayout::new(&dir, "25810808");
    let tables = ContentBundle::load(&layout)?.tables;
    for mode in InstanceCatalog::from_tables(&tables)
        .modes()
        .filter(|mode| matches!(mode.kind, InstanceKind::Expedition))
    {
        println!(
            "MODE {} level {:?} items {:?} achievement {:?} remote {}",
            mode.id,
            mode.required_level,
            mode.required_item_classes,
            mode.entry_achievement,
            mode.remote_entry
        );
    }
    for row in tables.house_type_data.iter().flat_map(|table| &table.rows) {
        println!("HOUSE {row:?}");
    }
    let progression = Progression::of_tables(&tables);
    for id in 1..30 {
        if let Some(standing) = progression.categorical(&id.to_string()) {
            println!(
                "STANDING {id} rank 31 xp {} rank 1 xp {}",
                standing.experience_for_rank(30),
                standing.experience_for_rank(0)
            );
        }
    }
    println!(
        "STAFF {:?}",
        progression.categorical("AzothStaff").is_some()
    );
    Ok(())
}
