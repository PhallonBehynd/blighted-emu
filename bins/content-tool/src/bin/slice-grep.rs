// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: the game files whose path holds one of the path words and whose decoded bytes hold a word.
//! Args: <game dir> <word> <path word>...
use content_tool::error::ToolError;
use content_tool::source::GameSource;
use nw_formats::azcs::{decode_azcs, is_azcs};
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let source = GameSource::open(Path::new(&args[1]))?;
    let raw = args[2].strip_prefix("hex:").map(hex::decode).transpose()?;
    let word = raw
        .clone()
        .unwrap_or_else(|| args[2].to_lowercase().into_bytes());
    let mut read = 0_u32;
    source.for_each_entry_read(
        |path| {
            let path = path.to_lowercase();
            args[3..].iter().any(|part| path.contains(part.as_str()))
        },
        |path, bytes| {
            let Ok(bytes) = bytes else {
                return Ok::<(), ToolError>(());
            };
            read += 1;
            let bytes = if is_azcs(&bytes) {
                decode_azcs(&bytes).unwrap_or_default()
            } else {
                bytes
            };
            let bytes = if raw.is_some() {
                bytes
            } else {
                bytes.to_ascii_lowercase()
            };
            let hits = bytes
                .windows(word.len())
                .enumerate()
                .filter(|(_, window)| *window == word.as_slice())
                .map(|(at, _)| at)
                .collect::<Vec<_>>();
            if let Some(first) = hits.first() {
                let end = bytes.len().min(first + word.len() + 60);
                println!(
                    "{}\t{path}\t{}",
                    hits.len(),
                    String::from_utf8_lossy(&bytes[*first..end])
                        .replace(|c: char| c.is_control(), ".")
                );
            }
            Ok(())
        },
    )?;
    println!("read {read}");
    Ok(())
}
