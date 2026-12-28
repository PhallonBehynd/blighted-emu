// SPDX-License-Identifier: AGPL-3.0-or-later
//! The store table ([`nw_protocol::store_api`]) from the game data: every enabled entitlement of
//! `javelindata_entitlements` with `RewardType` `Mount` and `SourceType` `Store` (52 in build
//! 25810808; its `Reward(s)` is the `MountId`) that has a store product, and the entitlements they
//! require (`RequiredEntitlements`: `Ent_Xpack_RiseOfTheAngryEarth_Owner` for 50 of them), which
//! every account holds on this server (Inferred: every retail player who rode a mount owned the
//! expansion).
//!
//! A mount's store product is the `javelindata_storeproducts` row with the mount's `DisplayName`
//! (Observed: 31 of 31 retail mount offers, `unlock_store_content` capture: `Mount_Wolf_1` for
//! `Ent_Mount_MTX_1_wolf`). Two rows with that name: the one whose `UniqueTagID` holds the mount's
//! variant, the last part of its `MountId` (`Mount_Lion_Reaper` for `Mount_MTX_8_lion_Reaper`).
//! A mount without a product is not sold: the client leaves out an offer whose alias names no
//! product (`entitlementsdatahandler.luac`: "No StoreProductData in JavelinData_StoreProducts.csv
//! found"). Build 25810808 sells 47 of the 52.
//!
//! The store also sells the consumables of [`SOLD_TOKENS`], those this server can honour: the
//! barbershop token, which the barber spends (6420), and the boost tokens whose status effects
//! the sim applies (the 5818 debit starts the effect, [`EffectTokens`]).
//!
//! Since 2026-12-28 (the user: "make sure players can purchase the augments and fireworks and
//! emotes and dyes for free") it sells every gear and mount dye ([`sold_dyes`]) and every emote
//! ([`sold_emotes`]) that has a product too. Not sold: camp and house goods, crests, mount gear,
//! bundles and the season pass (Observed, catalog of `buy_barbertoken_and_change_style`).

use std::collections::{BTreeMap, HashMap};

use nw_protocol::store_api::{
    RENAME_TOKEN, StoreEntitlement, StoreMount, StoreTable, StoreToken, StoreUnlock,
};

use crate::bundle::english;
use crate::generated::{EntitlementData, StoreProductData, Tables};

/// `RewardType` of a mount entitlement.
const MOUNT_REWARD: &str = "Mount";
/// `SourceType` of a store entitlement.
const STORE_SOURCE: &str = "Store";
/// Between the entitlements of a `RequiredEntitlements` cell (Inferred: every cell of build
/// 25810808 holds one).
const REQUIRED_SEPARATOR: char = ',';
/// Between the parts of a `MountId`; the last part is the mount's variant.
const MOUNT_ID_SEPARATOR: char = '_';

/// One consumable the store sells.
struct SoldToken {
    /// The entitlement: its `UniqueTagID`.
    entitlement: &'static str,
    /// Its `RewardType`: what spends it.
    reward_type: &'static str,
    /// The entitlement's name (its row has no `DisplayName`).
    name: &'static str,
    /// The store product: its `UniqueTagID`.
    product: &'static str,
    /// Tokens per purchase.
    amount: u32,
    /// Listed price in Marks of Fortune.
    list_price: u32,
}

/// The name of the name change (the client's own text `character_rename`, which no product uses).
const RENAME_NAME: &str = "Name Change";
/// The `RewardType` of an entitlement that starts a status effect (its `Reward(s)`).
const STATUS_EFFECT_REWARD: &str = "StatusEffect";
/// The emote products whose id and name share nothing with their entitlement's.
const RENAMED_EMOTES: [(&str, &str); 2] = [
    ("Emote_FireSpin", "Ent_Emote_FireSpinDance"),
    (
        "Emote_Premium_SnowballThrow",
        "Ent_PremiumEmote_SnowballThrow",
    ),
];
/// How the name text of a pack of ten of a dye ends.
const DYE_PACK_SUFFIX: &str = "_x10_name";
/// Boost tokens per retail purchase (Observed: each boost offer of the catalog holds 5).
const BOOST_TOKENS: u32 = 5;
/// The listed price of a boost token offer (Observed: `originalPrice` 5000 on each).
const BOOST_PRICE: u32 = 5_000;

/// The consumables the store sells. The barbershop token: Observed, retail catalog offer
/// `StoreItem_Token_Barbershop_X1` (`buy_barbertoken_and_change_style`): one `Consumable`
/// `Ent_Barbershop_Token` named `Barbershop Token`, `originalPrice` 10000, sold for 0; the
/// purchase raised the count from 14 to 15. The boosts: Observed, the same catalog's offers
/// `Token_GatheringXP_Boost`, `Token_WeaponXP_Boost`, `Token_TerritoryStanding_Boost` and
/// `Token_Proficiency_Boost`, each 5 of its `Ent_StatusEffect_Token_*` named as here, listed at
/// 5000.
const SOLD_TOKENS: [SoldToken; 13] = [
    // This server's own: a name change, for nothing ([`RENAME_TOKEN`]).
    SoldToken {
        entitlement: RENAME_TOKEN,
        reward_type: "TransmogToken",
        name: RENAME_NAME,
        product: "Token_Transmog_X1",
        amount: 1,
        list_price: 0,
    },
    SoldToken {
        entitlement: "Ent_Barbershop_Token",
        reward_type: "BarbershopToken",
        name: "Barbershop Token",
        product: "StoreItem_Token_Barbershop_X1",
        amount: 1,
        list_price: 10_000,
    },
    SoldToken {
        entitlement: "Ent_StatusEffect_Token_Gather_1",
        reward_type: STATUS_EFFECT_REWARD,
        name: "Gathering XP Boost Token",
        product: "Token_GatheringXP_Boost",
        amount: BOOST_TOKENS,
        list_price: BOOST_PRICE,
    },
    SoldToken {
        entitlement: "Ent_StatusEffect_Token_Weapon_1",
        reward_type: STATUS_EFFECT_REWARD,
        name: "Weapon XP Boost Token",
        product: "Token_WeaponXP_Boost",
        amount: BOOST_TOKENS,
        list_price: BOOST_PRICE,
    },
    SoldToken {
        entitlement: "Ent_StatusEffect_Token_Territory_1",
        reward_type: STATUS_EFFECT_REWARD,
        name: "Territory Standing Boost Token",
        product: "Token_TerritoryStanding_Boost",
        amount: BOOST_TOKENS,
        list_price: BOOST_PRICE,
    },
    SoldToken {
        entitlement: "Ent_StatusEffect_Token_Proficiency_1",
        reward_type: STATUS_EFFECT_REWARD,
        name: "Proficiency Boost Token",
        product: "Token_Proficiency_Boost",
        amount: BOOST_TOKENS,
        list_price: BOOST_PRICE,
    },
    SoldToken {
        entitlement: "Ent_StatusEffect_Token_Season_1",
        reward_type: STATUS_EFFECT_REWARD,
        name: "Season XP Boost Token",
        product: "Token_SeasonXP_Boost",
        amount: BOOST_TOKENS,
        list_price: BOOST_PRICE,
    },
    SoldToken {
        entitlement: "PremiumEmote_Firework1",
        reward_type: STATUS_EFFECT_REWARD,
        name: "Firework Permit 1",
        product: "Emote_Premium_Firework1",
        amount: BOOST_TOKENS,
        list_price: BOOST_PRICE,
    },
    SoldToken {
        entitlement: "PremiumEmote_Firework2",
        reward_type: STATUS_EFFECT_REWARD,
        name: "Firework Permit 2",
        product: "Emote_Premium_Firework2",
        amount: BOOST_TOKENS,
        list_price: BOOST_PRICE,
    },
    SoldToken {
        entitlement: "PremiumEmote_Firework3",
        reward_type: STATUS_EFFECT_REWARD,
        name: "Firework Permit 3",
        product: "Emote_Premium_Firework3",
        amount: BOOST_TOKENS,
        list_price: BOOST_PRICE,
    },
    SoldToken {
        entitlement: "PremiumEmote_Firework4",
        reward_type: STATUS_EFFECT_REWARD,
        name: "Firework Permit 4",
        product: "Emote_Premium_Firework4",
        amount: BOOST_TOKENS,
        list_price: BOOST_PRICE,
    },
    SoldToken {
        entitlement: "PremiumEmote_Firework5",
        reward_type: STATUS_EFFECT_REWARD,
        name: "Firework Permit 5",
        product: "Emote_Premium_Firework5",
        amount: BOOST_TOKENS,
        list_price: BOOST_PRICE,
    },
    SoldToken {
        entitlement: "Ent_PremiumEmote_WitchBroom",
        reward_type: STATUS_EFFECT_REWARD,
        name: "Witch Broom Permit",
        product: "Emote_Premium_WitchBroom",
        amount: BOOST_TOKENS,
        list_price: BOOST_PRICE,
    },
];

/// The status effect each enabled consumable entitlement of `RewardType` `StatusEffect` starts
/// when the 5818 `RequestTokenDebit` spends it: its `Reward(s)`, a `StatusID` (build 25810808:
/// the five `Ent_StatusEffect_Token_*` boosts and the premium emote timers; Observed,
/// `Playthrough_Part_02`: each debit of `Ent_StatusEffect_Token_Gather_1` and the other boosts
/// was followed by its `Token_*` effect).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EffectTokens {
    /// The `StatusID` by lowercase entitlement.
    by_entitlement: HashMap<String, String>,
}

impl EffectTokens {
    /// The tokens of the entitlement rows of `tables`.
    pub fn from_tables(tables: &Tables) -> Self {
        Self::build(
            tables
                .entitlement_data
                .iter()
                .flat_map(|table| &table.rows)
                .filter(|row| {
                    row.is_enabled
                        && row.is_consumable == Some(true)
                        && row.reward_type.as_deref() == Some(STATUS_EFFECT_REWARD)
                })
                .filter_map(|row| {
                    let effect = row.reward_s.as_deref()?.trim();
                    (!effect.is_empty()).then_some((row.unique_tag_id.as_str(), effect))
                }),
        )
    }

    /// The tokens of the (entitlement, `StatusID`) pairs `pairs`.
    pub fn build<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        Self {
            by_entitlement: pairs
                .into_iter()
                .map(|(entitlement, effect)| (entitlement.to_lowercase(), effect.to_owned()))
                .collect(),
        }
    }

    /// The `StatusID` the token `entitlement` (any case) starts; `None` for another entitlement.
    pub fn effect_of(&self, entitlement: &str) -> Option<&str> {
        self.by_entitlement
            .get(&entitlement.to_lowercase())
            .map(String::as_str)
    }
}

/// The bit of each entitlement in the client's entitlement state
/// (`nw_messages::EntitlementState`): its `EntitlementIndex`. Observed
/// (`mount-menu-buying-all-store-horses`): the purchase of `Ent_Mount_MTX_9_horse_Valkyrie`
/// (index 2364) set bit 2364 of the state, and that of `entMount_MTX_bear_Panda` (2673) bit 2673.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EntitlementIndexes {
    /// The `EntitlementIndex` by lowercase `UniqueTagID`.
    by_entitlement: HashMap<String, u32>,
}

impl EntitlementIndexes {
    /// The indexes of the entitlement rows of `tables`.
    pub fn from_tables(tables: &Tables) -> Self {
        Self::build(
            tables
                .entitlement_data
                .iter()
                .flat_map(|table| &table.rows)
                .filter_map(|row| {
                    let index = u32::try_from(row.entitlement_index).ok()?;
                    Some((row.unique_tag_id.as_str(), index))
                }),
        )
    }

    /// The indexes of the (entitlement, `EntitlementIndex`) pairs `pairs`.
    pub fn build<'a>(pairs: impl IntoIterator<Item = (&'a str, u32)>) -> Self {
        Self {
            by_entitlement: pairs
                .into_iter()
                .map(|(entitlement, index)| (entitlement.to_lowercase(), index))
                .collect(),
        }
    }

    /// The bit of `entitlement` (any case); `None` for an entitlement the game data lacks.
    pub fn index_of(&self, entitlement: &str) -> Option<u32> {
        self.by_entitlement
            .get(&entitlement.to_lowercase())
            .copied()
    }
}

/// The store products by lowercase `DisplayName`: the `UniqueTagID` of each.
#[derive(Debug, Default)]
pub struct StoreProducts {
    by_name: HashMap<String, Vec<String>>,
}

impl StoreProducts {
    /// The products of `products`: (`UniqueTagID`, `DisplayName`).
    pub fn build<'a>(products: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        let mut by_name: HashMap<String, Vec<String>> = HashMap::new();
        for (product, name) in products {
            by_name
                .entry(name.to_ascii_lowercase())
                .or_default()
                .push(product.to_owned());
        }
        Self { by_name }
    }

    /// The product of mount `mount` named `name`; `None` without one, or with two that its
    /// variant does not tell apart.
    fn of(&self, mount: &str, name: &str) -> Option<&str> {
        let named = self.by_name.get(&name.to_ascii_lowercase())?;
        if let [product] = named.as_slice() {
            return Some(product);
        }
        let variant = mount
            .rsplit(MOUNT_ID_SEPARATOR)
            .next()?
            .to_ascii_lowercase();
        let mut matching = named
            .iter()
            .filter(|product| product.to_ascii_lowercase().contains(&variant));
        match (matching.next(), matching.next()) {
            (Some(product), None) => Some(product),
            _ => None,
        }
    }
}

/// The store table of `tables`, with the English names of `text`.
pub fn store_table(tables: &Tables, text: &BTreeMap<String, String>) -> StoreTable {
    let rows: Vec<&EntitlementData> = tables
        .entitlement_data
        .iter()
        .flat_map(|table| &table.rows)
        .collect();
    let mount_names: HashMap<String, &str> = tables
        .mount_data
        .iter()
        .flat_map(|table| &table.rows)
        .map(|row| (row.mount_id.to_ascii_lowercase(), row.display_name.as_str()))
        .collect();
    let products = StoreProducts::build(
        tables
            .store_product_data
            .iter()
            .flat_map(|table| &table.rows)
            .map(|row| (row.unique_tag_id.as_str(), row.display_name.as_str())),
    );
    let product_rows: Vec<&StoreProductData> = tables
        .store_product_data
        .iter()
        .flat_map(|table| &table.rows)
        .collect();
    let mut tokens = sold_tokens(&rows, &product_rows, text);
    tokens.extend(sold_dyes(&rows, &product_rows, text));
    StoreTable {
        tokens,
        emotes: sold_emotes(tables, &rows, &product_rows, text),
        ..store_table_of(&rows, text, &mount_names, &products)
    }
}

/// The `RewardType` of a gear dye, a mount dye and an emote, and the `StoreProductType` of the
/// products of each.
const DYES: [(&str, &str); 2] = [("ItemDye", "ItemDyePack"), ("ItemMountDye", "MountDye")];
const EMOTE: (&str, &str) = ("Emote", "Emote");
/// Dyes per purchase (our choice: enough for two whole sets of one color).
const DYES_PER_PURCHASE: u32 = 10;
/// The listed price of a dye offer (our choice: no retail dye offer was recorded).
const DYE_PRICE: u32 = 1_000;
/// After the item id in the name key of a mount dye (`@DyeA032_Mounts_MasterName`).
const DYE_NAME_SUFFIX: &str = "_MasterName";
/// Between the emotes of one entitlement (`thumbs`).
const REWARDS_SEPARATOR: char = '+';

/// `id` without what differs between the names of one thing in two tables: case, `_`, and the
/// `Ent`, `StoreItem`, `Emote`, `Dye` and `MountDye` before it (and the misspelt `MoundDye`).
fn bare(id: &str) -> String {
    let mut bare = id.to_lowercase().replace(['_', ' ', '-'], "");
    for before in ["ent", "storeitem", "emote", "mountdye", "mounddye", "dye"] {
        if let Some(rest) = bare.strip_prefix(before).filter(|rest| !rest.is_empty()) {
            bare = rest.to_owned();
        }
    }
    bare
}

/// The enabled products of `products` of type `kind`.
fn products_of<'p>(products: &[&'p StoreProductData], kind: &str) -> Vec<&'p StoreProductData> {
    products
        .iter()
        .copied()
        .filter(|row| row.is_enabled != 0 && row.store_product_type == kind)
        .collect()
}

/// Whether two table cells name the same text.
fn same_text(one: &str, other: &str) -> bool {
    let key = |cell: &str| cell.trim_start_matches('@').to_lowercase();
    key(one) == key(other)
}

/// The dyes the store sells: each enabled consumable dye entitlement whose product is found by
/// its name. A gear dye `gold_dye` has the product `gold_dye` or `Dye_Gold`; a mount dye of the
/// item `DyeA032_Mounts` the one with the item's display name.
fn sold_dyes(
    rows: &[&EntitlementData],
    products: &[&StoreProductData],
    text: &BTreeMap<String, String>,
) -> Vec<StoreToken> {
    let mut sold = Vec::new();
    for (reward, kind) in DYES {
        let products = products_of(products, kind);
        for row in rows {
            if !row.is_enabled
                || row.is_consumable != Some(true)
                || row.reward_type.as_deref() != Some(reward)
            {
                continue;
            }
            let id = row.unique_tag_id.to_lowercase();
            let color = bare(id.trim_end_matches("_mounts").trim_end_matches("_dye"));
            let dye_name = row
                .reward_s
                .as_deref()
                .map(|item| format!("{}{DYE_NAME_SUFFIX}", item.trim()));
            let named = products.iter().find(|product| {
                bare(product.unique_tag_id.trim_end_matches("_dye")) == color
                    || dye_name
                        .as_deref()
                        .is_some_and(|name| same_text(name, &product.display_name))
            });
            // Some dyes have a pack of ten only (`Dye_Gold_X10`, named `@gold_dye_x10_name`).
            let pack = format!("@{id}{DYE_PACK_SUFFIX}");
            let Some(product) = named.or_else(|| {
                products
                    .iter()
                    .find(|product| product.display_name.eq_ignore_ascii_case(&pack))
            }) else {
                continue;
            };
            let name = english(text, &product.display_name).unwrap_or(&product.unique_tag_id);
            sold.push(StoreToken {
                token: StoreEntitlement {
                    entitlement: row.unique_tag_id.clone(),
                    name: name.to_owned(),
                },
                product: product.unique_tag_id.clone(),
                product_name: name.to_owned(),
                amount: DYES_PER_PURCHASE,
                list_price: DYE_PRICE,
            });
        }
    }
    sold
}

/// The emotes the store sells: each emote product with the enabled entitlement whose id, or
/// whose emote's id or display name, is the product's.
fn sold_emotes(
    tables: &Tables,
    rows: &[&EntitlementData],
    products: &[&StoreProductData],
    text: &BTreeMap<String, String>,
) -> Vec<StoreUnlock> {
    let names: HashMap<String, &str> = tables
        .emote_data
        .iter()
        .flat_map(|table| &table.rows)
        .filter(|row| row.is_enabled != 0)
        .map(|row| (row.unique_tag_id.to_lowercase(), row.display_name.as_str()))
        .collect();
    let emotes: Vec<(&EntitlementData, Vec<&str>)> = rows
        .iter()
        .filter(|row| row.is_enabled && row.reward_type.as_deref() == Some(EMOTE.0))
        .filter_map(|row| {
            let rewards: Vec<&str> = row
                .reward_s
                .as_deref()?
                .split(REWARDS_SEPARATOR)
                .map(str::trim)
                .filter(|emote| names.contains_key(&emote.to_lowercase()))
                .collect();
            (!rewards.is_empty()).then_some((*row, rewards))
        })
        .collect();
    let mut sold: Vec<StoreUnlock> = Vec::new();
    for product in products_of(products, EMOTE.1) {
        let id = bare(&product.unique_tag_id);
        let found = emotes
            .iter()
            .find(|(row, rewards)| {
                bare(&row.unique_tag_id) == id || rewards.iter().any(|emote| bare(emote) == id)
            })
            .or_else(|| {
                emotes.iter().find(|(_, rewards)| {
                    rewards.iter().any(|emote| {
                        names
                            .get(&emote.to_lowercase())
                            .is_some_and(|name| same_text(name, &product.display_name))
                    })
                })
            });
        let found = found.or_else(|| {
            let (_, entitlement) = RENAMED_EMOTES
                .iter()
                .find(|(renamed, _)| *renamed == product.unique_tag_id)?;
            emotes
                .iter()
                .find(|(row, _)| row.unique_tag_id == *entitlement)
        });
        let Some((row, _)) = found else {
            continue;
        };
        if sold
            .iter()
            .any(|emote| emote.unlock.entitlement == row.unique_tag_id)
        {
            continue;
        }
        sold.push(StoreUnlock {
            unlock: StoreEntitlement {
                entitlement: row.unique_tag_id.clone(),
                name: english(text, &product.display_name)
                    .unwrap_or(&product.unique_tag_id)
                    .to_owned(),
            },
            product: product.unique_tag_id.clone(),
        });
    }
    sold
}

/// The tokens of [`SOLD_TOKENS`] that the game data has: an enabled consumable entitlement of
/// that reward type, and an enabled product, with its English name from `text`.
fn sold_tokens(
    rows: &[&EntitlementData],
    products: &[&StoreProductData],
    text: &BTreeMap<String, String>,
) -> Vec<StoreToken> {
    SOLD_TOKENS
        .iter()
        .filter(|sold| {
            rows.iter().any(|row| {
                row.unique_tag_id == sold.entitlement
                    && row.is_enabled
                    && row.is_consumable == Some(true)
                    && row.reward_type.as_deref() == Some(sold.reward_type)
            })
        })
        .filter_map(|sold| {
            let product = products
                .iter()
                .find(|row| row.unique_tag_id == sold.product && row.is_enabled != 0)?;
            Some(StoreToken {
                token: StoreEntitlement {
                    entitlement: sold.entitlement.to_owned(),
                    name: sold.name.to_owned(),
                },
                product: sold.product.to_owned(),
                product_name: if sold.entitlement == RENAME_TOKEN {
                    sold.name.to_owned()
                } else {
                    english(text, &product.display_name)
                        .unwrap_or(sold.product)
                        .to_owned()
                },
                amount: sold.amount,
                list_price: sold.list_price,
            })
        })
        .collect()
}

/// The store table of the entitlement rows `rows`, with the English names of `text`, the
/// `DisplayName` of each mount by lowercase `MountId` (`mount_names`) and the store products.
pub fn store_table_of(
    rows: &[&EntitlementData],
    text: &BTreeMap<String, String>,
    mount_names: &HashMap<String, &str>,
    products: &StoreProducts,
) -> StoreTable {
    let entitlement = |row: &EntitlementData| StoreEntitlement {
        entitlement: row.unique_tag_id.clone(),
        name: row
            .display_name
            .as_deref()
            .and_then(|key| english(text, key))
            .unwrap_or(&row.unique_tag_id)
            .to_owned(),
    };
    let sold: Vec<&EntitlementData> = rows
        .iter()
        .copied()
        .filter(|row| {
            row.is_enabled
                && row.reward_type.as_deref() == Some(MOUNT_REWARD)
                && row.source_type.as_deref() == Some(STORE_SOURCE)
        })
        .collect();
    let mut required: Vec<&str> = sold
        .iter()
        .filter_map(|row| row.required_entitlements.as_deref())
        .flat_map(|cell| cell.split(REQUIRED_SEPARATOR))
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .collect();
    required.sort_unstable();
    required.dedup();
    StoreTable {
        tokens: Vec::new(),
        emotes: Vec::new(),
        mounts: sold
            .iter()
            .filter_map(|row| {
                let mount = row.reward_s.as_deref().filter(|id| !id.is_empty())?;
                let name = mount_names.get(&mount.to_ascii_lowercase())?;
                Some(StoreMount {
                    unlock: entitlement(row),
                    mount: mount.to_owned(),
                    product: products.of(mount, name)?.to_owned(),
                })
            })
            .collect(),
        held_by_all: required
            .into_iter()
            .map(|id| {
                rows.iter().find(|row| row.unique_tag_id == id).map_or_else(
                    || StoreEntitlement {
                        entitlement: id.to_owned(),
                        name: id.to_owned(),
                    },
                    |row| entitlement(row),
                )
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(
        id: &str,
        reward_type: &str,
        source: &str,
        reward: &str,
        required: &str,
    ) -> EntitlementData {
        EntitlementData {
            achievement_id: None,
            description: None,
            display_name: Some(format!("@{id}_name")),
            entitlement_index: 1,
            entitlement_info: None,
            icon: None,
            is_consumable: None,
            is_enabled: true,
            notes: None,
            objective_id: None,
            required_entitlements: Some(required.to_owned()),
            reward_s: Some(reward.to_owned()),
            reward_type: Some(reward_type.to_owned()),
            source_type: Some(source.to_owned()),
            unique_tag_id: id.to_owned(),
        }
    }

    #[test]
    fn the_store_sells_each_enabled_store_mount_and_everyone_holds_what_they_require() {
        const XPACK: &str = "Ent_Xpack_RiseOfTheAngryEarth_Owner";
        let mut disabled = row("Ent_Mount_Off", "Mount", "Store", "Mount_Off", "");
        disabled.is_enabled = false;
        let rows = [
            row(
                "Ent_Mount_MTX_7_bear_Ronin",
                "Mount",
                "Store",
                "Mount_MTX_7_bear_Ronin",
                XPACK,
            ),
            row(
                "Ent_Mount_MTX_1_wolf",
                "Mount",
                "Store",
                "Mount_MTX_1_wolf",
                XPACK,
            ),
            row(
                "Ent_Mount_Preorder",
                "Mount",
                "Preorder",
                "Mount_Preorder",
                "",
            ),
            row("Ent_Skin", "Skin", "Store", "Skin_1", ""),
            disabled,
            row(XPACK, "Expansion2023", "", "", ""),
        ];
        let rows: Vec<&EntitlementData> = rows.iter().collect();
        let text = BTreeMap::from([
            (
                "Ent_Mount_MTX_7_bear_Ronin_name".to_owned(),
                "Ronin Bear Mount".to_owned(),
            ),
            (
                format!("{}_name", XPACK.to_lowercase()),
                "Rise of the Angry Earth".to_owned(),
            ),
        ]);
        // Build 25810808: each mount's `DisplayName` and the products that carry it.
        let mount_names = HashMap::from([
            (
                "mount_mtx_7_bear_ronin".to_owned(),
                "@ui_mounts_MTX_7_bear_name",
            ),
            ("mount_mtx_1_wolf".to_owned(), "@ui_mounts_MTX_1_wolf_name"),
        ]);
        let products = StoreProducts::build([
            ("Mount_Bear_MTX7_Ronin", "@ui_mounts_MTX_7_bear_name"),
            ("Mount_Wolf_1", "@ui_mounts_MTX_1_wolf_name"),
        ]);
        let table = store_table_of(&rows, &text, &mount_names, &products);
        let sold: Vec<(&str, &str, &str, &str)> = table
            .mounts
            .iter()
            .map(|m| {
                (
                    m.unlock.entitlement.as_str(),
                    m.unlock.name.as_str(),
                    m.mount.as_str(),
                    m.product.as_str(),
                )
            })
            .collect();
        assert_eq!(
            sold,
            [
                (
                    "Ent_Mount_MTX_7_bear_Ronin",
                    "Ronin Bear Mount",
                    "Mount_MTX_7_bear_Ronin",
                    "Mount_Bear_MTX7_Ronin"
                ),
                (
                    "Ent_Mount_MTX_1_wolf",
                    "Ent_Mount_MTX_1_wolf",
                    "Mount_MTX_1_wolf",
                    "Mount_Wolf_1"
                ),
            ]
        );
        assert_eq!(
            table.held_by_all,
            [StoreEntitlement {
                entitlement: XPACK.to_owned(),
                name: "Rise of the Angry Earth".to_owned(),
            }]
        );
        let unsold = store_table_of(&rows, &text, &mount_names, &StoreProducts::default());
        assert!(
            unsold.mounts.is_empty(),
            "a mount without a product is not sold"
        );
    }

    fn product(id: &str, enabled: bool) -> StoreProductData {
        StoreProductData {
            description: None,
            display_name: format!("@{id}_name"),
            is_enabled: i64::from(enabled),
            landscape_image: String::new(),
            portrait_image: String::new(),
            square_image: String::new(),
            store_product_type: "TokenSingle".to_owned(),
            thumbnail_image: String::new(),
            type_description: String::new(),
            unique_tag_id: id.to_owned(),
        }
    }

    #[test]
    fn the_store_sells_the_barbershop_token_when_the_data_has_it_and_its_product() {
        const TOKEN: &str = "Ent_Barbershop_Token";
        const PRODUCT: &str = "StoreItem_Token_Barbershop_X1";
        let mut token = row(TOKEN, "BarbershopToken", "Store", "BarbershopToken", "");
        token.is_consumable = Some(true);
        token.display_name = None;
        let mut boost = row(
            "Ent_StatusEffect_Token_Weapon_1",
            "StatusEffect",
            "SeasonRewardTrack",
            "Token_Weapon_1",
            "",
        );
        boost.is_consumable = Some(true);
        let text = BTreeMap::from([(format!("{PRODUCT}_name"), "Barbershop Token X1".to_owned())]);
        let sold = sold_tokens(&[&token, &boost], &[&product(PRODUCT, true)], &text);
        assert_eq!(
            sold,
            [StoreToken {
                token: StoreEntitlement {
                    entitlement: TOKEN.to_owned(),
                    name: "Barbershop Token".to_owned(),
                },
                product: PRODUCT.to_owned(),
                product_name: "Barbershop Token X1".to_owned(),
                amount: 1,
                list_price: 10_000,
            }]
        );
        assert!(sold_tokens(&[&token], &[&product(PRODUCT, false)], &text).is_empty());
        assert!(sold_tokens(&[&boost], &[&product(PRODUCT, true)], &text).is_empty());
        token.is_consumable = Some(false);
        assert!(sold_tokens(&[&token], &[&product(PRODUCT, true)], &text).is_empty());
    }

    #[test]
    fn an_entitlement_s_bit_is_its_index_in_any_case() {
        const VALKYRIE: &str = "Ent_Mount_MTX_9_horse_Valkyrie";
        const VALKYRIE_INDEX: u32 = 2_364;
        let indexes = EntitlementIndexes::build([(VALKYRIE, VALKYRIE_INDEX)]);
        assert_eq!(indexes.index_of(VALKYRIE), Some(VALKYRIE_INDEX));
        assert_eq!(
            indexes.index_of(&VALKYRIE.to_uppercase()),
            Some(VALKYRIE_INDEX)
        );
        assert_eq!(indexes.index_of("Ent_Unknown"), None);
    }

    #[test]
    fn the_store_sells_the_boosts_it_honours_and_a_debit_names_the_token_s_effect() {
        const WEAPON: &str = "Ent_StatusEffect_Token_Weapon_1";
        const SEASON: &str = "Ent_StatusEffect_Token_Season_1";
        let boost = |id: &str, effect: &str| {
            let mut boost = row(id, STATUS_EFFECT_REWARD, "SeasonRewardTrack", effect, "");
            boost.is_consumable = Some(true);
            boost
        };
        let weapon = boost(WEAPON, "Token_Weapon_1");
        let season = boost(SEASON, "Token_Season_1");
        let products = [
            product("Token_WeaponXP_Boost", true),
            product("Token_SeasonXP_Boost", true),
        ];
        let text = BTreeMap::from([(
            "Token_WeaponXP_Boost_name".to_owned(),
            "Weapon XP Boost Token".to_owned(),
        )]);
        let sold = sold_tokens(&[&weapon, &season], &[&products[0], &products[1]], &text);
        assert_eq!(sold.len(), 2);
        assert_eq!(sold[1].token.entitlement, SEASON);
        assert_eq!(
            sold[..1],
            [StoreToken {
                token: StoreEntitlement {
                    entitlement: WEAPON.to_owned(),
                    name: "Weapon XP Boost Token".to_owned(),
                },
                product: "Token_WeaponXP_Boost".to_owned(),
                product_name: "Weapon XP Boost Token".to_owned(),
                amount: BOOST_TOKENS,
                list_price: BOOST_PRICE,
            }]
        );
        let tokens = EffectTokens::build([(WEAPON, "Token_Weapon_1"), (SEASON, "Token_Season_1")]);
        assert_eq!(
            tokens.effect_of("ent_statuseffect_token_weapon_1"),
            Some("Token_Weapon_1")
        );
        assert_eq!(tokens.effect_of("Ent_Barbershop_Token"), None);
    }

    #[test]
    fn a_shared_product_name_is_told_apart_by_the_mount_s_variant() {
        // Build 25810808: two lion products share the Reaper lion's name, and two products the
        // Blood grunt's.
        const LION_NAME: &str = "@ui_mounts_MTX_8_lion_name";
        const GRUNT_NAME: &str = "@ui_mounts_MTX_2_grunt_name";
        let products = StoreProducts::build([
            ("Mount_Lion_Reaper", LION_NAME),
            ("StoreItem_Mount_Lion_GreekGods", LION_NAME),
            ("StoreItem_Mount_Grunt_2_Blood", GRUNT_NAME),
            ("StoreItem_Mount_Horse_Coquette", GRUNT_NAME),
        ]);
        assert_eq!(
            products.of("Mount_MTX_8_lion_Reaper", LION_NAME),
            Some("Mount_Lion_Reaper")
        );
        assert_eq!(
            products.of("Mount_MTX_2_Grunt_Blood", GRUNT_NAME),
            Some("StoreItem_Mount_Grunt_2_Blood")
        );
        assert_eq!(products.of("Mount_MTX_8_lion_Plain", LION_NAME), None);
        assert_eq!(products.of("Mount_MTX_1_wolf", "@nothing"), None);
    }

    /// The dyes the game has no store product for (gifts of Amazon and the consoles): the client's
    /// store cannot show them.
    fn without_product(reward: &str) -> &'static [&'static str] {
        if reward == "ItemDye" {
            &[
                "shipgray_dye",
                "twitchpurple_dye",
                "primeblue_dye",
                "amazonorange_dye",
                "Ent_Dye_XboxGreen",
                "Ent_Dye_PlaystationBlue",
                "Ent_Dye_PCRed",
            ]
        } else {
            &[]
        }
    }

    /// The user, 2026-12-28: every dye, firework, augment and emote of the store can be got.
    #[test]
    fn the_store_sells_every_dye_and_emote_of_the_game() {
        let bundle = crate::ContentBundle::load(&crate::layout::repo_layout()).expect("bundle");
        let table = store_table(&bundle.tables, &bundle.text);
        let rows: Vec<&EntitlementData> = bundle
            .tables
            .entitlement_data
            .iter()
            .flat_map(|table| &table.rows)
            .collect();
        for (reward, _) in DYES {
            let missing: Vec<&str> = rows
                .iter()
                .filter(|row| row.is_enabled && row.reward_type.as_deref() == Some(reward))
                .map(|row| row.unique_tag_id.as_str())
                .filter(|id| table.token_of(id).is_none())
                .collect();
            assert_eq!(missing, without_product(reward), "{reward}");
        }
        for sold in &SOLD_TOKENS {
            assert!(
                table.token_of(sold.entitlement).is_some(),
                "{}",
                sold.entitlement
            );
        }
        let products: Vec<&StoreProductData> = bundle
            .tables
            .store_product_data
            .iter()
            .flat_map(|table| &table.rows)
            .collect();
        let unsold: Vec<&str> = products_of(&products, EMOTE.1)
            .iter()
            .map(|product| product.unique_tag_id.as_str())
            .filter(|id| !table.emotes.iter().any(|emote| emote.product == *id))
            .collect();
        // One is three emotes in one, the other's entitlement is switched off in the game data.
        assert_eq!(
            unsold,
            ["Emote_HearSeeSpeakNoEvil", "Ent_Emote_Viking_Walk"]
        );
        // One product is one offer: the client finds an offer by its product.
        let mut offered: Vec<&str> = table
            .tokens
            .iter()
            .map(|token| token.product.as_str())
            .collect();
        offered.extend(table.emotes.iter().map(|emote| emote.product.as_str()));
        let count = offered.len();
        offered.sort_unstable();
        offered.dedup();
        assert_eq!(offered.len(), count);
    }
}
