// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: prints the UI item class of the master items whose id holds a word, and how many
//! items each class has. Args: <content dir> <word>...
use std::collections::BTreeMap;

use nw_content::bundle::ContentBundle;
use nw_content::layout::ContentLayout;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let tables = ContentBundle::load(&ContentLayout::new(&args[1], "25810808"))?.tables;
    let mut classes: BTreeMap<String, u32> = BTreeMap::new();
    for row in tables.master_item_definitions.iter().flat_map(|t| &t.rows) {
        let class = row.ui_item_class.clone().unwrap_or_default();
        *classes.entry(class.clone()).or_default() += 1;
        let text = format!("{row:?}");
        let Some(id) = text
            .split("item_id: ")
            .nth(1)
            .and_then(|rest| rest.split('"').nth(1))
        else {
            continue;
        };
        if args[2..]
            .iter()
            .any(|word| id.to_lowercase().contains(&word.to_lowercase()))
        {
            println!("ITEM {id} class {class:?}");
        }
    }
    for (class, count) in classes {
        println!("CLASS {class:?} {count}");
    }
    Ok(())
}
