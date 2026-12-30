// SPDX-License-Identifier: GPL-3.0-or-later
//! The server a launcher package is made for. A community can build the launcher with its server
//! already filled in: set these environment variables at build time. A normal build has none of
//! them and works as before.
//!
//! - `NW_LAUNCHER_BUILT_IN_SERVER`: the server address, as a player would type it;
//! - `NW_LAUNCHER_BUILT_IN_NAME`: the name the saved server gets;
//! - `NW_LAUNCHER_BUILT_IN_INVITE`: the invitation code sent with a new account;
//! - `NW_LAUNCHER_BUILT_IN_NEWS`: the news feed shown when the server names none;
//! - `NW_LAUNCHER_BUILT_IN_REPORTS`: the page where players report a problem; the launcher shows
//!   a button that opens it in the browser;
//! - `NW_LAUNCHER_BUILT_IN_DATABASE`: the community's item database, with a button of its own;
//! - `NW_LAUNCHER_BUILT_IN_VERSION`: the version the launcher shows, as in its package;
//! - `NW_LAUNCHER_BUILT_IN_UPDATES`: set when the package's `tauri.conf.json` names the
//!   community's own update address and key.
//!
//! Without the last one such a package does not look for updates: the public release has no
//! built-in server and would replace it.

use crate::settings::{ServerProfile, Settings, same_server};

/// The address of the built-in server.
pub const SERVER: Option<&str> = option_env!("NW_LAUNCHER_BUILT_IN_SERVER");
/// The name of the built-in server.
pub const NAME: Option<&str> = option_env!("NW_LAUNCHER_BUILT_IN_NAME");
/// The invitation code of the built-in server.
pub const INVITE_CODE: Option<&str> = option_env!("NW_LAUNCHER_BUILT_IN_INVITE");
/// The news feed of the built-in server.
pub const NEWS: Option<&str> = option_env!("NW_LAUNCHER_BUILT_IN_NEWS");
/// The page where players report a problem.
pub const REPORTS: Option<&str> = option_env!("NW_LAUNCHER_BUILT_IN_REPORTS");
/// The community's item database.
pub const DATABASE: Option<&str> = option_env!("NW_LAUNCHER_BUILT_IN_DATABASE");
/// The version of the package.
pub const VERSION: Option<&str> = option_env!("NW_LAUNCHER_BUILT_IN_VERSION");
/// Whether the package has an update address of its own.
pub const UPDATES: Option<&str> = option_env!("NW_LAUNCHER_BUILT_IN_UPDATES");

/// Saves the built-in server in `settings` when it is missing, and selects it when no server is
/// selected, so the launcher connects to it at the first start.
pub fn add_server(settings: &mut Settings, server: Option<&str>, name: Option<&str>) {
    let Some(server) = server else { return };
    if !settings
        .profiles
        .iter()
        .any(|profile| same_server(&profile.server, server))
    {
        settings.profiles.push(ServerProfile {
            name: name.unwrap_or(server).to_owned(),
            server: server.to_owned(),
            launcher_token: None,
        });
    }
    if settings.selected_profile().is_none() {
        settings.selected = Some(server.to_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: &str = "play.example.org";

    #[test]
    fn the_first_start_has_the_built_in_server_selected() {
        let mut settings = Settings::default();
        add_server(&mut settings, Some(HOME), Some("Home"));
        add_server(&mut settings, Some(HOME), Some("Home"));
        assert_eq!(settings.profiles.len(), 1);
        let selected = settings.selected_profile().expect("selected");
        assert_eq!(
            (selected.name.as_str(), selected.server.as_str()),
            ("Home", HOME)
        );
    }

    #[test]
    fn a_login_and_another_selected_server_are_kept() {
        let mut settings = Settings::default();
        settings.connected(HOME, "Mine");
        settings.set_token(Some("token".to_owned()));
        settings.connected("other.example.org", "Other");
        add_server(&mut settings, Some(HOME), Some("Home"));
        assert_eq!(settings.selected.as_deref(), Some("other.example.org"));
        assert_eq!(settings.profiles.len(), 2);
        assert_eq!(
            settings.profiles[0].launcher_token.as_deref(),
            Some("token")
        );
    }

    #[test]
    fn a_normal_build_changes_nothing() {
        let mut settings = Settings::default();
        add_server(&mut settings, None, None);
        assert_eq!(settings, Settings::default());
    }
}
