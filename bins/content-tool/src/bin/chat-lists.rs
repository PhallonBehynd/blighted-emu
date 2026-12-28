// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: writes the chat filter's word lists of the game's paks to a folder, so a server
//! machine needs no game copy. Args: <game dir> <out dir>
use nw_formats::pak::{PakArchive, find_paks};
use nw_oodle::KrakenDecompressor;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let mut found = 0;
    for pak in find_paks(args[1].as_ref())? {
        let mut archive = PakArchive::open(&pak)?;
        for entry in archive.entries()? {
            let path = entry.path.to_lowercase().replace('\\', "/");
            if path.starts_with("dictionary/") && path.ends_with("/profanity.csv") {
                let out = std::path::Path::new(&args[2]).join(&path);
                std::fs::create_dir_all(out.parent().ok_or("no folder")?)?;
                std::fs::write(out, archive.read(&entry, &KrakenDecompressor)?)?;
                found += 1;
            }
        }
    }
    println!("{found} lists");
    Ok(())
}
