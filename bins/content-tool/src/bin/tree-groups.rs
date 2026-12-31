// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: what the regions' distributions place near points, and the slices with more than
//! one gatherable. Args: <game dir> [x y]...
use content_tool::distribution::{parse_distribution, region_origin};
use content_tool::error::ToolError;
use content_tool::source::GameSource;
use std::collections::BTreeMap;
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let source = GameSource::open(Path::new(&args[0]))?;
    let places: Vec<(f32, f32)> = args[1..]
        .chunks(2)
        .map(|p| (p[0].parse().unwrap(), p[1].parse().unwrap()))
        .collect();
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    source.for_each_entry(
        |path| path.contains("newworld_vitaeeterna") && path.ends_with("region.distribution"),
        |path, bytes| {
            let region = path.rsplit('/').nth(1).unwrap_or_default();
            let Some(origin) = region_origin(region) else {
                println!("no origin {path}");
                return Ok::<(), ToolError>(());
            };
            let Ok(distribution) = parse_distribution(&bytes) else {
                println!("unread {path}");
                return Ok(());
            };
            for row in &distribution.rows {
                let name = &distribution.slices[usize::from(row.slice)];
                *kinds.entry(name.clone()).or_default() += 1;
                let (x, y) = (origin[0] + row.at[0], origin[1] + row.at[1]);
                for (px, py) in &places {
                    let far = (x - px).hypot(y - py);
                    if far < 14.0 && name.contains("tree") {
                        println!(
                            "{px} {py}: {far:.1} m {name} at {x:.2} {y:.2} scale {}",
                            row.scale
                        );
                    }
                }
            }
            Ok(())
        },
    )?;
    for (name, count) in kinds {
        println!("K {count} {name}");
    }
    Ok(())
}
