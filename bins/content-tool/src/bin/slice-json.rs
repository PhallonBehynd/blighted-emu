// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: writes the whole element tree of chosen slices, one JSON line a slice:
//! {"path", "asset", "sub_id", "tree": [name crc, type id, value hex, [children]]}.
//! Args: <game dir> <list file> <out file>. A list line is a slice path, a folder that ends in
//! `/`, or the 32 hex digits of an asset id. With `--paths` as the list: every slice path of the
//! catalog with its asset and sub id.
use content_tool::error::ToolError;
use content_tool::source::GameSource;
use nw_formats::asset_catalog::{ASSET_CATALOG_ENTRY, slice_assets_in};
use nw_formats::azcs::{decode_azcs, is_azcs};
use nw_formats::objectstream::{Element, parse_object_stream};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::Path;

fn tree(element: &Element) -> Value {
    json!([
        element.name_crc.map(|crc| format!("{crc:08x}")),
        hex::encode(&element.type_id[..4]),
        hex::encode(&element.value),
        element.children.iter().map(tree).collect::<Vec<_>>()
    ])
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let source = GameSource::open(Path::new(&args[1]))?;
    let mut catalog = Vec::new();
    source.for_each_entry_read(
        |path| path == ASSET_CATALOG_ENTRY,
        |_, bytes| {
            catalog = bytes.unwrap_or_default();
            Ok::<(), ToolError>(())
        },
    )?;
    let assets: HashMap<String, (String, u32)> = slice_assets_in(&catalog, "slices/")?
        .into_iter()
        .map(|(path, (asset, sub_id))| (path, (hex::encode(asset), sub_id)))
        .collect();
    if args[2] == "--paths" {
        let mut rows: Vec<String> = assets
            .iter()
            .map(|(path, (asset, sub_id))| format!("{path}\t{asset}\t{sub_id}\n"))
            .collect();
        rows.sort();
        std::fs::write(&args[3], rows.concat())?;
        return Ok(());
    }
    let text = std::fs::read_to_string(&args[2])?;
    let lines: HashSet<String> = text
        .lines()
        .map(|line| line.trim().to_lowercase())
        .filter(|line| !line.is_empty())
        .collect();
    let folders: Vec<&String> = lines.iter().filter(|line| line.ends_with('/')).collect();
    let wanted = |path: &str| {
        path.ends_with(".dynamicslice")
            && (lines.contains(path)
                || folders
                    .iter()
                    .any(|folder| path.starts_with(folder.as_str()))
                || assets
                    .get(path)
                    .is_some_and(|(asset, _)| lines.contains(asset)))
    };
    let mut out = std::io::BufWriter::new(std::fs::File::create(&args[3])?);
    let mut count = 0;
    source.for_each_entry_read(|path| wanted(path), |path, bytes| {
        let Ok(bytes) = bytes else { println!("unread {path}"); return Ok::<(), ToolError>(()) };
        let bytes = if is_azcs(&bytes) { decode_azcs(&bytes).unwrap_or_default() } else { bytes };
        let Ok(root) = parse_object_stream(&bytes) else { println!("no parse {path}"); return Ok(()) };
        let row = json!({"path": path, "asset": assets.get(path).map(|asset| &asset.0), "sub_id": assets.get(path).map(|asset| asset.1), "tree": tree(&root)});
        if writeln!(out, "{row}").is_err() { println!("no write {path}"); }
        count += 1;
        Ok(())
    })?;
    out.flush()?;
    println!("{count} slices");
    Ok(())
}
