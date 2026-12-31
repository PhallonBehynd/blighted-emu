// SPDX-License-Identifier: AGPL-3.0-or-later
//! A gem or a charm of the bag put into a perk slot of an item (6983, run-15 items2 study).
//!
//! Retail MSQ15 (9 of 9 requests): the named slot of the item's perks held the empty perk of
//! the gem's socket; it took the gem's bucket perk that fits the item (a weapon got the gambit
//! gem perk, an armor piece the ward perk) in that same slot, the other slots kept their places
//! (no new sort), one gem left the bag stack, and nothing else changed: no coins, no counter,
//! gear score or durability.
//!
//! **The client's slot numbers.** The client shows an item's perks by falling CRC-32 of the
//! lowercase perk id, whatever order it got them in, and a request names a slot by its place in
//! that order ([`Gear::charm_order`]). Observed on the live server 2026-12-30: on items that had
//! taken a charm, all four misplaced or refused requests fit it, and none fits the stored order.

use nw_content::charms::{
    GEM_PERK_TYPE, SOCKET_DEFENSE, SOCKET_OFFENSE, SOCKET_SKILL, charm_perk_type, empty_perk,
    is_empty_perk, is_gem_socket,
};
use nw_content::item_rolls::ItemRolls;
use nw_content::starter::StarterKits;
use nw_messages::item_calls::{LOCATION_BAG, LOCATION_PAPERDOLL_SLOT};
use nw_messages::wire::RAW_ID_LEN;
use nw_formats::objectstream::lowercase_crc32;

use super::ItemReason;
use super::{Gear, Stack};

/// An instance id that names no stack: the reference names it by its place alone (every
/// retail 6983 body).
const NO_INSTANCE: [u8; RAW_ID_LEN] = [0; RAW_ID_LEN];

/// What a slotted gem or charm gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::world) struct SlottedCharm {
    /// The item that took it.
    pub(in crate::world) item_id: String,
    /// The perk its slot took.
    pub(in crate::world) perk_id: String,
    /// The perk of the gem or charm that was in the slot and is gone; `None` for an empty slot.
    pub(in crate::world) replaced: Option<String>,
}

/// Why a gem or charm was not slotted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::world) enum CharmRefusal {
    /// The named item is not there.
    NoSuchItem,
    /// The named bag slot holds no gem or charm (no socket type or bucket), or it is locked.
    NoCharm,
    /// The perk slot does not exist or does not take this gem or charm.
    WrongSlot,
    /// No perk of the bucket fits the item.
    NoFittingPerk,
}

/// A place a gem's or charm's target is named by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::world) struct CharmTarget {
    /// [`LOCATION_PAPERDOLL_SLOT`] or [`LOCATION_BAG`].
    pub(in crate::world) location: u32,
    /// The paperdoll slot or the bag slot.
    pub(in crate::world) slot: u32,
    /// The instance id; all zero names the place alone.
    pub(in crate::world) instance: [u8; RAW_ID_LEN],
}

impl Gear {
    /// The stack `target` names.
    fn charm_target(&self, target: CharmTarget) -> Option<&Stack> {
        let stack = match target.location {
            LOCATION_PAPERDOLL_SLOT => self
                .worn
                .iter()
                .find(|(slot_id, stack)| *slot_id == target.slot && stack.is_some())
                .and_then(|(_, stack)| stack.as_ref()),
            LOCATION_BAG => self
                .bag
                .get(usize::try_from(target.slot).ok()?)
                .and_then(Option::as_ref),
            _ => None,
        }?;
        (target.instance == NO_INSTANCE || stack.item.instance == target.instance).then_some(stack)
    }

    /// The stack `target` names, to change.
    fn charm_target_mut(&mut self, target: CharmTarget) -> Option<&mut Stack> {
        let stack = match target.location {
            LOCATION_PAPERDOLL_SLOT => self
                .worn
                .iter_mut()
                .find(|(slot_id, stack)| *slot_id == target.slot && stack.is_some())
                .and_then(|(_, stack)| stack.as_mut()),
            LOCATION_BAG => self
                .bag
                .get_mut(usize::try_from(target.slot).ok()?)
                .and_then(Option::as_mut),
            _ => None,
        }?;
        (target.instance == NO_INSTANCE || stack.item.instance == target.instance).then_some(stack)
    }

    /// The stored places of the perks of the item `target` names, in the order the client shows
    /// them (module notes); perks alike keep their order.
    pub(in crate::world) fn charm_order(&self, target: CharmTarget) -> Vec<u32> {
        let perks = self
            .charm_target(target)
            .map_or(&[][..], |stack| stack.perks.as_slice());
        let mut order: Vec<(u32, u32)> = (0..)
            .zip(perks)
            .map(|(at, perk)| (at, lowercase_crc32(perk)))
            .collect();
        order.sort_by_key(|(_, crc)| std::cmp::Reverse(*crc));
        order.into_iter().map(|(at, _)| at).collect()
    }

    /// Takes the charm out of perk slot `perk_index` (its stored place) of the item `target`
    /// names: the slot holds the empty perk of the charm's socket type again (server design, user
    /// 2026-12-30). A gem, a fixed perk and an empty slot stay.
    pub(in crate::world) fn remove_charm(
        &mut self,
        kits: &StarterKits,
        rolls: &ItemRolls,
        target: CharmTarget,
        perk_index: u32,
    ) -> Result<SlottedCharm, CharmRefusal> {
        let index = usize::try_from(perk_index).map_err(|_| CharmRefusal::WrongSlot)?;
        let stack = self
            .charm_target_mut(target)
            .ok_or(CharmRefusal::NoSuchItem)?;
        let current = stack
            .perks
            .get(index)
            .filter(|perk| !is_empty_perk(perk))
            .cloned()
            .ok_or(CharmRefusal::WrongSlot)?;
        let kind = rolls
            .perks
            .perk(&current)
            .map(|perk| perk.perk_type.as_str())
            .ok_or(CharmRefusal::WrongSlot)?;
        let empty = [SOCKET_OFFENSE, SOCKET_DEFENSE, SOCKET_SKILL]
            .into_iter()
            .find(|socket| {
                charm_perk_type(socket).is_some_and(|own| own.eq_ignore_ascii_case(kind))
            })
            .and_then(empty_perk)
            .ok_or(CharmRefusal::WrongSlot)?;
        let mut perks = stack.perks.clone();
        empty.clone_into(&mut perks[index]);
        let item_id = stack.item_id.clone();
        stack.set_perks(kits, perks);
        self.changed = true;
        self.unsaved = true;
        Ok(SlottedCharm {
            item_id,
            perk_id: empty.to_owned(),
            replaced: Some(current),
        })
    }

    /// Puts one gem or charm of bag slot `charm_slot` (instance `charm_instance`, all zero for
    /// any) into perk slot `perk_index` (its stored place) of the item `target` names (6983): the slot must hold
    /// the empty perk of the charm's socket type, or a gem perk when the charm is a gem and the
    /// item `CanReplaceGem`, or a charm perk of the charm's own socket type (player report
    /// 2026-12-28: the client offers it). Best guess: the old gem or charm is gone, as no capture
    /// replaced one. The
    /// slot takes a perk of the charm's bucket that fits the item and no other perk of it
    /// clashes with ([`nw_content::perks::PerkTable::pick`]); one charm leaves the bag. `below(n)`
    /// is a random number below `n`.
    #[allow(clippy::too_many_arguments, reason = "one request's fields")]
    pub(in crate::world) fn slot_charm(
        &mut self,
        kits: &StarterKits,
        rolls: &ItemRolls,
        target: CharmTarget,
        charm_slot: u32,
        charm_instance: [u8; RAW_ID_LEN],
        perk_index: u32,
        below: &mut impl FnMut(u32) -> u32,
    ) -> Result<SlottedCharm, CharmRefusal> {
        let (charm_id, _) = self.bag_item(charm_slot).ok_or(CharmRefusal::NoCharm)?;
        let charm_stack = self
            .bag
            .get(usize::try_from(charm_slot).map_err(|_| CharmRefusal::NoCharm)?)
            .and_then(Option::as_ref)
            .ok_or(CharmRefusal::NoCharm)?;
        if charm_stack.item.locked
            || (charm_instance != NO_INSTANCE && charm_stack.item.instance != charm_instance)
        {
            return Err(CharmRefusal::NoCharm);
        }
        let charm = rolls.item(charm_id).ok_or(CharmRefusal::NoCharm)?;
        let socket = charm.socket_type.as_deref().ok_or(CharmRefusal::NoCharm)?;
        let bucket = charm.resource_bucket.clone().ok_or(CharmRefusal::NoCharm)?;
        let empty = empty_perk(socket).ok_or(CharmRefusal::NoCharm)?;
        let stack = self.charm_target(target).ok_or(CharmRefusal::NoSuchItem)?;
        let item_id = stack.item_id.clone();
        let row = rolls.item(&item_id).ok_or(CharmRefusal::NoSuchItem)?;
        let named = usize::try_from(perk_index).map_err(|_| CharmRefusal::WrongSlot)?;
        let mut perks = stack.perks.clone();
        let current = perks.get(named).ok_or(CharmRefusal::WrongSlot)?;
        let replaces_gem = is_gem_socket(socket)
            && row.can_replace_gem
            && rolls
                .perks
                .perk(current)
                .is_some_and(|perk| perk.perk_type.eq_ignore_ascii_case(GEM_PERK_TYPE));
        let replaces_charm = charm_perk_type(socket).is_some_and(|kind| {
            rolls
                .perks
                .perk(current)
                .is_some_and(|perk| perk.perk_type.eq_ignore_ascii_case(kind))
        });
        if !current.eq_ignore_ascii_case(empty) && !replaces_gem && !replaces_charm {
            return Err(CharmRefusal::WrongSlot);
        }
        // The slot the player selected, also when another one of its kind is empty (user
        // 2026-12-29): the caller reads it from the client's order. The window opens with the
        // first slot selected (`charmpopup.luac`, `ShowCharms`).
        let index = named;
        let replaced = Some(current.clone()).filter(|perk| !perk.eq_ignore_ascii_case(empty));
        let held: Vec<String> = perks
            .iter()
            .enumerate()
            .filter(|(at, _)| *at != index)
            .map(|(_, perk_id)| perk_id.clone())
            .collect();
        let perk_id = rolls
            .perks
            .pick(&bucket, &item_id, &row.classes, &held, below)
            .ok_or(CharmRefusal::NoFittingPerk)?;
        if !self.take_from_slot(charm_slot, 1, ItemReason::Use) {
            return Err(CharmRefusal::NoCharm);
        }
        perks[index].clone_from(&perk_id);
        let stack = self
            .charm_target_mut(target)
            .ok_or(CharmRefusal::NoSuchItem)?;
        stack.set_perks(kits, perks);
        self.changed = true;
        self.unsaved = true;
        Ok(SlottedCharm {
            item_id,
            perk_id,
            replaced,
        })
    }
}

#[cfg(test)]
mod tests {
    use nw_content::item_rolls::{ItemRollRow, SOCKET_GEM};
    use nw_content::perks::{Perk, PerkBucketRow, PerkSheet, PerkSource, PerkTable, parts};
    use nw_messages::paperdoll::slot;

    use super::super::tests::{BACKSTORY, CHARACTER, SWORD, kits_with};
    use super::*;

    const GEM: &str = "OpalCutT4";
    const GEM_BUCKET: &str = "OpalCutT4";
    const EMPTY_GEM: &str = "PerkID_Gem_EmptyGemSlot";
    const WEAPON_GEM: &str = "PerkID_Gem_GambitGem4";
    const ARMOR_GEM: &str = "PerkID_Gem_ElementalWard4";
    const SWORD_PERK: &str = "PerkID_Weapon_DmgCrit";
    const GEMS: u32 = 2;

    fn perk(perk_id: &str, perk_type: &str, classes: &str) -> Perk {
        Perk {
            perk_id: perk_id.to_owned(),
            perk_type: perk_type.to_owned(),
            item_classes: parts(Some(classes)),
            excluded_classes: Vec::new(),
            labels: Vec::new(),
            display_name: Some(format!("@{perk_id}_Name")),
        }
    }

    fn rolls(can_replace_gem: bool) -> ItemRolls {
        let table = PerkTable::build(PerkSource {
            sheets: vec![PerkSheet {
                unique_id: "ItemPerks_Gems".to_owned(),
                perks: vec![
                    perk(EMPTY_GEM, "Gem", "EquippableMainHand+Armor"),
                    perk(WEAPON_GEM, "Gem", "EquippableMainHand"),
                    perk(ARMOR_GEM, "Gem", "Armor"),
                    perk(SWORD_PERK, "Generated", "EquippableMainHand"),
                ],
            }],
            buckets: vec![PerkBucketRow {
                id: GEM_BUCKET.to_owned(),
                chance: Some(1.0),
                entries: vec![ARMOR_GEM.to_owned(), WEAPON_GEM.to_owned()],
                ..PerkBucketRow::default()
            }],
            ..PerkSource::default()
        });
        ItemRolls::build(
            [
                ItemRollRow {
                    item_id: SWORD.to_owned(),
                    classes: parts(Some("Weapon+EquippableMainHand+Sword+Melee")),
                    can_replace_gem,
                    ..ItemRollRow::default()
                },
                ItemRollRow {
                    item_id: GEM.to_owned(),
                    classes: parts(Some("Resource")),
                    resource_bucket: Some(GEM_BUCKET.to_owned()),
                    socket_type: Some(SOCKET_GEM.to_owned()),
                    ..ItemRollRow::default()
                },
            ],
            table,
        )
    }

    /// The kit's gear with gems in the bag and the sword's perks `perks`: the gems' bag slot.
    fn gear_with_gems(perks: &[&str]) -> (Gear, StarterKits, u32) {
        let kits = kits_with(&[(GEM, "Resource")]);
        let mut gear = Gear::starter(&kits, CHARACTER, Some(BACKSTORY)).expect("gear");
        assert!(gear.add(kits.item(GEM).expect("gem"), GEMS, ItemReason::GmGive));
        let sword = gear
            .worn
            .iter_mut()
            .find(|(slot_id, _)| *slot_id == slot::MAIN_HAND_OPTION_1)
            .and_then(|(_, stack)| stack.as_mut())
            .expect("sword");
        sword.set_perks(&kits, perks.iter().map(|perk| (*perk).to_owned()).collect());
        let gem_slot = gear
            .bag_stacks()
            .iter()
            .find(|(_, item_id, _, _)| item_id == GEM)
            .map(|(bag_slot, ..)| *bag_slot)
            .expect("gems");
        (gear, kits, gem_slot)
    }

    fn sword_target() -> CharmTarget {
        CharmTarget {
            location: LOCATION_PAPERDOLL_SLOT,
            slot: slot::MAIN_HAND_OPTION_1,
            instance: NO_INSTANCE,
        }
    }

    fn sword_perks(gear: &Gear) -> Vec<String> {
        gear.charm_target(sword_target())
            .expect("sword")
            .perks
            .clone()
    }

    /// Slots a gem of bag slot `gem_slot` into perk slot `index` of `target`.
    fn try_slot(
        gear: &mut Gear,
        kits: &StarterKits,
        rolls: &ItemRolls,
        target: CharmTarget,
        gem_slot: u32,
        index: u32,
    ) -> Result<SlottedCharm, CharmRefusal> {
        gear.slot_charm(
            kits,
            rolls,
            target,
            gem_slot,
            NO_INSTANCE,
            index,
            &mut |_: u32| 0_u32,
        )
    }

    #[test]
    fn a_gem_fills_the_empty_slot_in_place_with_the_perk_that_fits() {
        let (mut gear, kits, gem_slot) = gear_with_gems(&[SWORD_PERK, EMPTY_GEM]);
        gear.take_unsaved();
        let slotted =
            try_slot(&mut gear, &kits, &rolls(false), sword_target(), gem_slot, 1).expect("slot");
        assert_eq!(slotted.item_id, SWORD);
        assert_eq!(slotted.perk_id, WEAPON_GEM);
        assert_eq!(sword_perks(&gear), [SWORD_PERK, WEAPON_GEM], "no new sort");
        assert_eq!(gear.bag_count(GEM), GEMS - 1);
        assert!(gear.take_unsaved().is_some(), "saved");
    }

    #[test]
    fn a_gem_needs_an_empty_slot_or_a_replaceable_gem() {
        let (mut gear, kits, gem_slot) = gear_with_gems(&[SWORD_PERK, WEAPON_GEM]);
        let fixed = rolls(false);
        for (index, why) in [
            (0, "a perk that is no socket"),
            (1, "a gem the item may not replace"),
            (4, "no such perk slot"),
        ] {
            assert_eq!(
                try_slot(&mut gear, &kits, &fixed, sword_target(), gem_slot, index),
                Err(CharmRefusal::WrongSlot),
                "{why}"
            );
        }
        assert_eq!(gear.bag_count(GEM), GEMS, "nothing taken");
        let replaceable = rolls(true);
        let replaced = try_slot(&mut gear, &kits, &replaceable, sword_target(), gem_slot, 1);
        assert_eq!(
            replaced.map(|slotted| slotted.perk_id),
            Ok(WEAPON_GEM.to_owned())
        );
        assert_eq!(gear.bag_count(GEM), GEMS - 1);
        let staff = CharmTarget {
            slot: slot::MAIN_HAND_OPTION_1 + 1,
            ..sword_target()
        };
        assert_eq!(
            try_slot(&mut gear, &kits, &replaceable, staff, gem_slot, 1),
            Err(CharmRefusal::NoSuchItem)
        );
    }

    /// A charm takes the place of a charm of its own socket type, of no other and of no fixed
    /// perk; the same charm again is refused and stays in the bag.
    #[test]
    fn a_charm_replaces_a_charm_of_its_own_type() {
        const NEW: &str = "PerkID_Slottable_New";
        const OLD: &str = "PerkID_Slottable_Old";
        const SKILL: &str = "PerkID_Slottable_Skill";
        let table = PerkTable::build(PerkSource {
            sheets: vec![PerkSheet {
                unique_id: "ItemPerks".to_owned(),
                perks: vec![
                    perk(NEW, "OffensiveCharm", "EquippableMainHand"),
                    perk(OLD, "OffensiveCharm", "EquippableMainHand"),
                    perk(SKILL, "SkillCharm", "EquippableMainHand"),
                    perk(SWORD_PERK, "Generated", "EquippableMainHand"),
                ],
            }],
            buckets: vec![PerkBucketRow {
                id: GEM_BUCKET.to_owned(),
                chance: Some(1.0),
                entries: vec![NEW.to_owned()],
                ..PerkBucketRow::default()
            }],
            ..PerkSource::default()
        });
        let rolls = ItemRolls::build(
            [
                ItemRollRow {
                    item_id: SWORD.to_owned(),
                    classes: parts(Some("Weapon+EquippableMainHand+Sword+Melee")),
                    ..ItemRollRow::default()
                },
                ItemRollRow {
                    item_id: GEM.to_owned(),
                    classes: parts(Some("Resource")),
                    resource_bucket: Some(GEM_BUCKET.to_owned()),
                    socket_type: Some("Offense".to_owned()),
                    ..ItemRollRow::default()
                },
            ],
            table,
        );
        let (mut gear, kits, slot) = gear_with_gems(&[SWORD_PERK, SKILL, OLD]);
        for index in [0, 1] {
            assert_eq!(
                try_slot(&mut gear, &kits, &rolls, sword_target(), slot, index),
                Err(CharmRefusal::WrongSlot)
            );
        }
        assert_eq!(gear.bag_count(GEM), GEMS, "nothing taken");
        try_slot(&mut gear, &kits, &rolls, sword_target(), slot, 2).expect("replaced");
        assert_eq!(sword_perks(&gear), [SWORD_PERK, SKILL, NEW]);
        assert_eq!(gear.bag_count(GEM), GEMS - 1, "one charm used");
        const EMPTY: &str = "PerkID_Charm_EmptyOffense";
        // Two slots of one kind: always the selected one, whichever of them is empty.
        for (before, index, after, replaced) in [
            ([OLD, EMPTY], 1, [OLD, NEW], None),
            ([OLD, EMPTY], 0, [NEW, EMPTY], Some(OLD)),
            ([EMPTY, OLD], 1, [EMPTY, NEW], Some(OLD)),
            ([EMPTY, EMPTY], 1, [EMPTY, NEW], None),
        ] {
            let (mut gear, kits, slot) = gear_with_gems(&before);
            let slotted =
                try_slot(&mut gear, &kits, &rolls, sword_target(), slot, index).expect("slotted");
            assert_eq!(sword_perks(&gear), after, "{before:?} slot {index}");
            assert_eq!(slotted.replaced.as_deref(), replaced);
        }
    }

    /// The whole request: the selected slot's charm is overwritten, and the player's bag gets
    /// the old charm or materials of it.
    #[test]
    fn an_overwritten_charm_pays_the_player() {
        use crate::world::tests::{NOW, SERVER_TIME, admit_at, connection, world_with_spawns};
        const PLAYER: u64 = 1;
        const NEW: &str = "PerkID_Slottable_New";
        const OLD_CHARM: &str = "OldCharm";
        const DUST: &str = "CharmDust";
        const SEAL: &str = "ChromaticSeal";
        const OLD: &str = "PerkID_Slottable_Old";
        const OVERWRITES: u32 = 40;
        const DUST_EACH: u32 = 100;
        let offense = |perk_id| perk(perk_id, "OffensiveCharm", "EquippableMainHand");
        let bucket = |id: &str, entry: &str| PerkBucketRow {
            id: id.to_owned(),
            chance: Some(1.0),
            entries: vec![entry.to_owned()],
            ..PerkBucketRow::default()
        };
        let charm = |id: &str| ItemRollRow {
            item_id: id.to_owned(),
            classes: parts(Some("Resource")),
            resource_bucket: Some(id.to_owned()),
            socket_type: Some("Offense".to_owned()),
            ..ItemRollRow::default()
        };
        let table = PerkTable::build(PerkSource {
            sheets: vec![PerkSheet {
                unique_id: "ItemPerks".to_owned(),
                perks: vec![offense(NEW), offense(OLD)],
            }],
            buckets: vec![bucket(GEM, NEW), bucket(OLD_CHARM, OLD)],
            ..PerkSource::default()
        });
        let sword = ItemRollRow {
            item_id: SWORD.to_owned(),
            classes: parts(Some("Weapon+EquippableMainHand+Sword+Melee")),
            ..ItemRollRow::default()
        };
        let mut world = world_with_spawns(Vec::new());
        let kits = kits_with(&[
            (GEM, "Resource"),
            (OLD_CHARM, "Resource"),
            (DUST, "Resource"),
            (SEAL, "Resource"),
        ]);
        world.content = std::sync::Arc::new(crate::player_content::PlayerContent {
            kits: kits.clone(),
            item_rolls: ItemRolls::build([sword, charm(GEM), charm(OLD_CHARM)], table),
            recipes: nw_content::crafting::Recipes::build(
                [nw_content::crafting::Recipe {
                    id: "Old_High".to_owned(),
                    item: OLD_CHARM.to_owned(),
                    quantity: 1,
                    ingredients: [(DUST, DUST_EACH), (SEAL, 1)]
                        .map(|(item, quantity)| nw_content::crafting::Ingredient {
                            kind: nw_content::crafting::IngredientKind::Item(item.to_owned()),
                            quantity,
                        })
                        .to_vec(),
                    stations: Vec::new(),
                }],
                [],
            ),
            ..Default::default()
        });
        let mut admit = admit_at(PLAYER, 0.0, true);
        admit.backstory = Some(BACKSTORY.to_owned());
        world.admit(&admit, NOW, SERVER_TIME).expect("admit");
        let entity = world.by_connection[&connection(PLAYER)];
        for _ in 0..OVERWRITES {
            let (gear, _, bag_slot) = gear_with_gems(&[OLD, OLD]);
            let mut player = world
                .world
                .get_mut::<crate::world::Player>(entity)
                .expect("player");
            let before = player.gear.replace(gear).expect("gear");
            let held = |item| before.bag_count(item);
            let (dust, charms, seals) = (held(DUST), held(OLD_CHARM), held(SEAL));
            let new = player.gear.as_mut().expect("gear");
            for (item, count) in [(DUST, dust), (OLD_CHARM, charms), (SEAL, seals)] {
                if count > 0 {
                    assert!(new.add(kits.item(item).expect("item"), count, ItemReason::GmGive));
                }
            }
            player.last_charm = None;
            let item = |location, slot| nw_messages::ItemRef {
                location,
                slot,
                instance: NO_INSTANCE,
                extra: 0,
            };
            let target = item(LOCATION_PAPERDOLL_SLOT, slot::MAIN_HAND_OPTION_1);
            world.slot_charm(entity, PLAYER, target, item(LOCATION_BAG, bag_slot), 1, NOW);
            let player = world
                .world
                .get::<crate::world::Player>(entity)
                .expect("player");
            let gear = player.gear.as_ref().expect("gear");
            assert_eq!(sword_perks(gear), [OLD, NEW], "the selected slot alone");
            let gained = |item, before| gear.bag_count(item) - before;
            assert!(gained(DUST, dust) <= 95);
            match gained(OLD_CHARM, charms) {
                0 => assert!(gained(SEAL, seals) <= 1),
                1 => assert_eq!(
                    (gained(DUST, dust), gained(SEAL, seals)),
                    (0, 0),
                    "the charm alone"
                ),
                more => panic!("{more} charms"),
            }
        }
        let player = world
            .world
            .get::<crate::world::Player>(entity)
            .expect("player");
        let gear = player.gear.as_ref().expect("gear");
        let (dust, charms) = (gear.bag_count(DUST), gear.bag_count(OLD_CHARM));
        assert!(
            (8..=32).contains(&charms),
            "about half of {OVERWRITES}: {charms}"
        );
        assert!((250..=1_900).contains(&dust), "about 950: {dust}");
        let seals = gear.bag_count(SEAL);
        assert!(
            (1..=22).contains(&seals),
            "about a quarter of {OVERWRITES}: {seals}"
        );
    }

    /// An item with two gem sockets (gem setting pins) takes a gem in each, unless the
    /// game's labels exclude the pair.
    #[cfg(feature = "local-data")]
    #[test]
    fn two_gem_sockets_take_two_gems() {
        let bundle =
            nw_content::ContentBundle::load(&nw_content::layout::repo_layout()).expect("bundle");
        let rolls = ItemRolls::from_tables(&bundle.tables);
        let mut refused = Vec::new();
        for item_id in [
            "Ring_Mythril_T52",
            "Amulet_Mythril_T52",
            "2hBow_Slots4_DropT5",
        ] {
            let item = rolls.item(item_id).expect("item");
            let pick = |gem: &ItemRollRow, held: &[String]| {
                let bucket = gem.resource_bucket.as_deref()?;
                rolls
                    .perks
                    .pick(bucket, item_id, &item.classes, held, &mut |_| 0)
            };
            let gems: Vec<_> = rolls
                .rows()
                .filter(|row| row.socket_type.as_deref() == Some(SOCKET_GEM))
                .filter_map(|gem| Some((gem, pick(gem, &[EMPTY_GEM.to_owned()])?)))
                .collect();
            println!("{item_id}: {} gems fit", gems.len());
            assert!(gems.len() > 10, "{item_id}: {}", gems.len());
            for (first, one) in &gems {
                for (second, _) in &gems {
                    if pick(second, std::slice::from_ref(one)).is_none() {
                        refused.push((item_id, first.item_id.clone(), second.item_id.clone()));
                    }
                }
            }
        }
        // The game's own exclusive labels keep two gems of one effect off an item; the others pair.
        let labels = |gem: &str, item_id: &str| {
            let item = rolls.item(item_id).expect("item");
            let bucket = rolls.item(gem).and_then(|row| row.resource_bucket.clone());
            let id = rolls
                .perks
                .pick(
                    &bucket.expect("bucket"),
                    item_id,
                    &item.classes,
                    &[],
                    &mut |_| 0,
                )
                .expect("perk");
            rolls.perks.perk(&id).expect("perk").labels.clone()
        };
        for (item_id, first, second) in &refused {
            let (one, two) = (labels(first, item_id), labels(second, item_id));
            assert!(
                one.iter().any(|label| two.contains(label)),
                "{item_id}: {first} {one:?} + {second} {two:?}"
            );
        }
        println!("{} pairs refused, all by a shared label", refused.len());
    }

    /// The charm perk types are those of the perks that charms give: no fixed perk of an item has
    /// one, and each perk of a charm has the type of its charm's socket.
    #[cfg(feature = "local-data")]
    #[test]
    fn charm_perk_types_name_charms_only() {
        let bundle =
            nw_content::ContentBundle::load(&nw_content::layout::repo_layout()).expect("bundle");
        let rolls = ItemRolls::from_tables(&bundle.tables);
        let mut given = std::collections::HashSet::new();
        let mut other = Vec::new();
        for charm in rolls.rows() {
            let Some(kind) = charm.socket_type.as_deref().and_then(charm_perk_type) else {
                continue;
            };
            let bucket = charm.resource_bucket.as_deref().expect("a bucket");
            for item in rolls.rows().filter(|row| row.item_id.contains("_DropT5")) {
                if let Some(id) =
                    rolls
                        .perks
                        .pick(bucket, &item.item_id, &item.classes, &[], &mut |_| 0)
                {
                    let perk = rolls.perks.perk(&id).expect("perk");
                    if !perk.perk_type.eq_ignore_ascii_case(kind) {
                        other.push((charm.item_id.clone(), id.clone(), perk.perk_type.clone()));
                    }
                    given.insert(id);
                }
            }
        }
        other.sort();
        other.dedup();
        println!("{} perks of charms; other type: {other:?}", given.len());
        assert!(given.len() > 100, "{}", given.len());
        assert!(other.is_empty(), "{other:?}");
        assert!(
            given
                .iter()
                .all(|id| !id.to_lowercase().contains("_fixed_")),
            "a charm gives a fixed perk"
        );
        for id in [
            "PerkID_Fixed_Armor_Conditioning_Thrust",
            "PerkID_Fixed_Armor_LifestealNoConsumable",
            "PerkID_Fixed_Weapon_HealOnDmg",
            "PerkID_Fixed_Ring_OnTargetDoT_DoTDurRed",
            "PerkID_Fixed_Earring_OnPotionFort",
        ] {
            let kind = &rolls.perks.perk(id).expect("fixed perk").perk_type;
            println!("{id}: {kind}");
            assert!(!kind.to_lowercase().ends_with("charm"), "{id}: {kind}");
        }
    }

    /// Every runeglass gem (socket type `Runeglass`) fits the gem socket of the soulmark gear: a
    /// weapon's or an armor piece's. Skipped without the game's tables.
    #[cfg(feature = "local-data")]
    #[test]
    fn every_runeglass_gem_goes_into_a_gem_socket() {
        /// The runeglass gems of build 25810808.
        const RUNEGLASS_GEMS: usize = 154;
        let bundle =
            nw_content::ContentBundle::load(&nw_content::layout::repo_layout()).expect("bundle");
        let rolls = ItemRolls::from_tables(&bundle.tables);
        let gear = [
            "2hBow_Slots4_DropT5",
            "1hDagger_Slot4_DropT5",
            "LightChest_Slots4_DropT5",
            "Ring_Slots4_DropT5",
            "Amulet_Slots4_DropT5",
            "Earring_Slots4_DropT5",
        ]
        .map(|id| rolls.item(id).expect("soulmark gear"));
        let mut gems = 0;
        for gem in rolls
            .rows()
            .filter(|row| row.item_id.starts_with("Runeglass_Gem_"))
        {
            gems += 1;
            let socket = gem.socket_type.as_deref().expect("a socket type");
            assert_eq!(empty_perk(socket), Some(EMPTY_GEM), "{}", gem.item_id);
            let bucket = gem.resource_bucket.as_deref().expect("a bucket");
            let held = [EMPTY_GEM.to_owned()];
            assert!(
                gear.iter().any(|item| rolls
                    .perks
                    .pick(bucket, &item.item_id, &item.classes, &held, &mut |_| 0)
                    .is_some()),
                "{} fits nothing",
                gem.item_id
            );
        }
        assert_eq!(gems, RUNEGLASS_GEMS);
    }

    /// Every charm made from an artifact's effect (design files `ACharm_*`) goes from its bucket
    /// into the gear its perk names, and into no other. Skipped without those design files.
    #[cfg(feature = "local-data")]
    #[test]
    fn every_artifact_charm_fits_the_gear_it_names() {
        const CHARM_PREFIX: &str = "ACharm_";
        let bundle =
            nw_content::ContentBundle::load(&nw_content::layout::repo_layout()).expect("bundle");
        let rolls = ItemRolls::from_tables(&bundle.tables);
        let gear = [
            "Sword",
            "Rapier",
            "GreatSword",
            "2hAxe",
            "2HHammer",
            "Spear",
            "Hatchet",
            "Flail",
            "Bow",
            "Musket",
            "Blunderbuss",
            "FireStaff",
            "LifeStaff",
            "IceMagic",
            "VoidGauntlet",
            "RoundShield",
            "KiteShield",
            "TowerShield",
            "EquippableHead+Armor",
            "EquippableChest+Armor",
            "EquippableHands+Armor",
            "EquippableLegs+Armor",
            "EquippableFeet+Armor",
            "EquippableAmulet",
            "EquippableRing",
            "EquippableToken",
        ];
        let samples: Vec<_> = gear
            .iter()
            .map(|class| {
                // A store skin holds the slot's class but not `Armor`.
                let classes: Vec<&str> = class.split('+').collect();
                (*class, rolls.first_of_classes(&classes).expect("an item"))
            })
            .collect();
        let mut charms = 0;
        for charm in rolls
            .rows()
            .filter(|row| row.item_id.starts_with(CHARM_PREFIX))
        {
            charms += 1;
            assert!(!charm.bind_on_pickup, "{} is not bound", charm.item_id);
            assert!(charm.socket_type.as_deref().and_then(empty_perk).is_some());
            let bucket = charm.resource_bucket.clone().expect("a bucket");
            let fitting: Vec<&str> = samples
                .iter()
                .filter(|(_, item)| {
                    let id =
                        rolls
                            .perks
                            .pick(&bucket, &item.item_id, &item.classes, &[], &mut |_| 0);
                    // A second one of the same charm does not go into the same item.
                    if let Some(id) = &id {
                        let twice = rolls.perks.pick(
                            &bucket,
                            &item.item_id,
                            &item.classes,
                            std::slice::from_ref(id),
                            &mut |_| 0,
                        );
                        assert_eq!(twice, None, "{} twice in {}", charm.item_id, item.item_id);
                    }
                    id.is_some()
                })
                .map(|(class, _)| *class)
                .collect();
            println!(
                "{} [{}]: {}",
                charm.item_id,
                charm.socket_type.as_deref().unwrap_or(""),
                if fitting.len() == samples.len() {
                    "all gear".to_owned()
                } else {
                    fitting.join(" ")
                }
            );
            assert!(!fitting.is_empty(), "{} fits nothing", charm.item_id);
        }
        println!("{charms} artifact charms");
        if charms > 0 {
            let swap = rolls.artifact_charms();
            let artifacts = rolls
                .rows()
                .filter(|row| row.classes.iter().any(|class| class == "Artifact"))
                .count();
            assert_eq!(swap.len(), artifacts, "every artifact has a charm");
            assert_eq!(swap["artifact_set1_mediumlegs"], ["ACharm_WellRounded"]);
            assert_eq!(
                swap["artifact_set1_2hstafffire"],
                ["ACharm_HellfiresFury", "ACharm_InnerPower"],
                "two effects, two charms"
            );
        }
    }

    /// The slots the player selects are the ones that change, on an item that took charms before:
    /// the requests of the live server of 2026-12-30, with the game's own perks.
    #[cfg(feature = "local-data")]
    #[test]
    fn the_selected_slot_changes_whatever_order_the_perks_are_stored_in() {
        use crate::world::tests::{NOW, SERVER_TIME, admit_at, connection, world_with_spawns};
        const PLAYER: u64 = 1;
        const GLOVES: &str = "LightHands_Slots4_DropT5";
        const BLIGHT: &str = "PerkID_Artifact_Set1_Blunderbuss";
        const GEM_PERK: &str = "PerkID_RuneglassGem_PhysicalSub_Heal";
        const CRIT: &str = "PerkID_Slottable_Common_DmgCrit";
        const FIXED: &str = "PerkID_Fixed_Armor_LifestealNoConsumable";
        const LEGS: &str = "PerkID_Artifact_Set1_LightLegs";
        const POISON: &str = "PerkID_Artifact_Set2_Bow";
        const EMPTY: &str = "PerkID_Charm_EmptyOffense";
        let bundle =
            nw_content::ContentBundle::load(&nw_content::layout::repo_layout()).expect("bundle");
        let mut world = world_with_spawns(Vec::new());
        let kits = StarterKits::from_tables(&bundle.tables);
        world.content = std::sync::Arc::new(crate::player_content::PlayerContent {
            kits: kits.clone(),
            item_rolls: ItemRolls::from_tables(&bundle.tables),
            recipes: nw_content::crafting::Recipes::from_tables(&bundle.tables),
            ..Default::default()
        });
        let mut admit = admit_at(PLAYER, 0.0, true);
        admit.backstory = Some(BACKSTORY.to_owned());
        world.admit(&admit, NOW, SERVER_TIME).expect("admit");
        let entity = world.by_connection[&connection(PLAYER)];
        let item = |location, slot| nw_messages::ItemRef {
            location,
            slot,
            instance: NO_INSTANCE,
            extra: 0,
        };
        // The gloves lie in the bag beside the charms.
        let start = |world: &mut crate::world::SimWorld, perks: &[&str]| -> (u32, u32, u32) {
            let mut player = world
                .world
                .get_mut::<crate::world::Player>(entity)
                .expect("player");
            player.last_charm = None;
            let mut gear = Gear::starter(&kits, CHARACTER, Some(BACKSTORY)).expect("gear");
            for id in [GLOVES, "ACharm_PoisonAffinity", "PerkCharm_DmgCrit"] {
                assert!(gear.add(kits.item(id).expect(id), 1, ItemReason::GmGive));
            }
            let slot = |gear: &Gear, id: &str| {
                let stacks = gear.bag_stacks();
                let found = stacks.iter().find(|(_, item, _, _)| item == id);
                found.map(|(slot, ..)| *slot).expect("slot")
            };
            let gloves = slot(&gear, GLOVES);
            let at = usize::try_from(gloves).expect("slot");
            let stack = gear.bag[at].as_mut().expect("gloves");
            stack.set_perks(&kits, perks.iter().map(|perk| (*perk).to_owned()).collect());
            let found = (
                gloves,
                slot(&gear, "ACharm_PoisonAffinity"),
                slot(&gear, "PerkCharm_DmgCrit"),
            );
            player.gear = Some(gear);
            found
        };
        let perks_of = |world: &crate::world::SimWorld, gloves: u32| -> Vec<String> {
            let player = world.world.get::<crate::world::Player>(entity).expect("player");
            let at = usize::try_from(gloves).expect("slot");
            let gear = player.gear.as_ref().expect("gear");
            gear.bag[at].as_ref().expect("gloves").perks.clone()
        };
        // 16:17:01: the player selected Blighted Enchantment, the game sent slot 2.
        let worn = [BLIGHT, GEM_PERK, CRIT, FIXED, LEGS];
        let (gloves, poison, _) = start(&mut world, &worn);
        let target = item(LOCATION_BAG, gloves);
        world.slot_charm(entity, PLAYER, target, item(LOCATION_BAG, poison), 2, NOW);
        assert_eq!(
            perks_of(&world, gloves),
            [POISON, GEM_PERK, CRIT, FIXED, LEGS],
            "Blighted Enchantment is gone, nothing else"
        );
        // One confirm that changes two slots: both numbers are of the order before it.
        let (gloves, poison, crit) = start(&mut world, &[EMPTY, GEM_PERK, FIXED, BLIGHT, LEGS]);
        let target = item(LOCATION_BAG, gloves);
        let shown = {
            let player = world.world.get::<crate::world::Player>(entity).expect("player");
            player.gear.as_ref().expect("gear").charm_order(CharmTarget {
                location: LOCATION_BAG,
                slot: gloves,
                instance: NO_INSTANCE,
            })
        };
        let named = |stored: u32| -> u32 {
            let at = shown.iter().position(|place| *place == stored);
            u32::try_from(at.expect("shown")).expect("place")
        };
        for (charm, stored) in [(crit, 3), (poison, 0)] {
            let charm = item(LOCATION_BAG, charm);
            world.slot_charm(entity, PLAYER, target, charm, named(stored), NOW);
        }
        assert_eq!(perks_of(&world, gloves), [POISON, GEM_PERK, FIXED, CRIT, LEGS]);
        // Taking a charm out: the item named as its own charm. A gem and a fixed perk stay.
        // The first one comes as the launcher's button sends it.
        let (gloves, ..) = start(&mut world, &worn);
        world.transmog_call(
            &connection(PLAYER),
            nw_messages::transmog::TransmogClientMsg::SetHidingSkinOnSlot {
                header: nw_messages::FacetHeader {
                    target: 0,
                    entity: 0,
                },
                slot: 4_194_304 + (LOCATION_BAG * 65_536 + gloves) * 8 + 2,
                hide: true,
            },
        );
        let after = [EMPTY, GEM_PERK, CRIT, FIXED, LEGS];
        assert_eq!(perks_of(&world, gloves), after);
        for (shown, what) in [(0, "gem"), (3, "fixed perk"), (9, "no slot")] {
            let (gloves, ..) = start(&mut world, &worn);
            let target = item(LOCATION_BAG, gloves);
            world.slot_charm(entity, PLAYER, target, target, shown, NOW);
            assert_eq!(perks_of(&world, gloves), worn, "{what}");
        }
        let (gloves, ..) = start(&mut world, &after);
        let target = item(LOCATION_BAG, gloves);
        for shown in 0..5 {
            world.slot_charm(entity, PLAYER, target, target, shown, NOW);
        }
        assert_eq!(
            perks_of(&world, gloves),
            [
                EMPTY,
                GEM_PERK,
                EMPTY,
                FIXED,
                "PerkID_Charm_EmptyDefense"
            ],
            "every charm out, an empty slot stays empty"
        );
    }
}
