// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: writes every capital, spawned slice and level station of the open world as lines.
//! Args: <content dir> <out file>
use nw_content::layout::ContentLayout;
use nw_world::WorldFile;
use nw_world::slice_data::spawned_place;
use std::io::Write;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let world = WorldFile::load(
        &ContentLayout::new(&args[1], "25810808"),
        "newworld_vitaeeterna",
    )?;
    let mut out = std::io::BufWriter::new(std::fs::File::create(&args[2])?);
    for c in &world.capitals {
        writeln!(
            out,
            "C\t{}\t{}\t{}\t{}\t{}\t{:?}\t{:?}\t{}\t{}",
            c.id,
            c.slice_name,
            c.position[0],
            c.position[1],
            c.position[2],
            c.rotation,
            c.scale,
            c.variant_name.as_deref().unwrap_or(""),
            c.slice_asset_id
        )?;
    }
    for s in &world.spawned {
        writeln!(
            out,
            "S\t{}\t{}\t{}\t{}\t{}\t{:?}\t\t{}\t",
            s.id,
            s.slice,
            s.position[0],
            s.position[1],
            s.position[2],
            spawned_place(s.id).map(|p| p.1),
            s.variant
        )?;
    }
    for t in &world.teleporters {
        writeln!(out, "T\t{t:?}")?;
    }
    for s in &world.stations {
        writeln!(out, "K\t{s:?}")?;
    }
    for t in &world.interact_tags {
        writeln!(out, "T\t{:?}\t{:?}", t.owner, t.tags)?;
    }
    Ok(())
}
