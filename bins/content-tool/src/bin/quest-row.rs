// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: the filled cells of the objective rows whose text holds a word, and the teleporters of the open
//! world near a place with the server's floor where each one puts the player.
//! Args: <content dir> <word> [<x> <y> <metres>]...
use nw_content::bundle::ContentBundle;
use nw_content::layout::ContentLayout;
use nw_sim_core::{Ground, player_level_ground};
use nw_world::WorldFile;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let part = args[2].to_lowercase();
    let layout = ContentLayout::new(&args[1], "25810808");
    let tables = ContentBundle::load(&layout)?.tables;
    for row in tables.objectives.iter().flat_map(|table| &table.rows) {
        let row = format!("{row:?}");
        if row.to_lowercase().contains(&part) {
            let cells: Vec<&str> = row
                .split(", ")
                .filter(|cell| !cell.ends_with(": None"))
                .collect();
            println!("OBJECTIVE {}\n", cells.join(", "));
        }
    }
    let indexes = nw_content::achievements::AchievementIndexes::from_tables(&tables);
    for id in [
        "95_s04_02",
        "DA_95_s04_Unlock_Boat",
        "95_s04_03_TD_IceCastleGate_Unlock",
        "95_s04_03_TD_ChessRoom_Unlock",
        "95_s04_03_TD_IceGarden_Unlock",
        "95_s04_03_TD_ThroneRoom_Unlock",
        "95_s04_03_TD_AncientCaves_Unlock",
        "95_s04_03_TD_MordredTrial_Unlock",
        "95_s04_04_TD_Porticullis_Unlock",
        "95_s04_04_TD_ToInnerLab_Unlock",
        "DA_95_s04_05_DiscussedRune",
        "95_s04_03_TD_MordredTrial_Complete",
        "95_s04_05",
        "95_s04_06",
    ] {
        println!("BIT {id} {:?}", indexes.index(id));
    }
    let world = WorldFile::load(&layout, "newworld_vitaeeterna")?;
    let (ground, _) = player_level_ground(&layout, "newworld_vitaeeterna")?;
    for place in args[3..].chunks(3) {
        let (x, y, far): (f32, f32, f32) =
            (place[0].parse()?, place[1].parse()?, place[2].parse()?);
        for door in &world.teleporters {
            let from = world
                .capitals
                .iter()
                .find(|capital| format!("{capital:?}").contains(&door.capital));
            let [to_x, to_y, to_z] = door.destination;
            let text = format!("{from:?}");
            if (to_x - x).hypot(to_y - y) <= far || text.contains("Season_04") {
                println!(
                    "DOOR to {:.1} {:.1} {:.1} floor {:?} channel {} from {}",
                    to_x,
                    to_y,
                    to_z,
                    ground.floor_at(to_x, to_y, to_z + 0.5),
                    door.channel,
                    text.chars().take(330).collect::<String>()
                );
            }
        }
    }
    Ok(())
}
