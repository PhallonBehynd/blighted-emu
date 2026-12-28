// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: writes pak entries whose path holds one of the given words into a folder.
//! Args: <game dir> <out dir> <word>...
use std::path::{Component, Path};

use content_tool::error::ToolError;
use content_tool::source::GameSource;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let source = GameSource::open(Path::new(&args[1]))?;
    let words: Vec<String> = args[3..].iter().map(|word| word.to_lowercase()).collect();
    let out = Path::new(&args[2]);
    let count = source.for_each_entry_read(
        |path| words.iter().any(|word| path.to_lowercase().contains(word)),
        |path, bytes| {
            let relative = Path::new(path);
            let safe = relative
                .components()
                .all(|part| matches!(part, Component::Normal(_)));
            if let (true, Ok(bytes)) = (safe, bytes) {
                let file = out.join(relative);
                std::fs::create_dir_all(file.parent().unwrap_or(out)).expect("folder");
                std::fs::write(&file, bytes).expect("write");
                println!("{path}");
            }
            Ok::<(), ToolError>(())
        },
    )?;
    println!("{count} entries");
    Ok(())
}
