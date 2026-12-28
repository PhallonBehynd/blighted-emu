// SPDX-License-Identifier: AGPL-3.0-or-later
//! The week's world boss in the message of the day (local add-on): the
//! game's main menu shows which event of the sim's rotation (`[combat.world_bosses]` of
//! `config/sim.toml`) is up. `edge-http` writes it into the served document and checks once a
//! minute whether a new week began, as often as the client asks for the document. A boss that a
//! game master picks with `!worldboss` does not show here. The calendar is read from the sim's own
//! file, so both always agree.

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use serde_json::Value;

use crate::cms::CmsDocument;
use crate::s3::LiveS3Objects;

/// Time between two looks at the calendar.
const PERIOD: Duration = Duration::from_secs(60);
/// The sim's prefix of settings from the environment.
const SIM_ENV_PREFIX: &str = "NW_SIM_";
const S_PER_WEEK: u64 = 7 * 24 * 3_600;
/// The languages of the document's members besides English, as prefixes.
const LANGUAGES: [&str; 8] = [
    "", "es-ES-", "es-MX-", "fr-FR-", "de-DE-", "pl-PL-", "it-IT-", "pt-BR-",
];
/// One event of the rotation, with the loot only it gives (names of the game's own text; the
/// tables `WorldEvent_OWB_<boss>710` and `725`, `WorldEvent_Crassus_*`, `WorldEvent_Fury_*`).
struct Event {
    name: &'static str,
    /// The rarest items, from the bonus box.
    top: &'static str,
    weapons: &'static str,
    armor: &'static str,
}

/// The events by week: the order of `ROTATION` in the sim's `world_bosses.rs`.
const EVENTS: [Event; 7] = [
    Event {
        name: "Mahantaram the Mammoth",
        top: "Footfall (Greatsword)",
        weapons: "Toothpick (Sword), Razor's Leaf (Rapier), Charon (Spear), Incendior (Blunderbuss), \
                  Dragon's Scale (Kite Shield)",
        armor: "Primal armor and jewelry",
    },
    Event {
        name: "Khepri the Lotus Scarab",
        top: "Beastfang (Rapier)",
        weapons: "Finger of Suetekh (Sword), Arm of Horus (Greatsword), Spear of the Defender (Spear), \
                  Hippopotamidaen Strength (War Hammer), Mayhem Maker (Blunderbuss)",
        armor: "Desert Berserker's (light), Leather Gladiator's (medium) and Grand General's (heavy) \
                armor, Legate's jewelry",
    },
    Event {
        name: "Ifrit the Fire Naga",
        top: "Fire of Battle (Hatchet)",
        weapons: "Strikeback (Greatsword), Rending Flail (Flail), Fire of Life (Life Staff), \
                  Snowmelt (Ice Gauntlet), Brightdark (Void Gauntlet)",
        armor: "Molten armor and jewelry",
    },
    Event {
        name: "Admiral Blackpowder",
        top: "The Hook (Great Axe)",
        weapons: "Thick Powder (Musket), Lighthouse (Fire Staff), Shardshot (Ice Gauntlet), \
                  Bursting Void (Void Gauntlet), Berserking Slayer (Blunderbuss)",
        armor: "Brined armor, Waterlogged jewelry",
    },
    Event {
        name: "Empress Zhou",
        top: "Taiying's Heart (Ice Gauntlet)",
        weapons: "Harbinger Bow, Hatchet, Life Staff, Blunderbuss and Kite Shield",
        armor: "Smyhle armor, Dynasty's Earring, Shipyard's Amulet and Ring",
    },
    Event {
        name: "Legacy of Crassus",
        top: "Golden Legion Pickaxe, Cyclops Decimus and Cyclops Lucanus Statuettes",
        weapons: "Wrath of Decimus (Great Axe), Hoplites Great Blade (Greatsword), Sagittar of \
                  Lucanus (Bow), Vesuvius (Fire Staff)",
        armor: "Decimus heavy armor (chest, gloves), Lucanus medium armor (head, legs, boots)",
    },
    Event {
        name: "Fury of the Spriggan",
        top: "Mountain Shaker (War Hammer), Burnweaver (Musket), Blazing Bush Hook (Spear), \
              Forest's Shadow (Void Gauntlet), Bramblehelm (light head), Trailblazer's Legguards \
              (light legs), Fungalthorn Logging Axe, Spriggan Flame Brazier schematic",
        weapons: "Vineborne weapons and shields",
        armor: "Vineborne armor",
    },
];

/// The sim's settings, as `config/cms` relative to the working directory.
const SIM_CONFIG: &str = "config/sim.toml";

/// The parts of `config/sim.toml` that hold the rotation.
#[derive(Debug, Deserialize)]
struct SimFile {
    combat: SimCombat,
}

#[derive(Debug, Deserialize)]
struct SimCombat {
    world_bosses: Option<BossNewsConfig>,
}

/// The rotation's calendar: `[combat.world_bosses]` of the sim.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct BossNewsConfig {
    enabled: bool,
    /// When the first week of the rotation starts, Unix seconds.
    first_week_unix_s: u64,
}

impl BossNewsConfig {
    /// The calendar in the sim's settings; `None` without that file or with the rotation off.
    pub fn of_the_sim() -> Option<Self> {
        Self::read(Path::new(SIM_CONFIG))
    }

    fn read(path: &Path) -> Option<Self> {
        match nw_common::config::load_config::<SimFile>(path, SIM_ENV_PREFIX) {
            Ok(file) => file.combat.world_bosses.filter(|bosses| bosses.enabled),
            Err(error) => {
                tracing::warn!(%error, "no world boss calendar: the main menu shows no boss");
                None
            }
        }
    }
}

/// The event at `unix_s` and the one a week later.
fn events_at(unix_s: u64, first_week_unix_s: u64) -> (&'static Event, &'static Event) {
    let week = unix_s.saturating_sub(first_week_unix_s) / S_PER_WEEK;
    let at = usize::try_from(week).unwrap_or_default() % EVENTS.len();
    (&EVENTS[at], &EVENTS[(at + 1) % EVENTS.len()])
}

/// `document` with the event of `unix_s` in its global announcement and in each world's.
fn announced(mut document: Value, unix_s: u64, config: BossNewsConfig) -> Value {
    let (now, next) = events_at(unix_s, config.first_week_unix_s);
    let title = format!("World boss this week: {}", now.name);
    let text = format!(
        "Look for the event on your map. It is at one place at a time, and the next place opens \
         30 minutes after a win. All levels can join and earn rewards.\n\
         Special loot (level 65+, major reward):\n\
         - Rarest: {}\n- Weapons: {}\n- Armor: {}\n\
         Next week: {}",
        now.top, now.weapons, now.armor, next.name
    );
    let set = |place: &mut Value, member: &str, value: &str| {
        for language in LANGUAGES {
            place[format!("{language}{member}")] = Value::from(value);
        }
    };
    let global = &mut document["globalAnnouncement"];
    set(global, "title", &title);
    set(global, "description", &text);
    for world in document["worlds"]
        .as_object_mut()
        .into_iter()
        .flat_map(serde_json::Map::values_mut)
    {
        set(world, "announcement", &title);
    }
    document
}

/// Writes the week's event into the served message of the day of `documents`, now and whenever
/// it changes. Runs until the task is dropped.
pub async fn run(config: BossNewsConfig, documents: LiveS3Objects) {
    let mut timer = tokio::time::interval(PERIOD);
    let key = CmsDocument::MessageOfTheDay.key();
    loop {
        timer.tick().await;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        let served = documents.current();
        let Some(document) = served
            .body(&key)
            .and_then(|body| serde_json::from_slice::<Value>(body).ok())
        else {
            continue;
        };
        let changed = announced(document.clone(), now, config);
        if changed != document {
            let (event, _) = events_at(now, config.first_week_unix_s);
            tracing::info!(
                event = event.name,
                "the main menu shows the week's world boss"
            );
            documents.replace(&key, changed.to_string().into_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: BossNewsConfig = BossNewsConfig {
        enabled: true,
        first_week_unix_s: 1_797_937_200,
    };

    #[test]
    fn the_event_changes_each_week_and_starts_over() {
        let at = |weeks: u64| {
            let (now, next) = events_at(
                FIRST.first_week_unix_s + weeks * S_PER_WEEK,
                FIRST.first_week_unix_s,
            );
            (now.name, next.name)
        };
        assert_eq!(at(0), ("Mahantaram the Mammoth", "Khepri the Lotus Scarab"));
        assert_eq!(at(3), ("Admiral Blackpowder", "Empress Zhou"));
        assert_eq!(at(6), ("Fury of the Spriggan", "Mahantaram the Mammoth"));
        assert_eq!(at(7), at(0));
    }

    #[test]
    fn the_document_keeps_its_shape_and_names_the_event_in_every_language() {
        let document: Value = serde_json::from_str(
            r#"{"worlds":{"a":{"announcement":"","warning":"w"}},"globalAnnouncement":{},"worldSets":{"live":{"setName":"PhallonWorld"}}}"#,
        )
        .expect("json");
        let shown = announced(document, FIRST.first_week_unix_s, FIRST);
        assert!(CmsDocument::MessageOfTheDay.has_retail_shape(&shown));
        let title = "World boss this week: Mahantaram the Mammoth";
        assert_eq!(shown["globalAnnouncement"]["title"], title);
        assert_eq!(shown["globalAnnouncement"]["de-DE-title"], title);
        assert_eq!(shown["worlds"]["a"]["announcement"], title);
        let text = shown["globalAnnouncement"]["description"]
            .as_str()
            .expect("text");
        assert!(text.contains("Rarest: Footfall (Greatsword)\n"), "{text}");
        assert!(
            text.ends_with("Next week: Khepri the Lotus Scarab"),
            "{text}"
        );
        assert_eq!(shown["worlds"]["a"]["warning"], "w");
        assert_eq!(shown["worldSets"]["live"]["setName"], "PhallonWorld");
        let again = announced(shown.clone(), FIRST.first_week_unix_s + 5, FIRST);
        assert_eq!(again, shown, "nothing to replace in the same week");
    }

    #[test]
    fn the_calendar_comes_from_the_committed_sim_settings() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../config/sim.toml");
        assert_eq!(BossNewsConfig::read(&path), Some(FIRST));
        assert_eq!(BossNewsConfig::read(Path::new("no/such/file.toml")), None);
    }
}
