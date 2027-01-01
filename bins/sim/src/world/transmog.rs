// SPDX-License-Identifier: AGPL-3.0-or-later
//! Skins, the transmog collection and the paperdoll dye of a player (run-15 items2 study).
//!
//! **Collection.** The account's skins (world table `account_skin`) are the appearances of the
//! items its characters held and the free skins ([`nw_content::skins`]). With the setting
//! `javelin.transmog-own-all-appearances` every known skin may be worn, store, Twitch and season
//! skins too; without it those are never granted. A player's held items are scanned every
//! [`SCAN_INTERVAL_MS`]; a new skin and the first load go to the database as a [`SkinJob`]
//! ([`SimWorld::take_skin_jobs`], answered by [`SimWorld::skins_collected`]).
//!
//! **Retail answers (Observed, `Hive_Transmog`, `HiveChangeSkins`, `Hive_Dye`, newchar
//! 2026-09-18).** At login two 5792: the character's empty global `ItemPool`, then the
//! account's `SkinCollection`. A skin enable (5692) answers with a 5771 (the worn item's
//! `ItemPool` entry and the skin's `EquippedSkins` entry with its dye) 100 to 130 ms later, then
//! 5985 (skin, slot), then the paperdoll change; a disable (5693) with a 5771 (the pool entry's
//! emptied `SkinSlot` link and the skin's entry, gone) and 5985 (0, slot). A dye (2224) takes
//! the dye items of its listed bag slots and answers, per dyed skin, a 5771 and 6147 (skin,
//! true). The screen flags (5302, 6105, 6463, 6486) had no answer in any capture. A skin hide
//! (5978) has no answer message either; the paperdoll's `hideSkins` list carries it (retail
//! `Hive_Transmog`: the slot's entry in the paperdoll change after each 5978).
//!
//! **A skin keeps its dye** (user 2026-12-28; retail `EquippedSkins` has one entry per skin of
//! the character). The dye given to a skin is saved per character (world table
//! `character_skin_dye`) and the skin has it again on every item it goes on later.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use bevy_ecs::component::Component;
use bevy_ecs::entity::Entity;
use nw_bus::ConnectionRef;
use nw_db::{AccountSkins, DbError};
use nw_messages::inventories::{
    ITEM_TYPE_INSTANCE, ITEM_TYPE_SKIN, REGIONALITY_GLOBAL, REGIONALITY_PERSONAL,
};
use nw_messages::items::{DYE_BYTES, SYNC_CRAFT_USED};
use nw_messages::wire::RAW_ID_LEN;
use nw_messages::{
    FacetHeader, INVENTORIES, InventoriesMsg, InventoryKey, ItemData, ItemLook, ServerMessage,
    ServiceInventory, ServiceItem, ServiceRequest, SkinError, TransmogClientMsg, TransmogServerMsg,
    transmog_header,
};
use uuid::Uuid;

use super::gear::ItemReason;
use super::{Player, SimWorld, send_now};

/// How often a player's held items are scanned for new skins (an engine timing, not a game
/// value: retail adds a skin when the item comes).
pub const SCAN_INTERVAL_MS: u64 = 1_000;
/// How long a failed skin job waits before the next try.
const RETRY_MS: u64 = 30_000;
/// The inventory type of the item pool.
const ITEM_POOL: &str = "ItemPool";
/// The inventory type of an account's skins.
const SKIN_COLLECTION: &str = "SkinCollection";
/// The inventory type of a character's dyed skins.
const EQUIPPED_SKINS: &str = "EquippedSkins";
/// The scope of an item-pool entry.
const GLOBAL_SCOPE: &str = "global";
/// The name of the link from an item-pool entry to its skin.
const SKIN_SLOT_LINK: &str = "SkinSlot";
/// The member of a collected skin.
const IS_COLLECTED: &str = "isCollected";
/// The most skins of one `SkinCollection` page (Observed, `Hive_Transmog`: 1962 skins in pages
/// of 1000 and 962).
const SKINS_PER_PAGE: usize = 1000;
/// The item type name of a skin in a page key (Observed, `Hive_Transmog`).
const SKIN_ITEM_NAME: &str = "Appearance";
/// The field mark of a page key.
const PAGE_KEY_MARK: &str = "##";
/// The owner text of an account's inventories: this and the persona id (the account id).
const ACCOUNT_OWNER_PREFIX: &str = "new-world|";
/// The value of a set integer flag member.
const MEMBER_SET: u64 = 1;
/// The version retail gives a new entry and an inventory listed at login.
const FIRST_VERSION: u64 = 1;
/// The source action of a new entry (retail 0).
const SOURCE_ADDED: u32 = 0;
/// The source action of a changed entry (retail 2, the pool entry of a disable).
const SOURCE_CHANGED: u32 = 2;
/// The transaction id of an entry that is not found.
const NO_TRANSACTION: [u8; RAW_ID_LEN] = [0; RAW_ID_LEN];
/// The dye members of an `EquippedSkins` entry, in the order retail sends them, with the dye
/// channel each holds (record channels R, G, B, A).
const DYE_MEMBERS: [(&str, usize); DYE_BYTES] = [("a", 3), ("b", 2), ("g", 1), ("r", 0)];
/// The chat line of a dye call with too few dyes.
const TOO_FEW_DYES: &str = "You do not have enough dyes for that. Dyes in your bag and from the \
    store count, dyes in a storage do not show here. The store sells them for free.";
/// A dye channel without a dye.
const NO_DYE: u8 = 0;

/// The transmog collection of a player as this sim knows it.
#[derive(Component, Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Wardrobe {
    /// Its account, once the collection is loaded.
    account: Option<Uuid>,
    /// The account's skins.
    collected: BTreeSet<u32>,
    /// Skins to add to the account.
    pending: BTreeSet<u32>,
    /// The dye the character gave each skin.
    dyes: BTreeMap<u32, [u8; DYE_BYTES]>,
    /// The dyes of these skins are still to be saved.
    unsaved_dyes: BTreeSet<u32>,
    /// A skin job runs.
    asking: bool,
    /// The login's 5792 are still due to its client.
    owes_inventories: bool,
    /// The next scan of its items.
    next_scan_ms: u64,
    /// No job before this time (after a failed one).
    retry_at_ms: u64,
    /// The version of its service entries.
    version: u64,
}

impl Wardrobe {
    /// The dye of `skin` is `dye` now, to be saved.
    fn dye_skin(&mut self, skin: u32, dye: [u8; DYE_BYTES]) {
        if self.dyes.insert(skin, dye) != Some(dye) {
            self.unsaved_dyes.insert(skin);
        }
    }

    /// The look `look` comes off an item: a dye its skin got before dyes were kept per skin is
    /// kept from here on.
    fn keep_dye_of(&mut self, look: &ItemLook) {
        if look.appearance != 0
            && look.skin_dye != [NO_DYE; DYE_BYTES]
            && !self.dyes.contains_key(&look.appearance)
        {
            self.dye_skin(look.appearance, look.skin_dye);
        }
    }
}

/// A skin job: add `collect` to the account of `character`, save the dyes `dyed` of its skins
/// and load both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkinJob {
    /// The player's entity number.
    pub number: u64,
    /// The player's character.
    pub character: Uuid,
    /// The skins to add.
    pub collect: Vec<u32>,
    /// The skins the character dyed, with their dyes.
    pub dyed: Vec<(u32, [u8; DYE_BYTES])>,
}

/// Why a transmog call was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TransmogRefusal {
    /// The collection is not loaded yet.
    NotLoaded,
    /// The account has not collected the skin.
    NotCollected,
    /// No item is worn in the slot.
    NoItem,
    /// The skin does not go on the item.
    WrongKind,
    /// The slot's item shows no skin.
    NoSkin,
    /// The bag, the storages and the account hold too few dyes.
    NotEnoughDyes,
}

impl TransmogRefusal {
    /// The reason the client shows for a skin call.
    const fn skin_error(self) -> SkinError {
        match self {
            Self::NotLoaded => SkinError::NotReady,
            Self::NotCollected => SkinError::NotUnlocked,
            Self::NoItem => SkinError::NoItem,
            Self::WrongKind => SkinError::WrongKind,
            Self::NoSkin | Self::NotEnoughDyes => SkinError::InvalidRequest,
        }
    }
}

/// The worn item a skin call names, as the answer needs it.
struct WornForSkin {
    /// The player's character id text.
    character: String,
    /// The next version of the player's service entries.
    version: u64,
    /// The item's class parts.
    classes: Vec<String>,
    /// The item's instance id.
    instance: [u8; RAW_ID_LEN],
    /// The item's look.
    look: ItemLook,
}

/// A random transaction or request id.
fn random_id() -> [u8; RAW_ID_LEN] {
    Uuid::new_v4().into_bytes()
}

/// The request context of an answer to the player of entity number `number`.
fn service_request(number: u64, regionality: u32) -> ServiceRequest {
    ServiceRequest {
        header: FacetHeader::of(INVENTORIES, number),
        regionality,
        request: random_id(),
        group: random_id(),
        requester: transmog_header(number).target,
    }
}

/// The upper-case hex id of an item instance (retail `ItemPool` ids).
fn instance_hex(instance: &[u8; RAW_ID_LEN]) -> String {
    instance.iter().map(|byte| format!("{byte:02X}")).collect()
}

/// The item-pool entry of the worn item `instance` of `character` at `version`.
fn pool_entry(
    instance: &[u8; RAW_ID_LEN],
    character: &str,
    version: u64,
    source: u32,
    link: Option<&str>,
) -> ServiceItem {
    ServiceItem {
        item_type: ITEM_TYPE_INSTANCE,
        id: instance_hex(instance),
        scope: GLOBAL_SCOPE.to_owned(),
        source,
        inventory: InventoryKey {
            kind: ITEM_POOL.to_owned(),
            owner: character.to_owned(),
        },
        version,
        transaction: random_id(),
        data: ItemData::Pool(link.map(str::to_owned)),
    }
}

/// The `EquippedSkins` entry of `skin` of `character`: with its dye `dye` at `version`, or gone.
fn skin_entry(skin: u32, character: &str, dyed: Option<(u64, [u8; DYE_BYTES])>) -> ServiceItem {
    let (version, transaction, data) = match dyed {
        Some((version, dye)) => (
            version,
            random_id(),
            ItemData::Skin(
                DYE_MEMBERS
                    .iter()
                    .map(|(name, channel)| ((*name).to_owned(), u64::from(dye[*channel])))
                    .collect(),
            ),
        ),
        None => (0, NO_TRANSACTION, ItemData::Missing),
    };
    ServiceItem {
        item_type: ITEM_TYPE_SKIN,
        id: skin.to_string(),
        scope: character.to_owned(),
        source: SOURCE_ADDED,
        inventory: InventoryKey {
            kind: EQUIPPED_SKINS.to_owned(),
            owner: character.to_owned(),
        },
        version,
        transaction,
        data,
    }
}

/// The 5792 of a login: the empty item pool of `character`, then the skins of `account` in
/// pages of [`SKINS_PER_PAGE`]. Observed (`Hive_Transmog`): the pages list the skins in the text
/// order of their ids, share the request group, the inventory version and transaction, each
/// with its own request id; a page before the last ends with the key
/// `<owner>##SkinCollection##Appearance##<its last id>##<owner>`, the last with none.
fn login_inventories(
    number: u64,
    character: &str,
    account: Uuid,
    skins: &BTreeSet<u32>,
) -> Vec<ServerMessage> {
    let owner = format!("{ACCOUNT_OWNER_PREFIX}{account}");
    let pool = InventoriesMsg::QueryInventories {
        request: service_request(number, REGIONALITY_GLOBAL),
        inventory: ServiceInventory {
            key: InventoryKey {
                kind: ITEM_POOL.to_owned(),
                owner: character.to_owned(),
            },
            items: Vec::new(),
            version: FIRST_VERSION,
            transaction: random_id(),
        },
        page_key: String::new(),
    };
    let collection_key = InventoryKey {
        kind: SKIN_COLLECTION.to_owned(),
        owner: owner.clone(),
    };
    let mut ids: Vec<String> = skins.iter().map(u32::to_string).collect();
    ids.sort_unstable();
    let request = service_request(number, REGIONALITY_PERSONAL);
    // Best guess: one version per collected skin (retail 310 for 423 skins).
    let version = skins.len() as u64;
    let transaction = random_id();
    let pages = ids.chunks(SKINS_PER_PAGE).count().max(1);
    let page_of = |index: usize| {
        let page = ids.chunks(SKINS_PER_PAGE).nth(index).unwrap_or_default();
        let page_key = match page.last() {
            Some(last) if index + 1 < pages => [
                owner.as_str(),
                SKIN_COLLECTION,
                SKIN_ITEM_NAME,
                last,
                owner.as_str(),
            ]
            .join(PAGE_KEY_MARK),
            _ => String::new(),
        };
        let items = page
            .iter()
            .map(|id| ServiceItem {
                item_type: ITEM_TYPE_SKIN,
                id: id.clone(),
                scope: owner.clone(),
                source: SOURCE_ADDED,
                inventory: collection_key.clone(),
                version: FIRST_VERSION,
                transaction: random_id(),
                data: ItemData::Listed {
                    members: vec![(IS_COLLECTED.to_owned(), MEMBER_SET)],
                    children: Vec::new(),
                },
            })
            .collect();
        ServerMessage::Inventories(InventoriesMsg::QueryInventories {
            request: ServiceRequest {
                request: random_id(),
                ..request.clone()
            },
            inventory: ServiceInventory {
                key: collection_key.clone(),
                items,
                version,
                transaction,
            },
            page_key,
        })
    };
    std::iter::once(ServerMessage::Inventories(pool))
        .chain((0..pages).map(page_of))
        .collect()
}

/// Which item a dye call names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DyedItem {
    /// The item worn in a paperdoll slot (2224).
    Worn(u32),
    /// The item in a bag slot (2994).
    Bag(u32),
}

/// One item to dye: which, its new colors, and whether they go on its skin.
type DyeOrder = (DyedItem, [u8; DYE_BYTES], bool);

/// Counts in `need` the dyes that turn the colors `old` into `new`: one for each channel with a
/// new color (taking a dye off costs nothing).
fn count_dyes(need: &mut BTreeMap<u8, u32>, old: &[u8], new: &[u8]) {
    for (new, old) in new.iter().zip(old) {
        if *new != NO_DYE && new != old {
            *need.entry(*new).or_default() += 1;
        }
    }
}

/// How `account` (each consumable entitlement and its count) pays `need` (color, count) with the
/// entitlements `held_by` names for a color: what each entitlement pays, and what is missing.
fn account_dyes<'c>(
    need: &BTreeMap<u8, u32>,
    account: &BTreeMap<String, i64>,
    held_by: impl Fn(u8) -> &'c [String],
) -> (Vec<(String, i64)>, u32) {
    let mut paid = Vec::new();
    let mut missing = 0;
    for (color, wanted) in need {
        let mut left = i64::from(*wanted);
        for entitlement in held_by(*color) {
            let taken = left.min(account.get(entitlement).copied().unwrap_or_default());
            if taken > 0 {
                paid.push((entitlement.clone(), taken));
                left -= taken;
            }
        }
        missing += u32::try_from(left).unwrap_or(u32::MAX);
    }
    (paid, missing)
}

impl SimWorld {
    /// Gives the player of entity number `number` its collection state; a login owes its
    /// client the 5792 of the collection.
    pub(super) fn transmog_arrived(&mut self, number: u64, login: bool) {
        if let Some(entity) = self.player_by_number(number) {
            self.world.entity_mut(entity).insert(Wardrobe {
                owes_inventories: login,
                ..Wardrobe::default()
            });
        }
    }

    /// Scans the held items of the players for new skins at `now_ms` and returns the skin jobs
    /// to run: a first load, or skins to add.
    pub fn take_skin_jobs(&mut self, now_ms: u64) -> Vec<SkinJob> {
        let content = Arc::clone(&self.content);
        let mut jobs = Vec::new();
        let mut query = self.world.query::<(&Player, &mut Wardrobe)>();
        for (player, mut wardrobe) in query.iter_mut(&mut self.world) {
            if now_ms >= wardrobe.next_scan_ms {
                wardrobe.next_scan_ms = now_ms.saturating_add(SCAN_INTERVAL_MS);
                let held = player
                    .gear
                    .iter()
                    .flat_map(|gear| gear.held_item_ids())
                    .filter_map(|item_id| content.skins.skin_of(item_id));
                let new: Vec<u32> = held
                    .chain(content.skins.free().iter().copied())
                    .filter(|skin| !wardrobe.collected.contains(skin))
                    .collect();
                wardrobe.pending.extend(new);
            }
            let wanted = wardrobe.account.is_none()
                || !wardrobe.pending.is_empty()
                || !wardrobe.unsaved_dyes.is_empty();
            if wanted && !wardrobe.asking && now_ms >= wardrobe.retry_at_ms {
                wardrobe.asking = true;
                jobs.push(SkinJob {
                    number: player.number,
                    character: player.character,
                    collect: wardrobe.pending.iter().copied().collect(),
                    dyed: wardrobe
                        .unsaved_dyes
                        .iter()
                        .filter_map(|skin| Some((*skin, *wardrobe.dyes.get(skin)?)))
                        .collect(),
                });
            }
        }
        jobs
    }

    /// Takes the answer of skin job `job`: the account and its skins, or the error (the job
    /// runs again after [`RETRY_MS`], never for a character the world does not hold). A login's
    /// 5792 go out after the first load ([`Self::send_owed_inventories`]).
    pub fn skins_collected(&mut self, job: &SkinJob, answer: Result<AccountSkins, DbError>) {
        let Some(entity) = self.player_by_number(job.number) else {
            return;
        };
        let now_ms = self.last_now_ms;
        let Some(player) = self.world.get::<Player>(entity) else {
            return;
        };
        let connection = player.connection.clone();
        let Some(mut wardrobe) = self.world.get_mut::<Wardrobe>(entity) else {
            return;
        };
        wardrobe.asking = false;
        let skins = match answer {
            Ok(skins) => skins,
            // A character the world does not hold (a load-test bot) never gets a collection.
            Err(DbError::NoSuchCharacter) => {
                wardrobe.retry_at_ms = u64::MAX;
                return;
            }
            Err(error) => {
                tracing::warn!(player = job.number, %error, "skin collection not saved");
                wardrobe.retry_at_ms = now_ms.saturating_add(RETRY_MS);
                return;
            }
        };
        // The job's dyes are saved, but one changed since the job started is still to be saved
        // and stays as it is here.
        for (skin, dye) in &job.dyed {
            if wardrobe.dyes.get(skin) == Some(dye) {
                wardrobe.unsaved_dyes.remove(skin);
            }
        }
        for (skin, dye) in skins.dyes {
            if !wardrobe.unsaved_dyes.contains(&skin) {
                wardrobe.dyes.insert(skin, dye);
            }
        }
        // A skin the account did not have is an unlock (5700) when the collection was
        // already loaded; the first load goes out as the login inventories
        // ([`Self::send_owed_inventories`]).
        let loaded = wardrobe.account.is_some();
        let fresh: Vec<u32> = skins
            .skins
            .iter()
            .copied()
            .filter(|skin| !wardrobe.collected.contains(skin))
            .collect();
        wardrobe.collected = skins.skins.into_iter().collect();
        let collected = wardrobe.collected.clone();
        if loaded && !fresh.is_empty() {
            let unlocks: Vec<ServerMessage> = fresh
                .iter()
                .map(|_| {
                    ServerMessage::Transmog(TransmogServerMsg::UnlockTransmogSkin {
                        header: transmog_header(job.number),
                        unlocked: nw_messages::transmog::SKIN_UNLOCKED,
                    })
                })
                .collect();
            send_now(&mut self.combat_messages, &connection, &unlocks);
        }
        wardrobe.pending.retain(|skin| !collected.contains(skin));
        wardrobe.account = Some(skins.account);
    }

    /// Sends the login 5792 a player owes once its collection is loaded and its own card went
    /// out (Observed, `Hive_Transmog`: the item pool 90 ms after the own card).
    pub(super) fn send_owed_inventories(&mut self) {
        let mut query = self.world.query::<(&Player, &mut Wardrobe)>();
        for (player, mut wardrobe) in query.iter_mut(&mut self.world) {
            let Some(account) = wardrobe.account else {
                continue;
            };
            if !player.own_card_sent || !std::mem::take(&mut wardrobe.owes_inventories) {
                continue;
            }
            let character = player.character.to_string();
            let messages =
                login_inventories(player.number, &character, account, &wardrobe.collected);
            send_now(&mut self.combat_messages, &player.connection, &messages);
        }
    }

    /// Answers transmog or dye call `call` of the player of `connection`.
    pub fn transmog_call(&mut self, connection: &ConnectionRef, call: TransmogClientMsg) {
        let Some(&entity) = self.by_connection.get(connection) else {
            return;
        };
        let Some(number) = self.world.get::<Player>(entity).map(|player| player.number) else {
            return;
        };
        // The skin the client waits for (0 for a skin taken off), and its slot.
        let waits = match &call {
            TransmogClientMsg::EnableItemSkin { slot, skin, .. } => Some((*slot, *skin)),
            TransmogClientMsg::DisableItemSkin { slot, .. } => Some((*slot, 0)),
            _ => None,
        };
        let answer = match call {
            TransmogClientMsg::EnableItemSkin { slot, skin, .. } => {
                self.enable_skin(entity, number, slot, skin)
            }
            TransmogClientMsg::DisableItemSkin { slot, .. } => {
                self.disable_skin(entity, number, slot)
            }
            // The bag slots both name are not needed: the server finds the dyes itself, in the
            // storages too.
            TransmogClientMsg::PaperdollDye { entries, .. } => {
                let orders: Vec<DyeOrder> = entries
                    .iter()
                    .map(|entry| (DyedItem::Worn(entry.slot), entry.dye, entry.skin.is_some()))
                    .collect();
                self.dye(entity, number, &orders)
            }
            TransmogClientMsg::InventoryItemDye {
                slot, dye, skin, ..
            } => self.dye(
                entity,
                number,
                &[(DyedItem::Bag(slot), dye, skin.is_some())],
            ),
            TransmogClientMsg::SetPreviewActive { active, .. } => {
                tracing::trace!(player = number, active, "transmog preview");
                Ok(Vec::new())
            }
            TransmogClientMsg::SetHidingSkinOnSlot { slot, .. }
                if let Some((item, perk_index)) = super::charms::taken_out(slot) =>
            {
                self.slot_charm(entity, number, item, item, perk_index, self.last_now_ms);
                Ok(Vec::new())
            }
            TransmogClientMsg::SetHidingSkinOnSlot { slot, .. }
                if let Some((boost, made)) = super::season_boosts::picked(slot) =>
            {
                self.pick_season_boost(entity, number, boost, made);
                Ok(Vec::new())
            }
            TransmogClientMsg::SetHidingSkinOnSlot { slot, hide, .. } => {
                if let Some(mut player) = self.world.get_mut::<Player>(entity)
                    && let Some(gear) = player.gear.as_mut()
                {
                    gear.set_hiding_skin(slot, hide);
                }
                tracing::debug!(player = number, slot, hide, "skin hidden on slot");
                Ok(Vec::new())
            }
            TransmogClientMsg::TransmogScreenOpen { open, .. } => {
                if let Some(mut player) = self.world.get_mut::<Player>(entity) {
                    player.in_transmog = open;
                }
                Ok(Vec::new())
            }
            TransmogClientMsg::ArmorDyeingOpen { open, .. } => {
                if let Some(mut player) = self.world.get_mut::<Player>(entity) {
                    player.dyes_armor = open;
                }
                Ok(Vec::new())
            }
            TransmogClientMsg::TransmogStationScreenOpen { open, .. } => {
                tracing::trace!(player = number, open, "transmog screen");
                Ok(Vec::new())
            }
        };
        if let Some((slot, skin)) = waits {
            // Players reported skins that never went on (2026-12-28): each try leaves a line.
            let refusal = answer.as_ref().err();
            tracing::info!(player = number, slot, skin, ?refusal, "skin call");
            if let Some(refusal) = refusal {
                let error = ServerMessage::Transmog(TransmogServerMsg::EnableSkinError {
                    header: transmog_header(number),
                    skin,
                    error: refusal.skin_error(),
                });
                send_now(&mut self.combat_messages, connection, &[error]);
            }
        }
        match answer {
            Ok(messages) if !messages.is_empty() => {
                send_now(&mut self.combat_messages, connection, &messages);
            }
            Ok(_) => {}
            Err(refusal) => {
                tracing::debug!(player = number, ?refusal, "transmog call refused");
                if refusal == TransmogRefusal::NotEnoughDyes
                    && let Some(character) = self
                        .world
                        .get::<Player>(entity)
                        .map(|player| player.character)
                {
                    self.queue_system_lines(vec![character], vec![TOO_FEW_DYES.to_owned()]);
                }
            }
        }
    }

    /// The worn item of `slot` of player `entity` with the next version of its service entries;
    /// refused before the collection is loaded.
    fn worn_for_skin(&mut self, entity: Entity, slot: u32) -> Result<WornForSkin, TransmogRefusal> {
        let content = Arc::clone(&self.content);
        let player = self
            .world
            .get::<Player>(entity)
            .ok_or(TransmogRefusal::NoItem)?;
        let character = player.character.to_string();
        let worn = player
            .gear
            .as_ref()
            .and_then(|gear| gear.worn_look(slot))
            .ok_or(TransmogRefusal::NoItem)?;
        let classes = content
            .item_rolls
            .item(worn.item_id)
            .map(|row| row.classes.clone())
            .unwrap_or_default();
        let (instance, look) = (worn.instance, worn.look);
        let mut wardrobe = self
            .world
            .get_mut::<Wardrobe>(entity)
            .ok_or(TransmogRefusal::NotLoaded)?;
        if wardrobe.account.is_none() {
            return Err(TransmogRefusal::NotLoaded);
        }
        wardrobe.version = wardrobe.version.saturating_add(1);
        Ok(WornForSkin {
            character,
            version: wardrobe.version,
            classes,
            instance,
            look,
        })
    }

    /// Whether the account of player `entity` collected `skin`, or the collection skin a
    /// gendered armor appearance stands for (`nw_content::skins` notes).
    fn has_skin(&self, entity: Entity, skin: u32) -> bool {
        // Every look is free (user 2026-12-26): normal gear, store, Twitch and season skins.
        // The client reads the same setting and offers them all.
        let own_all = self.content.gameplay.transmog_own_all == Some(true);
        (own_all && self.content.skins.is_skin(skin))
            || self.world.get::<Wardrobe>(entity).is_some_and(|wardrobe| {
                let collected = self.content.skins.collected_id(skin);
                wardrobe.collected.contains(&collected)
            })
    }

    /// Takes `paid` (entitlement, count) off the account of player `entity`: its count goes down
    /// at once, and the loop saves it.
    pub(super) fn pay_dyes(&mut self, entity: Entity, paid: Vec<(String, i64)>) {
        for (entitlement, amount) in paid {
            self.spend_from_account(entity, entitlement, amount);
        }
    }

    /// Takes the dyes of the new colors `new` of a mount off the account of player `entity`, as
    /// many as it holds (`old`: the mount's colors before). The client lists only held colors.
    pub(super) fn pay_mount_dyes(&mut self, entity: Entity, old: &[u8], new: &[u8]) {
        let content = Arc::clone(&self.content);
        let mut need = BTreeMap::new();
        count_dyes(&mut need, old, new);
        let Some(player) = self.world.get::<Player>(entity) else {
            return;
        };
        let (paid, _) = account_dyes(&need, &player.balances.consumables, |color| {
            content.dyes.held_for_mounts(color)
        });
        self.pay_dyes(entity, paid);
    }

    /// Gives player `entity` the look `look` on slot `slot`.
    fn set_look(&mut self, entity: Entity, slot: u32, look: ItemLook) -> bool {
        self.world
            .get_mut::<Player>(entity)
            .and_then(|mut player| {
                player
                    .gear
                    .as_mut()
                    .map(|gear| gear.set_worn_look(slot, look))
            })
            .unwrap_or(false)
    }

    /// 5692: skin `skin` over the item of `slot` (module notes).
    fn enable_skin(
        &mut self,
        entity: Entity,
        number: u64,
        slot: u32,
        skin: u32,
    ) -> Result<Vec<ServerMessage>, TransmogRefusal> {
        if !self.has_skin(entity, skin) {
            return Err(match self.world.get::<Wardrobe>(entity) {
                Some(wardrobe) if wardrobe.account.is_some() => TransmogRefusal::NotCollected,
                _ => TransmogRefusal::NotLoaded,
            });
        }
        let WornForSkin {
            character,
            version,
            classes,
            instance,
            look,
        } = self.worn_for_skin(entity, slot)?;
        if !self.content.skins.fits(skin, &classes) {
            return Err(TransmogRefusal::WrongKind);
        }
        // The same skin again stays as it is; another one comes with the dye it was given.
        let skin_dye = if look.appearance == skin {
            look.skin_dye
        } else {
            self.world
                .get_mut::<Wardrobe>(entity)
                .and_then(|mut wardrobe| {
                    wardrobe.keep_dye_of(&look);
                    wardrobe.dyes.get(&skin).copied()
                })
                .unwrap_or([NO_DYE; DYE_BYTES])
        };
        self.set_look(
            entity,
            slot,
            ItemLook {
                appearance: skin,
                skin_dye,
                ..look
            },
        );
        Ok(vec![
            skin_items(number, &character, &instance, version, skin, skin_dye),
            ServerMessage::Transmog(TransmogServerMsg::EnableSkinSuccess {
                header: transmog_header(number),
                skin,
                slot,
            }),
        ])
    }

    /// 5693: the item of `slot` without its skin (module notes).
    fn disable_skin(
        &mut self,
        entity: Entity,
        number: u64,
        slot: u32,
    ) -> Result<Vec<ServerMessage>, TransmogRefusal> {
        let WornForSkin {
            character,
            version,
            instance,
            look,
            ..
        } = self.worn_for_skin(entity, slot)?;
        if look.appearance == 0 {
            return Err(TransmogRefusal::NoSkin);
        }
        if let Some(mut wardrobe) = self.world.get_mut::<Wardrobe>(entity) {
            wardrobe.keep_dye_of(&look);
        }
        self.set_look(
            entity,
            slot,
            ItemLook {
                appearance: 0,
                skin_dye: [NO_DYE; DYE_BYTES],
                ..look
            },
        );
        let items = InventoriesMsg::GetItems {
            request: service_request(number, REGIONALITY_GLOBAL),
            items: vec![
                pool_entry(
                    &instance,
                    &character,
                    version,
                    SOURCE_CHANGED,
                    Some(SKIN_SLOT_LINK),
                ),
                skin_entry(look.appearance, &character, None),
            ],
        };
        Ok(vec![
            ServerMessage::Inventories(items),
            ServerMessage::Transmog(TransmogServerMsg::EnableSkinSuccess {
                header: transmog_header(number),
                skin: 0,
                slot,
            }),
        ])
    }

    /// 2224 and 2994: dyes the items of `orders` (module notes). A channel set to a new color
    /// takes one dye of that color: out of the bag first, then out of the storages, then off the
    /// account (the dyes of the store). Too few dyes refuse the whole request ("Not enough dyes
    /// to complete dyeing request!").
    fn dye(
        &mut self,
        entity: Entity,
        number: u64,
        orders: &[DyeOrder],
    ) -> Result<Vec<ServerMessage>, TransmogRefusal> {
        let content = Arc::clone(&self.content);
        let player = self
            .world
            .get::<Player>(entity)
            .ok_or(TransmogRefusal::NoItem)?;
        let gear = player.gear.as_ref().ok_or(TransmogRefusal::NoItem)?;
        let mut need: BTreeMap<u8, u32> = BTreeMap::new();
        let mut changes = Vec::new();
        for (item, dye, of_skin) in orders {
            let found = match item {
                DyedItem::Worn(slot) => {
                    gear.worn_look(*slot).map(|worn| (worn.instance, worn.look))
                }
                DyedItem::Bag(slot) => gear.bag_look(*slot),
            };
            let Some((instance, old)) = found else {
                continue;
            };
            let look = if *of_skin && old.appearance != 0 {
                count_dyes(&mut need, &old.skin_dye, dye);
                ItemLook {
                    skin_dye: *dye,
                    ..old
                }
            } else {
                count_dyes(&mut need, &old.dye, dye);
                ItemLook { dye: *dye, ..old }
            };
            if look != old {
                changes.push((*item, look, *of_skin, instance));
            }
        }
        // What the bag and the storages hold, then the account for the rest.
        let mut items = Vec::new();
        let mut rest = BTreeMap::new();
        for (color, wanted) in &need {
            let item = content.dyes.item_of(*color);
            let held = item.map_or(0, |item| gear.craft_count(item)).min(*wanted);
            if let Some(item) = item.filter(|_| held > 0) {
                items.push((item, held));
            }
            if *wanted > held {
                rest.insert(*color, wanted - held);
            }
        }
        let (paid, missing) = account_dyes(&rest, &player.balances.consumables, |color| {
            content.dyes.held_for_gear(color)
        });
        if missing > 0 {
            tracing::info!(player = number, ?rest, missing, "dye refused: too few dyes");
            return Err(TransmogRefusal::NotEnoughDyes);
        }
        tracing::info!(
            player = number,
            items = changes.len(),
            ?need,
            ?paid,
            "items dyed"
        );
        let character = player.character.to_string();
        if let Some(mut player) = self.world.get_mut::<Player>(entity)
            && let Some(gear) = player.gear.as_mut()
        {
            // Retail `Hive_Dye` 232.245 s: the dye stacks and the slots they left empty went
            // out with a craft's sync reason.
            for (item, quantity) in items {
                gear.take_with_storage(item, (quantity, SYNC_CRAFT_USED), ItemReason::Use);
            }
        }
        self.pay_dyes(entity, paid);
        let mut messages = Vec::new();
        for (item, look, of_skin, instance) in changes {
            match item {
                DyedItem::Worn(slot) => {
                    self.set_look(entity, slot, look);
                }
                DyedItem::Bag(slot) => {
                    if let Some(mut player) = self.world.get_mut::<Player>(entity)
                        && let Some(gear) = player.gear.as_mut()
                    {
                        gear.set_bag_look(slot, look);
                    }
                }
            }
            if look.appearance == 0 || !of_skin {
                continue;
            }
            let version =
                self.world
                    .get_mut::<Wardrobe>(entity)
                    .map_or(FIRST_VERSION, |mut wardrobe| {
                        wardrobe.dye_skin(look.appearance, look.skin_dye);
                        wardrobe.version = wardrobe.version.saturating_add(1);
                        wardrobe.version
                    });
            messages.push(skin_items(
                number,
                &character,
                &instance,
                version,
                look.appearance,
                look.skin_dye,
            ));
            messages.push(ServerMessage::Transmog(TransmogServerMsg::SkinDye {
                header: transmog_header(number),
                skin: look.appearance,
                ok: true,
            }));
        }
        Ok(messages)
    }
}

/// The 5771 of a shown skin: the worn item's pool entry and the skin's entry with `dye`.
fn skin_items(
    number: u64,
    character: &str,
    instance: &[u8; RAW_ID_LEN],
    version: u64,
    skin: u32,
    dye: [u8; DYE_BYTES],
) -> ServerMessage {
    ServerMessage::Inventories(InventoriesMsg::GetItems {
        request: service_request(number, REGIONALITY_GLOBAL),
        items: vec![
            pool_entry(instance, character, version, SOURCE_ADDED, None),
            skin_entry(skin, character, Some((version, dye))),
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dye_off_the_account_takes_what_each_entitlement_holds() {
        let need = BTreeMap::from([(6, 3), (9, 1)]);
        let account = BTreeMap::from([("gold".to_owned(), 2), ("gold_b".to_owned(), 5)]);
        let gold = ["gold".to_owned(), "gold_b".to_owned()];
        let held_by = |color| if color == 6 { &gold[..] } else { &[][..] };
        assert_eq!(
            account_dyes(&need, &account, held_by),
            (vec![("gold".to_owned(), 2), ("gold_b".to_owned(), 1)], 1)
        );
        let mut counted = BTreeMap::new();
        count_dyes(&mut counted, &[1, 2, 0, 0], &[1, 6, 6, 0]);
        assert_eq!(
            counted,
            BTreeMap::from([(6, 2)]),
            "a kept color costs nothing"
        );
    }

    #[test]
    fn a_skin_entry_holds_its_dye_as_retail_members() {
        let entry = skin_entry(0xb051_8525, "character", Some((2, [6, 0x94, 0x3e, 0x20])));
        assert_eq!(entry.id, "2958132517");
        assert_eq!(
            entry.data,
            ItemData::Skin(vec![
                ("a".to_owned(), 0x20),
                ("b".to_owned(), 0x3e),
                ("g".to_owned(), 0x94),
                ("r".to_owned(), 6),
            ])
        );
        let gone = skin_entry(1, "character", None);
        assert_eq!((gone.version, gone.data), (0, ItemData::Missing));
        assert_eq!(instance_hex(&[0xab; RAW_ID_LEN]).len(), 2 * RAW_ID_LEN);
    }

    #[test]
    fn a_large_collection_goes_in_pages_of_a_thousand() {
        const SKINS: u32 = 1962;
        let account = Uuid::from_u128(7);
        let skins: BTreeSet<u32> = (1..=SKINS).map(|skin| skin * 1_000_003).collect();
        let sent = login_inventories(1, "character", account, &skins);
        let pages: Vec<(&ServiceRequest, &ServiceInventory, &String)> = sent[1..]
            .iter()
            .filter_map(|message| match message {
                ServerMessage::Inventories(InventoriesMsg::QueryInventories {
                    request,
                    inventory,
                    page_key,
                }) => Some((request, inventory, page_key)),
                _ => None,
            })
            .collect();
        let sizes: Vec<usize> = pages
            .iter()
            .map(|(_, inventory, _)| inventory.items.len())
            .collect();
        assert_eq!(sizes, [1000, 962]);
        let ids: Vec<&str> = pages
            .iter()
            .flat_map(|(_, inventory, _)| inventory.items.iter().map(|item| item.id.as_str()))
            .collect();
        assert!(ids.is_sorted(), "the text order of the ids");
        assert_eq!(ids.len(), skins.len());
        let owner = format!("{ACCOUNT_OWNER_PREFIX}{account}");
        let last_of_first = pages[0].1.items.last().expect("item").id.clone();
        assert_eq!(
            *pages[0].2,
            format!("{owner}##SkinCollection##Appearance##{last_of_first}##{owner}")
        );
        assert!(pages[1].2.is_empty(), "the last page has no key");
        let (first, second) = (pages[0], pages[1]);
        assert_eq!(first.0.group, second.0.group);
        assert_ne!(first.0.request, second.0.request);
        assert_eq!(
            (first.1.version, first.1.transaction),
            (second.1.version, second.1.transaction)
        );
        for message in &sent {
            message.envelope().expect("each page encodes");
        }
        let empty = login_inventories(1, "character", account, &BTreeSet::new());
        assert_eq!(empty.len(), 2, "an empty collection is one page");
    }

    mod in_world {
        use std::sync::Arc;

        use nw_content::item_rolls::{ItemRollRow, ItemRolls};
        use nw_content::perks::{PerkTable, parts};
        use nw_content::skins::{DyeCatalog, SkinCatalog, SkinItemRow, SkinSource};
        use nw_messages::paperdoll::slot;
        use nw_messages::{FacetHeader, ServerMessage};

        use super::super::*;
        use crate::player_content::PlayerContent;
        use crate::world::Vitals;
        use crate::world::gear::Gear;
        use crate::world::gear::tests::{BACKSTORY, CHARACTER, FLINT, SWORD, kits};
        use crate::world::tests::{
            NOW, connection, join, messages_to, states_of, tick, world_with_spawns,
        };
        use nw_messages::{MemberState, ReplicatedList};

        const ACCOUNT: Uuid = Uuid::from_u128(0x5eed);
        /// A gendered appearance that stands for the sword's skin (made up: retail's are armor).
        const GENDERED_SWORD: &str = "m_1hSwordT2_FTUE";
        const SWORD_CLASS: &str = "Weapon+EquippableMainHand+Sword+Melee";
        /// The test flint is the dye of color 4 here.
        const DYE_COLOR: u8 = 4;
        const FLINTS: u32 = 3;

        fn header() -> FacetHeader {
            FacetHeader {
                target: 0,
                entity: 0,
            }
        }

        fn world() -> SimWorld {
            let mut world = world_with_spawns(Vec::new());
            world.content = Arc::new(PlayerContent {
                kits: kits(),
                item_rolls: ItemRolls::build(
                    [ItemRollRow {
                        item_id: SWORD.to_owned(),
                        classes: parts(Some(SWORD_CLASS)),
                        ..ItemRollRow::default()
                    }],
                    PerkTable::default(),
                ),
                skins: SkinCatalog::build(SkinSource {
                    items: vec![SkinItemRow {
                        item_id: SWORD.to_owned(),
                        classes: parts(Some(SWORD_CLASS)),
                        armor_appearance: None,
                        armor_appearance_female: None,
                        weapon_appearance: None,
                    }],
                    armor_appearances: vec![(GENDERED_SWORD.to_owned(), Some(SWORD.to_owned()))],
                    ..SkinSource::default()
                }),
                dyes: DyeCatalog::build(
                    [(FLINT.to_owned(), DYE_COLOR)],
                    [(STORE_COLOR, STORE_DYE.to_owned())],
                    [],
                ),
                ..PlayerContent::default()
            });
            join(&mut world, 1, 0.0);
            let kits = kits();
            let mut gear = Gear::starter(&kits, CHARACTER, Some(BACKSTORY)).expect("gear");
            assert!(gear.add(kits.item(FLINT).expect("flint"), FLINTS, ItemReason::GmGive));
            let entity = world.by_connection[&connection(1)];
            world.world.get_mut::<Player>(entity).expect("player").gear = Some(gear);
            world
        }

        /// Another player next to the wearer gets the skin of every weapon type and of armor in
        /// the same way: the shown item with the skin's id, then without it. A viewer who comes
        /// later gets it with the first look.
        #[test]
        fn another_player_sees_a_skin_on_daggers_as_on_any_weapon_and_armor() {
            const SKIN: &str = "TheSkin";
            let skin = nw_formats::objectstream::lowercase_crc32(SKIN);
            // The skin of `slot` in what player `viewer` gets of player 1 this tick.
            let seen = |world: &SimWorld, sent: &[crate::world::Outgoing], viewer, at: u32| {
                states_of(world, sent, &connection(viewer), 1)
                    .into_iter()
                    .find_map(|state| {
                        let MemberState::Paperdoll(paperdoll) = state else {
                            return None;
                        };
                        let public = paperdoll.public?;
                        let (Some(ReplicatedList::Full(slots)), Some(ReplicatedList::Full(looks))) =
                            (public.visible_slots, public.visuals)
                        else {
                            return None;
                        };
                        let place = slots.elements.iter().position(|slot| *slot == at)?;
                        Some(looks.elements.get(place)?.transmog)
                    })
            };
            let mut shown = Vec::new();
            for (slot, class) in [
                (slot::MAIN_HAND_OPTION_1, SWORD_CLASS),
                (
                    slot::MAIN_HAND_OPTION_1,
                    "Weapon+EquippableMainHand+Dagger+Melee",
                ),
                (
                    slot::MAIN_HAND_OPTION_1,
                    "Weapon+EquippableMainHand+Hatchet+Melee",
                ),
                (
                    slot::MAIN_HAND_OPTION_1,
                    "Weapon+EquippableTwoHand+Bow+Ranged",
                ),
                (slot::CHEST, "EquippableChest+Armor+Light"),
            ] {
                let mut world = world();
                let entity = world.by_connection[&connection(1)];
                let item_id = world
                    .world
                    .get::<Player>(entity)
                    .and_then(|player| {
                        Some(player.gear.as_ref()?.worn_look(slot)?.item_id.to_owned())
                    })
                    .expect("a worn item");
                let content = Arc::make_mut(&mut world.content);
                content.gameplay.transmog_own_all = Some(true);
                content.item_rolls = ItemRolls::build(
                    [ItemRollRow {
                        item_id,
                        classes: parts(Some(class)),
                        ..ItemRollRow::default()
                    }],
                    PerkTable::default(),
                );
                content.skins = SkinCatalog::build(SkinSource {
                    items: vec![SkinItemRow {
                        item_id: SKIN.to_owned(),
                        classes: parts(Some(class)),
                        armor_appearance: (slot == slot::CHEST).then(|| SKIN.to_owned()),
                        armor_appearance_female: (slot == slot::CHEST).then(|| SKIN.to_owned()),
                        weapon_appearance: None,
                    }],
                    ..SkinSource::default()
                });
                join(&mut world, 2, 3.0);
                let spawn = |world: &mut SimWorld, number| {
                    let entity = world.by_connection[&connection(number)];
                    let mut vitals = world.world.get_mut::<Vitals>(entity).expect("vitals");
                    vitals.spawned = true;
                };
                spawn(&mut world, 1);
                spawn(&mut world, 2);
                let mut at = NOW;
                let mut before = None;
                for _ in 0..20 {
                    at += 33;
                    let sent = tick(&mut world, at).messages;
                    before = seen(&world, &sent, 2, slot).or(before);
                }
                world.transmog_arrived(1, false);
                for job in world.take_skin_jobs(at) {
                    let answer = AccountSkins {
                        account: ACCOUNT,
                        skins: Vec::new(),
                        dyes: Vec::new(),
                    };
                    world.skins_collected(&job, Ok(answer));
                }
                world.transmog_call(
                    &connection(1),
                    TransmogClientMsg::EnableItemSkin {
                        header: header(),
                        slot,
                        skin,
                    },
                );
                let mut near = None;
                for _ in 0..20 {
                    at += 33;
                    let sent = tick(&mut world, at).messages;
                    near = seen(&world, &sent, 2, slot).or(near);
                }
                join(&mut world, 3, 4.0);
                spawn(&mut world, 3);
                let mut late = None;
                for _ in 0..20 {
                    at += 33;
                    let sent = tick(&mut world, at).messages;
                    late = seen(&world, &sent, 3, slot).or(late);
                }
                shown.push((class, before, near, late));
            }
            assert!(
                shown
                    .iter()
                    .all(|now| (now.1, now.2, now.3) == (Some(0), Some(skin), Some(skin))),
                "{shown:?}"
            );
        }

        fn sword_look(world: &SimWorld) -> ItemLook {
            let entity = world.by_connection[&connection(1)];
            world
                .world
                .get::<Player>(entity)
                .and_then(|player| player.gear.as_ref()?.worn_look(slot::MAIN_HAND_OPTION_1))
                .map(|worn| worn.look)
                .expect("sword")
        }

        #[test]
        fn a_held_item_gives_its_skin_and_the_login_gets_the_collection() {
            let mut world = world();
            let skin = world.content.skins.skin_of(SWORD).expect("skin");
            world.transmog_arrived(1, true);
            let jobs = world.take_skin_jobs(NOW);
            assert_eq!(jobs.len(), 1);
            assert_eq!(jobs[0].collect, [skin]);
            assert!(world.take_skin_jobs(NOW).is_empty(), "one job at a time");
            let answer = AccountSkins {
                account: ACCOUNT,
                skins: vec![skin],
                dyes: Vec::new(),
            };
            world.skins_collected(&jobs[0], Ok(answer));
            let inventories = |world: &mut SimWorld, now_ms| {
                messages_to(&tick(world, now_ms).messages, 1)
                    .into_iter()
                    .filter(|message| matches!(message, ServerMessage::Inventories(_)))
                    .count()
            };
            let entity = world.by_connection[&connection(1)];
            let card_sent = |world: &SimWorld| {
                world
                    .world
                    .get::<Player>(entity)
                    .is_some_and(|player| player.own_card_sent)
            };
            let mut now_ms = NOW;
            while !card_sent(&world) {
                assert_eq!(
                    inventories(&mut world, now_ms),
                    0,
                    "not before the own card"
                );
                now_ms += SCAN_INTERVAL_MS;
            }
            assert_eq!(
                inventories(&mut world, now_ms),
                2,
                "the item pool and the collection after the card"
            );
            assert_eq!(inventories(&mut world, now_ms + 1), 0, "once");
            assert!(world.take_skin_jobs(now_ms + SCAN_INTERVAL_MS).is_empty());
        }

        /// The script reads the transmog screen the client opens and closes.
        #[test]
        fn the_script_sees_the_open_transmog_screen() {
            let mut world = world();
            let entity = world.by_connection[&connection(1)];
            for open in [true, false] {
                world.transmog_call(
                    &connection(1),
                    TransmogClientMsg::TransmogScreenOpen {
                        header: header(),
                        open,
                    },
                );
                let player = world.world.get::<Player>(entity).expect("the player");
                assert_eq!(player.in_transmog, open);
            }
        }

        #[test]
        fn an_enable_of_a_gendered_appearance_takes_its_collected_skin() {
            let mut world = world();
            let skin = world.content.skins.skin_of(SWORD).expect("skin");
            world.transmog_arrived(1, false);
            let jobs = world.take_skin_jobs(NOW);
            world.skins_collected(
                &jobs[0],
                Ok(AccountSkins {
                    account: ACCOUNT,
                    skins: vec![skin],
                    dyes: Vec::new(),
                }),
            );
            let gendered = nw_formats::objectstream::lowercase_crc32(GENDERED_SWORD);
            world.transmog_call(
                &connection(1),
                TransmogClientMsg::EnableItemSkin {
                    header: header(),
                    slot: slot::MAIN_HAND_OPTION_1,
                    skin: gendered,
                },
            );
            assert_eq!(
                sword_look(&world).appearance,
                gendered,
                "the look the call names"
            );
        }

        #[test]
        fn a_character_the_world_does_not_hold_is_not_asked_again() {
            let mut world = world();
            world.transmog_arrived(1, true);
            let jobs = world.take_skin_jobs(NOW);
            world.skins_collected(&jobs[0], Err(DbError::NoSuchCharacter));
            assert!(world.take_skin_jobs(NOW + RETRY_MS).is_empty());
        }

        #[test]
        fn a_collected_skin_shows_on_the_sword_and_goes_again() {
            let mut world = world();
            let skin = world.content.skins.skin_of(SWORD).expect("skin");
            world.transmog_arrived(1, false);
            let enable = TransmogClientMsg::EnableItemSkin {
                header: header(),
                slot: slot::MAIN_HAND_OPTION_1,
                skin,
            };
            world.transmog_call(&connection(1), enable.clone());
            assert_eq!(
                sword_look(&world).appearance,
                0,
                "the collection is not loaded"
            );
            let jobs = world.take_skin_jobs(NOW);
            world.skins_collected(
                &jobs[0],
                Ok(AccountSkins {
                    account: ACCOUNT,
                    skins: vec![skin],
                    dyes: Vec::new(),
                }),
            );
            world.transmog_call(&connection(1), enable);
            assert_eq!(sword_look(&world).appearance, skin);
            let sent = messages_to(&tick(&mut world, NOW).messages, 1);
            assert!(sent.iter().any(|message| matches!(
                message,
                ServerMessage::Transmog(TransmogServerMsg::EnableSkinSuccess { skin: shown, .. })
                    if *shown == skin
            )));
            // The try before the collection was there got its reason, so the client stops waiting.
            assert!(sent.iter().any(|message| matches!(
                message,
                ServerMessage::Transmog(TransmogServerMsg::EnableSkinError {
                    skin: refused,
                    error: SkinError::NotReady,
                    ..
                }) if *refused == skin
            )));
            world.transmog_call(
                &connection(1),
                TransmogClientMsg::DisableItemSkin {
                    header: header(),
                    slot: slot::MAIN_HAND_OPTION_1,
                },
            );
            assert_eq!(sword_look(&world).appearance, 0);
        }

        #[test]
        fn with_the_own_all_setting_any_known_skin_goes_on_uncollected() {
            let mut world = world();
            let skin = world.content.skins.skin_of(SWORD).expect("skin");
            world.transmog_arrived(1, false);
            let jobs = world.take_skin_jobs(NOW);
            let empty = AccountSkins {
                account: ACCOUNT,
                skins: Vec::new(),
                dyes: Vec::new(),
            };
            world.skins_collected(&jobs[0], Ok(empty));
            let enable = |skin| TransmogClientMsg::EnableItemSkin {
                header: header(),
                slot: slot::MAIN_HAND_OPTION_1,
                skin,
            };
            world.transmog_call(&connection(1), enable(skin));
            assert_eq!(
                sword_look(&world).appearance,
                0,
                "not collected, setting off"
            );
            Arc::make_mut(&mut world.content).gameplay.transmog_own_all = Some(true);
            world.transmog_call(&connection(1), enable(skin));
            assert_eq!(sword_look(&world).appearance, skin);
            world.transmog_call(&connection(1), enable(skin ^ 1));
            assert_eq!(
                sword_look(&world).appearance,
                skin,
                "an unknown skin is refused"
            );
        }

        /// Gives the running skin job of `world` the answer of a database that holds `dyes`.
        fn loaded(world: &mut SimWorld, now_ms: u64, dyes: &[(u32, [u8; DYE_BYTES])]) -> SkinJob {
            let skin = world.content.skins.skin_of(SWORD).expect("skin");
            let job = world.take_skin_jobs(now_ms).pop().expect("a job");
            let answer = AccountSkins {
                account: ACCOUNT,
                skins: vec![skin],
                dyes: dyes.to_vec(),
            };
            world.skins_collected(&job, Ok(answer));
            job
        }

        fn show(world: &mut SimWorld, skin: Option<u32>) {
            let slot = slot::MAIN_HAND_OPTION_1;
            let call = match skin {
                Some(skin) => TransmogClientMsg::EnableItemSkin {
                    header: header(),
                    slot,
                    skin,
                },
                None => TransmogClientMsg::DisableItemSkin {
                    header: header(),
                    slot,
                },
            };
            world.transmog_call(&connection(1), call);
        }

        #[test]
        fn a_skin_keeps_its_dye_when_it_comes_off_and_goes_on_again() {
            const DYED: [u8; DYE_BYTES] = [DYE_COLOR, 0, 0, 0];
            let mut world = world();
            let skin = world.content.skins.skin_of(SWORD).expect("skin");
            world.transmog_arrived(1, false);
            loaded(&mut world, NOW, &[]);
            show(&mut world, Some(skin));
            assert_eq!(sword_look(&world).skin_dye, [0; DYE_BYTES], "never dyed");
            world.transmog_call(
                &connection(1),
                TransmogClientMsg::PaperdollDye {
                    header: header(),
                    entries: vec![nw_messages::DyeEntry {
                        slot: slot::MAIN_HAND_OPTION_1,
                        dye: DYED,
                        skin: Some(skin),
                    }],
                    bag_slots: vec![0],
                },
            );
            assert_eq!(sword_look(&world).skin_dye, DYED);
            show(&mut world, None);
            assert_eq!(sword_look(&world).skin_dye, [0; DYE_BYTES], "the bare item");
            show(&mut world, Some(skin));
            assert_eq!(sword_look(&world).skin_dye, DYED);
            // The dye goes to the database once.
            let job = loaded(&mut world, NOW, &[(skin, DYED)]);
            assert_eq!(job.dyed, [(skin, DYED)]);
            assert!(world.take_skin_jobs(NOW + SCAN_INTERVAL_MS).is_empty());
        }

        #[test]
        fn a_saved_dye_comes_with_the_skin_after_a_login_and_a_failed_save_runs_again() {
            const SAVED: [u8; DYE_BYTES] = [9, 0, 7, 0];
            let mut world = world();
            let skin = world.content.skins.skin_of(SWORD).expect("skin");
            world.transmog_arrived(1, true);
            let job = loaded(&mut world, NOW, &[(skin, SAVED)]);
            assert_eq!(job.dyed, []);
            show(&mut world, Some(skin));
            assert_eq!(sword_look(&world).skin_dye, SAVED);
            let entity = world.by_connection[&connection(1)];
            let mut wardrobe = world.world.get_mut::<Wardrobe>(entity).expect("wardrobe");
            wardrobe.dye_skin(skin, [0; DYE_BYTES]);
            let jobs = world.take_skin_jobs(NOW);
            assert_eq!(jobs[0].dyed, [(skin, [0; DYE_BYTES])]);
            world.skins_collected(
                &jobs[0],
                Err(DbError::SchemaNotCurrent {
                    expected: 1,
                    found: 0,
                }),
            );
            let later = world.last_now_ms + RETRY_MS;
            assert_eq!(world.take_skin_jobs(later.max(NOW))[0].dyed, jobs[0].dyed);
        }

        #[test]
        fn a_dye_from_before_the_dyes_were_kept_is_kept_when_the_skin_comes_off() {
            const OLD: [u8; DYE_BYTES] = [55, 0, 0, 0];
            let mut world = world();
            let skin = world.content.skins.skin_of(SWORD).expect("skin");
            world.transmog_arrived(1, false);
            loaded(&mut world, NOW, &[]);
            let entity = world.by_connection[&connection(1)];
            let look = ItemLook {
                appearance: skin,
                skin_dye: OLD,
                ..sword_look(&world)
            };
            assert!(world.set_look(entity, slot::MAIN_HAND_OPTION_1, look));
            show(&mut world, None);
            show(&mut world, Some(skin));
            assert_eq!(sword_look(&world).skin_dye, OLD);
        }

        const STORE_COLOR: u8 = 148;
        const STORE_DYE: &str = "gold_dye";

        #[test]
        fn a_store_dye_comes_off_the_account_for_worn_and_bag_items() {
            let mut world = world();
            let entity = world.by_connection[&connection(1)];
            world
                .world
                .get_mut::<Player>(entity)
                .expect("player")
                .balances
                .consumables
                .insert(STORE_DYE.to_owned(), 3);
            let held = |world: &SimWorld| {
                world
                    .world
                    .get::<Player>(entity)
                    .expect("player")
                    .balances
                    .consumables[STORE_DYE]
            };
            let gold = [STORE_COLOR, STORE_COLOR, 0, 0];
            world.transmog_call(
                &connection(1),
                TransmogClientMsg::PaperdollDye {
                    header: header(),
                    entries: vec![nw_messages::DyeEntry {
                        slot: slot::MAIN_HAND_OPTION_1,
                        dye: gold,
                        skin: None,
                    }],
                    bag_slots: Vec::new(),
                },
            );
            assert_eq!(sword_look(&world).dye, gold);
            assert_eq!(held(&world), 1);
            let of_bag = |dye| TransmogClientMsg::InventoryItemDye {
                header: header(),
                slot: 0,
                dye,
                skin: None,
                bag_slots: Vec::new(),
            };
            let bag_dye = |world: &SimWorld| {
                let player = world.world.get::<Player>(entity).expect("player");
                player
                    .gear
                    .as_ref()
                    .and_then(|gear| gear.bag_look(0))
                    .expect("item")
                    .1
                    .dye
            };
            // Two are too many: nothing changes. One is there.
            world.transmog_call(&connection(1), of_bag(gold));
            assert_eq!((bag_dye(&world), held(&world)), ([0; DYE_BYTES], 1));
            world.transmog_call(&connection(1), of_bag([STORE_COLOR, 0, 0, 0]));
            assert_eq!(bag_dye(&world), [STORE_COLOR, 0, 0, 0]);
            assert_eq!(held(&world), 0);
            let paid: Vec<_> = world
                .take_store_grants()
                .into_iter()
                .map(|grant| (grant.entitlement, grant.kind))
                .collect();
            let spend = |amount| {
                let kind = crate::world::store_purchase::GrantKind::Spend { amount };
                (STORE_DYE.to_owned(), kind)
            };
            assert_eq!(paid, [spend(2), spend(1)]);
        }

        #[test]
        fn a_dye_takes_one_dye_item_per_new_color() {
            let mut world = world();
            let dye = |dye| TransmogClientMsg::PaperdollDye {
                header: header(),
                entries: vec![nw_messages::DyeEntry {
                    slot: slot::MAIN_HAND_OPTION_1,
                    dye,
                    skin: None,
                }],
                bag_slots: vec![0],
            };
            world.transmog_call(&connection(1), dye([DYE_COLOR, DYE_COLOR, 0, 0]));
            assert_eq!(sword_look(&world).dye, [DYE_COLOR, DYE_COLOR, 0, 0]);
            let entity = world.by_connection[&connection(1)];
            let flints = |world: &SimWorld| {
                world
                    .world
                    .get::<Player>(entity)
                    .and_then(|player| player.gear.as_ref())
                    .map(|gear| gear.bag_count(FLINT))
            };
            assert_eq!(flints(&world), Some(FLINTS - 2));
            let states = world
                .world
                .get::<Player>(entity)
                .and_then(|player| player.gear.as_ref())
                .map(crate::world::gear::Gear::states);
            let Some(nw_messages::list_delta::ReplicatedList::Full(bag)) =
                states.and_then(|states| states.bag.items)
            else {
                panic!("a full bag list");
            };
            assert_eq!(
                bag.elements[0].sync_reason, SYNC_CRAFT_USED,
                "retail Hive_Dye 232.245 s"
            );
            // A color no dye holds and too few dyes change nothing.
            world.transmog_call(&connection(1), dye([9, 0, 0, 0]));
            world.transmog_call(&connection(1), dye([DYE_COLOR; DYE_BYTES]));
            assert_eq!(sword_look(&world).dye, [DYE_COLOR, DYE_COLOR, 0, 0]);
            assert_eq!(flints(&world), Some(FLINTS - 2));
        }
    }
}
