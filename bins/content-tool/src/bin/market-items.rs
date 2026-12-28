// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: the tradable items, one tab-separated line each, for the market file.
//! ITEM lines: id, English name, tier, category, family, group, type, bind on equip, max stack.
//! CRAFT lines: item, recipe, output quantity, tradeskill, recipe level, refining, fee, stations.
//! GATHER lines: gatherable, tradeskill, loot table. Arg: <content dir>.
use nw_content::bundle::{ContentBundle, english};
use nw_content::crafting::Recipes;
use nw_content::gathering::Gatherables;
use nw_content::layout::ContentLayout;
use nw_content::loot::{LootSource, LootTables};
use nw_formats::objectstream::lowercase_crc32;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let bundle = ContentBundle::load(&ContentLayout::new(&args[1], "25810808"))?;
    for row in bundle
        .tables
        .master_item_definitions
        .iter()
        .flat_map(|table| &table.rows)
    {
        if row.bind_on_pickup == Some(1)
            || row.trading_category.as_deref().is_none_or(str::is_empty)
        {
            continue;
        }
        let name = row
            .name
            .as_deref()
            .and_then(|key| english(&bundle.text, key))
            .unwrap_or("-");
        println!(
            "ITEM\t{}\t{name}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            row.item_id,
            row.tier.unwrap_or(0),
            row.trading_category.as_deref().unwrap_or("-"),
            row.trading_family.as_deref().unwrap_or("-"),
            row.trading_group.as_deref().unwrap_or("-"),
            row.item_type.as_deref().unwrap_or("-"),
            row.bind_on_equip.unwrap_or(0),
            row.max_stack_size.as_deref().unwrap_or("-"),
            row.ingredient_categories.as_deref().unwrap_or("-"),
            row.item_class.as_deref().unwrap_or("-"),
        );
    }
    let recipes = Recipes::from_tables(&bundle.tables);
    for recipe in recipes.iter() {
        let details = recipes.details(lowercase_crc32(&recipe.id));
        println!(
            "CRAFT\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:?}\t{:?}",
            recipe.item,
            recipe.id,
            recipe.quantity,
            details.tradeskill.as_deref().unwrap_or("-"),
            details.recipe_level,
            details.refining,
            details.fee,
            recipe.stations,
            recipe
                .ingredients
                .iter()
                .map(|i| format!("{:?}x{}", i.kind, i.quantity))
                .collect::<Vec<_>>(),
        );
    }
    for gatherable in Gatherables::from_tables(&bundle.tables).iter() {
        println!(
            "GATHER\t{}\t{}\t{}",
            gatherable.id,
            gatherable.tradeskill.as_deref().unwrap_or("-"),
            gatherable.loot_table.as_deref().unwrap_or("-"),
        );
    }
    // FROM lines: a tier 1 resource and what a player gathers it from.
    let loot = LootTables::from_tables(&bundle.tables);
    let gatherables = Gatherables::from_tables(&bundle.tables);
    for row in bundle
        .tables
        .master_item_definitions
        .iter()
        .flat_map(|table| &table.rows)
    {
        if row.tier != Some(1) || row.trading_category.as_deref() != Some("Resources") {
            continue;
        }
        let from: Vec<&str> = gatherables
            .iter()
            .filter(|node| {
                node.loot_table
                    .as_deref()
                    .is_some_and(|table| loot.table_drops(table, &row.item_id))
            })
            .map(|node| node.id.as_str())
            .collect();
        println!(
            "FROM\t{}\t{}\t{}",
            row.item_id,
            from.len(),
            from.iter().take(6).copied().collect::<Vec<_>>().join(",")
        );
    }
    // COOK lines: a cooking ingredient, its tier, the nodes in the world and the crates that drop
    // it, and the loot tables that name it.
    let mut tables: Vec<String> = LootSource::from_tables(&bundle.tables)
        .rows
        .into_iter()
        .map(|row| row.id)
        .collect();
    tables.sort();
    tables.dedup();
    for row in bundle
        .tables
        .master_item_definitions
        .iter()
        .flat_map(|table| &table.rows)
    {
        if row.trading_family.as_deref() != Some("CookingIngredients")
            || row.bind_on_pickup == Some(1)
            || row.item_id.starts_with("Fishing")
        {
            continue;
        }
        let nodes = |crate_node: bool| -> Vec<&str> {
            gatherables
                .iter()
                .filter(|node| node.loot_container == crate_node)
                .filter(|node| {
                    node.loot_table
                        .as_deref()
                        .is_some_and(|table| loot.table_drops(table, &row.item_id))
                })
                .map(|node| node.id.as_str())
                .collect()
        };
        let named: Vec<&str> = tables
            .iter()
            .filter(|table| loot.table_drops(table, &row.item_id))
            .map(String::as_str)
            .collect();
        println!(
            "COOK\t{}\t{}\t{}\t{}\t{}",
            row.item_id,
            row.tier.unwrap_or(0),
            nodes(false).join(","),
            nodes(true).join(","),
            named.join(",")
        );
    }
    Ok(())
}
