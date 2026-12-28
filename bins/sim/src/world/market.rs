// SPDX-License-Identifier: AGPL-3.0-or-later
//! The market merchant's rules (a local addition for a small server; retail has none):
//! `config/market.toml`, read again whenever the file changes.
//!
//! - `[materials]`: gathered materials the merchant sells, each with a price and a quantity that
//!   is filled up at the daily reset (05:00 in the server's region).
//! - `[crafted]`: the merchant buys crafted items from the player who crafted them. One unit is
//!   worth `tier_value[tier] * share * (1 + level_bonus * level / top level)`: `share` is 1 for
//!   gear and `stack_share` for an item that stacks, `level` is the seller's level in the
//!   tradeskill that makes the item.
//!
//! The orders are orders of the trading post ([`nw_db::fill_market`]), so a client shows them in
//! its own window. The merchant trades in every settlement: each player sees its orders at the
//! trading post it opened, with the prices of its own level.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::time::SystemTime;

use bevy_ecs::entity::Entity;
use nw_common::config::load_config;
use nw_content::resets::ResetCycle;
use nw_db::{MARKET_CHARACTER, MarketFill, MarketLine, Order, OrderKind, SavedItemRolls};
use nw_formats::objectstream::lowercase_crc32;
use serde::Deserialize;

use super::Player;
use super::SimWorld;
use super::economy::EconomyJob;
use crate::player_content::PlayerContent;

/// Where the settings are.
pub const MARKET_FILE: &str = "config/market.toml";
/// Where the server says what it made of them.
pub const MARKET_STATUS_FILE: &str = "local-data/market-status.txt";
/// No environment variable has this start: the file is the one source.
const MARKET_ENV_PREFIX: &str = "NW_MARKET_FILE_";
/// Hundredths per coin.
const HUNDREDTHS: f64 = 100.0;
/// The tiers of the game's items.
const TIERS: usize = 5;
/// Common to legendary.
const RARITIES: usize = 5;
/// The dearest price a line may have, coins (the client's wallet holds 500,000).
const MAX_PRICE: f64 = 500_000.0;
/// The most units a line may have.
const MAX_UNITS: u32 = 1_000_000;
/// How long a failed fill waits for its next try, ms.
const RETRY_MS: u64 = 30_000;

/// One material the merchant sells.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Material {
    /// Coins for one.
    pub price: f64,
    /// How many each day.
    pub quantity: u32,
}

/// `[crafted]`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Crafted {
    /// Whether the merchant buys crafted items.
    pub enabled: bool,
    /// Coins for one piece of gear of tier 1 to 5, by a crafter of level 0.
    pub tier_value: [f64; TIERS],
    /// What the top crafting level adds, as a share of the value (1.0: twice the value).
    pub level_bonus: f64,
    /// The value of one unit of an item that stacks, as a share of a piece of gear.
    pub stack_share: f64,
    /// How many of each piece of gear it buys a day.
    pub gear_per_day: u32,
    /// How many of each item that stacks it buys a day.
    pub stack_per_day: u32,
    /// Items with their own value at level 0, coins; 0: not bought.
    pub item_value: BTreeMap<String, f64>,
}

impl Default for Crafted {
    fn default() -> Self {
        Self {
            enabled: false,
            tier_value: [0.0; TIERS],
            level_bonus: 0.0,
            stack_share: 0.0,
            gear_per_day: 0,
            stack_per_day: 0,
            item_value: BTreeMap::new(),
        }
    }
}

/// `[rarity]`: what the rarity of a piece of gear does to its price.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rarity {
    /// The price is multiplied by this: common, uncommon, rare, epic, legendary.
    pub value: [f64; RARITIES],
}

impl Default for Rarity {
    fn default() -> Self {
        Self {
            value: [1.0; RARITIES],
        }
    }
}

/// `[loot]`: what the merchant pays for items no one has to have crafted.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Loot {
    /// Whether the merchant buys loot. Then it also buys craftable items from anyone, at the
    /// price of the seller's own crafting level: the price the window shows is the price paid.
    pub enabled: bool,
    /// The value of an item no recipe makes, as a share of a crafted one of its tier.
    pub share: f64,
}

/// `config/market.toml`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MarketConfig {
    /// The materials on sale, by item id.
    pub materials: BTreeMap<String, Material>,
    /// The crafted items bought.
    pub crafted: Crafted,
    /// The loot bought.
    pub loot: Loot,
    /// What rarity adds.
    pub rarity: Rarity,
}

/// `coins` in hundredths, rounded down, at least 1 for more than nothing.
fn hundredths(coins: f64) -> u64 {
    if coins <= 0.0 {
        return 0;
    }
    // A cent of a cent first, so that 0.29 is 29 and not 28.
    ((coins * HUNDREDTHS + 1e-6).floor() as u64).max(1)
}

/// The value of one unit at crafting level `level` of `top`, of an item worth `base` at level 0.
pub fn crafted_price(base: u64, level_bonus: f64, level: u16, top: u16) -> u64 {
    if top == 0 {
        return base;
    }
    let share = f64::from(level.min(top)) / f64::from(top);
    ((base as f64) * (1.0 + level_bonus * share) + 1e-6).floor() as u64
}

/// `price` for a piece of rarity `rarity` (0 common to 4 legendary), at least 1 for more than
/// nothing.
fn rarity_price(price: u64, values: &[f64; RARITIES], rarity: u32) -> u64 {
    let at = usize::try_from(rarity).map_or(RARITIES - 1, |rarity| rarity.min(RARITIES - 1));
    let worth = (price as f64) * values[at];
    if worth > 0.0 {
        ((worth + 1e-6).floor() as u64).max(1)
    } else {
        0
    }
}

impl MarketConfig {
    fn check(&self) -> Result<(), String> {
        let price = |value: f64| value.is_finite() && (0.0..=MAX_PRICE).contains(&value);
        for (item, line) in &self.materials {
            if !price(line.price) || line.price == 0.0 {
                return Err(format!(
                    "[materials] {item}: the price must be above 0 and at most {MAX_PRICE}"
                ));
            }
            if line.quantity > MAX_UNITS {
                return Err(format!(
                    "[materials] {item}: the quantity must be at most {MAX_UNITS}"
                ));
            }
        }
        let crafted = &self.crafted;
        if !crafted
            .tier_value
            .iter()
            .chain(crafted.item_value.values())
            .all(|value| price(*value))
        {
            return Err(format!(
                "[crafted] every value must be from 0 to {MAX_PRICE}"
            ));
        }
        if !(0.0..=10.0).contains(&crafted.level_bonus)
            || !(0.0..=1.0).contains(&crafted.stack_share)
        {
            return Err(
                "[crafted] level_bonus must be from 0 to 10 and stack_share from 0 to 1".into(),
            );
        }
        if !self
            .rarity
            .value
            .iter()
            .all(|value| (0.0..=100.0).contains(value))
        {
            return Err("[rarity] every value must be from 0 to 100".into());
        }
        if !(0.0..=1.0).contains(&self.loot.share) {
            return Err("[loot] share must be from 0 to 1".into());
        }
        if crafted.gear_per_day.max(crafted.stack_per_day) > MAX_UNITS {
            return Err(format!(
                "[crafted] the daily quantities must be at most {MAX_UNITS}"
            ));
        }
        Ok(())
    }

    /// The merchant's lines of `content`, and the names it does not know.
    fn lines(&self, content: &PlayerContent) -> (Vec<MarketLine>, Vec<String>) {
        let mut lines = Vec::new();
        let mut unknown = Vec::new();
        let plain = SavedItemRolls::default;
        for (id, material) in &self.materials {
            let known = content.trading.by_id(id);
            match known.filter(|item| content.kits.item(&item.item_id).is_some()) {
                Some(item) if material.quantity > 0 => lines.push(MarketLine {
                    kind: OrderKind::Sell,
                    item: item.order_item(0, Vec::new(), 0, plain()),
                    price: hundredths(material.price),
                    quantity: material.quantity,
                }),
                Some(_) => {}
                None => unknown.push(id.clone()),
            }
        }
        for id in self.crafted.item_value.keys() {
            if content.trading.by_id(id).is_none() {
                unknown.push(id.clone());
            }
        }
        if self.crafted.enabled {
            let own: HashMap<u32, f64> = self
                .crafted
                .item_value
                .iter()
                .map(|(id, value)| (lowercase_crc32(id), *value))
                .collect();
            let sold: Vec<u32> = self
                .materials
                .keys()
                .map(|id| lowercase_crc32(id))
                .collect();
            let mut bought: BTreeMap<String, MarketLine> = BTreeMap::new();
            for recipe in content.recipes.iter() {
                let crc = lowercase_crc32(&recipe.item);
                let details = content.recipes.details(lowercase_crc32(&recipe.id));
                let Some(item) = content.trading.by_crc(crc) else {
                    continue;
                };
                if details.tradeskill.is_none() || sold.contains(&crc) {
                    continue;
                }
                let gear = content
                    .item_rolls
                    .item(&item.item_id)
                    .is_some_and(|row| row.rolls());
                let tier = usize::try_from(item.tier).unwrap_or(0);
                let value = own.get(&crc).copied().or_else(|| {
                    let of_tier = tier
                        .checked_sub(1)
                        .and_then(|at| self.crafted.tier_value.get(at));
                    of_tier.map(|value| value * if gear { 1.0 } else { self.crafted.stack_share })
                });
                let quantity = if gear {
                    self.crafted.gear_per_day
                } else {
                    self.crafted.stack_per_day
                };
                let Some(price) = value.map(hundredths).filter(|price| *price > 0) else {
                    continue;
                };
                if quantity > 0 {
                    bought.insert(
                        item.item_id.clone(),
                        MarketLine {
                            kind: OrderKind::Buy,
                            item: item.order_item(0, Vec::new(), 0, plain()),
                            price,
                            quantity,
                        },
                    );
                }
            }
            if self.loot.enabled {
                // An item a shop sells for coins could be carried from the shop to the merchant.
                let in_shops: HashSet<u32> = content
                    .shops
                    .offers()
                    .filter(|offer| offer.coins > 0)
                    .filter_map(|offer| offer.item.as_ref())
                    .map(|(item, _)| lowercase_crc32(item))
                    .collect();
                for item in content.trading.items() {
                    let crc = lowercase_crc32(&item.item_id);
                    if bought.contains_key(&item.item_id)
                        || own.contains_key(&crc)
                        || sold.contains(&crc)
                        || in_shops.contains(&crc)
                        || content.kits.item(&item.item_id).is_none()
                    {
                        continue;
                    }
                    let gear = content
                        .item_rolls
                        .item(&item.item_id)
                        .is_some_and(|row| row.rolls());
                    let (share, quantity) = if gear {
                        (self.loot.share, self.crafted.gear_per_day)
                    } else {
                        (
                            self.loot.share * self.crafted.stack_share,
                            self.crafted.stack_per_day,
                        )
                    };
                    let price = usize::try_from(item.tier)
                        .ok()
                        .and_then(|tier| self.crafted.tier_value.get(tier.checked_sub(1)?))
                        .map_or(0, |value| hundredths(value * share));
                    if price > 0 && quantity > 0 {
                        bought.insert(
                            item.item_id.clone(),
                            MarketLine {
                                kind: OrderKind::Buy,
                                item: item.order_item(0, Vec::new(), 0, plain()),
                                price,
                                quantity,
                            },
                        );
                    }
                }
            }
            lines.extend(bought.into_values());
        }
        (lines, unknown)
    }
}

/// The tradeskill that makes each item; the first by name when several do.
fn skills(content: &PlayerContent) -> HashMap<u32, String> {
    let mut skills: HashMap<u32, String> = HashMap::new();
    for recipe in content.recipes.iter() {
        let details = content.recipes.details(lowercase_crc32(&recipe.id));
        if let Some(skill) = details.tradeskill {
            skills
                .entry(lowercase_crc32(&recipe.item))
                .and_modify(|known| {
                    if skill < *known {
                        known.clone_from(&skill);
                    }
                })
                .or_insert(skill);
        }
    }
    skills
}

/// The market of this sim.
#[derive(Debug, Default)]
pub(super) struct Market {
    config: MarketConfig,
    /// The change time of the file read last.
    read: Option<SystemTime>,
    /// The end of the day the orders are filled for, Unix seconds.
    filled_until: i64,
    /// A fill runs.
    filling: bool,
    /// The next try after a failed fill, Unix ms.
    retry_ms: u64,
    /// What the status file adds: names not known.
    unknown: Vec<String>,
    /// The tradeskill that makes each item, by the CRC-32 of its lowercase id.
    skills: HashMap<u32, String>,
    /// Its tables are there.
    prepared: bool,
    /// Good settings were read: without them the stored orders stay as they are.
    loaded: bool,
}

impl Market {
    /// Whether the merchant buys what its seller did not craft.
    pub(super) fn buys_loot(&self) -> bool {
        self.config.loot.enabled
    }
}

fn write_status(text: &str) {
    if let Err(error) = std::fs::write(MARKET_STATUS_FILE, format!("{text}\n")) {
        tracing::warn!(%error, "market status not written");
    }
}

impl SimWorld {
    /// Reads the market's settings when the file changed, and fills its orders when they or the
    /// day changed. Only a sim of the open world whose content names a file runs a market.
    pub(super) fn market_round(&mut self, now_ms: u64) {
        let Some(file): Option<PathBuf> = self.content.market_file.clone() else {
            return;
        };
        if self.market.filling || now_ms < self.market.retry_ms {
            return;
        }
        let Ok(changed) = std::fs::metadata(&file).and_then(|data| data.modified()) else {
            return;
        };
        if self.market.read != Some(changed) {
            let loaded = load_config::<MarketConfig>(&file, MARKET_ENV_PREFIX)
                .map_err(|error| error.to_string())
                .and_then(|config| config.check().map(|()| config));
            self.market.read = Some(changed);
            match loaded {
                Ok(config) => {
                    self.market.config = config;
                    self.market.loaded = true;
                    self.market.filled_until = 0;
                }
                Err(error) => {
                    tracing::warn!(%error, "market settings refused: the last good ones stay");
                    write_status(&format!(
                        "PROBLEM in {}: {error}\nThe market keeps the last good settings.",
                        file.display()
                    ));
                }
            }
        }
        let now_s = i64::try_from(now_ms / 1000).unwrap_or(i64::MAX);
        if !self.market.loaded || now_s < self.market.filled_until {
            return;
        }
        let day_end = self.region_clock().next(ResetCycle::Daily, now_s);
        let (lines, unknown) = self.market.config.lines(&self.content);
        let Some(outpost) = self.content.settlements.first() else {
            return;
        };
        self.market.unknown = unknown;
        if self.market.skills.is_empty() {
            self.market.skills = skills(&self.content);
        }
        self.market.filling = true;
        self.economy_job(EconomyJob::FillMarket {
            prepare: !self.market.prepared,
            lines,
            outpost,
            day_end,
        });
    }

    /// The answer of a fill for the day that ends at `day_end`.
    pub(super) fn market_filled(
        &mut self,
        filled: Result<MarketFill, nw_db::DbError>,
        (sells, buys): (usize, usize),
        day_end: i64,
        now_ms: u64,
    ) {
        self.market.filling = false;
        match filled {
            Ok(fill) => {
                self.market.prepared = true;
                self.market.filled_until = day_end;
                let unknown = &self.market.unknown;
                tracing::info!(?fill, sells, buys, ?unknown, "market filled");
                let mut text = format!(
                    "OK: {sells} materials on sale, {buys} items bought.\nLast change: {} new, {} changed, {} removed, {} filled up for a new day.",
                    fill.added, fill.changed, fill.removed, fill.restocked
                );
                if !unknown.is_empty() {
                    text.push_str(&format!("\nNot known, left out: {}", unknown.join(", ")));
                }
                write_status(&text);
            }
            Err(error) => {
                self.market.retry_ms = now_ms.saturating_add(RETRY_MS);
                tracing::warn!(%error, "market not filled");
            }
        }
    }

    /// What the merchant pays player `entity` for one unit of the crafted item of `order`.
    /// Gear is worth more by the rarity of the piece the sale takes: the one of `gear_score`
    /// (0: none named), as [`super::gear::Gear::stack_to_sell`] chooses it. The window shows the
    /// price of the piece that would go next.
    pub(super) fn market_price(&self, entity: Entity, order: &Order, gear_score: u32) -> u64 {
        let price = self.skill_price(entity, order);
        let item = &order.item.item_id;
        let Some(row) = self.content.item_rolls.item(item).filter(|row| row.rolls()) else {
            return price;
        };
        let perks = self
            .world
            .get::<Player>(entity)
            .and_then(|player| player.gear.as_ref())
            .and_then(|gear| gear.stack_to_sell(item, gear_score))
            .map_or(0, |(_, perks)| perks);
        let rarity = nw_content::perks::rarity(perks).max(row.force_rarity.unwrap_or_default());
        rarity_price(price, &self.market.config.rarity.value, rarity)
    }

    /// The price of one unit at the player's crafting level.
    fn skill_price(&self, entity: Entity, order: &Order) -> u64 {
        let Some(tradeskill) = self.market.skills.get(&order.item.item_crc) else {
            return order.price;
        };
        let top = self
            .content
            .progression
            .tradeskill(tradeskill)
            .map_or(0, |mastery| mastery.max_rank);
        let level = self.tradeskill_perks(entity, tradeskill).0;
        crafted_price(
            order.price,
            self.market.config.crafted.level_bonus,
            level,
            top,
        )
    }

    /// `order` as player `entity` sees it: one of the merchant's is at the settlement `outpost`
    /// of the player, at the price of its crafting level.
    pub(super) fn market_view(
        &self,
        entity: Option<Entity>,
        outpost: Option<u64>,
        order: Order,
    ) -> Order {
        if order.creator != MARKET_CHARACTER {
            return order;
        }
        let price = match (order.kind, entity) {
            (OrderKind::Buy, Some(entity)) => self.market_price(entity, &order, 0),
            _ => order.price,
        };
        Order {
            price,
            outpost: outpost.unwrap_or(order.outpost),
            ..order
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crafted_item_is_worth_more_at_a_higher_level() {
        assert_eq!(crafted_price(1_000, 1.0, 0, 250), 1_000);
        assert_eq!(crafted_price(1_000, 1.0, 125, 250), 1_500);
        assert_eq!(crafted_price(1_000, 1.0, 250, 250), 2_000);
        assert_eq!(
            crafted_price(1_000, 1.0, 300, 250),
            2_000,
            "held to the top level"
        );
        assert_eq!(crafted_price(1_000, 0.0, 250, 250), 1_000);
        assert_eq!(crafted_price(1_000, 1.0, 5, 0), 1_000);
    }

    #[test]
    fn the_merchant_buys_loot_only_when_told_and_for_a_share_of_a_crafted_piece() {
        let content = crate::world::economy::tests::trading_content(0.05);
        let config = |enabled| MarketConfig {
            crafted: Crafted {
                enabled: true,
                tier_value: [100.0; TIERS],
                stack_share: 0.5,
                gear_per_day: 5,
                stack_per_day: 50,
                ..Crafted::default()
            },
            loot: Loot {
                enabled,
                share: 0.25,
            },
            ..MarketConfig::default()
        };
        let bought = |config: &MarketConfig| -> Vec<(String, u64, u32)> {
            config
                .lines(&content)
                .0
                .into_iter()
                .map(|line| (line.item.item_id, line.price, line.quantity))
                .collect()
        };
        assert!(
            bought(&config(false)).is_empty(),
            "no recipe makes the test items"
        );
        let loot = bought(&config(true));
        assert!(!loot.is_empty());
        for (item, price, quantity) in loot {
            assert!(
                (price, quantity) == (1_250, 50) || (price, quantity) == (2_500, 5),
                "{item}: {price} x {quantity}"
            );
        }
        let sold = MarketConfig {
            materials: content
                .trading
                .items()
                .map(|item| {
                    (
                        item.item_id.clone(),
                        Material {
                            price: 1.0,
                            quantity: 1,
                        },
                    )
                })
                .collect(),
            ..config(true)
        };
        let lines = sold.lines(&content).0;
        assert!(
            lines.iter().all(|line| line.kind == OrderKind::Sell),
            "what it sells it does not buy"
        );
    }

    #[test]
    fn a_rarer_piece_is_worth_more() {
        let values = [1.0, 1.25, 1.5, 2.0, 3.0];
        let prices: Vec<u64> = (0..6)
            .map(|rarity| rarity_price(200, &values, rarity))
            .collect();
        assert_eq!(prices, [200, 250, 300, 400, 600, 600], "held to legendary");
        assert_eq!(rarity_price(0, &values, 4), 0);
        let mut config = MarketConfig::default();
        assert_eq!(
            config.rarity.value, [1.0; RARITIES],
            "without the section nothing changes"
        );
        config.rarity.value[4] = -1.0;
        assert!(config.check().is_err());
    }

    #[test]
    fn coins_become_hundredths() {
        assert_eq!(hundredths(0.29), 29);
        assert_eq!(hundredths(1.5), 150);
        assert_eq!(hundredths(0.001), 1, "nothing is free");
        assert_eq!(hundredths(0.0), 0);
    }

    #[test]
    fn a_bad_price_or_quantity_is_refused() {
        let with = |price, quantity| MarketConfig {
            materials: BTreeMap::from([("WoodT1".to_owned(), Material { price, quantity })]),
            ..MarketConfig::default()
        };
        assert!(with(0.05, 100).check().is_ok());
        assert!(with(0.0, 100).check().is_err());
        assert!(with(-1.0, 100).check().is_err());
        assert!(with(f64::NAN, 100).check().is_err());
        assert!(with(1.0, MAX_UNITS + 1).check().is_err());
    }
}
