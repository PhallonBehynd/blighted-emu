// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: the replicated slots, timelines, parts, prompts and spawners of chosen slices.
//! Args: <game dir> <list file> <out file>
use content_tool::collision::PakIndex;
use content_tool::dungeon_gates::describe_slices;
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let index = PakIndex::open(Path::new(&args[1]))?;
    let paths: Vec<String> = std::fs::read_to_string(&args[2])?
        .lines()
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect();
    let lines = describe_slices(&index, &paths)?;
    std::fs::write(&args[3], lines.join("\n"))?;
    println!("{} lines of {} slices", lines.len(), paths.len());
    Ok(())
}
