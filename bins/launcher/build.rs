// SPDX-License-Identifier: GPL-3.0-or-later
//! Tauri's build step: reads `tauri.conf.json`, puts the icon into the Windows program file and
//! makes the permission of each command that `capabilities/default.json` grants the page.

/// The commands of `src/commands.rs`, in the order `main.rs` registers them.
const COMMANDS: [&str; 20] = [
    "view",
    "connect",
    "rename_server",
    "remove_server",
    "log_in",
    "recover",
    "new_recovery_code",
    "recovery_code_saved",
    "discord_log_in",
    "play",
    "log_out",
    "set_options",
    "find_paths",
    "set_theme",
    "open_link",
    "open_database",
    "news_view",
    "news_picture",
    "update_view",
    "install_update",
];

/// The gzip file of the game pack to build in (`src/charm_pack.rs`); not set: none.
const PACK_ENV: &str = "NW_LAUNCHER_BUILT_IN_PACK";

/// Copies the game pack to where `src/charm_pack.rs` includes it.
fn build_in_pack() {
    println!("cargo:rerun-if-env-changed={PACK_ENV}");
    let pack = match std::env::var(PACK_ENV) {
        Ok(path) if !path.is_empty() => {
            println!("cargo:rerun-if-changed={path}");
            std::fs::read(&path).unwrap_or_else(|error| panic!("{PACK_ENV} {path}: {error}"))
        }
        _ => Vec::new(),
    };
    let out = std::env::var_os("OUT_DIR").expect("OUT_DIR");
    std::fs::write(std::path::Path::new(&out).join("charm-pack.gz"), pack).expect("the pack");
}

fn main() {
    build_in_pack();
    let attributes = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(&COMMANDS));
    if let Err(error) = tauri_build::try_build(attributes) {
        panic!("the launcher's Tauri build step failed: {error:#}");
    }
}
