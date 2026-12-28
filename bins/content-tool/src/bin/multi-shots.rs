// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: lists each player fragment with more than one ranged or cast clip. Args: <game dir>
use std::path::Path;

use content_tool::error::ToolError;
use content_tool::source::GameSource;
use nw_formats::mannequin::AnimDatabase;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let game = std::env::args().nth(1).ok_or("game dir?")?;
    GameSource::open(Path::new(&game))?.for_each_entry(
        |path| path.ends_with(".adb") && path.contains("player"),
        |path, bytes| {
            let Some(adb) = std::str::from_utf8(&bytes)
                .ok()
                .and_then(|text| AnimDatabase::parse(text).ok())
            else {
                return Ok::<(), ToolError>(());
            };
            for fragment in &adb.fragments {
                let clips: Vec<_> = fragment
                    .clips
                    .iter()
                    .filter(|clip| {
                        matches!(clip.kind.as_str(), "CAGE-RangedAttack" | "CAGE-CastSpell")
                    })
                    .collect();
                if clips.len() < 2 {
                    continue;
                }
                println!("== {path} {} {:?}", fragment.name, fragment.tags);
                for clip in clips {
                    println!("   {:.3} {} {:?}", clip.start_s, clip.kind, clip.params);
                }
            }
            Ok(())
        },
    )?;
    Ok(())
}
