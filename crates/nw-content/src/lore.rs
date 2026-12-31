// SPDX-License-Identifier: AGPL-3.0-or-later
//! The lore notes (`LoreData`): the title an interaction names and the achievement a note sets
//! once it is in the journal.

use std::collections::HashMap;

use nw_formats::objectstream::lowercase_crc32;

use crate::Tables;

/// Starts a localized name, such as the title of a note.
const LOCALIZED_MARK: char = '@';
/// Starts the achievement of a note whose row names none; the rest is its [`plain_title`]
/// (Inferred: the client names `@00_Aeternum_Title_31_01`, the ship's manifest task of Lessons of
/// a Pirate's Life waits for `Lore_unlock_00_Aeternum_Title_31_01`, and every `Lore_unlock_`
/// achievement has the game event `Read_LoreItem`).
const LORE_ACHIEVEMENT_PREFIX: &str = "Lore_unlock_";

/// `title` without the localized mark `@` that `LoreData` and the client start it with.
pub fn plain_title(title: &str) -> &str {
    title.trim_start_matches(LOCALIZED_MARK)
}

/// One lore note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoreNote {
    /// The CRC-32 of the lowercase `LoreID`, as the lore points of a level name it.
    pub id: u32,
    /// `Title` as the row has it: the name the interaction with the note carries.
    pub name: String,
    /// The [`plain_title`] of the name, in the case of the row.
    pub title: String,
    /// The achievement a read sets: `AchievementId` (Observed, bundle 25810808: the plaque
    /// `@99A_MSQ_SoulwardenIntro_Title_01_01` names `Lore_unlock_99A_MSQ_SoulwardenIntro_01_01`,
    /// the achievement `99A_MSQ_01_LearnSoulwardens` waits for), or `Lore_unlock_` and the
    /// title when the row names none.
    pub achievement: String,
}

impl LoreNote {
    /// The note `lore_id` of the name `name`, whose row names the achievement `achievement`
    /// (`None` or blank: none).
    pub fn of(lore_id: &str, name: &str, achievement: Option<&str>) -> Self {
        let title = plain_title(name);
        let achievement = achievement.map(str::trim).filter(|id| !id.is_empty());
        Self {
            id: lowercase_crc32(lore_id),
            name: name.to_owned(),
            title: title.to_owned(),
            achievement: achievement.map_or_else(
                || format!("{LORE_ACHIEVEMENT_PREFIX}{title}"),
                str::to_owned,
            ),
        }
    }
}

/// The notes of `tables`.
pub fn notes(tables: &Tables) -> impl Iterator<Item = LoreNote> {
    tables
        .lore_data
        .iter()
        .flat_map(|table| &table.rows)
        .map(|row| LoreNote::of(&row.lore_id, &row.title, row.achievement_id.as_deref()))
}

/// `Type` of a lore row that is a page (the others are topics and chapters).
const PAGE_TYPE: &str = "Default";
/// How many parents a page has at most: its chapter and its topic (bundle 25810808), with room.
const PARENTS_MAX: usize = 8;

/// The achievements of the pages below each lore row without a parent (a topic), by its
/// `LoreID` in lowercase.
pub fn pages_by_topic(tables: &Tables) -> HashMap<String, Vec<String>> {
    let rows = || tables.lore_data.iter().flat_map(|table| &table.rows);
    let parents: HashMap<String, String> = rows()
        .filter_map(|row| {
            let parent = row.parent_id.as_deref()?.trim();
            (!parent.is_empty()).then(|| (row.lore_id.to_lowercase(), parent.to_lowercase()))
        })
        .collect();
    let mut topics: HashMap<String, Vec<String>> = HashMap::new();
    for row in rows().filter(|row| row.r#type == PAGE_TYPE) {
        let mut top = row.lore_id.to_lowercase();
        for _ in 0..PARENTS_MAX {
            let Some(parent) = parents.get(&top) else {
                break;
            };
            top.clone_from(parent);
        }
        let note = LoreNote::of(&row.lore_id, &row.title, row.achievement_id.as_deref());
        let pages = topics.entry(top).or_default();
        if !pages.contains(&note.achievement) {
            pages.push(note.achievement);
        }
    }
    topics
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_sets_the_achievement_of_its_row_or_of_its_title() {
        let named = LoreNote::of("Note", "@99A_Title_01_01", Some("Lore_unlock_99A_01_01"));
        assert_eq!(named.achievement, "Lore_unlock_99A_01_01");
        assert_eq!(named.name, "@99A_Title_01_01");
        assert_eq!(named.title, "99A_Title_01_01");
        assert_eq!(named.id, lowercase_crc32("note"));
        let unnamed = LoreNote::of("Note", "@00_Aeternum_Title_31_01", Some(" "));
        assert_eq!(unnamed.achievement, "Lore_unlock_00_Aeternum_Title_31_01");
    }
}
