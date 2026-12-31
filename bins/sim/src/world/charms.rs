// SPDX-License-Identifier: AGPL-3.0-or-later
//! Gems and charms put into items (6983 and 7038, run-15 items2 study) and the notification
//! counts the answer carries.
//!
//! Retail MSQ15 (9 of 9 requests): about 40 ms after a 6983 the server sent one empty storage
//! search (7048: the gem stack changed; the world sends it with the item change), then 3234
//! `CharmSlotRequestsSucceeded` with the perk's `DisplayName` (`perkname`) and the item's `Name`
//! (`itemname`), then 3236 with that notification's count one higher; the item's records carry
//! the new perk. No coins and no other currency moved. The client sends 7038 about 170 ms after
//! each 6983 and when the charm window closes; retail answered it with nothing, and this server
//! keeps no pending request for it to drop. A refusal has its own notification,
//! `CharmSlotRequestsFailed` (best guess: sent alone, as 3233, since no capture holds one).

use std::sync::Arc;

use bevy_ecs::entity::Entity;
use nw_content::crafting::Recipes;
use nw_content::item_rolls::ItemRolls;
use nw_formats::objectstream::lowercase_crc32;
use nw_messages::item_calls::LOCATION_BAG;
use nw_messages::items::{PERK_SLOTS, SYNC_SALVAGE_GEAR};
use nw_messages::wire::RAW_ID_LEN;
use nw_messages::{
    ItemRef, Replacement, SendNotificationMsg, SendNotificationWithReplacementsMsg, ServerMessage,
};

use super::gear::{CharmRefusal, CharmTarget, ItemReason};
use super::{Player, SimWorld, send_now};

/// The notification of a slotted gem or charm.
const CHARM_SLOTTED: &str = "CharmSlotRequestsSucceeded";
/// The notification of a refused one.
const CHARM_REFUSED: &str = "CharmSlotRequestsFailed";
/// The most of each crafting material an overwritten charm gives back, percent (user
/// 2026-12-29).
const MATERIALS_BACK_PERCENT: u32 = 95;
/// One in this many overwritten charms comes back itself (user 2026-12-29: 50 %); the others
/// give materials.
const CHARM_BACK_ONE_IN: u32 = 2;
/// One in this many of those gives its seal or matrix back (user 2026-12-29: 50 %).
const SEAL_BACK_ONE_IN: u32 = 2;
/// The seal of a perk charm's recipe, and how the matrices of an artifact charm's begin.
const SEAL: &str = "ChromaticSeal";
const MATRIX_PREFIX: &str = "Matrix_";
/// The chat line for a charm taken out.
const CHARM_REMOVED: &str = "The charm is removed. The slot is empty again.";
/// The placeholder of the perk's name.
const PERK_NAME_KEY: &str = "perkname";
/// The placeholder of the item's name.
const ITEM_NAME_KEY: &str = "itemname";

/// How long after a charm request the same one again is a repeat, ms: the live client asked twice
/// for one confirm (2026-12-27), and a repeat would use a second gem up or show a false refusal.
const REPEAT_MS: u64 = 2_000;
/// How long the requests of one confirm take to come in, ms: they name slots of the order the
/// window showed, before the first of them changed it (live 2026-12-30: 3 ms from first to last).
const ONE_CONFIRM_MS: u64 = 700;
/// The stored place of a slot that the item does not have.
const NO_PLACE: u32 = u32::MAX;

/// The last charm request of a player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct LastCharmRequest {
    target: ItemRef,
    charm: ItemRef,
    perk_index: u32,
    at_ms: u64,
    /// The stored places of the target's perks in the order the client showed them, and since
    /// when that order counts.
    order: [u32; PERK_SLOTS],
    order_ms: u64,
}

impl LastCharmRequest {
    /// Whether `next` asks for the same within [`REPEAT_MS`].
    fn repeated_by(&self, next: &Self) -> bool {
        (self.target, self.charm, self.perk_index) == (next.target, next.charm, next.perk_index)
            && next.at_ms.saturating_sub(self.at_ms) < REPEAT_MS
    }

    /// Whether `next` comes from the same confirm on the same item.
    fn same_confirm(&self, next: &Self) -> bool {
        self.target == next.target && next.at_ms.saturating_sub(self.order_ms) < ONE_CONFIRM_MS
    }
}

/// What the player gets for the charm of perk `perk_id` that another one overwrote (server
/// design, user 2026-12-29): by a chance of one in [`CHARM_BACK_ONE_IN`] the charm itself. Else
/// its materials: by a chance of one in [`SEAL_BACK_ONE_IN`] the seal or matrix, and of each other
/// material a random share of up to [`MATERIALS_BACK_PERCENT`], rounded down. The cheapest recipe
/// counts, so that no craft gives more than it took. Nothing for a gem.
fn overwritten_gives(
    rolls: &ItemRolls,
    recipes: &Recipes,
    perk_id: &str,
    below: &mut impl FnMut(u32) -> u32,
) -> Vec<(String, u32)> {
    let Some(charm) = rolls.charm_of_perk(perk_id) else {
        return Vec::new();
    };
    if below(CHARM_BACK_ONE_IN) == 0 {
        return vec![(charm.to_owned(), 1)];
    }
    let mut items = Vec::new();
    for part in recipes
        .cheapest_making(charm)
        .into_iter()
        .flat_map(|recipe| &recipe.ingredients)
    {
        let Some(item) = recipes.item_for(part) else {
            continue;
        };
        let back = if is_seal(&item) {
            part.quantity * u32::from(below(SEAL_BACK_ONE_IN) == 0)
        } else {
            part.quantity * below(MATERIALS_BACK_PERCENT + 1) / 100
        };
        if back > 0 {
            items.push((item, back));
        }
    }
    items
}

/// Whether `item` is the seal or a matrix of a charm's recipe.
fn is_seal(item: &str) -> bool {
    item.eq_ignore_ascii_case(SEAL) || item.starts_with(MATRIX_PREFIX)
}

/// From here on the slot number of a "hide the skin of a slot" request is the launcher's "Remove
/// Charm" button and no paperdoll slot.
const TAKE_OUT: u32 = 1 << 22;

/// The item and the perk slot that a "hide the skin of a slot" request of slot `slot` asks to
/// empty; `None` for a real one. The game itself sends a charm request only with a real charm of
/// the bag, and a lock request only for some items, but this one always (seen in game
/// 2026-12-30). The number is [`TAKE_OUT`] + (location * 65536 + item slot) * 8 + perk slot, which
/// the scripts' 24-bit numbers hold exactly.
pub(super) fn taken_out(slot: u32) -> Option<(ItemRef, u32)> {
    let mark = slot.checked_sub(TAKE_OUT)?;
    let item = ItemRef {
        location: mark >> 19,
        slot: (mark >> 3) & 0xFFFF,
        instance: [0; RAW_ID_LEN],
        extra: 0,
    };
    (item.location <= 4).then_some((item, mark & 7))
}

impl SimWorld {
    /// Player `number` (`entity`) puts the gem or charm `charm` into perk slot `perk_index` of
    /// the item `target` (6983); the answer is the success or the refusal notification and the
    /// counts. A charm it overwrites gives the player something back ([`overwritten_gives`]).
    #[allow(clippy::too_many_arguments, reason = "one request's fields")]
    pub(super) fn slot_charm(
        &mut self,
        entity: Entity,
        number: u64,
        target: ItemRef,
        charm: ItemRef,
        perk_index: u32,
        now_ms: u64,
    ) {
        let mut request = LastCharmRequest {
            target,
            charm,
            perk_index,
            at_ms: self.server_ms,
            order: [NO_PLACE; PERK_SLOTS],
            order_ms: self.server_ms,
        };
        let place = CharmTarget {
            location: target.location,
            slot: target.slot,
            instance: target.instance,
        };
        // The item named as its own charm: the player takes the charm of the slot out (the
        // launcher's charm window, user 2026-12-30).
        let removes = (charm.location, charm.slot) == (target.location, target.slot);
        let content = Arc::clone(&self.content);
        let dice = &mut self.dice;
        let Some(mut player) = self.world.get_mut::<Player>(entity) else {
            return;
        };
        let player = &mut *player;
        let connection = player.connection.clone();
        if player
            .last_charm
            .is_some_and(|last| last.repeated_by(&request))
        {
            tracing::info!(
                player = number,
                ?target,
                ?charm,
                perk_index,
                "charm request repeated, ignored"
            );
            return;
        }
        if let Some(last) = player.last_charm.filter(|last| last.same_confirm(&request)) {
            (request.order, request.order_ms) = (last.order, last.order_ms);
        } else if let Some(gear) = player.gear.as_ref() {
            for (shown, stored) in request.order.iter_mut().zip(gear.charm_order(place)) {
                *shown = stored;
            }
        }
        player.last_charm = Some(request);
        let stored = usize::try_from(perk_index)
            .ok()
            .and_then(|shown| request.order.get(shown).copied())
            .unwrap_or(NO_PLACE);
        let result = if removes {
            player
                .gear
                .as_mut()
                .ok_or(CharmRefusal::NoSuchItem)
                .and_then(|gear| {
                    gear.remove_charm(&content.kits, &content.item_rolls, place, stored)
                })
        } else if charm.location != LOCATION_BAG {
            Err(CharmRefusal::NoCharm)
        } else {
            player
                .gear
                .as_mut()
                .ok_or(CharmRefusal::NoSuchItem)
                .and_then(|gear| {
                    gear.slot_charm(
                        &content.kits,
                        &content.item_rolls,
                        place,
                        charm.slot,
                        charm.instance,
                        stored,
                        &mut |below| dice.below(below),
                    )
                })
        };
        let given = match &result {
            Ok(slotted) => slotted
                .replaced
                .as_deref()
                .map(|perk| {
                    overwritten_gives(&content.item_rolls, &content.recipes, perk, &mut |below| {
                        dice.below(below)
                    })
                })
                .unwrap_or_default(),
            Err(_) => Vec::new(),
        };
        if removes && let Ok(slotted) = &result {
            tracing::info!(player = number, item = %slotted.item_id, removed = ?slotted.replaced, perk_index, stored, "charm removed");
            let character = player.character;
            self.queue_system_lines(vec![character], vec![CHARM_REMOVED.to_owned()]);
            self.charm_gives_back(number, given, now_ms);
            return;
        }
        let (notification, shown) = match result {
            Ok(slotted) => {
                tracing::info!(player = number, item = %slotted.item_id, perk = %slotted.perk_id, replaced = ?slotted.replaced, perk_index, stored, "gem or charm slotted");
                let perk_name = content
                    .item_rolls
                    .perks
                    .perk(&slotted.perk_id)
                    .and_then(|perk| perk.display_name.clone())
                    .unwrap_or(slotted.perk_id);
                let item_name = content
                    .item_names
                    .of(&slotted.item_id)
                    .map_or(slotted.item_id.clone(), str::to_owned);
                let notification = lowercase_crc32(CHARM_SLOTTED);
                let replacements = vec![
                    Replacement {
                        key: lowercase_crc32(PERK_NAME_KEY),
                        text: perk_name.into_bytes(),
                    },
                    Replacement {
                        key: lowercase_crc32(ITEM_NAME_KEY),
                        text: item_name.into_bytes(),
                    },
                ];
                (
                    notification,
                    ServerMessage::SendNotificationWithReplacements(
                        SendNotificationWithReplacementsMsg::to(number, notification, replacements),
                    ),
                )
            }
            Err(refusal) => {
                tracing::info!(
                    player = number,
                    ?refusal,
                    ?target,
                    ?charm,
                    perk_index,
                    stored,
                    "gem or charm refused"
                );
                let notification = lowercase_crc32(CHARM_REFUSED);
                (
                    notification,
                    ServerMessage::SendNotification(SendNotificationMsg::to(number, notification)),
                )
            }
        };
        let Some(sync) = self
            .world
            .get_mut::<Player>(entity)
            .map(|mut player| player.notification_sync(notification))
        else {
            return;
        };
        send_now(&mut self.combat_messages, &connection, &[shown, sync]);
        self.charm_gives_back(number, given, now_ms);
    }

    /// Gives player `number` what an overwritten or removed charm gives back.
    fn charm_gives_back(&mut self, number: u64, given: Vec<(String, u32)>, now_ms: u64) {
        if !given.is_empty() {
            tracing::info!(player = number, ?given, "a charm that is gone gives back");
            let items = given.into_iter().map(|item| (item, None)).collect();
            let reason = (SYNC_SALVAGE_GEAR, ItemReason::Salvage);
            self.give_drops(number, items, reason, now_ms);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_marked_hide_skin_request_takes_a_charm_out() {
        for (location, slot, place) in [(2, 2, 1), (1, 371, 4), (1, 0, 0), (4, 65_535, 7)] {
            let sent = TAKE_OUT + (location * 65_536 + slot) * 8 + place;
            assert!(sent < 1 << 24, "exact in the scripts' numbers");
            let (item, index) = taken_out(sent).expect("marked");
            assert_eq!((item.location, item.slot, index), (location, slot, place));
            assert_eq!(item.instance, [0; RAW_ID_LEN], "by its place alone");
        }
        for real in 0..64 {
            assert!(taken_out(real).is_none(), "a paperdoll slot");
        }
        assert!(taken_out(u32::MAX).is_none());
    }

    #[test]
    fn the_same_request_at_once_is_a_repeat() {
        let item = |slot| ItemRef {
            location: LOCATION_BAG,
            slot,
            instance: [0; 16],
            extra: 0,
        };
        let first = LastCharmRequest {
            target: item(1),
            charm: item(9),
            perk_index: 0,
            at_ms: 1_000,
            order: [NO_PLACE; PERK_SLOTS],
            order_ms: 1_000,
        };
        let at = |at_ms| {
            let mut next = first;
            next.at_ms = at_ms;
            next
        };
        assert!(first.repeated_by(&at(1_000)) && first.repeated_by(&at(1_200)));
        assert!(
            !first.repeated_by(&at(1_000 + REPEAT_MS)),
            "asked again later"
        );
        let other_slot = LastCharmRequest {
            perk_index: 1,
            ..first
        };
        assert!(!first.repeated_by(&other_slot), "two charms of one confirm");
        let other_charm = LastCharmRequest {
            charm: item(10),
            ..first
        };
        assert!(!first.repeated_by(&other_charm));
        let soon = LastCharmRequest {
            at_ms: 1_100,
            ..other_slot
        };
        assert!(first.same_confirm(&soon), "the order of the open window");
        let later = LastCharmRequest {
            at_ms: 1_000 + ONE_CONFIRM_MS,
            ..other_slot
        };
        assert!(!first.same_confirm(&later), "the window was opened again");
    }

    /// Every craftable charm of the game: the charm alone on one side of the coin; on the other
    /// its seal or matrix by a second coin, and never more than 95 % of any other material.
    #[cfg(feature = "local-data")]
    #[test]
    fn an_overwritten_charm_gives_materials_and_maybe_itself() {
        let bundle =
            nw_content::ContentBundle::load(&nw_content::layout::repo_layout()).expect("bundle");
        let rolls = ItemRolls::from_tables(&bundle.tables);
        let recipes = Recipes::from_tables(&bundle.tables);
        let (mut craftable, mut sealed, mut without) = (0, 0, Vec::new());
        let mut other_tokens = std::collections::BTreeSet::new();
        for row in rolls.rows() {
            let socket = row.socket_type.as_deref().unwrap_or_default();
            if nw_content::charms::charm_perk_type(socket).is_none() {
                continue;
            }
            let bucket = row.resource_bucket.as_deref().expect("bucket");
            for perk in rolls.perks.bucket_perks(bucket) {
                let charm = rolls.charm_of_perk(perk).expect("charm").to_owned();
                let won = overwritten_gives(&rolls, &recipes, perk, &mut |_| 0);
                assert_eq!(won, [(charm.clone(), 1)], "the charm alone");
                let plain = overwritten_gives(&rolls, &recipes, perk, &mut |below| below - 1);
                assert!(
                    plain.iter().all(|(item, _)| !is_seal(item)),
                    "{charm}: no seal"
                );
                // The first coin lost, the seal's coin won, the most of the rest.
                let mut first = true;
                let most = overwritten_gives(&rolls, &recipes, perk, &mut |below| {
                    if below > 2 || std::mem::take(&mut first) {
                        below - 1
                    } else {
                        0
                    }
                });
                assert!(most.iter().all(|(item, _)| *item != charm), "{charm}");
                let Some(recipe) = recipes.cheapest_making(&charm) else {
                    without.push(charm);
                    continue;
                };
                craftable += 1;
                // Six dagger charms are traded for tokens alone, without a seal.
                let seals = |items: &mut dyn Iterator<Item = (String, u32)>| -> u32 {
                    items
                        .filter(|(item, _)| is_seal(item))
                        .map(|(_, count)| count)
                        .sum()
                };
                let asked =
                    seals(&mut recipe.ingredients.iter().filter_map(|part| {
                        recipes.item_for(part).map(|item| (item, part.quantity))
                    }));
                sealed += asked;
                assert_eq!(seals(&mut most.iter().cloned()), asked, "{charm}: the seal");
                assert_eq!(
                    most.len(),
                    recipe.ingredients.len(),
                    "{charm}: of every material"
                );
                for other in recipes.iter() {
                    if !other.item.eq_ignore_ascii_case(&charm) || other.quantity != 1 {
                        continue;
                    }
                    for (item, back) in most.iter().filter(|(item, _)| !is_seal(item)) {
                        let taken: u32 = other
                            .ingredients
                            .iter()
                            .filter(|part| recipes.item_for(part).as_ref() == Some(item))
                            .map(|part| part.quantity)
                            .sum();
                        // A dagger charm's other trade takes another token.
                        if taken == 0 && other.id != recipe.id {
                            other_tokens.insert(charm.clone());
                            continue;
                        }
                        assert!(
                            back * 100 <= taken * 95,
                            "{charm}: {item} {back} of {taken}"
                        );
                    }
                }
            }
        }
        assert!(
            other_tokens
                .iter()
                .all(|charm| charm.starts_with("PerkCharm_Dagger_")),
            "{other_tokens:?}"
        );
        without.sort();
        without.dedup();
        println!("{craftable} perks of craftable charms; no recipe: {without:?}");
        assert!(craftable > 100 && sealed > 100, "{craftable} {sealed}");
        let gem = overwritten_gives(&rolls, &recipes, "PerkID_Gem_EmptyGemSlot", &mut |_| 0);
        assert!(gem.is_empty(), "a gem gives nothing");
    }

    #[test]
    fn the_placeholders_are_the_retail_keys() {
        /// The retail keys of `perkname` and `itemname` (notifications note).
        const RETAIL_PERK_NAME: u32 = 0xc793_6637;
        const RETAIL_ITEM_NAME: u32 = 0xf45d_1cce;
        assert_eq!(lowercase_crc32(PERK_NAME_KEY), RETAIL_PERK_NAME);
        assert_eq!(lowercase_crc32(ITEM_NAME_KEY), RETAIL_ITEM_NAME);
    }
}
