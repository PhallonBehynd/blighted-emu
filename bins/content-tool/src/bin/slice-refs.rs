// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: the printable texts of slices, and the paths of asset ids.
//! Args: <game dir> <asset id prefix,...> <slice path>...
use content_tool::error::ToolError;
use content_tool::source::GameSource;
use nw_formats::asset_catalog::{ASSET_CATALOG_ENTRY, slice_assets_in};
use nw_formats::azcs::{decode_azcs, is_azcs};
use nw_formats::objectstream::{Element, lowercase_crc32, parse_object_stream};
use std::path::Path;

fn show(element: &Element, depth: usize, entity: &mut String) {
    if element.name_crc == Some(lowercase_crc32("Name")) && element.value.len() > 2 {
        *entity = String::from_utf8_lossy(&element.value).into_owned();
        println!("  [{entity}]");
    }
    let text: String = element
        .value
        .iter()
        .map(|b| {
            if b.is_ascii_graphic() || *b == b' ' {
                char::from(*b)
            } else {
                '\n'
            }
        })
        .collect();
    for part in text
        .split('\n')
        .filter(|part| part.len() > 5 && element.name_crc != Some(lowercase_crc32("Name")))
    {
        println!(
            "      {:08x} {} {part}",
            element.name_crc.unwrap_or(0),
            &hex::encode(element.type_id)[..8]
        );
    }
    for child in &element.children {
        show(child, depth + 1, entity);
    }
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let source = GameSource::open(Path::new(&args[1]))?;
    let mut catalog = Vec::new();
    source.for_each_entry_read(
        |path| path == ASSET_CATALOG_ENTRY || args[3..].iter().any(|want| want == path),
        |path, bytes| {
            let Ok(bytes) = bytes else {
                return Ok::<(), ToolError>(());
            };
            if path == ASSET_CATALOG_ENTRY {
                catalog = bytes;
                return Ok(());
            }
            let bytes = if is_azcs(&bytes) {
                decode_azcs(&bytes).unwrap_or_default()
            } else {
                bytes
            };
            println!("=== {path} {} bytes", bytes.len());
            if let Ok(root) = parse_object_stream(&bytes) {
                show(&root, 0, &mut String::new());
            }
            Ok(())
        },
    )?;
    for (path, (asset, _)) in slice_assets_in(&catalog, "slices/")? {
        let id = hex::encode(asset);
        if args[2].split(',').any(|want| id.starts_with(want))
            || path.starts_with("slices/structures/settlements/station")
                && !path.contains("/stations/")
        {
            println!("ASSET {id} {path}");
        }
    }
    Ok(())
}
