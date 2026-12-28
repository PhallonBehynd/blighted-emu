// SPDX-License-Identifier: GPL-3.0-or-later
//! Puts the server's own game pack (new charms: their names, recipes, tables and pictures) into the
//! game's `assets` folder before a play and takes it out when the game has closed, so the official
//! game in the same folder never loads it.
//!
//! The pack is built into the launcher: `build.rs` copies the gzip file named by
//! `NW_LAUNCHER_BUILT_IN_PACK` into the program. A launcher built without it changes nothing.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;
use nw_formats::pak::ASSETS_DIR;

/// The built-in pack, gzip; empty without one.
const PACK: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/charm-pack.gz"));
/// The names it goes by. The game reads the paks of the folder by name, and which of two paks with
/// one entry wins is not known: it is there first and last.
const PACK_NAMES: [&str; 2] = ["AAPhallonCharms.pak", "zzPhallonCharms.pak"];

/// The `assets` folder of the game whose patched copy in `Bin64` is `patched_exe`.
fn assets_of(patched_exe: &Path) -> PathBuf {
    patched_exe
        .parent()
        .and_then(Path::parent)
        .map_or_else(|| PathBuf::from(ASSETS_DIR), |game| game.join(ASSETS_DIR))
}

/// Puts the pack into the game of `patched_exe`; a file that is already right stays.
///
/// # Errors
///
/// The folder cannot be written (a full disk, no permission).
pub fn put_in(patched_exe: &Path) -> io::Result<()> {
    put_pack_in(PACK, &assets_of(patched_exe))
}

fn put_pack_in(pack: &[u8], assets: &Path) -> io::Result<()> {
    if pack.is_empty() {
        return Ok(());
    }
    let mut content = Vec::new();
    GzDecoder::new(pack).read_to_end(&mut content)?;
    for name in PACK_NAMES {
        let path = assets.join(name);
        if fs::read(&path).is_ok_and(|held| held == content) {
            continue;
        }
        // A half written pack must never have the name the game reads.
        let part = assets.join(format!("{name}.part"));
        fs::write(&part, &content)?;
        fs::rename(&part, &path)?;
    }
    Ok(())
}

/// Takes the pack out of the game of `patched_exe`. A file that stays (the game still holds it) is
/// taken out after the next play.
pub fn take_out(patched_exe: &Path) {
    let assets = assets_of(patched_exe);
    for name in PACK_NAMES {
        let path = assets.join(name);
        if let Err(error) = fs::remove_file(&path)
            && error.kind() != io::ErrorKind::NotFound
        {
            eprintln!("charm pack: {} stays: {error}", path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::Compression;
    use flate2::write::GzEncoder;

    use super::*;

    #[test]
    fn the_pack_goes_in_replaces_an_old_one_and_comes_out_alone() {
        let game = tempfile::tempdir().expect("folder");
        let exe = game.path().join("Bin64/PhallonWorld.exe");
        let assets = game.path().join(ASSETS_DIR);
        fs::create_dir_all(&assets).expect("assets");
        let official = assets.join("DataStrm-part3.pak");
        fs::write(&official, "official").expect("official");
        assert_eq!(assets_of(&exe), assets);
        let mut gzip = GzEncoder::new(Vec::new(), Compression::fast());
        gzip.write_all(b"charms").expect("gzip");
        let pack = gzip.finish().expect("gzip");
        fs::write(assets.join(PACK_NAMES[0]), "older").expect("older");
        put_pack_in(&pack, &assets).expect("in");
        put_pack_in(&pack, &assets).expect("in again");
        for name in PACK_NAMES {
            assert_eq!(fs::read(assets.join(name)).expect("pack"), b"charms");
        }
        take_out(&exe);
        take_out(&exe);
        let left: Vec<_> = fs::read_dir(&assets)
            .expect("assets")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        assert_eq!(left, ["DataStrm-part3.pak"]);
        put_pack_in(&[], &assets).expect("nothing built in");
        assert_eq!(fs::read_dir(&assets).expect("assets").count(), 1);
    }
}
