// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: the rule of one status effect. Args: <content dir> <effect id>
use nw_content::bundle::ContentBundle;
use nw_content::layout::ContentLayout;
use nw_content::status_effects::StatusEffectRules;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let bundle = ContentBundle::load(&ContentLayout::new(&args[1], "25810808"))?;
    println!(
        "{:?}",
        StatusEffectRules::from_tables(&bundle.tables).by_id(&args[2])
    );
    Ok(())
}
