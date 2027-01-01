// SPDX-License-Identifier: AGPL-3.0-or-later
//! The salvage of bag items (craft report, run 15): `InitiateSalvage` (1733) names one bag slot
//! and its item's instance, `SalvageItemsInInventory` (6188) a list of bag slots. Each named
//! item leaves the bag, and its salvage gives what [`nw_content::salvage`] reads from its row:
//! the roll of its `RepairRecipe` table with its tier, rarity and gear score, or a fifth of its
//! "Salvage Values" recipe, and its `SalvageGameEventID`'s coins. The same call opens a loot
//! container item (retail: `ConcealedVaultLVL30` gave four alchemy reagents and coins,
//! `CRX_RewardContainerT3_Chestwear_30` a chest piece).
//!
//! Retail answers with no message of its own: the bag's changes (the item gone, the items
//! gained) and the wallet's (ledgers `Playthrough_Part_03`, `MSQ6-lv28`, `20261008-145727-200`).
//! The salvaged stack's record, or its emptied slot's, carries [`SYNC_SALVAGED`]; the items
//! gained carry [`SYNC_SALVAGE_GEAR`] for an item with durability, else [`SYNC_SALVAGE_OPENED`].
//! The client sends no count with 6188; each slot's whole stack goes (Inferred: the 13 retail
//! slots held one item each).

use std::collections::BTreeMap;
use std::sync::Arc;

use bevy_ecs::entity::Entity;
use nw_content::loot::{LootContext, loot_level};
use nw_content::perks::rarity;
use nw_content::salvage::SalvageSource;
use nw_messages::items::{SYNC_SALVAGE_GEAR, SYNC_SALVAGE_OPENED, SYNC_SALVAGED};
use nw_messages::wire::RAW_ID_LEN;

use super::gear::ItemReason;
use super::loot_bag::LimitsSent;
use super::{Player, SimWorld};
use crate::objectives::Event;

/// One bag item a salvage call names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SalvageTarget {
    /// Its bag slot.
    pub(super) bag_slot: u32,
    /// The instance id the call names (1733); `None` for a call that names slots only (6188).
    pub(super) instance: Option<[u8; RAW_ID_LEN]>,
    /// How many of the stack; `None` for the whole stack.
    pub(super) quantity: Option<u32>,
}

/// Why the salvage of one bag item is refused; the item stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SalvageRefusal {
    /// The slot is empty, or the player has no bag.
    Empty,
    /// The slot holds another instance than the call names.
    Instance,
    /// Its owner locked it (the packet catalog note: the server refuses locked items).
    Locked,
    /// Its row is not `IsSalvageable`.
    NotSalvageable,
    /// The stack holds fewer than the call asks for.
    Quantity,
    /// A container that holds nothing for this player: it stays closed.
    Nothing,
}

/// An empty perk slot of an item.
const NO_PERK: u32 = 0;

/// How many of an item's perk slots `perks` hold a perk.
fn own_perks(perks: &[u32]) -> usize {
    perks.iter().filter(|perk| **perk != NO_PERK).count()
}

/// Whether a rarity mask takes an item of `rarity` (bit `rarity` set).
fn rarity_taken(rarities: u8, rarity: u32) -> bool {
    1_u32
        .checked_shl(rarity)
        .is_some_and(|bit| u32::from(rarities) & bit != 0)
}

/// The item class of a box, cache or vial that is opened.
const CONTAINER_CLASS: &str = "LootContainer";
/// The most containers of one stack opened at once; the others stay closed. The client's slider
/// ends there too (`charms/openmany.py`). Live 2026-12-30: 300 gear caches at once held the client
/// of a player for more than a minute, the server was done in 0.1 s (user: 50).
const CONTAINERS_AT_ONCE: u32 = 50;
/// The chat line for a player who asked for more.
const REST_STAYS_CLOSED: &str = "You can open 50 at a time. The rest stay closed in your bag.";
/// The free places kept for what the next container may hold (a charm box: ten stacks).
const ROOM_FOR_ONE_MORE: usize = 12;

impl SimWorld {
    /// Player `number` (`entity`) salvages the bag items of `targets` at `now_ms`, one after
    /// the other; a refused one stays and the others go on.
    pub(super) fn salvage(
        &mut self,
        entity: Entity,
        number: u64,
        targets: &[SalvageTarget],
        now_ms: u64,
    ) {
        for target in targets {
            if let Err(refusal) = self.salvage_one(entity, number, *target, now_ms) {
                tracing::debug!(player = number, ?target, ?refusal, "salvage refused");
            }
        }
    }

    /// Player `number` (`entity`) salvages every bag item of UI item class `class` whose rarity
    /// bit is set in `rarities` (6024; craft2 report: retail 0x47 took 141 weapons and tools,
    /// 0x48 116 armor and jewelry pieces, 0x1f every rarity). A locked item stays (14 of 16
    /// retail), and so does one that is not salvageable ([`SimWorld::salvage`] refuses it).
    pub(super) fn salvage_by_class(
        &mut self,
        entity: Entity,
        number: u64,
        class: u64,
        rarities: u8,
        now_ms: u64,
    ) {
        let content = Arc::clone(&self.content);
        let targets: Vec<SalvageTarget> = self
            .world
            .get::<Player>(entity)
            .and_then(|player| player.gear.as_ref())
            .map(|gear| {
                gear.bag_stacks()
                    .into_iter()
                    .filter(|(_, item_id, _, locked)| {
                        !locked && content.is_of_ui_class(item_id, class)
                    })
                    .filter(|(bag_slot, item_id, _, _)| {
                        gear.bag_item(*bag_slot).is_some_and(|(_, item)| {
                            // Furniture has no perks: its rarity is the forced one of its row.
                            let forced = content.salvage.of(item_id).map_or(0, |rule| rule.rarity);
                            rarity_taken(rarities, rarity(own_perks(&item.perks)).max(forced))
                        })
                    })
                    .map(|(bag_slot, _, instance, _)| SalvageTarget {
                        bag_slot,
                        instance: Some(instance),
                        quantity: None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        tracing::debug!(
            player = number,
            class,
            rarities,
            items = targets.len(),
            "salvage by class"
        );
        self.salvage(entity, number, &targets, now_ms);
    }

    /// Whether the bag of player `entity` takes everything `gained` so far, together with `new`,
    /// and what one more container may hold.
    fn bag_takes(
        &self,
        entity: Entity,
        gained: &mut BTreeMap<String, u32>,
        new: &[(String, u32)],
    ) -> bool {
        for (item, quantity) in new {
            let total = gained.entry(item.clone()).or_default();
            *total = total.saturating_add(*quantity);
        }
        let kits = &self.content.kits;
        let mut entries: Vec<_> = gained
            .iter()
            .filter_map(|(item, quantity)| Some((kits.item(item)?, *quantity, false)))
            .collect();
        if let Some((item, _, _)) = entries.first().copied() {
            entries.extend([(item, 1, true); ROOM_FOR_ONE_MORE]);
        }
        self.world
            .get::<Player>(entity)
            .and_then(|player| player.gear.as_ref())
            .is_some_and(|gear| gear.has_room_for(&entries))
    }

    /// Salvages the bag item of `target`: it leaves the bag, its items go into the bag (less
    /// what the loot limits hold back), its game event's coins into the wallet, and its achievement
    /// (a schematic's recipe unlock) is set.
    fn salvage_one(
        &mut self,
        entity: Entity,
        number: u64,
        target: SalvageTarget,
        now_ms: u64,
    ) -> Result<(), SalvageRefusal> {
        let content = Arc::clone(&self.content);
        let (item_id, (gear_score, own_rarity), quantity, gained_reason) = {
            let mut player = self
                .world
                .get_mut::<Player>(entity)
                .ok_or(SalvageRefusal::Empty)?;
            let gear = player.gear.as_mut().ok_or(SalvageRefusal::Empty)?;
            let (item_id, item) = gear
                .bag_item(target.bag_slot)
                .ok_or(SalvageRefusal::Empty)?;
            if target
                .instance
                .is_some_and(|instance| instance != item.instance)
            {
                return Err(SalvageRefusal::Instance);
            }
            if item.locked {
                return Err(SalvageRefusal::Locked);
            }
            let quantity = target.quantity.unwrap_or(item.quantity);
            let (item_id, gear_score) = (item_id.to_owned(), item.gear_score);
            let own_rarity = rarity(own_perks(&item.perks));
            let gained_reason = if item.max_durability > 0 {
                SYNC_SALVAGE_GEAR
            } else {
                SYNC_SALVAGE_OPENED
            };
            if content.salvage.of(&item_id).is_none() {
                return Err(SalvageRefusal::NotSalvageable);
            }
            if quantity == 0 || quantity > item.quantity {
                return Err(SalvageRefusal::Quantity);
            }
            (item_id, (gear_score, own_rarity), quantity, gained_reason)
        };
        let Some(rule) = content.salvage.of(&item_id) else {
            return Err(SalvageRefusal::NotSalvageable);
        };
        // Many containers at once (user 2026-12-26): only as many as the bag has room for, the
        // others stay closed.
        let container = content.item_rolls.item(&item_id).is_some_and(|row| {
            row.classes
                .iter()
                .any(|class| class.eq_ignore_ascii_case(CONTAINER_CLASS))
        });
        let wanted = if container {
            quantity.min(CONTAINERS_AT_ONCE)
        } else {
            quantity
        };
        let mut items = Vec::new();
        let mut hints = BTreeMap::new();
        let asked = quantity;
        let (mut quantity, mut gained) = (0, BTreeMap::new());
        while quantity < wanted {
            quantity += 1;
            let before = items.len();
            match &rule.source {
                Some(SalvageSource::Table(table)) => {
                    let reached = self.reached_loot_limits(number);
                    let context = self.loot_context(number, None, &reached);
                    let levels = rule.levels(gear_score, own_rarity);
                    let dice = &mut self.dice;
                    let mut rolled =
                        content
                            .loot
                            .roll_salvage(table, context, levels, &mut |below| dice.below(below));
                    // Every piece of the soulmark gear caches asks for player level 65: at a
                    // lower level 100 of them gave nothing and were gone (live 2026-12-26). Such
                    // a container rolls for the level it is made for (`ContainerLevel`).
                    if container && rolled.items.is_empty() && rule.container_level > 0 {
                        let context = LootContext {
                            player: Some(loot_level(rule.container_level)),
                            ..context
                        };
                        rolled = content
                            .loot
                            .roll_salvage(table, context, levels, &mut |below| dice.below(below));
                    }
                    hints.extend(rolled.gear_scores.clone());
                    items.extend(self.limit_loot(number, rolled));
                }
                Some(SalvageSource::Recipe(_)) => items.extend(rule.returned()),
                None => {}
            }
            if container
                && quantity < wanted
                && !self.bag_takes(entity, &mut gained, &items[before..])
            {
                break;
            }
        }
        let from_table = matches!(rule.source, Some(SalvageSource::Table(_)));
        if container
            && from_table
            && items.is_empty()
            && rule.event.is_none()
            && rule.achievement.is_none()
        {
            tracing::warn!(player = number, item = %item_id, "a container held nothing: it stays closed");
            return Err(SalvageRefusal::Nothing);
        }
        let taken = self.world.get_mut::<Player>(entity).and_then(|mut player| {
            let gear = player.gear.as_mut()?;
            Some(gear.take_from_slot_as(
                target.bag_slot,
                (quantity, SYNC_SALVAGED),
                ItemReason::Salvage,
            ))
        });
        if taken != Some(true) {
            return Err(SalvageRefusal::Quantity);
        }
        if asked > wanted
            && let Some(player) = self.world.get::<Player>(entity)
        {
            let character = player.character;
            self.queue_system_lines(vec![character], vec![REST_STAYS_CLOSED.to_owned()]);
        }
        self.send_loot_limits(number, LimitsSent::Changed);
        tracing::debug!(player = number, item = %item_id, quantity, ?items, "salvaged");
        let reason = (gained_reason, ItemReason::Salvage);
        self.give_loot_hinted(number, items, hints, reason, now_ms);
        if let Some(event) = &rule.event {
            self.grant_event(number, event, quantity, now_ms);
        }
        if let Some(achievement) = &rule.achievement {
            self.earn_achievement(number, achievement, now_ms);
        }
        self.quest_event(
            number,
            Event::Salvaged {
                item: &item_id,
                quantity,
            },
            now_ms,
        );
        if let Some(row) = content.item_rolls.item(&item_id) {
            let salvaged = super::seasons::SeasonEvent::Salvaged {
                classes: &row.classes,
                tier: row.tier,
                count: quantity,
            };
            self.season_event(entity, salvaged);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {

    use std::sync::Arc;

    use nw_content::achievements::AchievementIndexes;
    use nw_content::rewards::{EventGrant, EventGrants};
    use nw_content::salvage::{Salvage, SalvageRow};

    use super::*;
    use crate::player_content::PlayerContent;
    use crate::world::gear;
    use crate::world::level_flow::AchievementRules;
    use crate::world::tests::{NOW, SERVER_TIME, admit_at, connection, world_with_spawns};

    /// The player's number.
    const PLAYER: u64 = 1;

    /// The kit items of the test content: a starter piece and a resource.
    const CHEST: &str = "SoldierArchetypeChest_Upgrade";
    const INGOT: &str = "IngotT2";
    /// Its "Salvage Values" recipe: 5 ingots.
    const RECIPE: &str = "SalvageSmall_MetalT2";
    const COIN_EVENT: &str = "SalvageCoinGrantT2";
    const COINS: u64 = 25;

    fn content() -> PlayerContent {
        PlayerContent {
            kits: gear::tests::kits_with(&[
                (CHEST, "EquippableChest+Armor+Heavy"),
                (INGOT, "Resource+Ingot"),
            ]),
            salvage: Salvage::build(
                [SalvageRow {
                    item: CHEST.to_owned(),
                    salvageable: true,
                    resources: Some(1),
                    repair_recipe: Some(RECIPE.to_owned()),
                    event: Some(COIN_EVENT.to_owned()),
                    achievement: None,
                    tier: Some(1),
                    rarity: None,
                    container_level: None,
                }],
                [(RECIPE.to_owned(), vec![(INGOT.to_owned(), 5)])],
            ),
            event_grants: EventGrants::build([(
                COIN_EVENT.to_owned(),
                EventGrant {
                    progression: None,
                    coins: (COINS, COINS),
                    territory_standing: 0.0,
                    achievement: None,
                    ..EventGrant::default()
                },
            )]),
            ..PlayerContent::default()
        }
    }

    /// The bag slot of `item` in `gear`.
    fn slot_of(gear: &gear::Gear, item: &str) -> Option<u32> {
        let slots = u32::try_from(nw_messages::STARTER_BAG_SLOTS).expect("slots");
        (0..slots).find(|slot| gear.bag_item(*slot).is_some_and(|(id, _)| id == item))
    }

    /// A world with `content` and achievement `rules`, and one player with the test
    /// backstory's kit, outside the tutorial.
    fn admitted(content: PlayerContent, rules: AchievementRules) -> (SimWorld, Entity) {
        let mut world = world_with_spawns(Vec::new());
        world.content = Arc::new(content);
        world.achievement_rules = rules;
        let mut admit = admit_at(PLAYER, 0.0, true);
        admit.backstory = Some(gear::tests::BACKSTORY.to_owned());
        world.admit(&admit, NOW, SERVER_TIME).expect("admit");
        let entity = world.by_connection[&connection(PLAYER)];
        (world, entity)
    }

    #[test]
    fn a_salvage_takes_the_item_and_gives_its_resources_and_coins() {
        let (mut world, entity) = admitted(content(), AchievementRules::default());
        let number = PLAYER;
        let (chest, ingot) = {
            let kits = &world.content.kits;
            (
                kits.item(CHEST).cloned().expect("chest"),
                kits.item(INGOT).cloned().expect("ingot"),
            )
        };
        let (slot, instance) = {
            let mut player = world.world.get_mut::<Player>(entity).expect("player");
            let gear = player.gear.as_mut().expect("gear");
            assert!(gear.add(&chest, 1, ItemReason::GmGive));
            assert!(gear.add(&ingot, 1, ItemReason::GmGive));
            let slot = slot_of(gear, CHEST).expect("slot");
            (slot, gear.bag_item(slot).expect("item").1.instance)
        };
        let coins_before = world.world.get::<Player>(entity).expect("player").coins;
        let wrong = SalvageTarget {
            bag_slot: slot,
            instance: Some([0; RAW_ID_LEN]),
            quantity: Some(1),
        };
        world.salvage(entity, number, &[wrong], NOW);
        let count = |world: &SimWorld, item: &str| {
            world
                .world
                .get::<Player>(entity)
                .and_then(|player| player.gear.as_ref())
                .map_or(0, |gear| gear.bag_count(item))
        };
        assert_eq!(count(&world, CHEST), 1, "another instance: refused");
        let target = SalvageTarget {
            instance: Some(instance),
            ..wrong
        };
        world.salvage(entity, number, &[target], NOW);
        assert_eq!(count(&world, CHEST), 0, "salvaged");
        assert_eq!(count(&world, INGOT), 2, "a fifth of the recipe's 5 ingots");
        // Retail `20261008-145727-200` 1622.944 s: the salvaged gear's slot went out empty with
        // 24, the resources it gave with 33.
        let reasons = {
            let player = world.world.get::<Player>(entity).expect("player");
            let gear = player.gear.as_ref().expect("gear");
            let ingot = slot_of(gear, INGOT).expect("ingot slot");
            let Some(nw_messages::list_delta::ReplicatedList::Full(bag)) = gear.states().bag.items
            else {
                panic!("a full bag list");
            };
            let reason = |slot: u32| bag.elements[usize::try_from(slot).expect("slot")].sync_reason;
            (reason(slot), reason(ingot))
        };
        assert_eq!(reasons, (SYNC_SALVAGED, SYNC_SALVAGE_GEAR));
        let ingot_slot = {
            let player = world.world.get::<Player>(entity).expect("player");
            assert_eq!(player.coins, coins_before + COINS);
            assert!(player.coins_changed);
            let gear = player.gear.as_ref().expect("gear");
            slot_of(gear, INGOT).expect("ingot slot")
        };
        let by_slot = SalvageTarget {
            bag_slot: ingot_slot,
            instance: None,
            quantity: None,
        };
        world.salvage(entity, number, &[by_slot], NOW);
        assert_eq!(count(&world, INGOT), 2, "an ingot is not salvageable");
    }

    /// Whether a player has achievement `achievement` before and after the salvage of one
    /// `item` (master item classes `classes`) by salvage row `row`, with game event grants
    /// `grants`.
    fn achievement_around_salvage(
        item: &str,
        classes: &str,
        row: SalvageRow,
        grants: EventGrants,
        achievement: &str,
    ) -> (bool, bool) {
        const ACHIEVEMENT_BIT: u32 = 3;
        let mut content = content();
        content.kits = gear::tests::kits_with(&[(item, classes)]);
        content.salvage = Salvage::build([row], []);
        content.event_grants = grants;
        let rules = AchievementRules::of(
            &AchievementIndexes::build([(achievement.to_owned(), ACHIEVEMENT_BIT)]),
            &[],
        );
        let (mut world, entity) = admitted(content, rules);
        let given = world.content.kits.item(item).cloned().expect("item");
        let slot = {
            let mut player = world.world.get_mut::<Player>(entity).expect("player");
            let gear = player.gear.as_mut().expect("gear");
            assert!(gear.add(&given, 1, ItemReason::GmGive));
            slot_of(gear, item).expect("slot")
        };
        let rules = world.achievement_rules.clone();
        let has = |world: &SimWorld| {
            world
                .world
                .get::<Player>(entity)
                .expect("player")
                .flow
                .has_achievement(&rules, achievement)
        };
        let before = has(&world);
        let target = SalvageTarget {
            bag_slot: slot,
            instance: None,
            quantity: None,
        };
        world.salvage(entity, PLAYER, &[target], NOW);
        (before, has(&world))
    }

    #[test]
    fn a_schematic_salvage_sets_the_achievement_its_recipe_asks_for() {
        /// A weapon schematic of build 25810808 and the achievement its recipe asks for.
        const SCHEMATIC: &str = "Schematic_ShatterslashT4";
        const UNLOCK: &str = "ShatterslashT4";
        let row = SalvageRow {
            item: SCHEMATIC.to_owned(),
            salvageable: true,
            achievement: Some(UNLOCK.to_owned()),
            ..SalvageRow::default()
        };
        let grants = EventGrants::default();
        assert_eq!(
            achievement_around_salvage(SCHEMATIC, "Resource+WeaponSchematic", row, grants, UNLOCK),
            (false, true),
            "the recipe is learned"
        );
    }

    #[test]
    fn a_reward_box_salvage_sets_the_achievement_of_its_game_event() {
        /// Rows of build 25810808: the mount reward box of `EF_Tour_0`, its salvage game event
        /// and the achievement that event sets (the quest's `9401_OpenedReward` waits for it).
        const BOX: &str = "MountItem_MountReward_Box_1";
        const EVENT: &str = "Reward_MountReward_Box_1";
        const AWARD: &str = "AwardAchievement_Mount_Horse_1";
        let row = SalvageRow {
            item: BOX.to_owned(),
            salvageable: true,
            event: Some(EVENT.to_owned()),
            ..SalvageRow::default()
        };
        let grants = EventGrants::build([(
            EVENT.to_owned(),
            EventGrant {
                achievement: Some(AWARD.to_owned()),
                ..EventGrant::default()
            },
        )]);
        assert_eq!(
            achievement_around_salvage(BOX, "LootContainer", row, grants, AWARD),
            (false, true),
            "the box's event sets it"
        );
    }

    #[test]
    fn a_rarity_mask_takes_the_rarities_of_its_bits() {
        // Retail 0x1f: common to legendary.
        assert!((0..=4).all(|rarity| rarity_taken(0x1f, rarity)));
        assert!(!rarity_taken(0x1f, 5));
        assert!(rarity_taken(0b100, 2) && !rarity_taken(0b100, 1));
        assert!(!rarity_taken(0xff, 40));
    }

    /// The gear caches of the Reekwater soulmark shop keep their promise "740 Gear Score, Legendary"
    /// (user 2026-12-26: 500 to 598 and epic), the dagger cache its 750.
    #[test]
    fn the_soulmark_gear_caches_give_their_own_gear_score_and_legendary_gear() {
        let bundle =
            nw_content::ContentBundle::load(&nw_content::layout::repo_layout()).expect("bundle");
        let tables = &bundle.tables;
        let mut open = 0;
        for (id, wanted) in [
            ("ReekwaterRand4SlotCache", 740),
            ("ReekwaterRandOverchargedCache", 740),
            ("ReekwaterRandElementallychargedCache", 740),
            ("ReekwaterRandFocusedCache", 740),
            ("ReekwaterRandTenacityCache", 740),
            ("ReekwaterRandSecondWindCache", 740),
            ("ReekwaterRandEnrageCache", 740),
            ("ReekwaterRandDaggerCache", 750),
        ] {
            let (mut world, entity) = admitted(content(), AchievementRules::default());
            let content = Arc::make_mut(&mut world.content);
            content.kits = nw_content::starter::StarterKits::from_tables(tables);
            content.loot = nw_content::loot::LootTables::from_tables(tables);
            content.salvage = Salvage::from_tables(tables);
            content.item_rolls = nw_content::item_rolls::ItemRolls::from_tables(tables);
            // The player of the test is new: level 1, as the caches ask for 65.
            content.player_loot_levels = nw_content::loot::PlayerLootLevels::from_tables(tables);
            let item = content.kits.item(id).cloned().expect("cache");
            let target = {
                let mut player = world.world.get_mut::<Player>(entity).expect("player");
                let gear = player.gear.as_mut().expect("gear");
                assert!(gear.add(&item, 40, ItemReason::GmGive));
                SalvageTarget {
                    bag_slot: slot_of(gear, id).expect("slot"),
                    instance: None,
                    quantity: None,
                }
            };
            world.salvage(entity, PLAYER, &[target], NOW);
            let player = world.world.get::<Player>(entity).expect("player");
            let gear = player.gear.as_ref().expect("gear");
            let mut pieces = 0;
            for slot in 0..500 {
                let Some((name, held)) = gear.bag_item(slot) else {
                    continue;
                };
                if held.max_durability == 0 || name == CHEST {
                    continue;
                }
                let perks = own_perks(&held.perks);
                println!("{id}: {name} {} with {perks} perks", held.gear_score);
                assert_eq!(held.gear_score, wanted, "{id}: {name}");
                assert_eq!(rarity(perks), 4, "{id}: {name} is legendary: {perks} perks");
                pieces += 1;
            }
            assert!(pieces > 0, "{id}: gear came out");
            open += pieces;
        }
        println!("{open} pieces");
    }

    /// The boxes of the Reekwater shop (design files `ReekwaterRandPerkItem*`, `PW_*`): 500
    /// soulmarks give ten perk charms or ten runeglass gems, 10,000 one artifact charm, to a player of any level, and in
    /// the long run every one of them. Skipped without those design files.
    #[cfg(feature = "local-data")]
    #[test]
    fn the_charm_boxes_give_ten_perk_charms_or_one_artifact_charm() {
        const TOKEN: &str = "RW_PVEResource_Token";
        const SHOP: &str = "Specialty_ReekwaterShop1";
        // Box, price, the prefix of what is in it, how many a box, how many kinds, boxes opened
        // (what the bag holds: the rest would lie at the player's feet), fair bounds.
        let boxes = [
            (
                "ReekwaterRandPerkItemCache",
                500,
                "PerkCharm_",
                10,
                137,
                2_000,
                90..215,
            ),
            (
                "PW_ArtifactCharmCache",
                10_000,
                "ACharm_",
                1,
                88,
                5_000,
                25..95,
            ),
            (
                "PW_RuneglassCache",
                500,
                "Runeglass_Gem_",
                10,
                154,
                2_000,
                80..190,
            ),
        ];
        let bundle =
            nw_content::ContentBundle::load(&nw_content::layout::repo_layout()).expect("bundle");
        let tables = &bundle.tables;
        let recipes = nw_content::crafting::Recipes::from_tables(tables);
        let charms = bundle
            .tables
            .master_item_definitions
            .iter()
            .flat_map(|table| &table.rows);
        if !charms.clone().any(|row| row.item_id.starts_with("ACharm_")) {
            return;
        }
        for (id, price, prefix, each, kinds, opened, fair) in boxes {
            let recipe = recipes.making(id).expect("in the shop");
            let [ingredient] = recipe.ingredients.as_slice() else {
                panic!("{id}: one price");
            };
            assert_eq!(ingredient.quantity, price, "{id}");
            assert_eq!(recipes.item_for(ingredient).as_deref(), Some(TOKEN));
            assert!(recipe.made_at(SHOP), "{id}");
            let (mut world, entity) = admitted(content(), AchievementRules::default());
            let content = Arc::make_mut(&mut world.content);
            content.kits = nw_content::starter::StarterKits::from_tables(tables);
            content.loot = nw_content::loot::LootTables::from_tables(tables);
            content.salvage = Salvage::from_tables(tables);
            content.item_rolls = nw_content::item_rolls::ItemRolls::from_tables(tables);
            let item = content.kits.item(id).cloned().expect("box");
            let target = {
                let mut player = world.world.get_mut::<Player>(entity).expect("player");
                let gear = player.gear.as_mut().expect("gear");
                assert!(gear.add(&item, opened, ItemReason::GmGive));
                let bag_slot = slot_of(gear, id).expect("slot");
                SalvageTarget {
                    bag_slot,
                    instance: None,
                    quantity: None,
                }
            };
            let held = |world: &SimWorld| {
                let mut held: std::collections::BTreeMap<String, u32> = Default::default();
                let player = world.world.get::<Player>(entity).expect("player");
                for (_, item, _, _) in player.gear.as_ref().expect("gear").bag_stacks() {
                    let count = player.gear.as_ref().expect("gear").bag_count(&item);
                    held.insert(item, count);
                }
                held
            };
            let left = |world: &SimWorld| held(world).get(id).copied().unwrap_or_default();
            let mut before = left(&world);
            while before > 0 {
                world.salvage(entity, PLAYER, &[target], NOW);
                let now = left(&world);
                assert_eq!(before - now, before.min(CONTAINERS_AT_ONCE), "{id}: a go");
                before = now;
            }
            let held = held(&world);
            assert_eq!(held.get(id), None, "opened");
            let counts: Vec<u32> = held
                .iter()
                .filter(|(item, _)| item.starts_with(prefix))
                .map(|(_, count)| *count)
                .collect();
            assert_eq!(
                (counts.len(), counts.iter().sum::<u32>()),
                (kinds, each * opened),
                "{id}"
            );
            assert!(
                counts.iter().all(|count| fair.contains(count)),
                "{id}: {counts:?}"
            );
            let others = held
                .keys()
                .filter(|item| item.contains("Charm") && !item.starts_with(prefix));
            assert_eq!(others.count(), 0, "{id}: nothing else");
            println!("{opened} of {id} opened");
        }
    }

    /// Of 300 caches asked for at once, 50 open and the others stay closed.
    #[cfg(feature = "local-data")]
    #[test]
    fn of_300_caches_50_open_and_the_rest_stay_closed() {
        const BOX: &str = "ReekwaterRandPerkItemCache";
        const HELD: u32 = 300;
        const OPENED: u32 = 50;
        let bundle =
            nw_content::ContentBundle::load(&nw_content::layout::repo_layout()).expect("bundle");
        let tables = &bundle.tables;
        let (mut world, entity) = admitted(content(), AchievementRules::default());
        let content = Arc::make_mut(&mut world.content);
        content.kits = nw_content::starter::StarterKits::from_tables(tables);
        content.loot = nw_content::loot::LootTables::from_tables(tables);
        content.salvage = Salvage::from_tables(tables);
        content.item_rolls = nw_content::item_rolls::ItemRolls::from_tables(tables);
        let kits = content.kits.clone();
        let item = kits.item(BOX).expect("box");
        let mut player = world.world.get_mut::<Player>(entity).expect("player");
        let gear = player.gear.as_mut().expect("gear");
        assert!(gear.add(item, HELD, ItemReason::GmGive));
        let target = SalvageTarget {
            bag_slot: slot_of(gear, BOX).expect("slot"),
            instance: None,
            quantity: Some(HELD),
        };
        world.salvage(entity, PLAYER, &[target], NOW);
        let player = world.world.get::<Player>(entity).expect("player");
        let gear = player.gear.as_ref().expect("gear");
        assert_eq!(gear.bag_count(BOX), HELD - OPENED);
        let charms: u32 = gear
            .bag_stacks()
            .iter()
            .filter(|(_, item, _, _)| item.starts_with("PerkCharm_"))
            .filter_map(|(slot, _, _, _)| gear.bag_item(*slot))
            .map(|(_, item)| item.quantity)
            .sum();
        assert_eq!(charms, 10 * OPENED, "ten of each opened box");
    }

    /// A stack of boxes opened with a nearly full bag: only as many as fit, nothing on the ground.
    #[cfg(feature = "local-data")]
    #[test]
    fn boxes_opened_at_once_stop_at_a_full_bag() {
        const BOX: &str = "ReekwaterRandPerkItemCache";
        const HELD: u32 = 50;
        const FREE: usize = 30;
        let bundle =
            nw_content::ContentBundle::load(&nw_content::layout::repo_layout()).expect("bundle");
        let tables = &bundle.tables;
        let (mut world, entity) = admitted(content(), AchievementRules::default());
        let content = Arc::make_mut(&mut world.content);
        content.kits = nw_content::starter::StarterKits::from_tables(tables);
        content.loot = nw_content::loot::LootTables::from_tables(tables);
        content.salvage = Salvage::from_tables(tables);
        content.item_rolls = nw_content::item_rolls::ItemRolls::from_tables(tables);
        let kits = content.kits.clone();
        let item = kits.item(BOX).expect("box");
        let filler = kits.item("1hSkinningKnifeT1");
        let filler = filler.expect("a knife");
        let bag_slot = {
            let mut player = world.world.get_mut::<Player>(entity).expect("player");
            let gear = player.gear.as_mut().expect("gear");
            assert!(gear.add(item, HELD, ItemReason::GmGive));
            let many = vec![(filler, 1, true); FREE + 1];
            while gear.has_room_for(&many) {
                assert!(gear.add_with_values(
                    &kits,
                    filler,
                    1,
                    &nw_bus::ItemState::default(),
                    (SYNC_SALVAGED, ItemReason::GmGive)
                ));
            }
            slot_of(gear, BOX).expect("slot")
        };
        let target = SalvageTarget {
            bag_slot,
            instance: None,
            quantity: Some(HELD),
        };
        world.salvage(entity, PLAYER, &[target], NOW);
        let player = world.world.get::<Player>(entity).expect("player");
        let gear = player.gear.as_ref().expect("gear");
        let left = gear.bag_count(BOX);
        assert!((1..HELD).contains(&left), "{left} stay closed");
        let charms: u32 = gear
            .bag_stacks()
            .iter()
            .filter(|(_, item, _, _)| item.starts_with("PerkCharm_"))
            .filter_map(|(slot, _, _, _)| gear.bag_item(*slot))
            .map(|(_, item)| item.quantity)
            .sum();
        assert_eq!(charms, 10 * (HELD - left), "none on the ground");
        println!(
            "{} of {HELD} boxes opened into {FREE} free places",
            HELD - left
        );
    }

    /// Live 2026-12-31 (report 62f09c): no piece of furniture could be salvaged, neither alone
    /// nor with "salvage all".
    #[cfg(feature = "local-data")]
    #[test]
    fn furniture_is_salvaged_alone_and_with_its_class_by_rarity() {
        /// 15 `TimberT2`, 10 `IngotT2` and a stain; common.
        const CHAIR: &str = "House_HousingItem_Chair_Settler_Chair01_A";
        const CHAIRS: u32 = 4;
        const TIMBER: &str = "TimberT2";
        /// The rarity bits of the client's popup.
        const COMMON: u8 = 1;
        const UNCOMMON: u8 = 1 << 1;
        let bundle =
            nw_content::ContentBundle::load(&nw_content::layout::repo_layout()).expect("bundle");
        let tables = &bundle.tables;
        let (mut world, entity) = admitted(content(), AchievementRules::default());
        let content = Arc::make_mut(&mut world.content);
        content.kits = nw_content::starter::StarterKits::from_tables(tables);
        content.salvage = Salvage::from_tables(tables);
        content.housing_classes = crate::player_content::housing_classes(tables);
        let class = (0..512)
            .find(|class| content.is_of_ui_class(CHAIR, *class))
            .expect("the class of furniture");
        let green = nw_content::starter::housing_item_rows(tables)
            .find(|row| {
                row.is_salvageable == Some(true)
                    && row.salvage_resources == Some(true)
                    && row.force_rarity == Some(1)
                    && row.ui_item_class.as_deref() == Some("UI_Furniture")
            })
            .and_then(|row| row.house_item_id.clone())
            .expect("an uncommon piece");
        let kits = content.kits.clone();
        let give = |world: &mut SimWorld, item: &str, count: u32| {
            let mut player = world.world.get_mut::<Player>(entity).expect("player");
            let gear = player.gear.as_mut().expect("gear");
            assert!(gear.add(kits.item(item).expect("item"), count, ItemReason::GmGive));
            let held = |slot: &u32| gear.bag_item(*slot).is_some_and(|(id, _)| id == item);
            (0..500).find(held).expect("slot")
        };
        let count = |world: &SimWorld, item: &str| {
            let player = world.world.get::<Player>(entity).expect("player");
            player.gear.as_ref().expect("gear").bag_count(item)
        };
        let bag_slot = give(&mut world, CHAIR, CHAIRS);
        let one = SalvageTarget {
            bag_slot,
            instance: None,
            quantity: Some(1),
        };
        world.salvage(entity, PLAYER, &[one], NOW);
        assert_eq!(count(&world, CHAIR), CHAIRS - 1, "one of the stack");
        assert_eq!(count(&world, TIMBER), 3, "a fifth of 15");
        give(&mut world, &green, 1);
        world.salvage_by_class(entity, PLAYER, class, UNCOMMON, NOW);
        assert_eq!(count(&world, &green), 0);
        assert_eq!(count(&world, CHAIR), CHAIRS - 1, "a common one stays");
        let timber = count(&world, TIMBER);
        give(&mut world, &green, 1);
        world.salvage_by_class(entity, PLAYER, class, COMMON, NOW);
        assert_eq!(count(&world, CHAIR), 0);
        assert_eq!(count(&world, TIMBER), timber + 3 * (CHAIRS - 1));
        assert_eq!(count(&world, &green), 1, "an uncommon one stays");
    }
}
