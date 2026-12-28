// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: prints the filled cells of the game event and reward modifier rows, and what a match's end event gives.
//! Args: <content dir> <event id part>
use nw_content::bundle::ContentBundle;
use nw_content::game_mode_rewards::ModeRewards;
use nw_content::layout::ContentLayout;

fn shown(row: &impl std::fmt::Debug) -> String {
    let text = format!("{row:?}");
    let cells: Vec<&str> = text
        .split(", ")
        .filter(|cell| !cell.ends_with(": None"))
        .collect();
    cells.join(", ")
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let part = args[2].to_lowercase();
    let tables = ContentBundle::load(&ContentLayout::new(&args[1], "25810808"))?.tables;
    let rewards = ModeRewards::from_tables(&tables);
    for row in tables.game_event_data.iter().flat_map(|table| &table.rows) {
        if row.event_id.to_lowercase().contains(&part) {
            println!(
                "EVENT {}\nGIVES {:?}\n",
                shown(row),
                rewards.get(&row.event_id)
            );
        }
    }
    for row in tables
        .reward_modifier_data
        .iter()
        .flat_map(|table| &table.rows)
    {
        if row.modifiers.to_lowercase().contains(&part) {
            println!("MODIFIER {}\n", shown(row));
        }
    }
    for row in tables
        .reward_data
        .iter()
        .flat_map(|table| &table.rows)
        .filter(|row| [1, 60, 65, 70].contains(&row.level))
    {
        println!("WAR {}\n", shown(row));
    }
    Ok(())
}
