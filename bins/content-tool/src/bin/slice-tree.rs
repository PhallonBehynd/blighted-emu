// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: prints the entities of a slice whose data holds a word, as a tree.
//! Args: <game dir> <slice path> <word> <max entities>
use content_tool::error::ToolError;
use content_tool::source::GameSource;
use nw_formats::azcs::{decode_azcs, is_azcs};
use nw_formats::objectstream::{Element, lowercase_crc32, parse_object_stream};
use std::path::Path;

fn holds(element: &Element, word: &[u8]) -> bool {
    element
        .value
        .to_ascii_lowercase()
        .windows(word.len())
        .any(|part| part == word)
        || element.children.iter().any(|child| holds(child, word))
}
fn show(element: &Element, depth: usize) {
    let text: String = String::from_utf8_lossy(&element.value)
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() || c == ' ' {
                c
            } else {
                '.'
            }
        })
        .take(110)
        .collect();
    println!(
        "{}{:08x} type={} len={} hex={} {}",
        "  ".repeat(depth),
        element.name_crc.unwrap_or(0),
        &hex::encode(element.type_id)[..8],
        element.value.len(),
        hex::encode(&element.value[..element.value.len().min(48)]),
        text
    );
    for child in &element.children {
        show(child, depth + 1);
    }
}
fn entities<'a>(element: &'a Element, components: u32, found: &mut Vec<&'a Element>) {
    if element
        .children
        .iter()
        .any(|child| child.name_crc == Some(components))
    {
        found.push(element);
        return;
    }
    for child in &element.children {
        entities(child, components, found);
    }
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let source = GameSource::open(Path::new(&args[1]))?;
    let word = args[3].to_lowercase().into_bytes();
    let most: usize = args[4].parse()?;
    source.for_each_entry_read(
        |path| path.to_lowercase() == args[2],
        |path, bytes| {
            let Ok(bytes) = bytes else {
                return Ok::<(), ToolError>(());
            };
            let bytes = if is_azcs(&bytes) {
                decode_azcs(&bytes).unwrap_or_default()
            } else {
                bytes
            };
            let Ok(root) = parse_object_stream(&bytes) else {
                println!("no parse");
                return Ok(());
            };
            let mut all = Vec::new();
            entities(&root, lowercase_crc32("Components"), &mut all);
            println!(
                "{path}: {} entities, {} hold the word",
                all.len(),
                all.iter().filter(|e| holds(e, &word)).count()
            );
            for entity in all.iter().filter(|e| holds(e, &word)).take(most) {
                println!("-----");
                show(entity, 0);
            }
            Ok(())
        },
    )?;
    Ok(())
}
