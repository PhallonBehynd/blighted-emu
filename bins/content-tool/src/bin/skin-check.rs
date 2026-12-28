// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: which looks the client offers does the server's skin rule refuse. Args: <content dir>
use std::collections::BTreeMap;

use nw_content::bundle::ContentBundle;
use nw_content::layout::ContentLayout;
use nw_content::perks::parts;
use nw_content::skins::{SkinCatalog, skin_kind};
use nw_formats::objectstream::lowercase_crc32;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let tables = ContentBundle::load(&ContentLayout::new(&args[1], "25810808"))?.tables;
    let skins = SkinCatalog::from_tables(&tables);
    let mut offered: Vec<(String, Vec<String>)> = Vec::new();
    for row in tables
        .armor_appearance_definitions
        .iter()
        .flat_map(|table| &table.rows)
    {
        if let (Some(name), Some(_)) = (&row.appearance_name, &row.name) {
            let _ = name;
            offered.push((row.item_id.clone(), parts(row.item_class.as_deref())));
        }
    }
    for row in tables
        .weapon_appearance_definitions
        .iter()
        .flat_map(|table| &table.rows)
    {
        if row.name.is_some() {
            offered.push((
                row.weapon_appearance_id.clone(),
                parts(row.item_class.as_deref()),
            ));
        }
    }
    let mut tally: BTreeMap<String, (usize, Vec<String>)> = BTreeMap::new();
    for (name, classes) in &offered {
        let skin = lowercase_crc32(name);
        let kind = skin_kind(classes).unwrap_or_else(|| format!("none {classes:?}"));
        let state = if !skins.is_skin(skin) {
            "UNKNOWN"
        } else if skins.fits(skin, classes) {
            "ok"
        } else {
            "WRONG KIND"
        };
        let entry = tally.entry(format!("{state}\t{kind}")).or_default();
        entry.0 += 1;
        if entry.1.len() < 4 {
            entry.1.push(name.clone());
        }
    }
    for (what, (count, names)) in tally {
        println!("{count}\t{what}\t{names:?}");
    }
    Ok(())
}
