// SPDX-License-Identifier: GPL-3.0-or-later
//! Finds the paths the launch options need on this PC: the Steam install, its libraries, the
//! patched game copy and the installed Proton builds. The options window offers what it finds;
//! the player can still type any path.

use std::path::{Path, PathBuf};

use crate::game::PATCHED_EXE_NAME;
use crate::patch_client::OFFICIAL_EXE_NAME;

/// Steam's library list, under the Steam install.
const LIBRARY_LIST: [&str; 2] = ["steamapps", "libraryfolders.vdf"];
/// The key of a library folder in the library list.
const LIBRARY_PATH_KEY: &str = "\"path\"";
/// Folder of installed games in a library.
const GAMES_DIR: [&str; 2] = ["steamapps", "common"];
/// The game folder in a library, and its executable folder.
const GAME_DIR: &str = "New World";
const GAME_BIN_DIR: &str = "Bin64";
/// Folder of community Proton builds (for example GE-Proton) under the Steam install.
const COMPAT_TOOLS_DIR: &str = "compatibilitytools.d";
/// The Proton program in a Proton build folder.
const PROTON_PROGRAM: &str = "proton";
/// The quote and escape characters of Steam's text format.
const VDF_QUOTE: char = '"';
const VDF_ESCAPED_BACKSLASH: &str = "\\\\";
const BACKSLASH: &str = "\\";

/// Home folder variable, and the Steam install folders under it (native, old link, Flatpak).
#[cfg(not(windows))]
const HOME_ENV: &str = "HOME";
#[cfg(not(windows))]
const STEAM_HOME_DIRS: [&str; 4] = [
    ".local/share/Steam",
    ".steam/steam",
    ".steam/debian-installation",
    ".var/app/com.valvesoftware.Steam/data/Steam",
];
/// Program files variable on Windows, and the Steam folder under it.
#[cfg(windows)]
const PROGRAM_FILES_ENV: &str = "ProgramFiles(x86)";
#[cfg(windows)]
const STEAM_PROGRAM_DIR: &str = "Steam";

/// One Proton build found on this PC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtonBuild {
    /// The build folder name, for example `GE-Proton10-12`.
    pub name: String,
    /// The `proton` program.
    pub program: PathBuf,
}

/// What a scan of this PC found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// The first Steam install folder that has a library list.
    pub steam_install: Option<PathBuf>,
    /// The patched game copy in a Steam library.
    pub game_exe: Option<PathBuf>,
    /// The Proton builds, by name.
    pub protons: Vec<ProtonBuild>,
}

/// The value of `SteamPath` in the output of `reg query`.
#[cfg(any(windows, test))]
fn steam_path_value(output: &str) -> Option<PathBuf> {
    output.lines().find_map(|line| {
        let value = line.trim().strip_prefix("SteamPath")?.trim_start();
        let path = value.strip_prefix("REG_SZ")?.trim();
        (!path.is_empty()).then(|| PathBuf::from(path))
    })
}

/// The Steam folder that Steam itself wrote into the Windows registry, wherever it is installed.
fn registry_steam_install() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        /// No console window opens for the query.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let output = std::process::Command::new("reg")
            .args(["query", r"HKCU\Software\Valve\Steam", "/v", "SteamPath"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()?;
        steam_path_value(&String::from_utf8_lossy(&output.stdout))
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// The Steam install folders to try, in order, from environment variables.
pub fn steam_install_candidates(lookup: impl Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    #[cfg(not(windows))]
    {
        lookup(HOME_ENV)
            .filter(|home| !home.is_empty())
            .map(|home| {
                STEAM_HOME_DIRS
                    .iter()
                    .map(|dir| Path::new(&home).join(dir))
                    .collect()
            })
            .unwrap_or_default()
    }
    #[cfg(windows)]
    {
        lookup(PROGRAM_FILES_ENV)
            .filter(|dir| !dir.is_empty())
            .map(|dir| vec![Path::new(&dir).join(STEAM_PROGRAM_DIR)])
            .unwrap_or_default()
    }
}

fn library_list(steam_install: &Path) -> PathBuf {
    LIBRARY_LIST
        .iter()
        .fold(steam_install.to_path_buf(), |path, part| path.join(part))
}

/// The library folders named in the text of Steam's `libraryfolders.vdf`.
pub fn parse_library_paths(text: &str) -> Vec<PathBuf> {
    text.lines()
        .filter_map(|line| line.trim().strip_prefix(LIBRARY_PATH_KEY))
        .filter_map(|rest| {
            let value = rest
                .trim()
                .strip_prefix(VDF_QUOTE)?
                .strip_suffix(VDF_QUOTE)?;
            Some(PathBuf::from(
                value.replace(VDF_ESCAPED_BACKSLASH, BACKSLASH),
            ))
        })
        .collect()
}

/// The Steam libraries: the install folder itself, then each folder of its library list.
pub fn library_folders(steam_install: &Path) -> Vec<PathBuf> {
    let mut folders = vec![steam_install.to_path_buf()];
    if let Ok(text) = std::fs::read_to_string(library_list(steam_install)) {
        for folder in parse_library_paths(&text) {
            if !folders.contains(&folder) {
                folders.push(folder);
            }
        }
    }
    folders
}

/// The patched game copy's path inside a library.
pub fn game_exe_in(library: &Path) -> PathBuf {
    GAMES_DIR
        .iter()
        .fold(library.to_path_buf(), |path, part| path.join(part))
        .join(GAME_DIR)
        .join(GAME_BIN_DIR)
        .join(PATCHED_EXE_NAME)
}

/// The patched game copy's path for what the player gave as the game: the path itself when the
/// official program is beside it, else the one in the `Bin64` folder that `given` names, holds or
/// stands beside (the game folder, `Bin64`, `NewWorldLauncher.exe`; seen 2026-12-25 on Ubuntu).
/// `given` as it is when none of them has the official program.
pub fn settled_game_exe(given: &str) -> String {
    let given = given.trim();
    let path = Path::new(given);
    if given.is_empty() || path.with_file_name(OFFICIAL_EXE_NAME).is_file() {
        // The official program itself, or another program beside it: the copy goes there.
        return if path
            .file_name()
            .is_some_and(|name| name != PATCHED_EXE_NAME)
        {
            path.with_file_name(PATCHED_EXE_NAME).display().to_string()
        } else {
            given.to_owned()
        };
    }
    [
        Some(path.to_path_buf()),
        Some(path.join(GAME_BIN_DIR)),
        path.parent().map(|parent| parent.join(GAME_BIN_DIR)),
    ]
    .into_iter()
    .flatten()
    .find(|dir| dir.join(OFFICIAL_EXE_NAME).is_file())
    .map_or_else(
        || given.to_owned(),
        |dir| dir.join(PATCHED_EXE_NAME).display().to_string(),
    )
}

/// The Proton builds in the sub-folders of `dir` that hold a `proton` program.
fn protons_in(dir: &Path) -> Vec<ProtonBuild> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let program = entry.path().join(PROTON_PROGRAM);
            program.is_file().then(|| ProtonBuild {
                name: entry.file_name().to_string_lossy().into_owned(),
                program,
            })
        })
        .collect()
}

/// The Proton builds of the Steam install and its libraries, sorted by name.
pub fn proton_builds(steam_install: &Path, libraries: &[PathBuf]) -> Vec<ProtonBuild> {
    let mut builds = protons_in(&steam_install.join(COMPAT_TOOLS_DIR));
    for library in libraries {
        let games = GAMES_DIR
            .iter()
            .fold(library.clone(), |path, part| path.join(part));
        builds.extend(protons_in(&games));
    }
    builds.sort_by(|a, b| a.name.cmp(&b.name));
    builds.dedup_by(|a, b| a.program == b.program);
    builds
}

/// Scans this PC: the first Steam install with a library list, its libraries, the patched game
/// copy and the Proton builds.
pub fn scan(lookup: impl Fn(&str) -> Option<String>) -> Found {
    let Some(steam_install) = registry_steam_install()
        .into_iter()
        .chain(steam_install_candidates(lookup))
        .find(|candidate| library_list(candidate).is_file())
    else {
        return Found::default();
    };
    let libraries = library_folders(&steam_install);
    let game_exe = libraries
        .iter()
        .map(|library| game_exe_in(library))
        // On a PC that never ran this launcher only the official program is there; the launcher
        // makes the patched copy beside it before the first play.
        .find(|exe| exe.is_file() || exe.with_file_name(OFFICIAL_EXE_NAME).is_file());
    let protons = proton_builds(&steam_install, &libraries);
    Found {
        steam_install: Some(steam_install),
        game_exe,
        protons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_registry_answer_gives_the_steam_folder() {
        let output = "\r\nHKEY_CURRENT_USER\\Software\\Valve\\Steam\r\n    SteamPath    REG_SZ    d:/my games/steam\r\n\r\n";
        assert_eq!(
            steam_path_value(output),
            Some(PathBuf::from("d:/my games/steam"))
        );
        assert_eq!(steam_path_value("ERROR: not found"), None);
    }

    #[test]
    fn a_game_folder_or_another_program_leads_to_the_copy_in_bin64() {
        let dir = tempfile::tempdir().expect("folder");
        let game = dir.path().join("New World");
        let bin = game.join(GAME_BIN_DIR);
        std::fs::create_dir_all(&bin).expect("Bin64");
        std::fs::write(bin.join(OFFICIAL_EXE_NAME), b"x").expect("official");
        let copy = bin.join(PATCHED_EXE_NAME).display().to_string();
        for given in [
            game.clone(),
            bin.clone(),
            bin.join(OFFICIAL_EXE_NAME),
            bin.join(PATCHED_EXE_NAME),
            game.join("NewWorldLauncher.exe"),
            game.join(OFFICIAL_EXE_NAME),
        ] {
            assert_eq!(
                settled_game_exe(&given.display().to_string()),
                copy,
                "{given:?}"
            );
        }
        assert_eq!(settled_game_exe(&format!("{}/", game.display())), copy);
        assert_eq!(settled_game_exe(""), "");
        assert_eq!(settled_game_exe("/nowhere/x.exe"), "/nowhere/x.exe");
    }

    #[test]
    fn library_paths_are_read_from_the_library_list() {
        let text = r#"
"libraryfolders"
{
	"0"
	{
		"path"		"/home/p/.local/share/Steam"
		"label"		""
	}
	"1"
	{
		"path"		"D:\\SteamLibrary"
	}
}
"#;
        assert_eq!(
            parse_library_paths(text),
            [
                PathBuf::from("/home/p/.local/share/Steam"),
                PathBuf::from("D:\\SteamLibrary")
            ]
        );
    }

    #[test]
    fn a_scan_finds_the_libraries_the_game_and_the_proton_builds() {
        let root = tempfile::tempdir().expect("dir");
        let steam = root.path().join("Steam");
        let library = root.path().join("Library");
        let list = library_list(&steam);
        std::fs::create_dir_all(list.parent().expect("parent")).expect("steamapps");
        std::fs::write(&list, format!("\"path\"\t\t\"{}\"\n", library.display()))
            .expect("library list");
        let exe = game_exe_in(&library);
        std::fs::create_dir_all(exe.parent().expect("parent")).expect("game");
        std::fs::write(&exe, "").expect("exe");
        let ge = steam.join(COMPAT_TOOLS_DIR).join("GE-Proton10-12");
        let valve = library.join("steamapps/common/Proton 10.0");
        let runtime = library.join("steamapps/common/Proton EasyAntiCheat Runtime");
        for dir in [&ge, &valve, &runtime] {
            std::fs::create_dir_all(dir).expect("tool dir");
        }
        for dir in [&ge, &valve] {
            std::fs::write(dir.join(PROTON_PROGRAM), "").expect("proton");
        }

        assert_eq!(library_folders(&steam), [steam.clone(), library.clone()]);
        let builds = proton_builds(&steam, &library_folders(&steam));
        assert_eq!(
            builds,
            [
                ProtonBuild {
                    name: "GE-Proton10-12".to_owned(),
                    program: ge.join(PROTON_PROGRAM),
                },
                ProtonBuild {
                    name: "Proton 10.0".to_owned(),
                    program: valve.join(PROTON_PROGRAM),
                },
            ]
        );
        #[cfg(not(windows))]
        {
            let home = root.path().to_string_lossy().into_owned();
            let native = root.path().join(STEAM_HOME_DIRS[0]);
            std::fs::create_dir_all(native.parent().expect("parent")).expect("share");
            std::fs::rename(&steam, &native).expect("move steam");
            let found = scan(|name| (name == HOME_ENV).then(|| home.clone()));
            assert_eq!(found.steam_install, Some(native));
            assert_eq!(found.game_exe, Some(exe.clone()));
            // A PC that never ran the launcher has only the official program.
            std::fs::remove_file(&exe).expect("remove the patched copy");
            let scan_home = || scan(|name| (name == HOME_ENV).then(|| home.clone())).game_exe;
            assert_eq!(scan_home(), None);
            std::fs::write(exe.with_file_name(OFFICIAL_EXE_NAME), "").expect("official");
            assert_eq!(scan_home(), Some(exe));
            assert_eq!(found.protons.len(), builds.len());
        }
    }

    #[test]
    fn no_steam_install_finds_nothing() {
        assert_eq!(scan(|_| None), Found::default());
    }
}
