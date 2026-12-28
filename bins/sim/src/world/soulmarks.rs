// SPDX-License-Identifier: AGPL-3.0-or-later
//! Soulmarks of Reekwater: its chests and enemies give them on top of their own loot.
//!
//! The game data (build 25810808) holds soulmark tables for Reekwater's enemies
//! (`ReekwaterUplevelCreatureMaster`) and for its small, medium and large soulwarden chests, but
//! no row names the enemies' table and the world file places none of the three chests: retail's
//! servers added both. Decision: every loot chest that stands in Reekwater rolls the table of its
//! size, and every enemy killed there rolls the enemies' table. Only the soulmarks of these
//! tables count: the rest (artifacts, gypsum) drops from the enemy's own table. The soulwarden
//! tombs give soulmarks by their own table.

use nw_content::loot::LootContext;

use super::SimWorld;

/// `TerritoryID` of Reekwater.
const REEKWATER: u16 = 5;
/// What the id of a soulmark starts with (`RW_PVEResource_Token`, `RW_PVEResource_TokenRare`).
const SOULMARK: &str = "RW_PVEResource_Token";
/// The enemies' table: 10 each, more for a named, an elite and a boss (by the roll's tags).
pub(super) const ENEMY_TABLE: &str = "ReekwaterUplevelCreatureMaster";

/// The soulmark table of a chest whose gatherable is `gatherable`; `None` for another object.
pub(super) fn chest_table(gatherable: &str) -> Option<&'static str> {
    let id = gatherable.to_ascii_lowercase();
    if id.starts_with("lootlarget3elitepoi") {
        Some("ReekwaterUplevelChestLarge")
    } else if id.starts_with("lootlarge") {
        Some("ReekwaterUplevelChestMedium")
    } else if id.starts_with("lootsmall") || id.starts_with("lootmedium") {
        Some("ReekwaterUplevelChestSmall")
    } else {
        None
    }
}

impl SimWorld {
    /// The soulmarks that player `number` gets from `table` in `context`; none outside
    /// Reekwater's open world, and none beside `items` that hold soulmarks already (a tomb).
    pub(super) fn soulmarks(
        &mut self,
        number: u64,
        table: &str,
        context: LootContext<'_>,
        items: &[(String, u32)],
    ) -> Vec<(String, u32)> {
        if self.expedition_run().is_some()
            || !self.loot_territories(number).contains(&REEKWATER)
            || items.iter().any(|(item, _)| item.starts_with(SOULMARK))
        {
            return Vec::new();
        }
        let content = std::sync::Arc::clone(&self.content);
        let dice = &mut self.dice;
        let mut rolled = content
            .loot
            .roll(table, context, &mut |below| dice.below(below))
            .items;
        rolled.retain(|(item, _)| item.starts_with(SOULMARK));
        rolled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chest_gives_the_soulmarks_of_its_size() {
        for (gatherable, table) in [
            ("LootMediumT3", Some("ReekwaterUplevelChestSmall")),
            ("LootSmallT3", Some("ReekwaterUplevelChestSmall")),
            ("LootLargeT3", Some("ReekwaterUplevelChestMedium")),
            ("LootLargeT3ElitePOI", Some("ReekwaterUplevelChestLarge")),
            ("Flint", None),
            ("16BS_AncientGlyphLock_Chest", None),
        ] {
            assert_eq!(chest_table(gatherable), table, "{gatherable}");
        }
    }

    /// With the real tables: a chest and enemies in Reekwater give soulmarks and nothing else of
    /// the tables; outside Reekwater, and beside a tomb's own soulmarks, there are none.
    #[test]
    fn only_reekwater_gives_soulmarks() {
        use crate::world::tests::{NOW, SERVER_TIME, admit_at, table, world_with_spawns};
        const PLAYER: u64 = 1;
        const MONARCHS_BLUFFS: u16 = 12;
        let bundle = nw_content::bundle::ContentBundle::load(&nw_content::layout::repo_layout())
            .expect("bundle");
        let mut world = world_with_spawns(Vec::new());
        world.content = std::sync::Arc::new(crate::player_content::PlayerContent {
            loot: nw_content::loot::LootTables::from_tables(&bundle.tables),
            ..(*world.content).clone()
        });
        world.set_table(&table(&["sim-a"])).expect("table");
        world
            .admit(&admit_at(PLAYER, 100.0, true), NOW, SERVER_TIME)
            .expect("admit");
        let entity = world.player_by_number(PLAYER).expect("player");
        let small = chest_table("LootMediumT3").expect("small");
        let large = chest_table("LootLargeT3ElitePOI").expect("large");
        world.territory_changed(entity, MONARCHS_BLUFFS, true);
        assert!(
            world
                .soulmarks(PLAYER, small, LootContext::default(), &[])
                .is_empty()
        );
        world.territory_changed(entity, MONARCHS_BLUFFS, false);
        world.territory_changed(entity, REEKWATER, true);
        let mark = |count: u32| vec![(SOULMARK.to_owned(), count)];
        assert_eq!(
            world.soulmarks(PLAYER, small, LootContext::default(), &[]),
            mark(10)
        );
        assert!(
            world
                .soulmarks(PLAYER, small, LootContext::default(), &mark(100))
                .is_empty(),
            "a tomb gives its own"
        );
        let given = world.soulmarks(PLAYER, large, LootContext::default(), &[]);
        assert_eq!(given.len(), 2, "{given:?}");
        assert!(given.contains(&("RW_PVEResource_TokenRare".to_owned(), 10)));
        for (tags, least, most) in [
            (vec!["Common".to_owned()], 10, 10),
            (vec!["Named".to_owned()], 40, 70),
            (vec!["EliteBoss".to_owned()], 130, 180),
        ] {
            let context = LootContext {
                tags: &tags,
                ..LootContext::default()
            };
            let given = world.soulmarks(PLAYER, ENEMY_TABLE, context, &[]);
            assert_eq!(given.len(), 1, "{tags:?}: {given:?}");
            assert_eq!(given[0].0, SOULMARK);
            assert!((least..=most).contains(&given[0].1), "{tags:?}: {given:?}");
        }
    }
}
