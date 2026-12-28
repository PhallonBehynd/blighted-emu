// SPDX-License-Identifier: AGPL-3.0-or-later
//! `systems --check skins` (local addition, 2026-12-28): one bot puts skins on worn armor and a
//! weapon with the ids a game client sends (armor: the male or female row), gets a reason for a
//! skin that does not fit, buys a dye, an emote and fireworks for nothing, and dyes a skin, a worn
//! item and an item in its bag with bought and with held dyes.

use nw_content::skins::DyeCatalog;
use nw_formats::objectstream::lowercase_crc32;
use nw_messages::FacetHeader;
use nw_messages::crafting_state::CRAFTING_STATE_COMPONENT;
use nw_messages::facet::component;
use nw_messages::store::{REQUEST_SUCCESS_TYPE_INDEX, StoreCall, StorePurchase};
use nw_messages::transmog::{
    DyeEntry, SkinError, TransmogClientMsg, TransmogServerMsg, transmog_header,
};
use nw_messages::wire::RAW_ID_LEN;
use nw_protocol::store_api::STORE_CURRENCY;

use crate::activity::{Act, Proof, STEP_WAIT, Step, gm_done, step};
use crate::systems::{SystemsData, item_index};

const HEAD: u32 = 0;
const CHEST: u32 = 1;
const HAND: u32 = 24;
const HEAD_SKIN: &str = "m_DynastyWarriorHeavy_Head";
const CHEST_SKIN: &str = "f_DynastyWarriorHeavy_Chest";
const SWORD_SKIN: &str = "1hSwordT5";
/// A dye item, and the entitlement of a store dye.
const DYE_ITEM: &str = "DyeA004";
const STORE_DYE: &str = "silver_dye";
const EMOTE: &str = "Ent_Emote_LizardRun";
const FIREWORK: &str = "PremiumEmote_Firework1";
const BAG_ITEM: &str = "LightChestT1";

/// A step that sends the call `call` makes for the bot's own entity.
fn call(what: String, call: impl Fn(u64) -> TransmogClientMsg + 'static, proof: Proof) -> Step {
    let act = Act::Call(Box::new(move |own| {
        let call = call(own);
        Ok((call.type_index(), call.encode()?))
    }));
    step(what, vec![act], proof, STEP_WAIT)
}

/// A proof that one transmog answer of the server passes `wanted`; another answer fails.
fn answer(described: &str, wanted: impl Fn(&TransmogServerMsg) -> bool + 'static) -> Proof {
    Proof::Check(
        Box::new(move |sight| {
            let got: Vec<TransmogServerMsg> = sight
                .messages
                .iter()
                .filter_map(|received| {
                    let index = received.envelope.type_index()?;
                    TransmogServerMsg::is_type(index)
                        .then(|| TransmogServerMsg::decode(index, &received.envelope.body).ok())?
                })
                .collect();
            if got.iter().any(&wanted) {
                return Some(Ok(()));
            }
            got.iter()
                .find(|message| matches!(message, TransmogServerMsg::EnableSkinError { .. }))
                .map(|message| Err(format!("{message:?}")))
        }),
        described.to_owned(),
    )
}

/// The header of the dye calls: the crafting component.
fn dye_header(own: u64) -> FacetHeader {
    FacetHeader::of(CRAFTING_STATE_COMPONENT, own)
}

fn enable(slot: u32, name: &str) -> Step {
    let skin = lowercase_crc32(name);
    call(
        format!("put the skin {name} on slot {slot}"),
        move |own| TransmogClientMsg::EnableItemSkin {
            header: transmog_header(own),
            slot,
            skin,
        },
        answer("the skin is on", move |message| {
            matches!(message, TransmogServerMsg::EnableSkinSuccess { skin: on, slot: at, .. }
                if (*on, *at) == (skin, slot))
        }),
    )
}

fn buy(entitlement: &'static str, salt: u8) -> Step {
    let request = [salt; RAW_ID_LEN];
    step(
        format!("buy {entitlement} for nothing"),
        vec![Act::Call(Box::new(move |own| {
            let call = StoreCall::Purchase {
                header: FacetHeader::of(component::ENTITLEMENT, own),
                purchase: StorePurchase {
                    language: b"en-US".to_vec(),
                    currency: b"USD".to_vec(),
                    country: b"US".to_vec(),
                    word_a: 1,
                    transaction: request,
                    offer: entitlement.as_bytes().to_vec(),
                    offer_again: entitlement.as_bytes().to_vec(),
                    byte_b: 0,
                    product: STORE_CURRENCY.as_bytes().to_vec(),
                    price: 0,
                    byte_c: 1,
                },
            };
            Ok((call.type_index(), call.encode()?))
        }))],
        Proof::Message(REQUEST_SUCCESS_TYPE_INDEX),
        STEP_WAIT,
    )
}

fn holds(entitlement: &'static str, count: u32) -> Step {
    step(
        format!("the account holds {count} {entitlement}"),
        Vec::new(),
        Proof::Check(
            Box::new(move |sight| {
                let held = sight.entitlements?.balance_of(lowercase_crc32(entitlement));
                (held == Some(count)).then_some(Ok(()))
            }),
            format!("a balance of {count}"),
        ),
        STEP_WAIT,
    )
}

fn dye_worn(what: &str, slot: u32, dye: [u8; 4], skin: Option<&str>, proof: Proof) -> Step {
    let skin = skin.map(lowercase_crc32);
    call(
        format!("dye {what}"),
        move |own| TransmogClientMsg::PaperdollDye {
            header: dye_header(own),
            entries: vec![DyeEntry { slot, dye, skin }],
            bag_slots: Vec::new(),
        },
        proof,
    )
}

/// The steps of the check.
pub(crate) fn skins(data: &SystemsData<'_>) -> Result<Vec<Step>, String> {
    let dyes = DyeCatalog::from_tables(data.activity.tables);
    let held = dyes
        .color_of(DYE_ITEM)
        .ok_or_else(|| format!("no dye {DYE_ITEM}"))?;
    let bought = (1..=u8::MAX)
        .find(|color| dyes.held_for_gear(*color).iter().any(|id| id == STORE_DYE))
        .ok_or_else(|| format!("no color of {STORE_DYE}"))?;
    let bag_item = item_index(data, BAG_ITEM)?;
    let chest_skin = lowercase_crc32(CHEST_SKIN);
    let wrong = call(
        "a chest skin does not go on the head".to_owned(),
        move |own| TransmogClientMsg::EnableItemSkin {
            header: transmog_header(own),
            slot: HEAD,
            skin: chest_skin,
        },
        Proof::Check(
            Box::new(move |sight| {
                sight.messages.iter().find_map(|received| {
                    let index = received.envelope.type_index()?;
                    if !TransmogServerMsg::is_type(index) {
                        return None;
                    }
                    match TransmogServerMsg::decode(index, &received.envelope.body).ok()? {
                        TransmogServerMsg::EnableSkinError { skin, error, .. } => {
                            Some(if (skin, error) == (chest_skin, SkinError::WrongKind) {
                                Ok(())
                            } else {
                                Err(format!("{error:?}"))
                            })
                        }
                        _ => None,
                    }
                })
            }),
            "the reason \"mismatched types\"".to_owned(),
        ),
    );
    let bag_dyed = step(
        "dye the chest in the bag with a bought dye",
        vec![Act::Dynamic(Box::new(move |sight| {
            let slot = sight
                .bag
                .iter()
                .position(|item| item.quantity > 0 && item.item_index == bag_item)?;
            let call = TransmogClientMsg::InventoryItemDye {
                header: dye_header(sight.own),
                slot: u32::try_from(slot).ok()?,
                dye: [bought, 0, 0, 0],
                skin: None,
                bag_slots: Vec::new(),
            };
            Some(call.encode().map(|body| vec![(call.type_index(), body)]))
        }))],
        Proof::Check(
            Box::new(move |sight| {
                sight
                    .bag
                    .iter()
                    .any(|item| item.item_index == bag_item && item.dye == [bought, 0, 0, 0])
                    .then_some(Ok(()))
            }),
            "the bag item with its new color".to_owned(),
        ),
        STEP_WAIT,
    );
    Ok(vec![
        gm_done(format!("!wear HeavyHeadAT3 {HEAD} 600")),
        gm_done(format!("!wear HeavyChestAT3 {CHEST} 600")),
        gm_done(format!("!wear 1hSwordT3 {HAND} 600")),
        gm_done(format!("!give {DYE_ITEM} 3")),
        gm_done(format!("!give {BAG_ITEM} 1")),
        enable(HEAD, HEAD_SKIN),
        enable(CHEST, CHEST_SKIN),
        enable(HAND, SWORD_SKIN),
        wrong,
        call(
            "take the head's skin off".to_owned(),
            move |own| TransmogClientMsg::DisableItemSkin {
                header: transmog_header(own),
                slot: HEAD,
            },
            answer("the skin is off", |message| {
                matches!(
                    message,
                    TransmogServerMsg::EnableSkinSuccess {
                        skin: 0,
                        slot: HEAD,
                        ..
                    }
                )
            }),
        ),
        enable(HEAD, HEAD_SKIN),
        dye_worn(
            "the chest's skin with a dye of the bag",
            CHEST,
            [held, 0, 0, 0],
            Some(CHEST_SKIN),
            answer("the skin is dyed", move |message| {
                matches!(message, TransmogServerMsg::SkinDye { skin, ok: true, .. }
                    if *skin == chest_skin)
            }),
        ),
        buy(STORE_DYE, 11),
        holds(STORE_DYE, 10),
        buy(EMOTE, 12),
        buy(FIREWORK, 13),
        dye_worn(
            "the worn head itself with two bought dyes",
            HEAD,
            [bought, bought, 0, 0],
            None,
            Proof::Check(
                Box::new(|sight| {
                    let held = sight.entitlements?.balance_of(lowercase_crc32(STORE_DYE));
                    (held == Some(8)).then_some(Ok(()))
                }),
                "8 bought dyes left".to_owned(),
            ),
        ),
        bag_dyed,
        holds(STORE_DYE, 7),
    ])
}
