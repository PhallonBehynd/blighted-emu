// SPDX-License-Identifier: AGPL-3.0-or-later
//! `systems --check market` (local addition): one bot buys a tier 1 material from the market
//! merchant, is refused for an item it did not craft, crafts a stack item and a piece of gear,
//! sells each once, is refused for a second one, and sees a lower price at a lower crafting
//! level. The prices it saw go to standard error, one `MARKET` line each.

use std::sync::{Arc, Mutex, PoisonError};

use nw_content::crafting::Recipes;
use nw_formats::objectstream::lowercase_crc32;
use nw_messages::FacetHeader;
use nw_messages::contracts::{
    CONTRACT_ACTION_FAILED_TYPE_INDEX, CONTRACTS_COMPONENT, ContractCall, ContractKind,
    ContractMessage, NO_LIMIT, RETAIL_REQUEST_TAIL, SearchQuery, reason,
};
use nw_messages::item_descriptor::ShortItemDescriptor;
use nw_messages::wire::RAW_ID_LEN;

use crate::activity::{Act, BotSight, Proof, STEP_WAIT, Step, craft_item, gm_done, step};
use crate::systems::{
    READ_PAUSE, SystemsData, bag_count, item_index, open_trading_post, request_id, settlement,
    state_coins,
};

/// A material of the lab's market file.
const MATERIAL: &str = "WoodT1";
const UNITS: u32 = 10;
/// The crafted items: one that stacks, one piece of gear, each with its tradeskill.
const CRAFTED: [(&str, &str); 2] = [("IngotT2", "Smelting"), ("1hSwordT2", "Weaponsmithing")];

/// The contract the last search found: its id, price and open units.
type Found = Arc<Mutex<Option<([u8; RAW_ID_LEN], u64, u32)>>>;

fn get<T: Copy>(cell: &Mutex<Option<T>>) -> Option<T> {
    *cell.lock().unwrap_or_else(PoisonError::into_inner)
}

fn set<T>(cell: &Mutex<Option<T>>, value: T) {
    *cell.lock().unwrap_or_else(PoisonError::into_inner) = Some(value);
}

fn query(kind: ContractKind, item: &str) -> SearchQuery {
    SearchQuery {
        first: 1,
        start: 0,
        page_size: 100,
        action: u8::from(kind == ContractKind::Buy),
        word_a: 0,
        byte_b: u8::from(kind == ContractKind::Sell),
        word_c: 0,
        category: Vec::new(),
        family: Vec::new(),
        group: Vec::new(),
        item: item.as_bytes().to_vec(),
        byte_d: 0,
        tier: NO_LIMIT,
        outposts: Vec::new(),
        float_e: -1.0,
        pairs: Vec::new(),
        bounds: [NO_LIMIT; 5],
        perks: Vec::new(),
        lists: [Vec::new(), Vec::new()],
        more_bounds: [NO_LIMIT; 4],
        perk_logic: 0,
        word_f: 1,
        word_g: 0,
    }
}

/// Searches the merchant's order of `item` and keeps it in `found`.
fn search(kind: ContractKind, item: &'static str, salt: u64, found: &Found) -> Step {
    let keep = Arc::clone(found);
    step(
        format!("search the {kind:?} orders of {item}"),
        vec![
            Act::Pause(READ_PAUSE),
            Act::Dynamic(Box::new(move |sight| {
                let call = ContractCall::Search {
                    header: FacetHeader::of(CONTRACTS_COMPONENT, sight.own),
                    query: Box::new(query(kind, item)),
                    lookup: request_id(sight.own, salt),
                };
                Some(call.encode().map(|body| vec![(call.type_index(), body)]))
            })),
        ],
        Proof::Check(
            Box::new(move |sight| {
                sight.messages.iter().find_map(|received| {
                    let index = received.envelope.type_index()?;
                    let Ok(ContractMessage::SearchResults(page)) =
                        ContractMessage::decode(index, &received.envelope.body)?
                    else {
                        return None;
                    };
                    if page.lookup != request_id(sight.own, salt) {
                        return None;
                    }
                    let Some(order) = page.contracts.first() else {
                        return Some(Err(format!("no order of {item}")));
                    };
                    eprintln!(
                        "MARKET {kind:?} {item}: price {} open {} outpost {:x} results {}",
                        order.price,
                        order.quantity,
                        order.outpost,
                        page.contracts.len()
                    );
                    set(&keep, (order.id, order.price, order.quantity));
                    Some(Ok(()))
                })
            }),
            format!("a search page with {item}"),
        ),
        STEP_WAIT,
    )
}

/// Completes `units` of the order in `found`, proved by `proof`.
fn complete(
    kind: ContractKind,
    item: &'static str,
    units: u32,
    salt: u64,
    found: &Found,
    (what, proof): (&str, Proof),
) -> Step {
    let order = Arc::clone(found);
    step(
        format!("{what} ({units} {item})"),
        vec![
            Act::Dynamic(Box::new(move |sight| {
                let (contract, ..) = get(&order)?;
                let call = ContractCall::Complete {
                    header: FacetHeader::of(CONTRACTS_COMPONENT, sight.own),
                    contract,
                    request: request_id(sight.own, salt),
                    kind: kind.value(),
                    count: units,
                    reason: reason::SUCCEEDED,
                    item: ShortItemDescriptor {
                        item_crc: lowercase_crc32(item),
                        quantity: units,
                        gear_score: 0,
                        perks: Vec::new(),
                    },
                    tail: RETAIL_REQUEST_TAIL,
                };
                Some(call.encode().map(|body| vec![(call.type_index(), body)]))
            })),
            Act::Pause(READ_PAUSE * 3),
            Act::Gm("!state".to_owned()),
            Act::Pause(READ_PAUSE),
        ],
        proof,
        STEP_WAIT * 2,
    )
}

fn refused(sight: &BotSight<'_>) -> bool {
    sight
        .messages
        .iter()
        .any(|m| m.envelope.type_index() == Some(CONTRACT_ACTION_FAILED_TYPE_INDEX))
}

/// A proof that the call was refused and the bag holds `count` of the item again.
fn refusal(index: u32, count: u32) -> Proof {
    Proof::Check(
        Box::new(move |sight| {
            (refused(sight) && bag_count(sight.bag, index) == count).then_some(Ok(()))
        }),
        format!("a refusal and {count} still in the bag"),
    )
}

fn note_coins(coins: &Arc<Mutex<Option<u64>>>) -> Step {
    let keep = Arc::clone(coins);
    step(
        "note the coins",
        vec![Act::Gm("!state".to_owned()), Act::Pause(READ_PAUSE)],
        Proof::Check(
            Box::new(move |sight| {
                set(&keep, state_coins(sight.lines)?);
                Some(Ok(()))
            }),
            "a state line".to_owned(),
        ),
        STEP_WAIT,
    )
}

/// The trading tax of the lab's settings.
const TAX: f64 = 0.05;

/// A proof that the coins changed by the found price of `units` and its tax: less for a buy,
/// more for a sale.
fn coins_moved(
    kind: ContractKind,
    units: u32,
    coins: &Arc<Mutex<Option<u64>>>,
    found: &Found,
    holds: impl Fn(&BotSight<'_>) -> bool + 'static,
) -> Proof {
    let (coins, found) = (Arc::clone(coins), Arc::clone(found));
    Proof::Check(
        Box::new(move |sight| {
            if refused(sight) {
                return Some(Err("refused".to_owned()));
            }
            let (now, before, (_, price, _)) =
                (state_coins(sight.lines)?, get(&coins)?, get(&found)?);
            if !holds(sight) {
                return None;
            }
            let total = price * u64::from(units);
            let tax = (total as f64 * TAX).floor() as u64;
            let wanted = if kind == ContractKind::Sell {
                before - total - tax
            } else {
                before + total - tax
            };
            eprintln!("MARKET coins {before} -> {now} (price {price} x {units}, tax {tax})");
            Some(if now == wanted {
                Ok(())
            } else {
                Err(format!("coins {now}, {wanted} expected"))
            })
        }),
        "the goods and the exact coins".to_owned(),
    )
}

/// The steps of the check.
pub(crate) fn market(data: &SystemsData<'_>) -> Result<Vec<Step>, String> {
    let capital = settlement(data)?;
    let found: Found = Arc::default();
    let coins = Arc::default();
    let material = item_index(data, MATERIAL)?;
    let mut salt = 100;
    let mut next = || {
        salt += 1;
        salt
    };
    let mut steps = vec![
        gm_done("!coins 100000".to_owned()),
        open_trading_post(capital),
        search(ContractKind::Sell, MATERIAL, next(), &found),
        note_coins(&coins),
        complete(
            ContractKind::Sell,
            MATERIAL,
            UNITS,
            next(),
            &found,
            (
                "buy from the merchant",
                coins_moved(ContractKind::Sell, UNITS, &coins, &found, move |sight| {
                    bag_count(sight.bag, material) >= UNITS
                }),
            ),
        ),
        search(ContractKind::Sell, MATERIAL, next(), &found),
    ];
    let recipes = Recipes::from_tables(data.activity.tables);
    for (item, skill) in CRAFTED {
        let index = item_index(data, item)?;
        steps.push(gm_done(format!("!give {item} 1")));
        steps.push(open_trading_post(capital));
        steps.push(gm_done(format!("!mastery {skill} 1")));
        steps.push(search(ContractKind::Buy, item, next(), &found));
        steps.push(complete(
            ContractKind::Buy,
            item,
            1,
            next(),
            &found,
            ("the merchant refuses one not crafted", refusal(index, 1)),
        ));
        steps.extend(craft_item(data.activity, &recipes, item)?);
        steps.push(open_trading_post(capital));
        steps.push(search(ContractKind::Buy, item, next(), &found));
        steps.push(note_coins(&coins));
        steps.push(complete(
            ContractKind::Buy,
            item,
            1,
            next(),
            &found,
            (
                "sell the crafted one to the merchant",
                coins_moved(ContractKind::Buy, 1, &coins, &found, move |sight| {
                    bag_count(sight.bag, index) >= 1
                }),
            ),
        ));
    }
    Ok(steps)
}
