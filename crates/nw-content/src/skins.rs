// SPDX-License-Identifier: AGPL-3.0-or-later
//! Item skins and dyes (run-15 items2 study): the skin each item gives to the transmog
//! collection, which items a skin fits, the skins every character has for free, and the dye
//! colors and dye items.
//!
//! **Skin ids (Observed).** A skin is the CRC-32 of a lowercase appearance id: all 423 skins of
//! a retail `SkinCollection` match. An armor item gives the `AppearanceName` of the
//! `ArmorAppearanceDefinitions` row its `ArmorAppearanceM` names (2676 of 2677 rows whose
//! appearance is collected; the name is shared by both genders); a weapon or tool gives its
//! `WeaponAppearanceOverride`, else its own `ItemID` (1448 of 1450).
//!
//! **The id a client sends for an armor skin (Observed, found 2026-12-28).** A skin call (5692) and
//! the item's look name the *gendered* row: retail `b0518525` is `m_DynastyWarriorHeavy_Head`, not
//! the shared name the collection holds. [`SkinCatalog::collected_id`] turns one into the other.
//!
//! **What a skin fits (best guess).** A skin goes on an item of the same kind: armor of the same
//! paperdoll slot (`EquippableHead`, ...), a weapon or tool of the same type (the class part
//! after its `Equippable` part, as in `Weapon+EquippableTwoHand+GreatSword+Melee`).
//!
//! **Free skins (Observed: `ItemSkinData`).** 2612 of 2621 rows are entitlements (store,
//! Twitch, season and leaderboard rewards) and are never granted here. Of the 9 others, the 5
//! without an `Outfit` (the hide-armor skins) are every character's; the 4 of the
//! `RabbitsRevenge2024` outfit come from that event (best guess: an outfit is an event reward).
//!
//! **Published look (Observed: 427 armor slots of retail `PublishedData`, the character select
//! look).** Each armor slot holds the CRC-32 of the lowercase `ArmorAppearanceDefinitions`
//! `ItemID` the character shows there, of its gender (`m_DynastyWarriorHeavy_Chest`): store
//! skins appear in them, so a worn skin counts over its item ([`SkinCatalog::published_look`]).
//!
//! **Gendered skin calls (Observed: `Hive_Transmog`).** An armor skin enable (5692) names the
//! CRC-32 of the gendered `ItemID` (`m_DynastyWarriorHeavy_Head`, 7 of 7 calls), never the
//! collection's `AppearanceName` one; the owned and fit checks take its collection skin
//! ([`SkinCatalog::collection_skin`]).

use std::collections::HashMap;

use nw_formats::objectstream::lowercase_crc32;

use crate::Tables;
use crate::perks::parts;
use crate::starter::EquipSlot;

/// The armor slots of a published look, in [`PublishedLook`] order.
pub const PUBLISHED_SLOTS: [EquipSlot; 5] = [
    EquipSlot::Head,
    EquipSlot::Chest,
    EquipSlot::Hands,
    EquipSlot::Legs,
    EquipSlot::Feet,
];
/// The appearance a character shows in each slot of [`PUBLISHED_SLOTS`]: the CRC-32 of the
/// lowercase gendered appearance id, 0 for a slot it wears nothing in.
pub type PublishedLook = [u32; PUBLISHED_SLOTS.len()];
/// A published look slot that shows nothing.
pub const NO_APPEARANCE: u32 = 0;

/// The `Gender` of a female armor row.
const FEMALE: &str = "Female";

/// The start of the class part that names where an item is worn.
const EQUIPPABLE_PREFIX: &str = "Equippable";
/// The class parts of the armor slots: a skin of one of these goes on armor of the same slot.
const ARMOR_SLOTS: [&str; 5] = [
    "EquippableHead",
    "EquippableChest",
    "EquippableHands",
    "EquippableLegs",
    "EquippableFeet",
];
/// The class parts of items whose appearance is a weapon appearance.
const WEAPON_SLOTS: [&str; 4] = [
    "EquippableMainHand",
    "EquippableTwoHand",
    "EquippableOffHand",
    "EquippableTool",
];

/// The kind of item a skin goes on, from an item's class parts: the armor slot part, else the
/// part after the `Equippable` part (the weapon or tool type), else that part.
pub fn skin_kind(classes: &[String]) -> Option<String> {
    let at = classes
        .iter()
        .position(|part| part.starts_with(EQUIPPABLE_PREFIX))?;
    let slot = &classes[at];
    if ARMOR_SLOTS
        .iter()
        .any(|armor| armor.eq_ignore_ascii_case(slot))
    {
        return Some(slot.to_lowercase());
    }
    Some(classes.get(at + 1).unwrap_or(slot).to_lowercase())
}

/// One `MasterItemDefinitions` row as the skins need it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SkinItemRow {
    /// `ItemID`.
    pub item_id: String,
    /// The parts of `ItemClass`.
    pub classes: Vec<String>,
    /// `ArmorAppearanceM`.
    pub armor_appearance: Option<String>,
    /// `ArmorAppearanceF`.
    pub armor_appearance_female: Option<String>,
    /// `WeaponAppearanceOverride`.
    pub weapon_appearance: Option<String>,
}

/// What a [`SkinCatalog`] is built from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SkinSource {
    /// The item rows.
    pub items: Vec<SkinItemRow>,
    /// `ArmorAppearanceDefinitions`: (`ItemID`, `AppearanceName`).
    pub armor_appearances: Vec<(String, Option<String>)>,
    /// The `ToItemID` of the `ItemSkinData` rows every character has.
    pub free_items: Vec<String>,
    /// The rows of both appearance tables with their own class: what the client offers.
    pub looks: Vec<LookRow>,
}

/// One row of `ArmorAppearanceDefinitions` or `WeaponAppearanceDefinitions`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LookRow {
    /// The row's id: gendered for armor (`m_DynastyWarriorHeavy_Head`).
    pub id: String,
    /// The id the collection holds: `AppearanceName` of armor, else the row's id.
    pub name: String,
    /// `Female` armor.
    pub female: bool,
    /// The parts of `ItemClass`.
    pub classes: Vec<String>,
}

impl SkinSource {
    /// The skin rows of `tables`.
    pub fn from_tables(tables: &Tables) -> Self {
        let filled = |cell: &Option<String>| cell.clone().filter(|text| !text.trim().is_empty());
        Self {
            items: tables
                .master_item_definitions
                .iter()
                .flat_map(|table| &table.rows)
                .map(|row| SkinItemRow {
                    item_id: row.item_id.clone(),
                    classes: parts(row.item_class.as_deref()),
                    armor_appearance: filled(&row.armor_appearance_m),
                    armor_appearance_female: filled(&row.armor_appearance_f),
                    weapon_appearance: filled(&row.weapon_appearance_override),
                })
                .collect(),
            armor_appearances: tables
                .armor_appearance_definitions
                .iter()
                .flat_map(|table| &table.rows)
                .map(|row| (row.item_id.clone(), filled(&row.appearance_name)))
                .collect(),
            free_items: tables
                .item_skin_data
                .iter()
                .flat_map(|table| &table.rows)
                .filter(|row| row.is_entitlement == 0 && filled(&row.outfit).is_none())
                .map(|row| row.to_item_id.clone())
                .collect(),
            looks: tables
                .armor_appearance_definitions
                .iter()
                .flat_map(|table| &table.rows)
                .map(|row| LookRow {
                    id: row.item_id.clone(),
                    name: filled(&row.appearance_name).unwrap_or_else(|| row.item_id.clone()),
                    female: row
                        .gender
                        .as_deref()
                        .is_some_and(|gender| gender.eq_ignore_ascii_case(FEMALE)),
                    classes: parts(row.item_class.as_deref()),
                })
                .chain(
                    tables
                        .weapon_appearance_definitions
                        .iter()
                        .flat_map(|table| &table.rows)
                        .map(|row| LookRow {
                            id: row.weapon_appearance_id.clone(),
                            name: row.weapon_appearance_id.clone(),
                            female: false,
                            classes: parts(row.item_class.as_deref()),
                        }),
                )
                .collect(),
        }
    }
}

/// The skins of the items.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SkinCatalog {
    /// The skin of each lowercase item id.
    by_item: HashMap<String, u32>,
    /// The kind each skin goes on ([`skin_kind`]).
    kinds: HashMap<u32, String>,
    /// The skins every character has.
    free: Vec<u32>,
    /// The published slot and look of each lowercase armor item id.
    armor_looks: HashMap<String, (usize, GenderedLook)>,
    /// The look of each armor skin: that of the first item that gives it.
    skin_looks: HashMap<u32, GenderedLook>,
    /// The collected skin of each gendered armor id.
    collected: HashMap<u32, u32>,
    /// The collection skin of each gendered armor appearance whose `AppearanceName` is another
    /// id (CRC-32 of the lowercase `ItemID` to that of the lowercase name).
    collection_skins: HashMap<u32, u32>,
}

/// The appearance CRCs of one armor look, male and female.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct GenderedLook {
    male: u32,
    female: u32,
}

impl GenderedLook {
    const fn of(&self, female: bool) -> u32 {
        if female { self.female } else { self.male }
    }
}

impl SkinCatalog {
    /// The skins of `tables`.
    pub fn from_tables(tables: &Tables) -> Self {
        Self::build(SkinSource::from_tables(tables))
    }

    /// The skins of `source` (module notes).
    pub fn build(source: SkinSource) -> Self {
        let names: HashMap<String, Option<String>> = source
            .armor_appearances
            .into_iter()
            .map(|(item_id, name)| (item_id.to_lowercase(), name))
            .collect();
        let mut catalog = Self {
            collection_skins: names
                .iter()
                .filter_map(|(item_id, name)| {
                    let (gendered, skin) =
                        (lowercase_crc32(item_id), lowercase_crc32(name.as_ref()?));
                    (gendered != skin).then_some((gendered, skin))
                })
                .collect(),
            ..Self::default()
        };
        for row in &source.items {
            let weapon = row.classes.iter().any(|part| {
                WEAPON_SLOTS
                    .iter()
                    .any(|slot| slot.eq_ignore_ascii_case(part))
            });
            let appearance = if weapon {
                Some(
                    row.weapon_appearance
                        .clone()
                        .unwrap_or_else(|| row.item_id.clone()),
                )
            } else {
                row.armor_appearance.as_ref().map(|appearance| {
                    names
                        .get(&appearance.to_lowercase())
                        .cloned()
                        .flatten()
                        .unwrap_or_else(|| appearance.clone())
                })
            };
            let (Some(appearance), Some(kind)) = (appearance, skin_kind(&row.classes)) else {
                continue;
            };
            let skin = lowercase_crc32(&appearance);
            catalog.by_item.insert(row.item_id.to_lowercase(), skin);
            catalog.kinds.entry(skin).or_insert(kind);
            let slot = row.classes.iter().find_map(|part| {
                PUBLISHED_SLOTS
                    .iter()
                    .position(|slot| EquipSlot::of_item_class(part) == Some(*slot))
            });
            if let (Some(slot), Some(male)) = (slot, &row.armor_appearance) {
                let female = row.armor_appearance_female.as_ref().unwrap_or(male);
                let look = GenderedLook {
                    male: lowercase_crc32(male),
                    female: lowercase_crc32(female),
                };
                catalog
                    .armor_looks
                    .insert(row.item_id.to_lowercase(), (slot, look));
                catalog.skin_looks.entry(skin).or_insert(look);
            }
        }
        let mut offered: HashMap<u32, GenderedLook> = HashMap::new();
        for row in &source.looks {
            let (id, skin) = (lowercase_crc32(&row.id), lowercase_crc32(&row.name));
            if id != skin {
                catalog.collected.insert(id, skin);
                let look = offered.entry(skin).or_insert(GenderedLook {
                    male: id,
                    female: id,
                });
                if row.female {
                    look.female = id;
                } else {
                    look.male = id;
                }
            }
            // The client checks the class of the look itself before it asks.
            if let Some(kind) = skin_kind(&row.classes) {
                catalog.kinds.insert(skin, kind);
            }
        }
        // Looks no item gives.
        for (skin, look) in offered {
            catalog.skin_looks.entry(skin).or_insert(look);
        }
        catalog.free = source
            .free_items
            .iter()
            .filter_map(|item_id| catalog.skin_of(item_id))
            .collect();
        catalog
    }

    /// The skin item `item_id` (any case) gives; `None` for an item without an appearance.
    pub fn skin_of(&self, item_id: &str) -> Option<u32> {
        self.by_item.get(&item_id.to_lowercase()).copied()
    }

    /// Every armor skin: its id in the collection, the place of its slot in [`PUBLISHED_SLOTS`]
    /// and the gendered ids that put it on (male, female).
    pub fn armor_skins(&self) -> impl Iterator<Item = (u32, usize, [u32; 2])> {
        self.armor_looks.iter().filter_map(|(item_id, (slot, _))| {
            let skin = self.by_item.get(item_id)?;
            let look = self.skin_looks.get(skin)?;
            Some((*skin, *slot, [look.male, look.female]))
        })
    }

    /// The skins every character has.
    pub fn free(&self) -> &[u32] {
        &self.free
    }

    /// The published look of a character of gender `female` who wears `worn` (item id, applied
    /// skin or 0): each armor item's appearance, or its skin's when one is applied ([module
    /// notes](self)). Items that are not armor are left out.
    pub fn published_look<'a>(
        &self,
        worn: impl IntoIterator<Item = (&'a str, u32)>,
        female: bool,
    ) -> PublishedLook {
        let mut look = [NO_APPEARANCE; PUBLISHED_SLOTS.len()];
        for (item_id, skin) in worn {
            let Some((slot, item_look)) = self.armor_looks.get(&item_id.to_lowercase()) else {
                continue;
            };
            let shown = self
                .skin_looks
                .get(&self.collection_skin(skin))
                .unwrap_or(item_look);
            look[*slot] = shown.of(female);
        }
        look
    }

    /// [`Self::published_look`] of `worn` (item id, applied skin or 0, the dye it shows: a color
    /// of each mask channel R, G, B, A), followed by the dye of each slot, R in its lowest byte.
    pub fn published_look_and_dyes<'a>(
        &self,
        worn: impl IntoIterator<Item = (&'a str, u32, [u8; 4])>,
        female: bool,
    ) -> Vec<u32> {
        let mut dyes = [0; PUBLISHED_SLOTS.len()];
        let mut bare = Vec::new();
        for (item_id, skin, dye) in worn {
            if let Some((slot, _)) = self.armor_looks.get(&item_id.to_lowercase()) {
                dyes[*slot] = u32::from_le_bytes(dye);
            }
            bare.push((item_id, skin));
        }
        let mut look = self.published_look(bare, female).to_vec();
        look.extend(dyes);
        look
    }

    /// The id the collection holds for `skin` ([`Self::collection_skin`]).
    pub fn collected_id(&self, skin: u32) -> u32 {
        self.collection_skin(skin)
    }

    /// Whether `skin` (gendered or collected id) is a skin of this build.
    pub fn is_skin(&self, skin: u32) -> bool {
        self.kinds.contains_key(&self.collected_id(skin))
    }

    /// The collection skin of `skin`: its own, or the one a gendered armor appearance stands
    /// for ([module notes](self)).
    pub fn collection_skin(&self, skin: u32) -> u32 {
        // The store looks name their skin in the look table alone.
        self.collection_skins
            .get(&skin)
            .or_else(|| self.collected.get(&skin))
            .copied()
            .unwrap_or(skin)
    }

    /// Whether `skin` (a collection skin or a gendered armor appearance) goes on an item of
    /// `classes`.
    pub fn fits(&self, skin: u32, classes: &[String]) -> bool {
        self.kinds
            .get(&self.collection_skin(skin))
            .is_some_and(|kind| skin_kind(classes).as_deref() == Some(kind.as_str()))
    }
}

/// The dyes: the item of each color, and the account goods that hold it.
///
/// Every color a player holds a dye of goes on, store colors (`IsEntitlement`, 42 of 127) too:
/// their dyes lie on the account (`ItemDye` and `ItemMountDye` entitlements, sold for nothing),
/// or in a bag or a storage.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DyeCatalog {
    /// The dye item (`DyeItemDefinitions`) of each `DyeColorData` index.
    items: HashMap<u8, String>,
    /// The color of each dye item by lowercase id.
    colors: HashMap<String, u8>,
    /// The entitlements that hold a dye of each color for gear.
    gear: HashMap<u8, Vec<String>>,
    /// The same for mounts.
    mounts: HashMap<u8, Vec<String>>,
}

/// The `RewardType` of a gear dye and of a mount dye entitlement.
const DYE_REWARD: &str = "ItemDye";
const MOUNT_DYE_REWARD: &str = "ItemMountDye";

impl DyeCatalog {
    /// The dyes of `tables`.
    pub fn from_tables(tables: &Tables) -> Self {
        let items: Vec<(String, u8)> = tables
            .dye_item_definitions
            .iter()
            .flat_map(|table| &table.rows)
            .filter_map(|row| Some((row.dye_item_id.clone(), u8::try_from(row.color_index).ok()?)))
            .collect();
        let mount_items: Vec<(String, u8)> = tables
            .mount_dye_item_definitions
            .iter()
            .flat_map(|table| &table.rows)
            .filter_map(|row| {
                Some((
                    row.mount_dye_item_id.clone(),
                    u8::try_from(row.color_index).ok()?,
                ))
            })
            .collect();
        let held_by = |reward: &str, items: &[(String, u8)]| -> Vec<(u8, String)> {
            tables
                .entitlement_data
                .iter()
                .flat_map(|table| &table.rows)
                .filter(|row| row.is_enabled && row.reward_type.as_deref() == Some(reward))
                .filter_map(|row| {
                    let item = row.reward_s.as_deref()?.trim();
                    let (_, color) = items.iter().find(|(id, _)| id.eq_ignore_ascii_case(item))?;
                    Some((*color, row.unique_tag_id.clone()))
                })
                .collect()
        };
        let (gear, mounts) = (
            held_by(DYE_REWARD, &items),
            held_by(MOUNT_DYE_REWARD, &mount_items),
        );
        Self::build(items, gear, mounts)
    }

    /// The dyes of the (dye item, color) pairs `items`, held on an account by the (color,
    /// entitlement) pairs `gear` and, for a mount, `mounts`.
    pub fn build(
        items: impl IntoIterator<Item = (String, u8)>,
        gear: impl IntoIterator<Item = (u8, String)>,
        mounts: impl IntoIterator<Item = (u8, String)>,
    ) -> Self {
        let mut catalog = Self::default();
        for (item_id, color) in items {
            catalog.colors.insert(item_id.to_lowercase(), color);
            catalog.items.insert(color, item_id);
        }
        for (color, entitlement) in gear {
            catalog.gear.entry(color).or_default().push(entitlement);
        }
        for (color, entitlement) in mounts {
            catalog.mounts.entry(color).or_default().push(entitlement);
        }
        catalog
    }

    /// The color of dye item `item_id` (any case); `None` for another item.
    pub fn color_of(&self, item_id: &str) -> Option<u8> {
        self.colors.get(&item_id.to_lowercase()).copied()
    }

    /// The dye item of color `color`; `None` for an unknown color.
    pub fn item_of(&self, color: u8) -> Option<&str> {
        self.items.get(&color).map(String::as_str)
    }

    /// The entitlements that hold a gear dye of color `color`.
    pub fn held_for_gear(&self, color: u8) -> &[String] {
        self.gear.get(&color).map_or(&[], Vec::as_slice)
    }

    /// The entitlements that hold a mount dye of color `color`.
    pub fn held_for_mounts(&self, color: u8) -> &[String] {
        self.mounts.get(&color).map_or(&[], Vec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(item_id: &str, classes: &str, armor: Option<&str>, weapon: Option<&str>) -> SkinItemRow {
        SkinItemRow {
            item_id: item_id.to_owned(),
            classes: parts(Some(classes)),
            armor_appearance: armor.map(str::to_owned),
            armor_appearance_female: armor.map(|male| format!("f_{male}")),
            weapon_appearance: weapon.map(str::to_owned),
        }
    }

    fn catalog() -> SkinCatalog {
        SkinCatalog::build(SkinSource {
            items: vec![
                row(
                    "HeavyChest_MonarchsBluffT3",
                    "EquippableChest+Armor+Heavy",
                    Some("Conquistador_Chest_T2"),
                    None,
                ),
                row(
                    "LightChestT1",
                    "EquippableChest+Armor+Light",
                    Some("Cloth_Shirt_T1"),
                    None,
                ),
                row(
                    "2hBowMonarchsBluffT3",
                    "Weapon+EquippableTwoHand+Bow+Ranged",
                    None,
                    Some("2hBowT3"),
                ),
                row("2hBowT4", "Weapon+EquippableTwoHand+Bow+Ranged", None, None),
                row(
                    "2hGreatSwordT2",
                    "Weapon+EquippableTwoHand+GreatSword+Melee",
                    None,
                    None,
                ),
                row(
                    "Skin_Head_HideHelmet",
                    "EquippableHead+Skin",
                    Some("HideHelmet"),
                    None,
                ),
                row("PotionHealthT1", "Consumable+Potion", None, None),
            ],
            armor_appearances: ["Conquistador_Chest_T2", "f_Conquistador_Chest_T2"]
                .map(|item_id| (item_id.to_owned(), Some("Conquistador_Chest".to_owned())))
                .to_vec(),
            free_items: vec!["Skin_Head_HideHelmet".to_owned(), "NoSuchItem".to_owned()],
            looks: [("m_Dynasty_Chest", false), ("f_Dynasty_Chest", true)]
                .map(|(id, female)| LookRow {
                    id: id.to_owned(),
                    name: "Dynasty_Chest".to_owned(),
                    female,
                    classes: parts(Some("MTX+EquippableChest+Heavy")),
                })
                .to_vec(),
        })
    }

    #[test]
    fn a_client_names_an_armor_skin_by_its_gendered_id() {
        let catalog = catalog();
        let shared = lowercase_crc32("Dynasty_Chest");
        let chest = parts(Some("EquippableChest+Armor+Light"));
        for id in ["m_Dynasty_Chest", "f_Dynasty_Chest", "Dynasty_Chest"] {
            let skin = lowercase_crc32(id);
            assert!(catalog.is_skin(skin), "{id}");
            assert!(catalog.fits(skin, &chest), "{id}");
            assert_eq!(catalog.collected_id(skin), shared, "{id}");
            for (female, shown) in [(false, "m_Dynasty_Chest"), (true, "f_Dynasty_Chest")] {
                let look = catalog.published_look([("LightChestT1", skin)], female);
                assert!(look.contains(&lowercase_crc32(shown)), "{id} as {shown}");
            }
        }
        assert!(!catalog.is_skin(lowercase_crc32("x_Dynasty_Chest")));
    }

    #[test]
    fn the_published_look_shows_each_slots_item_or_its_skin_by_gender() {
        let catalog = catalog();
        let worn = [
            ("HeavyChest_MonarchsBluffT3", NO_APPEARANCE),
            ("2hBowT4", NO_APPEARANCE),
        ];
        let chest = PUBLISHED_SLOTS
            .iter()
            .position(|slot| *slot == EquipSlot::Chest)
            .expect("chest");
        let male = catalog.published_look(worn, false);
        assert_eq!(male[chest], lowercase_crc32("Conquistador_Chest_T2"));
        assert_eq!(
            male.iter().filter(|crc| **crc != NO_APPEARANCE).count(),
            1,
            "a weapon has no armor slot"
        );
        assert_eq!(
            catalog.published_look(worn, true)[chest],
            lowercase_crc32("f_Conquistador_Chest_T2")
        );
        let cloth = catalog.skin_of("LightChestT1").expect("skin");
        assert_eq!(
            catalog.published_look([("HeavyChest_MonarchsBluffT3", cloth)], false)[chest],
            lowercase_crc32("Cloth_Shirt_T1"),
            "the skin shows over the item"
        );
        assert_eq!(
            catalog.published_look([], false),
            [NO_APPEARANCE; PUBLISHED_SLOTS.len()]
        );
    }

    #[test]
    fn items_give_their_appearance_as_a_skin() {
        let catalog = catalog();
        assert_eq!(
            catalog.skin_of("heavychest_monarchsbluffT3"),
            Some(lowercase_crc32("Conquistador_Chest"))
        );
        assert_eq!(
            catalog.skin_of("LightChestT1"),
            Some(lowercase_crc32("Cloth_Shirt_T1"))
        );
        assert_eq!(
            catalog.skin_of("2hBowMonarchsBluffT3"),
            Some(lowercase_crc32("2hBowT3"))
        );
        assert_eq!(catalog.skin_of("2hBowT4"), Some(lowercase_crc32("2hBowT4")));
        assert_eq!(catalog.skin_of("PotionHealthT1"), None);
        assert_eq!(catalog.free(), [lowercase_crc32("HideHelmet")]);
    }

    #[test]
    fn a_skin_fits_the_same_slot_or_weapon_type() {
        let catalog = catalog();
        let chest = lowercase_crc32("Conquistador_Chest");
        let bow = lowercase_crc32("2hBowT3");
        assert!(catalog.fits(chest, &parts(Some("EquippableChest+Armor+Light"))));
        assert!(!catalog.fits(chest, &parts(Some("EquippableLegs+Armor+Heavy"))));
        assert!(catalog.fits(bow, &parts(Some("Weapon+EquippableTwoHand+Bow+Ranged"))));
        assert!(!catalog.fits(
            bow,
            &parts(Some("Weapon+EquippableTwoHand+GreatSword+Melee"))
        ));
        assert!(!catalog.fits(0, &parts(Some("EquippableChest"))));
    }

    #[test]
    fn a_gendered_appearance_stands_for_its_collection_skin() {
        let catalog = catalog();
        let chest = lowercase_crc32("Conquistador_Chest");
        for gendered in ["Conquistador_Chest_T2", "f_Conquistador_Chest_T2"] {
            assert_eq!(catalog.collection_skin(lowercase_crc32(gendered)), chest);
            assert!(catalog.fits(
                lowercase_crc32(gendered),
                &parts(Some("EquippableChest+Armor+Light"))
            ));
        }
        assert_eq!(
            catalog.collection_skin(chest),
            chest,
            "a collection skin is its own"
        );
        let bow = lowercase_crc32("2hBowT3");
        assert_eq!(catalog.collection_skin(bow), bow);
    }

    #[test]
    fn the_retail_gendered_skin_calls_name_collected_skins() {
        // Observed (`Hive_Transmog`): the skins of the 7 armor enables (5692) and the slot of
        // each (`m_DynastyWarriorHeavy_Head`, `m_FrontWasteDeluxe_chest`, `_head`, `_legs`,
        // `_feet`, `_gloves`, `m_SeanceMaskLeatherTeeth_head`).
        const CALLS: [(u32, &str); 7] = [
            (0xb051_8525, "EquippableHead"),
            (0x9852_c157, "EquippableChest"),
            (0xb7ed_cf81, "EquippableHead"),
            (0xed06_7a97, "EquippableLegs"),
            (0x2ee9_6dd2, "EquippableFeet"),
            (0xba27_bcd4, "EquippableHands"),
            (0x49a0_0f2e, "EquippableHead"),
        ];
        let bundle = crate::ContentBundle::load(&crate::layout::repo_layout()).expect("bundle");
        let catalog = SkinCatalog::from_tables(&bundle.tables);
        for (call, slot) in CALLS {
            let skin = catalog.collection_skin(call);
            assert_ne!(skin, call, "{call:#010x} is a gendered appearance");
            assert!(
                catalog.by_item.values().any(|given| *given == skin),
                "{call:#010x} stands for a skin an item gives"
            );
            let armor = parts(Some(&format!("{slot}+Armor+Heavy")));
            assert!(catalog.fits(call, &armor), "{call:#010x} fits its {slot}");
        }
    }

    #[test]
    fn dyes_know_their_colors_and_store_colors() {
        let dyes = DyeCatalog::build(
            [("DyeB4".to_owned(), 4), ("DyeA148".to_owned(), 148)],
            [(148, "gold_dye".to_owned())],
            [(148, "gold_dye_mounts".to_owned())],
        );
        assert_eq!(dyes.item_of(148), Some("DyeA148"));
        assert_eq!(dyes.item_of(5), None);
        assert_eq!(dyes.held_for_gear(148), ["gold_dye"]);
        assert_eq!(dyes.held_for_mounts(148), ["gold_dye_mounts"]);
        assert!(dyes.held_for_gear(4).is_empty());
        assert_eq!(dyes.color_of("dyeb4"), Some(4));
        assert_eq!(dyes.color_of("PotionHealthT1"), None);
    }
}
