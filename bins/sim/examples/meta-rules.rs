// SPDX-License-Identifier: AGPL-3.0-or-later
//! Writes how the server measures each meta achievement as JSON, for a page that shows a
//! player's progress from its saved state: `meta-rules <content folder> <output>`.
//!
//! Every achievement has its `total` and a `kind`: `counter` (the saved counter `key` over
//! `per`), `rank` (the ranks of progression `id`, reached at the experience of `starts`),
//! `level`, `skills` (the lowest rank of all `of`), `flags` (how many of the achievement indexes
//! `of` are set), `quests` (how many of the objectives `of` are done), or a plain count.

use nw_content::layout::ContentLayout;
use nw_content::meta_achievements::{
    Deed, FISH_MEASURE_STEPS, MINUTES_PER_HOUR, MetaAchievementRules, MetaKind,
};
use nw_content::progression::{Mastery, Progression, WEAPON_MASTERY_RANK_TABLE};
use serde_json::{Map, Value, json};
use sim::charting::ChartRules;

/// The level the charted places lie in.
const LEVEL: &str = "newworld_vitaeeterna";

fn starts(mastery: &Mastery) -> Vec<u32> {
    (0..=mastery.max_rank)
        .map(|rank| mastery.experience_for_rank(rank))
        .collect()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (Some(content), Some(output)) = (args.next(), args.next()) else {
        return Err("meta-rules <content folder> <output>".into());
    };
    let build = nw_content::client_build::load_client_build("config/client-build.toml".as_ref())?;
    let layout = ContentLayout::open(content, &build)?;
    let bundle = nw_content::ContentBundle::load(&layout)?;
    let tables = &bundle.tables;
    let level = nw_world::WorldFile::load(&layout, LEVEL)?;
    let rules = MetaAchievementRules::from_tables(tables);
    let progression = Progression::of_tables(tables);
    let charting = ChartRules::of(tables, &level);
    let indexes = nw_content::achievements::AchievementIndexes::from_tables(tables);
    let flags = |ids: &mut dyn Iterator<Item = &str>| -> Vec<u32> {
        ids.filter_map(|id| indexes.index(id)).collect()
    };
    let places = |territory: Option<u32>, elite_only: bool| {
        flags(
            &mut charting
                .places()
                .filter(|(_, at, elite)| {
                    (territory.is_none() || *at == territory) && (*elite || !elite_only)
                })
                .map(|(id, ..)| id),
        )
    };
    let levels: Vec<u32> = (0..=progression.max_level())
        .filter_map(|level| progression.experience_for_level(level))
        .collect();
    let mut out = Map::new();
    for rule in rules.rules() {
        let per = match rule.kind {
            MetaKind::Count(Deed::MinutePlayed) => MINUTES_PER_HOUR,
            MetaKind::Count(Deed::FishLength | Deed::FishWeight) => FISH_MEASURE_STEPS,
            _ => 1,
        };
        let mut row = match &rule.kind {
            kind if kind.counted() => json!({"kind": "counter", "key": rule.counter, "per": per}),
            MetaKind::CharacterLevel => json!({"kind": "level", "starts": levels}),
            MetaKind::Progression(id) => match progression
                .mastery(id)
                .or_else(|| progression.tradeskill(id))
                .or_else(|| progression.categorical(id))
            {
                Some(mastery) => {
                    json!({"kind": "rank", "id": mastery.id, "starts": starts(mastery)})
                }
                None => continue,
            },
            MetaKind::RankTableAny(table)
                if table.eq_ignore_ascii_case(WEAPON_MASTERY_RANK_TABLE) =>
            {
                let of: Vec<Value> = progression
                    .masteries()
                    .iter()
                    .map(|mastery| json!({"id": mastery.id, "starts": starts(mastery)}))
                    .collect();
                json!({"kind": "best", "of": of})
            }
            MetaKind::AllTradeskills => {
                let of: Vec<Value> = progression
                    .tradeskills()
                    .iter()
                    .map(|skill| json!({"id": skill.id, "starts": starts(skill)}))
                    .collect();
                json!({"kind": "skills", "of": of})
            }
            MetaKind::MetaAchievementCount => json!({"kind": "metas"}),
            MetaKind::TitleCount => json!({"kind": "titles"}),
            MetaKind::QuestTotal => json!({"kind": "quests"}),
            MetaKind::HousesOwned => json!({"kind": "houses"}),
            MetaKind::Achievements(ids) => {
                json!({"kind": "flags", "all": true, "of": flags(&mut ids.iter().map(String::as_str))})
            }
            MetaKind::AchievementCategory(category) => json!({"kind": "flags", "of":
                flags(&mut rules.category_achievements(category).iter().map(String::as_str))}),
            MetaKind::LorePages(topic) => json!({"kind": "flags", "of":
                flags(&mut rules.lore_pages(topic).iter().map(String::as_str))}),
            MetaKind::Charted(territory) => {
                json!({"kind": "flags", "of": places(*territory, false)})
            }
            MetaKind::ChartedElite => json!({"kind": "flags", "of": places(None, true)}),
            MetaKind::QuestArc(tag) => {
                json!({"kind": "quests", "all": true, "of": rules.arc_objectives(tag)})
            }
            _ => continue,
        };
        row["total"] = json!(rule.total);
        out.insert(rule.id.to_lowercase(), row);
    }
    println!("{} of {} achievements", out.len(), rules.rules().len());
    std::fs::write(output, serde_json::to_vec(&out)?)?;
    Ok(())
}
