// SPDX-License-Identifier: AGPL-3.0-or-later
//! The status effects that worn perks hold (`PerkData.Affix` -> `AffixStatData.StatusEffect`):
//! 138 perks of build 25810808, the tool, armour, amulet and bag tradeskill perks among them
//! (`PerkID_Tools_Efficiency_Mining` -> `Status_Perk_Tools_Efficiency_Mining`).
//!
//! **Observed** (client `FUN_143675f70` reads `ScalingPerGearScore` with `FUN_14367c270`): the
//! cell is a comma list of steps, each `<gearScore>:<scale>`, the first without a gear score
//! (`0.00457,625:0.008`). **Observed** (retail `general-other-01`, the own local effects map at
//! 1792964570474): `Status_Perk_Bags_HarestingWeight` held with potency 2.5078 (a half float)
//! while the player wore a `BagAT4` of gear score 430 (scale `0.00457,625:0.008`):
//! 1 + 0.00457 x (430 - 100) = 2.508. So the potency is 1 plus, from gear score 100 up to the
//! item's, each step's scale per gear score point (Inferred from that one entry: the other two
//! bags, 525 and 580, give 2.94 and 3.19). A perk without the cell has potency 1
//! (`Status_Perk_Weapon_OnCritEmpower`, potency 1 in the same map).
//!
//! A perk with an `EquipAbility`, one ability or a comma list of them (246 perks), turns them on
//! while it is worn ([`PerkEffects::abilities_of`]: the ability lists test them with
//! `IfAbilityActive`). Such a perk has its own `ScalingPerGearScore` too
//! (`PerkID_Weapon_Melee_ChargedHeavy_Rend`: `0.005,550:0.00`, no `Affix`): the numbers of its
//! abilities take that potency ([`PerkEffects::ability_potency`]; Observed: the client's
//! `FUN_1467ead40` adds up the potency of the held copies of an ability, and 189 of the 191 texts
//! of the perks with a scale write `{perkMultiplier}`). **Unknown**: `ScalingPerGearScoreAttributes`.

use crate::status_effects::family_shares;
use std::collections::{HashMap, HashSet};

use crate::Tables;
use crate::generated::{AbilityData, AffixStatData};
use crate::passive_abilities::{list_of, stack_max_of, stands};

/// The gear score from which the scale counts (module notes).
const SCALE_FROM_GEAR_SCORE: u32 = 100;
/// The potency of a perk at the scale's start.
const BASE_POTENCY: f64 = 1.0;
/// Separates the steps of a `ScalingPerGearScore` cell.
const STEP_SEPARATOR: char = ',';
/// Separates a step's gear score and scale.
const GEAR_SCORE_SEPARATOR: char = ':';
/// The affix `Affix_Artifact_Set1_Earring2` names the ability of its perk as its status effect; the
/// effect (health, stamina and mana a second) has the other id (build 25810808).
const MISNAMED_EFFECTS: [(&str, &str); 2] = [
    (
        "GlobalPerk_Artifact_Set1_Earring2",
        "Status_Perk_Artifact_Set1_Earring2",
    ),
    // `Affix2025_Armor_HercyneRaid_1` (less damage over time): no effect has its name either.
    (
        "Status_Raid_ItemPerk_Armor_DoTPotency",
        "Status_ItemPerk_Raid_Perk_Armor_DoTPotency",
    ),
];
/// An affix a perk names that does not exist, and the one its text means
/// (`PerkID_StatSwap_GatheringYield`).
const MISNAMED_AFFIX: (&str, &str) = (
    "affix_statswap_craftingbonus",
    "affix_statswap_gatheringyield",
);
/// The effect of an affix that names none and holds its share of territory standing itself
/// (`Affix_Bags_BonusTown`): the effect of the same perk, with the same 5 percent.
const STANDING_EFFECT: &str = "Status_Perk_Bags_BonusTown";
/// The table of the artifacts' abilities (its `UniqueID`).
const ARTIFACT_ABILITIES: &str = "ArtifactsAbilityTable";
/// Separates the abilities of an `EquipAbility` cell, and the affixes of an `Affix` cell.
const ABILITY_SEPARATOR: char = ',';
/// The shares that worn affixes add to a player's health and rates.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BodyStats {
    /// `MaxHealthMod`: of the max health.
    pub max_health: f64,
    /// `StaminaRate`: of the stamina regeneration.
    pub stamina_rate: f64,
    /// `ManaRate`: of the mana regeneration.
    pub mana_rate: f64,
}

/// The bow artifact's charm perk turns on the ability that builds its static charges, and not the
/// one that fires the bolt at three of them, which its text promises ("Hitting with bow lightning
/// damage at 3 stacks will consume the charges and trigger a bolt of lightning"): (the first, the
/// second).
const BOW_BOLT: (&str, &str) = (
    "GlobalPerk_Artifact_Set1_BowPerk",
    "GlobalPerk_Artifact_Set1_BowPerk2",
);

/// The shares that worn perks add per damage type (`IntID`): the plain number cells of their
/// affixes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TypeStats {
    /// `DMG*`: added to the holder's hits of that type.
    pub damage: Vec<(u8, f64)>,
    /// `ABS*`: taken from the hits of that type on the holder.
    pub absorption: Vec<(u8, f64)>,
    /// `DMGVitalsCategory`: added to the holder's hits on that family of enemies.
    pub family_damage: Vec<(String, f64)>,
    /// `ABSVitalsCategory`: taken from the hits of that family on the holder.
    pub family_absorption: Vec<(String, f64)>,
}

impl TypeStats {
    /// The sum of the shares of `list` for damage type `tag`.
    pub fn sum(list: &[(u8, f64)], tag: u8) -> f64 {
        list.iter()
            .filter(|(own, _)| *own == tag)
            .map(|(_, share)| share)
            .sum()
    }

    /// Adds `scale` times `other`.
    fn add(&mut self, other: &Self, scale: f64) {
        let scaled = |list: &[(u8, f64)]| -> Vec<(u8, f64)> {
            list.iter()
                .map(|(tag, share)| (*tag, share * scale))
                .collect()
        };
        self.damage.extend(scaled(&other.damage));
        self.absorption.extend(scaled(&other.absorption));
        let of_families = |list: &[(String, f64)]| -> Vec<(String, f64)> {
            list.iter()
                .map(|(family, share)| (family.clone(), share * scale))
                .collect()
        };
        self.family_damage.extend(of_families(&other.family_damage));
        self.family_absorption
            .extend(of_families(&other.family_absorption));
    }

    /// The cells of `row`, by the `IntID` of each damage type of `types`.
    fn of_row(row: &AffixStatData, types: &HashMap<String, u8>) -> Self {
        let of = |cells: [(&str, Option<f64>); 12]| -> Vec<(u8, f64)> {
            cells
                .into_iter()
                .filter_map(|(name, share)| {
                    Some((*types.get(name)?, share.filter(|share| *share != 0.0)?))
                })
                .collect()
        };
        Self {
            damage: of([
                ("acid", row.dmg_acid),
                ("arcane", row.dmg_arcane),
                ("corruption", row.dmg_corruption),
                ("fire", row.dmg_fire),
                ("ice", row.dmg_ice),
                ("lightning", row.dmg_lightning),
                ("nature", row.dmg_nature),
                ("siege", row.dmg_siege),
                ("slash", row.dmg_slash),
                ("standard", row.dmg_standard),
                ("strike", row.dmg_strike),
                ("thrust", row.dmg_thrust),
            ]),
            absorption: of([
                ("acid", row.abs_acid),
                ("arcane", row.abs_arcane),
                ("corruption", row.abs_corruption),
                ("fire", row.abs_fire),
                ("ice", row.abs_ice),
                ("lightning", row.abs_lightning),
                ("nature", row.abs_nature),
                ("siege", row.abs_siege),
                ("slash", row.abs_slash),
                ("standard", row.abs_standard),
                ("strike", row.abs_strike),
                ("thrust", row.abs_thrust),
            ]),
            family_damage: family_shares(row.dmg_vitals_category.as_deref()),
            family_absorption: family_shares(row.abs_vitals_category.as_deref()),
        }
    }
}

/// The share of a weapon's damage that its gem turns into another type (`DamagePercentage` and
/// `DamageType` of the affix: `Electrified4`, 0.5 `Lightning`).
#[derive(Debug, Clone, PartialEq)]
pub struct DamageConversion {
    /// The share of each hit.
    pub share: f64,
    /// The `IntID` of its type.
    pub tag: u8,
    /// Its type (`TypeID`).
    pub damage_type: String,
    /// Whether the type is elemental.
    pub elemental: bool,
}

/// A perk's `ScalingPerGearScore`: how its strength grows with its item's gear score (module
/// notes). The affliction shares of a worn perk's affix grow with it too
/// ([`crate::afflictions::PerkShares`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GearScoreScale {
    /// (gear score from which it applies, scale per point), ascending.
    steps: Vec<(u32, f64)>,
}

impl GearScoreScale {
    /// The scale of `ScalingPerGearScore` cell `scaling`; a missing cell, or one that does not
    /// read, gives none (potency 1 at every gear score).
    pub fn of_cell(scaling: Option<&str>) -> Self {
        Self {
            steps: scaling.map(steps_of).unwrap_or_default(),
        }
    }

    /// The potency on an item of gear score `gear_score` (module notes).
    pub fn potency(&self, gear_score: u32) -> f64 {
        let mut potency = BASE_POTENCY;
        for (index, (from, scale)) in self.steps.iter().enumerate() {
            let start = (*from).max(SCALE_FROM_GEAR_SCORE);
            let end = self
                .steps
                .get(index + 1)
                .map_or(gear_score, |(next, _)| (*next).min(gear_score));
            if end > start {
                potency += scale * f64::from(end - start);
            }
        }
        potency
    }
}

/// The effect one perk holds while its item is worn.
#[derive(Debug, Clone, PartialEq)]
pub struct PerkEffect {
    /// `AffixStatData.StatusEffect`: the effect's `StatusID`.
    pub status_effect: String,
    /// `ScalingPerGearScore`.
    scale: GearScoreScale,
}

impl PerkEffect {
    /// The effect `status_effect` with the scale of `ScalingPerGearScore` cell `scaling`.
    pub fn new(status_effect: &str, scaling: Option<&str>) -> Self {
        Self {
            status_effect: status_effect.to_owned(),
            scale: GearScoreScale::of_cell(scaling),
        }
    }

    /// The potency on an item of gear score `gear_score` (module notes).
    pub fn potency(&self, gear_score: u32) -> f64 {
        self.scale.potency(gear_score)
    }
}

/// The steps of a `ScalingPerGearScore` cell, ascending; none when a step does not read.
fn steps_of(cell: &str) -> Vec<(u32, f64)> {
    let steps: Option<Vec<(u32, f64)>> = cell
        .split(STEP_SEPARATOR)
        .map(str::trim)
        .filter(|step| !step.is_empty())
        .map(|step| match step.split_once(GEAR_SCORE_SEPARATOR) {
            Some((from, scale)) => Some((from.trim().parse().ok()?, scale.trim().parse().ok()?)),
            None => Some((0, step.parse().ok()?)),
        })
        .collect();
    let mut steps = steps.unwrap_or_default();
    steps.sort_by_key(|(from, _)| *from);
    steps
}

/// The abilities a perk turns on while it is worn, with the perk's `ScalingPerGearScore`.
#[derive(Debug, Clone, PartialEq)]
pub struct PerkAbilities {
    /// `EquipAbility`: the `AbilityID` of each.
    abilities: Vec<String>,
    /// `ScalingPerGearScore`.
    scale: GearScoreScale,
}

impl PerkAbilities {
    /// The abilities of `EquipAbility` cell `cell` with the scale of `ScalingPerGearScore` cell
    /// `scaling`; `None` for an empty cell.
    pub fn of_cells(cell: Option<&str>, scaling: Option<&str>) -> Option<Self> {
        let abilities = list_of(cell);
        (!abilities.is_empty()).then(|| Self {
            abilities,
            scale: GearScoreScale::of_cell(scaling),
        })
    }
}

/// The effect of every perk that holds one, and the abilities of every perk that turns some on, by
/// lowercase `PerkID`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PerkEffects {
    by_perk: HashMap<String, PerkEffect>,
    /// The effects a perk holds through its ability (`OnEquipStatusEffect` of an ability with no
    /// event: `GlobalPerk_Artifact_Set1_MediumLegs`, "+9 all attributes").
    worn: HashMap<String, Vec<PerkEffect>>,
    /// How many worn copies of an artifact's perk count (the greatest `IsStackableMax` of its
    /// abilities); a perk that is not here has no limit of its own.
    copies: HashMap<String, u32>,
    /// `MaxStaminaMod` of the affix of each perk that has one.
    stamina: HashMap<String, f64>,
    /// What the affix of a perk (lowercase id) adds to its wearer's health and rates, and its
    /// growth with the gear score.
    body: HashMap<String, (BodyStats, GearScoreScale)>,
    /// The perks (lowercase ids) whose item loses no durability (`DisableDurabilityLoss`).
    lasting: HashSet<String>,
    /// The per-type shares of the affixes of each perk that has some, and how they grow.
    by_type: HashMap<String, (TypeStats, GearScoreScale)>,
    /// What the gem of each perk with a conversion turns the weapon's damage into.
    conversions: HashMap<String, DamageConversion>,
    abilities: HashMap<String, PerkAbilities>,
}

impl PerkEffects {
    /// The effects of `tables`: each perk with an `Affix` whose `AffixStatData` row names a
    /// `StatusEffect`; and each perk's `EquipAbility`.
    pub fn from_tables(tables: &Tables) -> Self {
        let abilities = tables
            .perk_data
            .iter()
            .flat_map(|table| &table.rows)
            .filter_map(|row| {
                let abilities = PerkAbilities::of_cells(
                    row.equip_ability.as_deref().map(with_bow_bolt).as_deref(),
                    row.scaling_per_gear_score.as_deref(),
                )?;
                Some((row.perk_id.to_lowercase(), abilities))
            })
            .collect();
        let effects: HashMap<String, &str> = tables
            .affix_stat_data
            .iter()
            .flat_map(|table| &table.rows)
            .filter_map(|row| {
                let effect = row
                    .status_effect
                    .as_deref()
                    .filter(|cell| !cell.is_empty())
                    .or_else(|| {
                        row.territory_standing_mod
                            .is_some_and(|more| more != 0.0)
                            .then_some(STANDING_EFFECT)
                    })?;
                let effect = MISNAMED_EFFECTS
                    .iter()
                    .find(|(wrong, _)| *wrong == effect)
                    .map_or(effect, |(_, right)| *right);
                Some((row.status_id.to_lowercase(), effect))
            })
            .collect();
        Self::build(
            tables
                .perk_data
                .iter()
                .flat_map(|table| &table.rows)
                .filter_map(|row| {
                    let affix = row.affix.as_deref()?.to_lowercase();
                    let affix = if affix == MISNAMED_AFFIX.0 {
                        MISNAMED_AFFIX.1.to_owned()
                    } else {
                        affix
                    };
                    let effect = effects.get(&affix)?;
                    Some((
                        row.perk_id.clone(),
                        PerkEffect::new(effect, row.scaling_per_gear_score.as_deref()),
                    ))
                }),
        )
        .with_abilities(abilities)
        .with_worn(tables)
        .with_types(tables)
    }

    /// These effects with the per-type shares and the conversions of the perks' affixes. An
    /// `Affix` cell may name two (`PhysicalWard4,Affix_Runeglass_LightningDamage`).
    fn with_types(mut self, tables: &Tables) -> Self {
        let types: HashMap<String, (u8, bool)> = tables
            .damage_type_data
            .iter()
            .flat_map(|table| &table.rows)
            .filter_map(|row| {
                Some((
                    row.type_id.to_lowercase(),
                    (
                        u8::try_from(row.int_id).ok()?,
                        row.category.eq_ignore_ascii_case("Elemental"),
                    ),
                ))
            })
            .collect();
        let tags = types
            .iter()
            .map(|(name, (tag, _))| (name.clone(), *tag))
            .collect();
        let affixes: HashMap<String, (TypeStats, Option<DamageConversion>)> = tables
            .affix_stat_data
            .iter()
            .flat_map(|table| &table.rows)
            .map(|row| {
                let conversion = row.damage_type.as_deref().and_then(|damage_type| {
                    let (tag, elemental) = *types.get(&damage_type.trim().to_lowercase())?;
                    Some(DamageConversion {
                        share: row.damage_percentage.filter(|share| *share > 0.0)?.min(1.0),
                        tag,
                        damage_type: damage_type.trim().to_owned(),
                        elemental,
                    })
                });
                (
                    row.status_id.to_lowercase(),
                    (TypeStats::of_row(row, &tags), conversion),
                )
            })
            .collect();
        for row in tables.perk_data.iter().flat_map(|table| &table.rows) {
            let id = row.perk_id.to_lowercase();
            let mut stats = TypeStats::default();
            for affix in list_of(row.affix.as_deref()) {
                let Some((own, conversion)) = affixes.get(&affix.to_lowercase()) else {
                    continue;
                };
                stats.add(own, 1.0);
                if let Some(conversion) = conversion {
                    self.conversions
                        .entry(id.clone())
                        .or_insert_with(|| conversion.clone());
                }
            }
            if stats != TypeStats::default() {
                let scale = GearScoreScale::of_cell(row.scaling_per_gear_score.as_deref());
                self.by_type.entry(id).or_insert((stats, scale));
            }
        }
        self
    }

    /// The per-type shares of the worn `perks` (perk id, its item's gear score): each copy counts
    /// (Inferred: the slottable stat perks have no limit of their own).
    pub fn type_stats_of<'a>(&self, perks: impl IntoIterator<Item = (&'a str, u32)>) -> TypeStats {
        let mut sum = TypeStats::default();
        for (perk, gear_score) in perks {
            if let Some((stats, scale)) = self.by_type.get(&perk.to_lowercase()) {
                sum.add(stats, scale.potency(gear_score));
            }
        }
        sum
    }

    /// What perk `perk` (any case) of a weapon turns a share of its damage into.
    pub fn conversion_of(&self, perk: &str) -> Option<&DamageConversion> {
        self.conversions.get(&perk.to_lowercase())
    }

    /// These effects with those that perks hold through their abilities, and the copies of an
    /// artifact's perk that count.
    fn with_worn(mut self, tables: &Tables) -> Self {
        let stamina: HashMap<String, f64> = tables
            .affix_stat_data
            .iter()
            .flat_map(|table| &table.rows)
            .filter_map(|row| {
                let more = row.max_stamina_mod.filter(|more| *more != 0.0)?;
                Some((row.status_id.to_lowercase(), more))
            })
            .collect();
        self.stamina = tables
            .perk_data
            .iter()
            .flat_map(|table| &table.rows)
            .filter_map(|row| {
                let more = stamina.get(&row.affix.as_deref()?.to_lowercase())?;
                Some((row.perk_id.to_lowercase(), *more))
            })
            .collect();
        let affixes: HashMap<String, &AffixStatData> = tables
            .affix_stat_data
            .iter()
            .flat_map(|table| &table.rows)
            .map(|row| (row.status_id.to_lowercase(), row))
            .collect();
        for perk in tables.perk_data.iter().flat_map(|table| &table.rows) {
            let Some(row) = perk
                .affix
                .as_deref()
                .and_then(|affix| affixes.get(&affix.to_lowercase()))
            else {
                continue;
            };
            let id = perk.perk_id.to_lowercase();
            if row.disable_durability_loss == Some(true) {
                self.lasting.insert(id.clone());
            }
            let body = BodyStats {
                max_health: row.max_health_mod.unwrap_or_default(),
                stamina_rate: row.stamina_rate.unwrap_or_default(),
                mana_rate: row.mana_rate.unwrap_or_default(),
            };
            if body != BodyStats::default() {
                let scale = GearScoreScale::of_cell(perk.scaling_per_gear_score.as_deref());
                self.body.insert(id, (body, scale));
            }
        }
        let rows: HashMap<String, (bool, &AbilityData)> = tables
            .ability_data
            .iter()
            .flat_map(|table| {
                let artifact = table.unique_id.eq_ignore_ascii_case(ARTIFACT_ABILITIES);
                table.rows.iter().map(move |row| (artifact, row))
            })
            .map(|(artifact, row)| (row.ability_id.to_lowercase(), (artifact, row)))
            .collect();
        for (perk, held) in &self.abilities {
            for ability in &held.abilities {
                let Some((artifact, row)) = rows.get(&ability.trim().to_lowercase()) else {
                    continue;
                };
                if *artifact {
                    let copies = self.copies.entry(perk.clone()).or_default();
                    *copies = (*copies).max(stack_max_of(row));
                }
                if stands(row) {
                    self.worn.entry(perk.clone()).or_default().extend(
                        list_of(row.on_equip_status_effect.as_deref())
                            .into_iter()
                            .map(|status_effect| PerkEffect {
                                status_effect,
                                scale: held.scale.clone(),
                            }),
                    );
                }
            }
        }
        self
    }

    /// Every effect that perk `perk` (any case) holds while it is worn: its affix's and those of
    /// its abilities.
    pub fn all_of(&self, perk: &str) -> impl Iterator<Item = &PerkEffect> {
        let id = perk.to_lowercase();
        self.by_perk
            .get(&id)
            .into_iter()
            .chain(self.worn.get(&id).into_iter().flatten())
    }

    /// Whether perk `perk` (any case) turns on ability `ability` (any case) while it is worn.
    pub fn turns_on(&self, perk: &str, ability: &str) -> bool {
        self.abilities
            .get(&perk.to_lowercase())
            .is_some_and(|held| {
                held.abilities
                    .iter()
                    .any(|own| own.eq_ignore_ascii_case(ability))
            })
    }

    /// Whether an item with one of `perks` loses no durability ("This item no longer loses
    /// durability").
    pub fn is_lasting<'a>(&self, perks: impl IntoIterator<Item = &'a str>) -> bool {
        perks
            .into_iter()
            .any(|perk| self.lasting.contains(&perk.to_lowercase()))
    }

    /// The shares the worn `perks` (perk id, its item's gear score) add to the health and the
    /// rates of the player, each up to its own count of copies.
    pub fn body_of<'a>(&self, perks: impl IntoIterator<Item = (&'a str, u32)>) -> BodyStats {
        let mut copies: HashMap<String, u32> = HashMap::new();
        let mut sum = BodyStats::default();
        for (perk, gear_score) in perks {
            let id = perk.to_lowercase();
            let Some((body, scale)) = self.body.get(&id) else {
                continue;
            };
            let limit = self.copies_of(&id);
            let worn = copies.entry(id).or_default();
            *worn += 1;
            if limit.is_some_and(|limit| *worn > limit) {
                continue;
            }
            let potency = scale.potency(gear_score);
            sum.max_health += body.max_health * potency;
            sum.stamina_rate += body.stamina_rate * potency;
            sum.mana_rate += body.mana_rate * potency;
        }
        sum
    }

    /// The share the worn `perks` add to the max stamina, each up to its own count of copies.
    pub fn stamina_of<'a>(&self, perks: impl IntoIterator<Item = &'a str>) -> f64 {
        let mut copies: HashMap<String, u32> = HashMap::new();
        let mut sum = 0.0;
        for perk in perks {
            let id = perk.to_lowercase();
            let Some(more) = self.stamina.get(&id) else {
                continue;
            };
            let limit = self.copies_of(&id);
            let worn = copies.entry(id).or_default();
            *worn += 1;
            if limit.is_none_or(|limit| *worn <= limit) {
                sum += more;
            }
        }
        sum
    }

    /// How many worn copies of perk `perk` (any case) count; `None`: each.
    pub fn copies_of(&self, perk: &str) -> Option<u32> {
        self.copies.get(&perk.to_lowercase()).copied()
    }

    /// These effects, with the `EquipAbility` of each perk (lowercase id to its abilities).
    pub fn with_abilities(self, abilities: HashMap<String, PerkAbilities>) -> Self {
        Self { abilities, ..self }
    }

    /// The abilities perk `perk` (any case) turns on while it is worn.
    pub fn abilities_of(&self, perk: &str) -> &[String] {
        self.abilities
            .get(&perk.to_lowercase())
            .map_or(&[], |perk| perk.abilities.as_slice())
    }

    /// The potency of the abilities of perk `perk` (any case) on an item of gear score
    /// `gear_score` (module notes); 1 for a perk with no ability or no scale.
    pub fn ability_potency(&self, perk: &str, gear_score: u32) -> f64 {
        self.abilities
            .get(&perk.to_lowercase())
            .map_or(BASE_POTENCY, |perk| perk.scale.potency(gear_score))
    }

    /// The effects of `perks` (perk id, effect); the first of an id wins.
    pub fn build(perks: impl IntoIterator<Item = (String, PerkEffect)>) -> Self {
        let mut by_perk = HashMap::new();
        for (perk, effect) in perks {
            by_perk.entry(perk.to_lowercase()).or_insert(effect);
        }
        Self {
            by_perk,
            ..Self::default()
        }
    }

    /// The effect of perk `perk` (any case).
    pub fn of(&self, perk: &str) -> Option<&PerkEffect> {
        self.by_perk.get(&perk.to_lowercase())
    }
}

/// The `EquipAbility` cell `cell`, with the bolt of the bow artifact when it has its charges
/// ([`BOW_BOLT`]).
fn with_bow_bolt(cell: &str) -> String {
    let names = |ability: &str| {
        cell.split(ABILITY_SEPARATOR)
            .any(|own| own.trim().eq_ignore_ascii_case(ability))
    };
    if names(BOW_BOLT.0) && !names(BOW_BOLT.1) {
        format!("{cell}{ABILITY_SEPARATOR}{}", BOW_BOLT.1)
    } else {
        cell.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bow_charm_fires_its_bolt_too() {
        assert_eq!(
            with_bow_bolt("GlobalPerk_Artifact_Set1_BowPerk"),
            "GlobalPerk_Artifact_Set1_BowPerk,GlobalPerk_Artifact_Set1_BowPerk2"
        );
        assert_eq!(with_bow_bolt("Other"), "Other");
    }

    #[test]
    fn type_shares_add_up_with_the_gear_score() {
        const ARCANE: u8 = 8;
        let harness = TypeStats {
            damage: vec![(ARCANE, 0.0236)],
            absorption: Vec::new(),
            ..TypeStats::default()
        };
        let effects = PerkEffects {
            by_type: HashMap::from([(
                "harness".to_owned(),
                (harness, GearScoreScale::of_cell(Some("0,725:0.00365"))),
            )]),
            ..PerkEffects::default()
        };
        let worn = effects.type_stats_of([("Harness", 800), ("harness", 700), ("other", 800)]);
        let sum = TypeStats::sum(&worn.damage, ARCANE);
        assert!(
            (sum - 0.0236 * (1.0 + 75.0 * 0.003_65 + 1.0)).abs() < 1e-9,
            "{sum}"
        );
        assert!(TypeStats::sum(&worn.absorption, ARCANE).abs() < 1e-12);
    }

    /// `PerkID_Bags_HarestingWeight`'s cell (build 25810808; the data spells it so).
    const BAG_SCALING: &str = "0.00457,625:0.008";
    /// The retail potency, as the half float read it.
    const RETAIL_POTENCY: f64 = 2.507_812_5;
    /// The half float's step near 2.5.
    const HALF_STEP: f64 = 0.001_953_125;

    #[test]
    fn the_potency_of_the_retail_bag_fits_its_gear_score() {
        let bag = PerkEffect::new("Status_Perk_Bags_HarestingWeight", Some(BAG_SCALING));
        assert!((bag.potency(430) - RETAIL_POTENCY).abs() < HALF_STEP);
        assert!((bag.potency(625) - (1.0 + 0.004_57 * 525.0)).abs() < 1e-9);
        assert!(
            (bag.potency(700) - (1.0 + 0.004_57 * 525.0 + 0.008 * 75.0)).abs() < 1e-9,
            "the second step from 625"
        );
        assert!((bag.potency(50) - 1.0).abs() < 1e-12, "below 100: none");
    }

    #[test]
    fn a_perk_without_scaling_or_with_a_bad_cell_has_potency_one() {
        let plain = PerkEffect::new("Status_Perk_Weapon_OnCritEmpower", None);
        assert!((plain.potency(600) - 1.0).abs() < 1e-12);
        let bad = PerkEffect::new("Status_Perk_Lucky", Some("x,625:0"));
        assert!((bad.potency(600) - 1.0).abs() < 1e-12);
        let stops = PerkEffect::new("Status_Perk_Lucky", Some("0.00909090909090909,625:0"));
        assert!(
            (stops.potency(700) - stops.potency(625)).abs() < 1e-12,
            "a scale of 0 from 625"
        );
    }

    #[test]
    fn perks_are_found_by_their_id_in_any_case() {
        let effects = PerkEffects::build([(
            "PerkID_Tools_Efficiency_Mining".to_owned(),
            PerkEffect::new("Status_Perk_Tools_Efficiency_Mining", Some("7.27E-3")),
        )]);
        let effect = effects.of("perkid_tools_efficiency_mining").expect("perk");
        assert_eq!(effect.status_effect, "Status_Perk_Tools_Efficiency_Mining");
        assert!(effects.of("PerkID_Common_Luck").is_none());
    }

    /// `PerkID_Weapon_Melee_ChargedHeavy_Rend` (build 25810808): `ScalingPerGearScore`
    /// `0.005,550:0.00`, so its ability's effects grow up to gear score 550 and stop there.
    #[test]
    fn a_perk_ability_takes_the_perk_s_gear_score_potency() {
        const PERK: &str = "PerkID_Weapon_Melee_ChargedHeavy_Rend";
        const ABILITY: &str = "Global_Weapon_Melee_ChargedHeavy_Rend";
        let effects = PerkEffects::build([]).with_abilities(HashMap::from([(
            PERK.to_lowercase(),
            PerkAbilities::of_cells(Some(ABILITY), Some("0.005,550:0.00")).expect("ability"),
        )]));
        assert!((effects.ability_potency(PERK, 500) - (1.0 + 0.005 * 400.0)).abs() < 1e-9);
        assert!(
            (effects.ability_potency(PERK, 600) - (1.0 + 0.005 * 450.0)).abs() < 1e-9,
            "no growth past 550"
        );
        assert!((effects.ability_potency("PerkID_Common_Luck", 600) - 1.0).abs() < 1e-12);
    }

    /// The `EquipAbility` cell of `PerkID_WeaponMastery_Musket_Traps` (build 25810808).
    #[test]
    fn a_perk_names_the_abilities_it_turns_on_in_any_case() {
        const CELL: &str =
            "MasteryPerk_Ability_Musket_Traps,MasteryPerk_Ability_Musket_Traps_Bleed";
        let effects = PerkEffects::build([]).with_abilities(HashMap::from([(
            "perkid_weaponmastery_musket_traps".to_owned(),
            PerkAbilities::of_cells(Some(CELL), None).expect("abilities"),
        )]));
        assert_eq!(
            effects.abilities_of("PerkID_WeaponMastery_Musket_Traps"),
            [
                "MasteryPerk_Ability_Musket_Traps",
                "MasteryPerk_Ability_Musket_Traps_Bleed"
            ]
        );
        assert!(effects.abilities_of("PerkID_Common_Luck").is_empty());
        assert_eq!(PerkAbilities::of_cells(Some(" "), None), None);
    }

    /// The check of 2026-12-27: these columns of the affixes were never read.
    #[test]
    fn worn_affixes_add_health_rates_and_lasting_items() {
        let bundle = crate::ContentBundle::load(&crate::layout::repo_layout()).expect("bundle");
        let effects = PerkEffects::from_tables(&bundle.tables);
        let near = |value: f64, wanted: f64| (value - wanted).abs() < 1e-9;
        // 1 + (550 - 100) * 0.003333, no more above 550.
        let health = effects.body_of([("PerkID_Armor_Health", 725)]).max_health;
        assert!(near(health, 0.008 * (1.0 + 450.0 * 0.003333)), "{health}");
        assert!(
            effects
                .body_of([("PerkID_Earring_StaminaRegen", 100)])
                .stamina_rate
                > 0.0
        );
        assert!(near(
            effects
                .body_of([("PerkID_Earring_ManaRegen", 100)])
                .mana_rate,
            0.25
        ));
        assert_eq!(
            effects.body_of([("PerkID_Armor_Durability", 700)]),
            BodyStats::default()
        );
        assert!(effects.is_lasting(["other", "perkid_armor_durability"]));
        assert!(effects.is_lasting(["PerkID_Tools_Durability"]));
        assert!(!effects.is_lasting(["PerkID_Armor_Health"]));
        // Effects under a wrong or no name in their affix.
        for (perk, effect) in [
            ("PerkID_Bags_BonusTown", STANDING_EFFECT),
            (
                "PerkID_Slottable_Common_DoTPotencyRed_Haste",
                "Status_ItemPerk_Raid_Perk_Armor_DoTPotency",
            ),
        ] {
            let held: Vec<&PerkEffect> = effects.all_of(perk).collect();
            assert!(
                held.iter().any(|held| held.status_effect == effect),
                "{perk}: {held:?}"
            );
        }
        assert!(effects.of("PerkID_StatSwap_GatheringYield").is_some());
    }

    #[test]
    fn a_perk_turns_on_each_ability_its_cell_names() {
        let effects = PerkEffects::build([]).with_abilities(HashMap::from([(
            "perkid_musket_powershot".to_owned(),
            PerkAbilities::of_cells(Some("Perk_PowerShot, Perk_PowerShot_Dmg"), None)
                .expect("two abilities"),
        )]));
        assert_eq!(
            effects.abilities_of("PerkID_Musket_PowerShot"),
            ["Perk_PowerShot", "Perk_PowerShot_Dmg"]
        );
    }
}
