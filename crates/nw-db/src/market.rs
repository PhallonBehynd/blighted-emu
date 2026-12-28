// SPDX-License-Identifier: AGPL-3.0-or-later
//! The market merchant (a local addition for a small server; retail has none): one built-in
//! character that keeps sell orders of gathered materials and buy orders of crafted items at the
//! trading post, filled up at each daily reset, and the tally of what each player crafted.
//!
//! Its tables are made here at the start of the sim that runs the market, not by a migration, so
//! a server without the market keeps the schema it had.

use sqlx::types::Json;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::error::DbError;
use crate::trading_post::{
    NO_REQUIRED_LEVEL, OrderItem, OrderKind, STATUS_AVAILABLE, STATUS_RESOLVED, int,
    outpost_column, seconds, signed,
};

/// The merchant's character.
pub const MARKET_CHARACTER: Uuid = Uuid::from_u128(0x4d41_524b_4554_4000_8000_0000_0000_0001);
/// The merchant's account: no login has it.
const MARKET_ACCOUNT: Uuid = Uuid::from_u128(0x4d41_524b_4554_4000_8000_0000_0000_0002);
/// The merchant's name; a player cannot take it (a space and a sign are not allowed in names).
const MARKET_NAME: &str = "Market Merchant *";
/// Two sims never fill the market at the same time.
const MARKET_LOCK: i64 = 0x4d41_524b_4554;
/// How long a closed order with sales stays in its buyers' histories.
const KEEP_CLOSED_DAYS: i32 = 14;
/// An order ends an hour past the reset: the market itself replaces it at the reset.
const SLACK_SECONDS: i64 = 3_600;
/// `ContractCompletionReason` expired.
const REASON_EXPIRED: i16 = 4;

/// One thing the merchant sells or buys.
#[derive(Debug, Clone, PartialEq)]
pub struct MarketLine {
    /// Sell: players buy it from the merchant. Buy: players sell it to the merchant.
    pub kind: OrderKind,
    /// The item.
    pub item: OrderItem,
    /// The price of one unit, hundredths (a buy order: before the seller's level bonus).
    pub price: u64,
    /// Units per day.
    pub quantity: u32,
}

/// What a fill of the market did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MarketFill {
    /// Orders filled up for a new day.
    pub restocked: u32,
    /// Orders whose price or quantity the settings changed.
    pub changed: u32,
    /// Orders new in the settings.
    pub added: u32,
    /// Orders no longer in the settings.
    pub removed: u32,
}

/// Makes the market's tables and its merchant, when they are missing.
///
/// # Errors
///
/// Returns [`DbError::Database`] when PostgreSQL fails.
pub async fn prepare_market(world: &PgPool) -> Result<(), DbError> {
    let mut transaction = locked(world).await?;
    for statement in [
        "CREATE TABLE IF NOT EXISTS market_line (
            kind SMALLINT NOT NULL,
            item_id TEXT NOT NULL,
            contract_id UUID NOT NULL,
            price BIGINT NOT NULL,
            quantity INTEGER NOT NULL,
            day_end BIGINT NOT NULL,
            PRIMARY KEY (kind, item_id))",
        "CREATE TABLE IF NOT EXISTS market_crafted (
            character_id UUID NOT NULL REFERENCES player_character (character_id) ON DELETE CASCADE,
            item_id TEXT NOT NULL,
            units BIGINT NOT NULL CHECK (units >= 0),
            PRIMARY KEY (character_id, item_id))",
    ] {
        sqlx::query(statement).execute(&mut *transaction).await?;
    }
    sqlx::query(
        "INSERT INTO player_character (character_id, account_id, name, appearance) \
         VALUES ($1, $2, $3, '{}'::jsonb) ON CONFLICT DO NOTHING",
    )
    .bind(MARKET_CHARACTER)
    .bind(MARKET_ACCOUNT)
    .bind(MARKET_NAME)
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(())
}

async fn locked(world: &PgPool) -> Result<Transaction<'static, Postgres>, DbError> {
    let mut transaction = world.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(MARKET_LOCK)
        .execute(&mut *transaction)
        .await?;
    Ok(transaction)
}

/// Brings the merchant's orders in line with `lines` for the day that ends at Unix second
/// `day_end`: on a new day each is filled up to its quantity; on the same day a changed price
/// counts at once and a changed quantity adds or takes the difference, so what players bought
/// today stays bought. `outpost` is the settlement stored with the orders (each player sees the
/// one it is at).
///
/// # Errors
///
/// Returns [`DbError::Database`] when PostgreSQL fails (nothing changes) and
/// [`DbError::OutOfRange`] for a value outside its column.
pub async fn fill_market(
    world: &PgPool,
    lines: &[MarketLine],
    outpost: u64,
    day_end: i64,
    now_ms: u64,
) -> Result<MarketFill, DbError> {
    let mut transaction = locked(world).await?;
    let mut fill = MarketFill::default();
    let stored: Vec<(i16, String, Uuid, i64, i32, i64)> = sqlx::query_as(
        "SELECT kind, item_id, contract_id, price, quantity, day_end FROM market_line",
    )
    .fetch_all(&mut *transaction)
    .await?;
    let mut stored: std::collections::HashMap<(i16, String), (Uuid, i64, i32, i64)> = stored
        .into_iter()
        .map(|(kind, item, id, price, quantity, day)| ((kind, item), (id, price, quantity, day)))
        .collect();
    // A new day for the orders nobody used, whose line stays the same: only their end moves, in
    // one statement (the lines of loot are thousands).
    let mut same: Vec<Uuid> = Vec::new();
    for line in lines {
        let known = stored.get(&(line.kind.column(), line.item.item_id.clone()));
        if let Some((id, price, quantity, day)) = known
            && *day != day_end
            && (*price, *quantity)
                == (
                    signed(line.price, "price")?,
                    int(line.quantity, "quantity_posted")?,
                )
        {
            same.push(*id);
        }
    }
    let renewed: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE trading_post_contract SET expires_at = to_timestamp($2), updated_at = to_timestamp($3) \
         WHERE contract_id = ANY($1) AND status = $4 AND quantity_open = quantity_posted \
         AND quantity_posted = (SELECT l.quantity FROM market_line l \
         WHERE l.contract_id = trading_post_contract.contract_id) RETURNING contract_id",
    )
    .bind(&same)
    .bind((day_end + SLACK_SECONDS) as f64)
    .bind(seconds(now_ms))
    .bind(STATUS_AVAILABLE)
    .fetch_all(&mut *transaction)
    .await?;
    sqlx::query("UPDATE market_line SET day_end = $2 WHERE contract_id = ANY($1)")
        .bind(&renewed)
        .bind(day_end)
        .execute(&mut *transaction)
        .await?;
    fill.restocked += u32::try_from(renewed.len()).unwrap_or(u32::MAX);
    let renewed: std::collections::HashSet<Uuid> = renewed.into_iter().collect();
    for (id, .., day) in stored.values_mut() {
        if renewed.contains(id) {
            *day = day_end;
        }
    }
    for line in lines {
        let price = signed(line.price, "price")?;
        let quantity = int(line.quantity, "quantity_posted")?;
        let known = stored.remove(&(line.kind.column(), line.item.item_id.clone()));
        let open = match known {
            Some((id, known_price, known_quantity, day)) if day == day_end => {
                if (known_price, known_quantity) == (price, quantity) {
                    continue;
                }
                fill.changed += 1;
                let left = close(&mut transaction, id, now_ms).await?;
                (i64::from(left) + i64::from(quantity) - i64::from(known_quantity)).max(0)
            }
            Some((id, ..)) => {
                fill.restocked += 1;
                close(&mut transaction, id, now_ms).await?;
                i64::from(quantity)
            }
            None => {
                fill.added += 1;
                i64::from(quantity)
            }
        };
        let open = i32::try_from(open).unwrap_or(i32::MAX);
        let id = Uuid::new_v4();
        if open > 0 {
            post(&mut transaction, id, line, open, outpost, day_end, now_ms).await?;
        }
        sqlx::query(
            "INSERT INTO market_line (kind, item_id, contract_id, price, quantity, day_end) \
             VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT (kind, item_id) DO UPDATE SET \
             contract_id = $3, price = $4, quantity = $5, day_end = $6",
        )
        .bind(line.kind.column())
        .bind(&line.item.item_id)
        .bind(id)
        .bind(price)
        .bind(quantity)
        .bind(day_end)
        .execute(&mut *transaction)
        .await?;
    }
    for ((kind, item), (id, ..)) in stored {
        fill.removed += 1;
        close(&mut transaction, id, now_ms).await?;
        sqlx::query("DELETE FROM market_line WHERE kind = $1 AND item_id = $2")
            .bind(kind)
            .bind(item)
            .execute(&mut *transaction)
            .await?;
    }
    // What the merchant got stays in no bag, and old closed orders leave the histories.
    sqlx::query("DELETE FROM trading_post_delivery WHERE character_id = $1")
        .bind(MARKET_CHARACTER)
        .execute(&mut *transaction)
        .await?;
    sqlx::query(
        "DELETE FROM trading_post_contract WHERE creator_id = $1 AND status <> $2 \
         AND updated_at < now() - make_interval(days => $3)",
    )
    .bind(MARKET_CHARACTER)
    .bind(STATUS_AVAILABLE)
    .bind(KEEP_CLOSED_DAYS)
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(fill)
}

/// Ends the merchant's order `id` and gives the units it had left. One that no player used is
/// removed; one with sales stays, resolved, for the histories of its buyers.
async fn close(
    transaction: &mut Transaction<'static, Postgres>,
    id: Uuid,
    now_ms: u64,
) -> Result<i32, DbError> {
    // The lock first: a sale that runs now ends before the units left are read.
    let row: Option<(i32, i32)> = sqlx::query_as(
        "SELECT quantity_posted, quantity_open FROM trading_post_contract \
         WHERE contract_id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut **transaction)
    .await?;
    let Some((posted, open)) = row else {
        return Ok(0);
    };
    if posted == open {
        sqlx::query("DELETE FROM trading_post_contract WHERE contract_id = $1")
            .bind(id)
            .execute(&mut **transaction)
            .await?;
        return Ok(open);
    }
    sqlx::query(
        "UPDATE trading_post_contract SET status = $2, version = version + 1, \
         reason = CASE WHEN quantity_open = 0 THEN reason ELSE $3 END, \
         completed_at = COALESCE(completed_at, to_timestamp($4)), updated_at = to_timestamp($4) \
         WHERE contract_id = $1",
    )
    .bind(id)
    .bind(STATUS_RESOLVED)
    .bind(REASON_EXPIRED)
    .bind(seconds(now_ms))
    .execute(&mut **transaction)
    .await?;
    Ok(open)
}

async fn post(
    transaction: &mut Transaction<'static, Postgres>,
    id: Uuid,
    line: &MarketLine,
    quantity: i32,
    outpost: u64,
    day_end: i64,
    now_ms: u64,
) -> Result<(), DbError> {
    sqlx::query(
        "INSERT INTO trading_post_contract (contract_id, kind, status, version, creator_id, \
         outpost, item_id, item_crc, category, family, item_group, tier, gear_score, \
         required_level, perks, gem_perk_count, price, quantity_posted, quantity_open, reason, \
         tax_rate, created_at, expires_at, updated_at) VALUES ($1, $2, $3, 1, $4, $5, $6, $7, \
         $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $17, 0, 0, to_timestamp($18), \
         to_timestamp($19), to_timestamp($18))",
    )
    .bind(id)
    .bind(line.kind.column())
    .bind(STATUS_AVAILABLE)
    .bind(MARKET_CHARACTER)
    .bind(outpost_column(outpost))
    .bind(&line.item.item_id)
    .bind(i64::from(line.item.item_crc))
    .bind(&line.item.category)
    .bind(&line.item.family)
    .bind(&line.item.group)
    .bind(int(line.item.tier, "tier")?)
    .bind(int(line.item.gear_score, "gear_score")?)
    .bind(
        line.item
            .required_level
            .map_or(Ok(NO_REQUIRED_LEVEL), |level| int(level, "required_level"))?,
    )
    .bind(Json(&line.item.perks))
    .bind(int(line.item.gem_perk_count, "gem_perk_count")?)
    .bind(signed(line.price, "price")?)
    .bind(quantity)
    .bind(seconds(now_ms))
    .bind((day_end + SLACK_SECONDS) as f64)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

/// Counts `units` of `item_id` that `character` crafted: the merchant buys so many from it.
///
/// # Errors
///
/// Returns [`DbError::Database`] when PostgreSQL fails.
pub async fn note_crafted(
    world: &PgPool,
    character: Uuid,
    item_id: &str,
    units: u32,
) -> Result<(), DbError> {
    sqlx::query(
        "INSERT INTO market_crafted (character_id, item_id, units) VALUES ($1, $2, $3) \
         ON CONFLICT (character_id, item_id) DO UPDATE SET units = market_crafted.units + $3",
    )
    .bind(character)
    .bind(item_id)
    .bind(i64::from(units))
    .execute(world)
    .await?;
    Ok(())
}

/// Takes `units` of `item_id` off what `character` crafted; `false` (nothing taken) when it
/// crafted fewer.
pub(crate) async fn take_crafted(
    transaction: &mut Transaction<'static, Postgres>,
    character: Uuid,
    item_id: &str,
    units: u32,
) -> Result<bool, DbError> {
    let taken = sqlx::query(
        "UPDATE market_crafted SET units = units - $3 \
         WHERE character_id = $1 AND item_id = $2 AND units >= $3",
    )
    .bind(character)
    .bind(item_id)
    .bind(i64::from(units))
    .execute(&mut **transaction)
    .await?;
    Ok(taken.rows_affected() == 1)
}

#[cfg(all(test, feature = "infra"))]
mod tests {
    use super::*;
    use crate::items::SavedItemRolls;
    use crate::test_db::with_test_schema;
    use crate::{
        CharacterOrders, NewCharacter, Order, OrderRefusal, OrderSearch, WORLD_MIGRATOR,
        character_orders, complete_order, insert_character, search_orders, sell_to_market,
        take_deliveries,
    };

    const NOW_MS: u64 = 1_798_761_600_000;
    const DAY_END: i64 = 1_798_800_000;
    const DAY: i64 = 86_400;
    const OUTPOST: u64 = 7;
    /// What the client's search names: another settlement than the stored one.
    const ELSEWHERE: u64 = 8;
    const TAX: f64 = 0.05;

    fn line(kind: OrderKind, item: &str, price: u64, quantity: u32) -> MarketLine {
        MarketLine {
            kind,
            item: OrderItem {
                item_id: item.to_owned(),
                item_crc: 1,
                category: "Resources".to_owned(),
                family: "RawResources".to_owned(),
                group: "Wood".to_owned(),
                tier: 1,
                gear_score: 0,
                required_level: None,
                perks: Vec::new(),
                gem_perk_count: 0,
                rolls: SavedItemRolls::default(),
            },
            price,
            quantity,
        }
    }

    async fn player(pool: &PgPool, name: &str) -> Uuid {
        insert_character(
            pool,
            &NewCharacter {
                id: Uuid::new_v4(),
                account_id: Uuid::new_v4(),
                name: name.to_owned(),
                appearance: serde_json::json!({}),
            },
        )
        .await
        .expect("insert")
        .id
    }

    async fn found(pool: &PgPool, kind: OrderKind, item: &str, now_ms: u64) -> Option<Order> {
        let page = search_orders(
            pool,
            &OrderSearch {
                kind,
                category: None,
                family: None,
                group: None,
                item_id: Some(item.to_owned()),
                tier: None,
                outposts: vec![ELSEWHERE],
                perks: Vec::new(),
                start: 0,
                limit: 100,
                now_ms,
            },
        )
        .await
        .expect("search");
        assert!(page.orders.len() <= 1, "one order an item");
        page.orders.into_iter().next()
    }

    async fn buy(pool: &PgPool, buyer: Uuid, order: Uuid, units: u32) -> Result<(), OrderRefusal> {
        complete_order(
            pool,
            order,
            buyer,
            units,
            TAX,
            Uuid::new_v4(),
            (&SavedItemRolls::default(), None),
            NOW_MS,
        )
        .await
        .expect("buy")
        .map(|_| ())
    }

    #[tokio::test]
    async fn materials_fill_up_at_the_reset_and_follow_the_settings() {
        with_test_schema(async |pool| {
            WORLD_MIGRATOR.run(pool).await.expect("migrate");
            prepare_market(pool).await.expect("prepare");
            prepare_market(pool).await.expect("a second start");
            let buyer = player(pool, "Buyer").await;
            let sell = OrderKind::Sell;
            let wood = |price, quantity| vec![line(sell, "WoodT1", price, quantity)];
            let fill = async |lines: Vec<MarketLine>, day_end| {
                fill_market(pool, &lines, OUTPOST, day_end, NOW_MS)
                    .await
                    .expect("fill")
            };
            let open = async || found(pool, sell, "WoodT1", NOW_MS).await;

            assert_eq!(fill(wood(10, 100), DAY_END).await.added, 1);
            let order = open().await.expect("on sale in every settlement");
            assert_eq!((order.price, order.open), (10, 100));
            buy(pool, buyer, order.id, 30).await.expect("bought");
            assert_eq!(open().await.expect("left").open, 70);

            // A restart on the same day gives nothing back.
            assert_eq!(fill(wood(10, 100), DAY_END).await, MarketFill::default());
            assert_eq!(open().await.expect("left").open, 70);
            // A new price counts at once; more a day adds the difference.
            assert_eq!(fill(wood(25, 150), DAY_END).await.changed, 1);
            let order = open().await.expect("changed");
            assert_eq!((order.price, order.open), (25, 120));
            // Sold out, then more: only the difference is there.
            buy(pool, buyer, order.id, 120).await.expect("bought");
            assert!(open().await.is_none());
            assert_eq!(fill(wood(25, 160), DAY_END).await.changed, 1);
            assert_eq!(open().await.expect("more").open, 10);
            // The next day: full again.
            assert_eq!(fill(wood(25, 160), DAY_END + DAY).await.restocked, 1);
            assert_eq!(open().await.expect("full").open, 160);
            // Off the settings: gone.
            assert_eq!(fill(Vec::new(), DAY_END + DAY).await.removed, 1);
            assert!(open().await.is_none());

            // The buyer's goods and history are there; the merchant keeps nothing.
            let units: u32 = take_deliveries(pool, &[buyer])
                .await
                .expect("take")
                .iter()
                .filter_map(|taken| taken.delivery.item.as_ref().map(|(_, units)| *units))
                .sum();
            assert_eq!(units, 150);
            assert!(
                take_deliveries(pool, &[MARKET_CHARACTER])
                    .await
                    .expect("take")
                    .is_empty()
            );
            let history = character_orders(
                pool,
                &CharacterOrders {
                    character: buyer,
                    open: true,
                    closed: true,
                    created: false,
                    completed: true,
                    kinds: vec![sell],
                    start: 0,
                    limit: 10,
                },
            )
            .await
            .expect("history");
            assert_eq!(history.len(), 2);
        })
        .await;
    }

    #[tokio::test]
    async fn the_merchant_buys_only_what_the_seller_crafted_at_the_sellers_price() {
        with_test_schema(async |pool| {
            WORLD_MIGRATOR.run(pool).await.expect("migrate");
            prepare_market(pool).await.expect("prepare");
            let seller = player(pool, "Seller").await;
            let other = player(pool, "Other").await;
            let lines = [line(OrderKind::Buy, "SwordT2", 200, 3)];
            fill_market(pool, &lines, OUTPOST, DAY_END, NOW_MS)
                .await
                .expect("fill");
            let order = found(pool, OrderKind::Buy, "SwordT2", NOW_MS)
                .await
                .expect("bought")
                .id;
            let sell_as = async |character, units, price, crafted_only| {
                sell_to_market(
                    pool,
                    order,
                    character,
                    units,
                    TAX,
                    Uuid::new_v4(),
                    (&SavedItemRolls::default(), None, price, crafted_only),
                    NOW_MS,
                )
                .await
                .expect("sell")
                .map(|done| (done.total, done.completer_tax))
            };
            let sell = async |character, units, price| sell_as(character, units, price, true).await;
            assert_eq!(sell(seller, 1, 300).await, Err(OrderRefusal::NotCrafted));
            note_crafted(pool, seller, "SwordT2", 1)
                .await
                .expect("note");
            note_crafted(pool, seller, "SwordT2", 1)
                .await
                .expect("note");
            assert_eq!(sell(other, 1, 300).await, Err(OrderRefusal::NotCrafted));
            assert_eq!(sell(seller, 3, 300).await, Err(OrderRefusal::NotCrafted));
            assert_eq!(sell(seller, 1, 300).await, Ok((300, 15)));
            assert_eq!(sell(seller, 1, 400).await, Ok((400, 20)));
            assert_eq!(sell(seller, 1, 400).await, Err(OrderRefusal::NotCrafted));
            note_crafted(pool, seller, "SwordT2", 5)
                .await
                .expect("note");
            assert_eq!(
                sell(seller, 2, 400).await,
                Err(OrderRefusal::NotEnoughUnits)
            );
            let coins: u64 = take_deliveries(pool, &[seller])
                .await
                .expect("take")
                .iter()
                .map(|taken| taken.delivery.coins)
                .sum();
            assert_eq!(coins, 285 + 380);
            // A market that buys loot takes it from who did not craft it.
            assert_eq!(sell_as(other, 1, 100, false).await, Ok((100, 5)));
        })
        .await;
    }
}
