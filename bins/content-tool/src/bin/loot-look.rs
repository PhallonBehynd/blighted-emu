// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: prints loot tables, loot limits and game events of the game data.
//! Args: <content dir> <text>...: every loot table, limit, event and container whose id holds
//! one of the texts (any case); `table:<id>` follows a table to its end;
//! `bucket:<id>` lists a bucket; `names` lists every item with its name key.
use nw_content::bundle::ContentBundle;
use nw_content::layout::ContentLayout;
use nw_content::loot::LootSource;

fn show(source: &LootSource, id: &str, depth: usize, seen: &mut Vec<String>) {
    let id = id.trim_start_matches("[LTID]").trim_start_matches("[LIM]");
    if seen.iter().any(|known| known.eq_ignore_ascii_case(id)) || depth > 6 {
        return;
    }
    seen.push(id.to_owned());
    for suffix in ["", "_Qty", "_Probs"] {
        for row in source
            .rows
            .iter()
            .filter(|row| row.id.eq_ignore_ascii_case(&format!("{id}{suffix}")))
        {
            println!(
                "{}{} {:?} cond={:?} max={:?} gs={:?} bonus={:?} level={} perks={} cells={:?}",
                "  ".repeat(depth),
                row.id,
                row.and_or,
                row.conditions,
                row.max_roll,
                row.gear_score_ranges,
                row.gs_bonus,
                row.use_level_gs,
                row.perk_overrides.len(),
                row.cells.values().take(60).collect::<Vec<_>>()
            );
        }
    }
    let next: Vec<String> = source
        .rows
        .iter()
        .filter(|row| row.id.eq_ignore_ascii_case(id))
        .flat_map(|row| row.cells.values().cloned())
        .collect();
    for cell in next {
        if cell.starts_with("[LTID]") || cell.starts_with("[LIM]") {
            show(source, &cell, depth + 1, seen);
        } else if let Some(bucket) = cell.strip_prefix("[LBID]") {
            let items: Vec<String> = source
                .bucket_items
                .iter()
                .filter(|item| item.bucket.eq_ignore_ascii_case(bucket))
                .map(|item| format!("{} x{:?} {:?}", item.item, item.quantity, item.tags))
                .collect();
            println!(
                "{}bucket {bucket}: {} {:?}",
                "  ".repeat(depth + 1),
                items.len(),
                &items[..items.len().min(12)]
            );
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let layout = ContentLayout::new(&args[1], "25810808");
    let tables = ContentBundle::load(&layout)?.tables;
    let source = LootSource::from_tables(&tables);
    for arg in &args[2..] {
        println!("=== {arg}");
        if let Some(id) = arg.strip_prefix("table:") {
            show(&source, id, 0, &mut Vec::new());
            continue;
        }
        if let Some(bucket) = arg.strip_prefix("bucket:") {
            for item in source
                .bucket_items
                .iter()
                .filter(|item| item.bucket.eq_ignore_ascii_case(bucket))
            {
                println!("{}", item.item);
            }
            continue;
        }
        if arg == "names" {
            for row in tables
                .master_item_definitions
                .iter()
                .flat_map(|table| &table.rows)
            {
                println!(
                    "{}\t{:?}\t{:?}",
                    row.item_id, row.name, row.item_type_display_name
                );
            }
            continue;
        }
        let holds = |text: &str| text.to_lowercase().contains(&arg.to_lowercase());
        for row in source.rows.iter().filter(|row| holds(&row.id)) {
            println!(
                "table {} {:?} cells={:?}",
                row.id,
                row.conditions,
                row.cells.values().take(8).collect::<Vec<_>>()
            );
        }
        for row in tables.loot_limit_data.iter().flat_map(|table| &table.rows) {
            let text = format!("{row:?}");
            if holds(&text) {
                println!("limit {text}");
            }
        }
        for row in tables.game_event_data.iter().flat_map(|table| &table.rows) {
            let text = format!("{row:?}");
            if holds(&text) {
                println!(
                    "event {}",
                    text.split(", ")
                        .filter(|part| !part.ends_with("None") && !part.ends_with("\"\")"))
                        .collect::<Vec<_>>()
                        .join(", ")
                );
            }
        }
        for row in tables.schedule_data.iter().flat_map(|table| &table.rows) {
            let text = format!("{row:?}");
            if holds(&text) {
                println!("schedule {text}");
            }
        }
    }
    Ok(())
}
