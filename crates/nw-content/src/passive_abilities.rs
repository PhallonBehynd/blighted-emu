// SPDX-License-Identifier: AGPL-3.0-or-later
//! The passive abilities that combat events trigger: the `AbilityData` rows with `OnHit`,
//! `OnCrit`, `OnKill`, `OnHitTaken`, `OnBlockedHit`, `OnBlockedHitTaken`, `OnBlockBreak`,
//! `OnTargetBlockBreak`, `OnHeadShot` or `OnHitBehind` set (1,249 rows of the player tables of build 25810808: weapon mastery
//! passives and upgrades, item, gem, artifact and set perks, attribute thresholds), and since
//! 2026-11-29 `OnHitTakenWhileInvulnerable` (32 rows: the dodge success perks),
//! `OnCritTaken` (12), `OnUsedConsumable` (21: the earring potion perks) and `OnWeaponSwap`
//! (5), and `OnGatheringComplete` (the tool perk `Global_Tools_HasteOnGather`). Not read
//! (Unknown or no event the server runs): `OnStatusEffectApplied`, `OnHealed`,
//! `OnDismount`, `OnExecuted`, `OnTargetSet`, `OnHasDied`, `OnProjPassedThrough`,
//! `OnHealthChanged`, `OnDeath`, the `AbilityTrigger` cell (`OnPerform`,
//! `AfterPerform`) and the rows of 1 or 2.
//!
//! A row is a trigger, the conditions of the event it needs and the effects it has. The engine
//! reads these columns (column names in the data, **Inferred** meaning from the names and the
//! values of the 1,249 rows, no retail capture of a passive):
//!
//! - Conditions: `ActivationCooldown` (seconds between two firings), `WeaponTag` (a tag of the
//!   held weapon's stance, `Rifle`, `Axe`), `AttackType` and `IgnoreDisabledAttackTypes` (the
//!   hit's `DamageData.AttackType`), `DamageTableRow` (the hit's damage row), `DamageIsMelee`,
//!   `DamageIsRanged` (`DamageData.IsRanged`), `DamageTypes`, `TargetHealthPercent`,
//!   `MyHealthPercent`, `MyStaminaPercent`, `MyManaPercent` with their comparisons,
//!   `TargetStatusEffect` / `TargetStatusEffectCategory` with `TargetStatusEffectComparison`
//!   and `TargetStatusEffectStackSize` (`NotEqual`: the other side holds none; a count: at
//!   least or exactly that many stacks; no comparison: holds one), `StatusEffect` /
//!   `StatusEffectCategories` the same on the own side (`CheckOwnedStatusEffects`,
//!   `CheckStatusEffectsOnTargetOwned`: only the effects the holder applied), `DontHaveStatusEffect`,
//!   `EquipLoadCategory`,
//!   `TargetVitalsCategory`, `AttackerVitalsCategory`, `DistFromDefender`,
//!   `RequiredAbilityID` and `RequiredEquippedAbilityID` (held abilities),
//!   `ExcludeFromGameModes`, and `RequireReaction` (the hit dealt damage).
//! - Effects: `SelfApplyStatusEffect`, `OtherApplyStatusEffect`, `RemoveStatusEffects`,
//!   `BaseDamage` (a share added to the hit's damage), `BaseDamageReduction` (a share taken from
//!   a hit taken), `CritChance`, `CritDamage`, `HeadshotDamage` and `HitFromBehindDamage` (a
//!   share added to a head shot, to a hit from behind), `DmgPctToHealth` (a share of the hit healed),
//!   `Mana` (a share of the mana max), `Stamina` (points), `Knockback` (metres the target goes
//!   back), and `CooldownTimer` seconds for
//!   `CooldownID` under `CDRImmediatelyOptions`.
//!
//! A weapon tree node without a trigger whose effects all change a hit (`BaseDamage`,
//! `BaseDamageReduction`, `CritChance`, `CritDamage`: the fire staff's
//! `Passive_Firestaff_FireMage_CritDmg`, the flame thrower's `Upgrade_Firestaff_FlameThrower_Dmg`)
//! holds while its conditions hold: every hit of the holder and every hit on it fire it
//! ([`ALWAYS_ON_TRIGGERS`]; **Inferred**: the row names no event, and its effects only change a
//! hit). An active ability's own row (`IsActiveAbility`) is no passive.
//!
//! A row with any other condition column ([`PassiveAbility::unread_conditions`]) never fires:
//! the engine cannot tell whether it holds. Effect columns the engine does not carry out are
//! listed in [`PassiveAbility::unread_effects`].

use std::collections::HashMap;

use nw_formats::mannequin::StatusTest;
use nw_formats::objectstream::lowercase_crc32;

use crate::Tables;
use crate::generated::AbilityData;
use crate::status_effects::{RowKey, StatusEffectRules};

/// Separates the entries of a list cell.
const LIST_SEPARATOR: char = ',';
/// A health, stamina or mana cell is a percent.
const PERCENT: f64 = 100.0;
/// Milliseconds per second of an `ActivationCooldown`.
const MS_PER_SECOND: f64 = 1000.0;
/// The copies of an ability that count when its row does not stack.
const ONE_COPY: u32 = 1;
/// The `DamageData.IsRanged` cell of a ranged row (the others write `0` or nothing).
const RANGED_CELL: &str = "1";
/// The `CDRImmediatelyOptions` that shortens every ability of the held weapon.
const ACTIVE_WEAPON_SCOPE: &str = "ActiveWeapon";
/// The `CDRImmediatelyOptions` that shortens every ability but the named one.
const ALL_EXCEPT_SCOPE: &str = "AllExcept";
/// The `CDRImmediatelyOptions` that shortens every cooldown the holder has (build 25810808:
/// only `Foc_Bonus_350_1`, with no `CooldownId`).
const ALL_SCOPE: &str = "All";
/// The `RemoveStatusEffects` cell that removes the effects of `StatusEffectsList`.
const ABILITY_SPECIFIC: &str = "AbilitySpecific";
/// The `AbilityTrigger` cell of an ability's use.
const ON_PERFORM: &str = "OnPerform";
/// The `AbilityTrigger` cell of an ability's end.
const AFTER_PERFORM: &str = "AfterPerform";

/// The events that fire a node that names none: the holder's hits and the hits on it.
pub const ALWAYS_ON_TRIGGERS: [Trigger; 2] = [Trigger::Hit, Trigger::HitTaken];

/// A combat event that fires passive abilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Trigger {
    /// The holder hit a target (`OnHit`).
    Hit,
    /// The holder's hit was a crit (`OnCrit`).
    Crit,
    /// The holder's hit killed its target (`OnKill`).
    Kill,
    /// The holder took a hit (`OnHitTaken`).
    HitTaken,
    /// The target blocked the holder's hit (`OnBlockedHit`).
    BlockedHit,
    /// The holder blocked a hit (`OnBlockedHitTaken`).
    BlockedHitTaken,
    /// The holder's guard broke (`OnBlockBreak`).
    BlockBreak,
    /// The holder broke the target's guard (`OnTargetBlockBreak`).
    TargetBlockBreak,
    /// The holder's ranged hit was a head shot (`OnHeadShot`).
    HeadShot,
    /// The holder hit the target from behind (`OnHitBehind`).
    HitBehind,
    /// A hit on the holder missed in its dodge's invulnerable time (`OnHitTakenWhileInvulnerable`;
    /// Inferred from the rows: the dodge success perks `Global_Weapon_DodgeSuccess_*`).
    HitTakenWhileInvulnerable,
    /// A hit on the holder was a crit (`OnCritTaken`).
    CritTaken,
    /// The holder used a consumable (`OnUsedConsumable`; Inferred from the rows: the earring
    /// perks `Global_Earring_HealthOnPotion` and the others name a potion).
    UsedConsumable,
    /// The holder swapped its weapon (`OnWeaponSwap`).
    WeaponSwap,
    /// A status effect was applied to the holder (`OnStatusEffectApplied`); the row's
    /// `StatusEffectBeingApplied` names which ([`Condition::BeingApplied`]).
    StatusEffectApplied,
    /// The holder's heal landed on another player (`OnHealed`; Inferred from the rows, the life
    /// staff and healer set perks with a target health condition).
    Healed,
    /// The holder used an ability (`AbilityTrigger` `OnPerform`); the row's `AbilityList`
    /// names which ([`Condition::Performed`]).
    Performed,
    /// The holder's ability ended (`AbilityTrigger` `AfterPerform`).
    AfterPerformed,
    /// An action of the holder ended (`AfterAction`: its dodge); [`Condition::Ended`] names
    /// which.
    ActionEnded,
    /// No event: the row holds its effects while its conditions hold (`NumAroundMe` rows with
    /// `SelfApplyStatusEffect` and no event: "gain empower when 3 or more foes are within 4 m").
    Held,
    /// The holder's hit killed its target (`OnExecuted`). Observed (own status effect maps of
    /// 1,220 retail ledgers, 2026-11-29): the effects of `Global_Weapon_OnKillHeal`,
    /// `OnKillFortify` and `OnKillEmpower` came within 1 s of an own kill (a 2071 with
    /// `DamageCausedDeath`) 7,983 of 9,253 times, a median 139 ms after it. Unknown: how it
    /// differs from `OnKill`.
    Executed,
    /// A target the holder's hits earned kill credit on died, by any player's hit
    /// (`OnContributedKill`). Inferred from the data: `Foc_Bonus_250_1`, the only row that sets
    /// it, also sets `OnExecuted`, so the holder's own kill fires it twice.
    ContributedKill,
    /// The holder's gather ended with its harvest (`OnGatheringComplete`; build 25810808:
    /// `Global_Tools_HasteOnGather`, the `EquipAbility` of `PerkID_Tools_HasteOnGather`,
    /// self-applies `Status_Perk_Tool_HasteOnGather`).
    GatheringComplete,
    /// A hit on the holder would take the last of its health (`OnFatalDamageTaken`; client text
    /// of `Ult_Passive_Hatchet_ImmortalWhen0HP`: "When you receive lethal damage, avoid death").
    FatalHit,
    /// The holder's shot passed through a friend (`OnProjPassedThrough`; client text of
    /// `Passive_Lifestaff_Healing_HealOnLight`: "Light attacks now heal ... when passing through
    /// an ally").
    PassedThrough,
    /// The holder has played an action for long enough (`OnInActionLongEnough`);
    /// [`Condition::Acting`] names which and how long: "blocking for 2s".
    InActionLongEnough,
}

impl Trigger {
    /// Whether the holder made the hit of this event (else it took it).
    pub const fn by_holder(self) -> bool {
        matches!(
            self,
            Self::Hit
                | Self::Crit
                | Self::Kill
                | Self::BlockedHit
                | Self::TargetBlockBreak
                | Self::HeadShot
                | Self::HitBehind
                | Self::Executed
        )
    }
}

/// A comparison of a condition cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compare {
    /// `LessThan`.
    Less,
    /// `LessThanOrEqual`.
    LessOrEqual,
    /// `Equal`.
    Equal,
    /// `NotEqual`.
    NotEqual,
    /// `GreaterThanOrEqual`.
    GreaterOrEqual,
    /// `GreaterThan`.
    Greater,
}

impl Compare {
    /// The comparison a cell names; the case varies and two spellings are wrong in the data
    /// (`GreatherThanOrEqual`, `GreaterThanorEqual`). `None` for another word.
    pub fn of(cell: &str) -> Option<Self> {
        match cell.trim().to_ascii_lowercase().as_str() {
            "lessthan" => Some(Self::Less),
            "lessthanorequal" => Some(Self::LessOrEqual),
            "equal" => Some(Self::Equal),
            "notequal" => Some(Self::NotEqual),
            "greaterthanorequal" | "greatherthanorequal" => Some(Self::GreaterOrEqual),
            "greaterthan" => Some(Self::Greater),
            _ => None,
        }
    }

    /// Whether `value` compares to `limit` so.
    pub fn holds(self, value: f64, limit: f64) -> bool {
        match self {
            Self::Less => value < limit,
            Self::LessOrEqual => value <= limit,
            Self::Equal => (value - limit).abs() < f64::EPSILON,
            Self::NotEqual => (value - limit).abs() >= f64::EPSILON,
            Self::GreaterOrEqual => value >= limit,
            Self::Greater => value > limit,
        }
    }
}

/// The side of an event a condition or an effect is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The ability's holder.
    Holder,
    /// The other one: the target of the holder's hit, or the attacker of a hit it took.
    Other,
}

/// A vital of a side, as a share of its max.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vital {
    /// Health.
    Health,
    /// Stamina.
    Stamina,
    /// Mana.
    Mana,
}

/// What status effects a condition looks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EffectMatch {
    /// Effects of these `StatusID`s.
    Ids(Vec<String>),
    /// Effects of these categories.
    Categories(Vec<String>),
}

impl EffectMatch {
    /// What the status effect test `test` (`IfHasStatusEffect`) looks for: its effect id, else
    /// its category; `None` for a test that names neither.
    pub fn of_test(test: &StatusTest) -> Option<Self> {
        match (&test.effect, &test.category) {
            (Some(effect), _) => Some(Self::Ids(vec![effect.clone()])),
            (None, Some(category)) => Some(Self::Categories(vec![category.clone()])),
            (None, None) => None,
        }
    }

    /// Whether the effect of CRC-32 `crc` (of its lowercase id) is one it names: by its id, or
    /// by a category of its rule in `rules`.
    pub fn matches(&self, rules: &StatusEffectRules, crc: u32) -> bool {
        match self {
            Self::Ids(ids) => ids.iter().any(|id| lowercase_crc32(id) == crc),
            Self::Categories(categories) => rules.get(crc).is_some_and(|rule| {
                categories
                    .iter()
                    .any(|category| rule.has_category(&category.to_lowercase()))
            }),
        }
    }
}

/// How many stacks of the matched effects a condition needs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StackRule {
    /// At least one.
    Any,
    /// None (`NotEqual` without a count).
    None,
    /// The stack count compares to the count.
    Count(Compare, u32),
}

impl StackRule {
    /// The rule of a comparison cell and a stack count cell.
    fn of(compare: Option<&str>, stacks: Option<i64>) -> Self {
        let count = stacks.and_then(|stacks| u32::try_from(stacks).ok());
        match (compare.and_then(Compare::of), count) {
            (Some(Compare::NotEqual), None) => Self::None,
            (Some(compare), Some(count)) => Self::Count(compare, count),
            _ => Self::Any,
        }
    }

    /// Whether `stacks` stacks meet it.
    pub fn holds(self, stacks: u32) -> bool {
        match self {
            Self::Any => stacks > 0,
            Self::None => stacks == 0,
            Self::Count(compare, count) => compare.holds(f64::from(stacks), f64::from(count)),
        }
    }
}

/// One condition of an event.
#[derive(Debug, Clone, PartialEq)]
pub enum Condition {
    /// A stance tag of the held weapon (`WeaponTag`).
    WeaponTag(String),
    /// The hit's attack type is one of these (`AttackType`).
    AttackTypes(Vec<String>),
    /// The hit's attack type is none of these (`IgnoreDisabledAttackTypes`).
    NotAttackTypes(Vec<String>),
    /// The hit's damage row is one of these (`DamageTableRow`, or `RemoteDamageTableRow` for the
    /// row of a hit the holder's spell or trap deals), by CRC-32 of the lowercase `DamageID`
    /// ([`RowKey::row`]). Inferred from the rows: no row fills both columns, and the remote
    /// lists name such rows (`GlobalPerk_Ability_Musket_Traps_Bleed`: `Musket_Trap_DMG,Musket_Trap`,
    /// the two rows of the musket's trap).
    DamageRows(Vec<u32>),
    /// The hit is melee (`DamageIsMelee`).
    Melee,
    /// The hit is ranged (`DamageIsRanged`).
    Ranged,
    /// The hit's damage type is one of these (`DamageTypes`).
    DamageTypes(Vec<String>),
    /// The hit's own damage type is elemental (`true`) or physical (`DamageCategory`).
    Elemental(bool),
    /// A vital of a side compares to a share of its max.
    Vital {
        /// Whose vital.
        side: Side,
        /// Which vital.
        vital: Vital,
        /// How it compares.
        compare: Compare,
        /// The share of the max it compares to.
        share: f64,
    },
    /// A side holds the matched effects by the stack rule.
    Effects {
        /// Whose effects.
        side: Side,
        /// Which effects.
        matched: EffectMatch,
        /// How many stacks.
        stacks: StackRule,
        /// Only the effects the holder applied count (`CheckOwnedStatusEffects` on the own
        /// side, `CheckStatusEffectsOnTargetOwned` on the other).
        owned: bool,
    },
    /// The holder's equip load is one of these (`EquipLoadCategory`: `Fast`, `Normal`,
    /// `Slow`).
    EquipLoads(Vec<String>),
    /// The holder holds none of these effects (`DontHaveStatusEffect`).
    LacksEffects(Vec<String>),
    /// A side's vitals category is this one (`TargetVitalsCategory`, `AttackerVitalsCategory`).
    Category {
        /// Whose category.
        side: Side,
        /// The `VitalsCategory` (`Player`, `Hostile`).
        category: String,
    },
    /// The distance between the two compares to these metres (`DistFromDefender`).
    Distance {
        /// How it compares.
        compare: Compare,
        /// The metres it compares to.
        metres: f64,
    },
    /// The weapon in the holder's hand is a magic one (`true`) or another (`false`;
    /// `SlayerScriptCondition` `MagicWeaponUnsheathed`, `NonMagicWeaponUnsheathed`).
    MagicWeapon(bool),
    /// The hit dealt damage (`RequireReaction`).
    Reaction,
    /// The world runs none of these game modes (`ExcludeFromGameModes`).
    NotInGameModes(Vec<String>),
    /// The status effect the event applied is one of these (`StatusEffectBeingApplied`), by
    /// CRC-32 of the lowercase id.
    BeingApplied(Vec<u32>),
    /// The ability the event used is one of these (`AbilityList`), by CRC-32 of the lowercase id.
    Performed(Vec<u32>),
    /// The consumable the event used is one of these items (`IsConsumableIds`), by CRC-32 of
    /// the lowercase item id (the rows write `serumregent5` and `SerumRegenT5`).
    UsedConsumable(Vec<u32>),
    /// The consumable the event used is none of these items (`IsNotConsumableIds`), by CRC-32
    /// of the lowercase item id.
    NotUsedConsumable(Vec<u32>),
    /// The holder has played one of these actions or fragments for this long (`InAction`,
    /// `InSequence`, `InActionTime`). Client text of `Passive_Musket_Sharpshooter_DMGIfAim2Sec`
    /// (`InActionTime` 2.0): "after aiming down sights for more than 2s". Not read on a row that
    /// names its damage rows: they name the attack, and a shot lands after its action.
    Acting {
        /// The action and fragment names.
        names: Vec<String>,
        /// The least time, ms.
        for_ms: u64,
    },
    /// The action that ended is one of these (`AfterAction`), by CRC-32 of the lowercase name.
    Ended(Vec<u32>),
    /// The side's grit is on (`HasGritActive`, `TargetHasGritActive`).
    Grit(Side),
    /// The holder's hands hold an item of one of these classes (`RequiredEquipment`:
    /// `RoundShield`, `KiteShield`, `TowerShield`).
    Equipment(Vec<String>),
    /// Every ability of the holder's weapon in its slots is on cooldown
    /// (`AbilityOnCooldownOptions` `ActiveWeapon`; client text: "while all abilities are on
    /// cooldown").
    AllOnCooldown,
    /// The holder just raised its guard (`MyMarker` `BlockEarly`: "blocking attacks just after
    /// raising your guard").
    BlockEarly,
    /// The holder is in combat, or not (`IsInCombatState`, `IsNotInCombatState`).
    InCombat(bool),
    /// So many foes or allies are near (`NumAroundMe`, `NumAroundComparisonType`).
    Crowd {
        /// How the number compares.
        compare: Compare,
        /// The number it compares to.
        count: u32,
    },
    /// The hit's number in its count.
    Count(CountRule),
}

/// Who a row's [`Condition::Crowd`] counts, where and how far. The rows hold neither the radius
/// nor the side: both come from their client texts ([`CROWD_RADII_M`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Crowd {
    /// It counts the allies of the holder, else its foes: the rows that ask for fewer than a
    /// number ("When no allies are within 5m").
    pub allies: bool,
    /// It counts around the other side, else around the holder: the damage rows of an area away
    /// from the holder, which name no event ("for each enemy in Ice Storm").
    pub around_other: bool,
    /// How far, m.
    pub radius_m: f32,
}

/// The radius of the rows whose text gives none, or 5 m.
const CROWD_RADIUS_M: f32 = 5.0;
/// The radii of the client texts that are not [`CROWD_RADIUS_M`], by `AbilityID`.
const CROWD_RADII_M: [(&str, f32); 7] = [
    ("Passive_Bow_Skirmish_HasteWhenFoesNear", 3.0),
    ("Passive_Greataxe_Mauler_DmgWhenFoesNear", 4.0),
    ("Passive_Greataxe_Mauler_ArmorWhenFoesNear", 4.0),
    ("Passive_WarHammer_CrowdCrusher_ArmorPerNearbyEnemy", 3.0),
    ("Passive_Musket_Trapper_BackSpdNearEnemy", 8.0),
    ("Ultimate_Greataxe_Reaper", 14.0),
    ("IceStormPunishingStorm", 4.0),
];
/// The rows that count allies although they ask for at least one ("While near 1 or more
/// allies").
const ALLY_CROWDS: [&str; 1] = ["Ultimate_Flail_Eldritch"];
/// The hit rows whose text wants the hits on one target ("If 3 consecutive shots hit the same
/// target", "If all 3 arrows hit the same target").
const SAME_TARGET_ROWS: [&str; 2] = [
    "Upgrade_Musket_Shooters_CDROnSameTarget",
    "Upgrade_Bow_RapidAccuracy_CDROnLast",
];
/// The hit rows whose text wants the hits in one attack ("Hitting at least 2 targets with a
/// great axe light attack").
const ONE_ATTACK_ROWS: [&str; 1] = ["Passive_Greataxe_Reaper_HasteOnLight"];

/// Which of the hits that meet its other conditions a row fires at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CountRule {
    /// The hit's number in its attack compares to `hits` (`NumberOfTrackedHits`; client texts:
    /// "Max 5 reductions per ability use", "Max 5 hits per attack").
    PerAttack {
        /// How it compares.
        compare: Compare,
        /// The number it compares to.
        hits: u32,
    },
    /// Each `hits`-th hit (`NumSuccessfulHits`: "Every third thrown hatchet hit").
    Every {
        /// The hits it takes.
        hits: u32,
        /// They must be of one attack.
        one_attack: bool,
    },
    /// Each `hits`-th hit in a row (`NumConsecutiveHits`): a hit that does not meet the row's
    /// other conditions starts the count again.
    InARow {
        /// The hits it takes.
        hits: u32,
        /// They must be on one target.
        same_target: bool,
    },
}

/// What a row's shares are multiplied by.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Per {
    /// The number of [`Crowd`], at most this (`MaxNumAroundMe`: "by 10% for every enemy within
    /// 5m. Max 5 targets").
    Near(u32),
    /// The effects of its [`Condition::Effects`] that a side holds, at most `max`
    /// (`PerStatusEffectOnTarget`, `PerStatusEffectOnSelf`), or their stacks
    /// (`PerStatusEffectStackOnSelf`).
    Effects {
        /// Whose effects.
        side: Side,
        /// It counts the stacks, not the effects.
        stacks: bool,
        /// The most that count.
        max: u32,
    },
}

/// Which cooldowns a cooldown effect changes (`CDRImmediatelyOptions`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CooldownScope {
    /// The ability of this id (`AbilitySpecific`).
    Ability(String),
    /// Every ability of the held weapon (`ActiveWeapon`).
    ActiveWeapon,
    /// Every ability of the held weapon but this one (`AllExcept`).
    AllExcept(String),
    /// Every running cooldown of the holder (`All`).
    All,
}

/// One effect of a fired ability.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Status effects on a side (`SelfApplyStatusEffect`, `OtherApplyStatusEffect`).
    Apply {
        /// On whom.
        side: Side,
        /// The `StatusID`s.
        ids: Vec<String>,
    },
    /// Ends these effects on the holder (`RemoveStatusEffects`).
    RemoveOwn(Vec<String>),
    /// A share added to the holder's hit (`BaseDamage`).
    DamageShare(f64),
    /// A share taken from a hit on the holder (`BaseDamageReduction`).
    TakenShare(f64),
    /// Added to the holder's crit chance for the hit (`CritChance`).
    CritChance(f64),
    /// Added to the holder's crit multiplier for the hit (`CritDamage`).
    CritDamage(f64),
    /// A share added to the holder's head shot (`HeadshotDamage`).
    HeadshotShare(f64),
    /// A share added to the holder's hit from behind (`HitFromBehindDamage`).
    BehindShare(f64),
    /// A share of the target's armor the holder's hit passes by (`ArmorPenetration`; Inferred
    /// from `Passive_Musket_Trapper_StamDMGPenetrate`'s text: 0.1 "increases armor penetration
    /// ... by 10%", so the hit meets 0.9 of the armor, as a rend lowers it).
    ArmorPenetration(f64),
    /// A share added to the stamina the holder's blocked hit takes from the guard
    /// (`BlockDamage`; `Passive_Musket_Trapper_StamDMGPenetrate`'s text: 0.5 "increases the
    /// stamina damage ... dealt to enemies blocking with shields by 50%").
    BlockStamina(f64),
    /// A share of the hit's damage healed (`DmgPctToHealth`).
    LifeSteal(f64),
    /// A share of the mana max given (`Mana`; below 0 taken).
    ManaShare(f64),
    /// Stamina points given (`Stamina`).
    Stamina(f64),
    /// Metres the holder's hit knocks its target back (`Knockback`; Inferred unit: the player
    /// rows hold 1 to 4, the warhammer's 4).
    Knockback(f64),
    /// The health the holder keeps from a fatal hit (`SetHealthOnFatalDamageTaken`).
    SurviveWith(u32),
    /// A share added to the mana the holder's casts cost (`ManaCostMult`, below 0: less).
    /// Inferred: it counts for every cost while the row's `WeaponTag` is in the hands; the one
    /// row that sets it (`Passive_VoidGauntlet_ReducedManaCostHighMana`) lists in `ManaCostList`
    /// every cost row of its weapon.
    ManaCost(f64),
    /// The spell whose effects the holder and its group hold, all the time
    /// (`CastSpell` with `DisableCastSpellDurability` on a row with no event: "While holding a
    /// sword, grant Empower to all group members").
    Aura(String),
    /// The spell its holder casts (`CastSpell`), a `SpellID`.
    CastSpell(String),
    /// Seconds added to the matched timed effects the other side holds
    /// (`TargetStatusEffectDurationMod`, the effects of `TargetStatusEffectDurationList`, else of
    /// `TargetStatusEffectDurationCats`). Observed (retail, 7 musket ledgers): a mob's
    /// `Musket_PowderBurn_Burn` (`BaseDuration` 7) held 11.0 to 11.4 s, as
    /// `Upgrade_Musket_Burn_ExtendBurnOnHeadshot` adds 4 at the head shot that applied it.
    LengthenOther {
        /// Which effects.
        matched: EffectMatch,
        /// The seconds added.
        seconds: f64,
    },
    /// A share of their duration added to the matched timed effects a side holds
    /// (`TargetStatusEffectDurationMult`, `StatusEffectDurationMult` with the cats and lists of
    /// [`Effect::LengthenOther`]; below 0 shorter: "Hitting a target with a thrown hatchet
    /// extends the duration of all hatchet debuffs you applied on the target by 25%").
    Lengthen {
        /// Whose effects.
        side: Side,
        /// Which effects.
        matched: EffectMatch,
        /// The share.
        share: f64,
        /// Only those the holder applied (`OnlyChangeOwnedStatusEffects`).
        owned: bool,
    },
    /// Ends up to `count` effects of these categories on a side (`NumStatusEffectsToRemove`
    /// with `StatusEffectCategoriesList`; `RemoveTargetStatusEffectCats` with
    /// `NumTargetStatusEffectsToRemove`): "causes you to lose 1 debuff".
    Cleanse {
        /// Whose effects.
        side: Side,
        /// Their categories, lowercase.
        categories: Vec<String>,
        /// How many.
        count: u32,
    },
    /// Ends these effects on the other side (`RemoveTargetStatusEffectsList`), which takes `share`
    /// of the damage they had left (`ConsumeTargetStatusEffectMult`; 0: none).
    Consume {
        /// The `StatusID`s.
        ids: Vec<String>,
        /// The share of the damage left.
        share: f64,
    },
    /// Moves up to `count` effects of these categories from the holder to the other side
    /// (`NumStatusEffectsToTransfer`, `StatusEffectCategoryToTransfer`).
    Transfer {
        /// Their categories, lowercase.
        categories: Vec<String>,
        /// How many.
        count: u32,
    },
    /// A share added to the holder's heal (`HealScalingValueMultiplier`).
    HealShare(f64),
    /// A share taken from the stamina a blocked hit takes from the holder's guard
    /// (`BlockDamageReduction`).
    GuardShare(f64),
    /// A share added to the threat of the holder's hit (`ThreatDamage`).
    ThreatShare(f64),
    /// Taken from the crit multiplier of a crit on the holder (`CritDamageReduction`).
    CritTaken(f64),
    /// The hit deals this damage row in place of its own (`DamageTableRowOverride`), by CRC-32
    /// of the lowercase `DamageID`.
    HitRow(u32),
    /// Shares added to the holder's armor against the hit it takes (`PhysicalArmor`,
    /// `ElementalArmor` of a row with an event or a condition).
    OwnArmor {
        /// Against physical hits.
        physical: f64,
        /// Against elemental hits.
        elemental: f64,
    },
    /// The hit puts these effects on its target in place of its row's
    /// (`DamageTableStatusEffectOverride`).
    HitEffects(Vec<String>),
    /// Seconds added to cooldowns (`CooldownTimer`; below 0 shorter).
    Cooldown {
        /// Which cooldowns.
        scope: CooldownScope,
        /// The seconds added.
        seconds: f64,
    },
}

impl Effect {
    /// Whether it changes the hit itself, so it must be known before the hit lands.
    pub const fn changes_hit(&self) -> bool {
        matches!(
            self,
            Self::DamageShare(_)
                | Self::TakenShare(_)
                | Self::CritChance(_)
                | Self::CritDamage(_)
                | Self::HeadshotShare(_)
                | Self::BehindShare(_)
                | Self::ArmorPenetration(_)
                | Self::BlockStamina(_)
                | Self::GuardShare(_)
                | Self::ThreatShare(_)
                | Self::CritTaken(_)
                | Self::HitRow(_)
                | Self::OwnArmor { .. }
        )
    }
}

/// One passive ability that combat events fire.
#[derive(Debug, Clone, PartialEq)]
pub struct PassiveAbility {
    /// `AbilityID`.
    pub id: String,
    /// The events that fire it.
    pub triggers: Vec<Trigger>,
    /// Abilities the holder must also hold (`RequiredAbilityID`, `RequiredEquippedAbilityID`).
    pub requires: Vec<String>,
    /// The abilities the holder must not hold (`SlayerScriptCondition`
    /// `Dagger_NotHaveFinalAmbushUpgrade`).
    pub forbids: Vec<String>,
    /// `RequiredEquippedAbilityID`: a helper row, held with that ability (**Inferred**: 59
    /// combat rows, `Passive_Flail_Crusader_Passive5_Helper1` among them, are no mastery point,
    /// perk or attribute ability, and name the ability they help here).
    pub helps: Option<String>,
    /// What the event must meet.
    pub conditions: Vec<Condition>,
    /// What it does.
    pub effects: Vec<Effect>,
    /// The time between two firings (`ActivationCooldown`).
    pub cooldown_ms: u64,
    /// How many held copies count (`IsStackableAbility`, `IsStackableMax`): numeric effects
    /// scale by the copies.
    pub stack_max: u32,
    /// Who its [`Condition::Crowd`] counts.
    pub crowd: Option<Crowd>,
    /// What multiplies its shares.
    pub per: Option<Per>,
    /// The effects it puts on the other side hit for the holder's weapon, not for the hit that
    /// set them off (`StatusEffectDamageTableRowOverride` names a row of coefficient 1, "bleed
    /// for 10% weapon damage"; `UseDefenderWeaponOnApplyOtherSE` the weapon of the side hit).
    pub weapon_based: bool,
    /// The condition columns its row fills that the engine does not check.
    pub unread_conditions: Vec<&'static str>,
    /// The effect columns its row fills that the engine does not carry out.
    pub unread_effects: Vec<&'static str>,
}

impl PassiveAbility {
    /// The ability of `row`; `None` for a row no combat event fires.
    pub fn of_row(row: &AbilityData) -> Option<Self> {
        let triggers = events_of(row);
        let effects = effects_of(row);
        let passive = row.is_active_ability != Some(true);
        let named_event = !triggers.is_empty();
        let mut triggers = triggers;
        // A share of the guard's loss counts when the holder blocks, whatever event its row
        // names (`Passive_Greatsword_Def_7` names `OnBlockedHit`, `Passive_Sword_Defender_RngBlock`
        // none; their texts: "while blocking", "when blocking a ranged attack").
        if passive
            && effects
                .iter()
                .any(|effect| matches!(effect, Effect::GuardShare(_)))
            && !triggers.contains(&Trigger::BlockedHitTaken)
        {
            triggers.push(Trigger::BlockedHitTaken);
        }
        let applies_own = effects.iter().any(|effect| {
            matches!(
                effect,
                Effect::Apply {
                    side: Side::Holder,
                    ..
                }
            )
        });
        let triggers = if !triggers.is_empty() {
            triggers
        } else if passive && !effects.is_empty() && text(&row.after_action) {
            vec![Trigger::ActionEnded]
        } else if passive
            && (applies_own && count(row.num_around_me)
                || nonzero(row.mana_cost_mult).is_some()
                || effects
                    .iter()
                    .any(|effect| matches!(effect, Effect::Aura(_))))
        {
            vec![Trigger::Held]
        } else if row.is_active_ability != Some(true)
            && !effects.is_empty()
            && effects.iter().all(Effect::changes_hit)
        {
            ALWAYS_ON_TRIGGERS.to_vec()
        } else {
            return None;
        };
        Some(Self {
            id: row.ability_id.clone(),
            triggers,
            requires: [&row.required_ability_id, &row.required_equipped_ability_id]
                .into_iter()
                .filter_map(|cell| filled(cell.as_deref()))
                .map(str::to_owned)
                .collect(),
            forbids: (filled(row.slayer_script_condition.as_deref()) == Some(NO_FINAL_AMBUSH))
                .then(|| FINAL_AMBUSH_UPGRADE.to_owned())
                .into_iter()
                .collect(),
            helps: filled(row.required_equipped_ability_id.as_deref()).map(str::to_owned),
            conditions: conditions_of(row),
            crowd: count(row.num_around_me).then(|| crowd_of(row, named_event)),
            per: per_of(row),
            effects,
            // An activation cooldown is a few seconds.
            cooldown_ms: (row.activation_cooldown.unwrap_or_default().max(0.0) * MS_PER_SECOND)
                .round() as u64,
            stack_max: stack_max_of(row),
            weapon_based: text(&row.status_effect_damage_table_row_override)
                || row.use_defender_weapon_on_apply_other_se == Some(true),
            unread_conditions: unread(row, UNREAD_CONDITIONS),
            unread_effects: unread(row, UNREAD_EFFECTS),
        })
    }

    /// Whether the engine can fire it: it checks every condition and has an effect.
    pub fn fires(&self) -> bool {
        self.unread_conditions.is_empty() && !self.effects.is_empty()
    }

    /// Whether `trigger` fires it.
    pub fn fired_by(&self, trigger: Trigger) -> bool {
        self.triggers.contains(&trigger)
    }
}

/// Whether `row` holds all the time for the equip loads it names: it is no active ability, and it
/// asks for nothing but an equip load (the attack types of [`Condition::NotAttackTypes`] only say
/// which hits its other cells change).
pub(crate) fn stands(row: &AbilityData) -> bool {
    row.is_active_ability != Some(true)
        && unread(row, UNREAD_CONDITIONS).is_empty()
        && !text(&row.required_ability_id)
        && !text(&row.required_equipped_ability_id)
        && conditions_of(row).iter().all(|condition| {
            matches!(
                condition,
                Condition::EquipLoads(_) | Condition::NotAttackTypes(_)
            )
        })
}

/// The events that fire `row`.
pub(crate) fn events_of(row: &AbilityData) -> Vec<Trigger> {
    [
        (row.on_hit, Trigger::Hit),
        (row.on_crit, Trigger::Crit),
        (row.on_kill, Trigger::Kill),
        (row.on_hit_taken, Trigger::HitTaken),
        (row.on_blocked_hit, Trigger::BlockedHit),
        (row.on_blocked_hit_taken, Trigger::BlockedHitTaken),
        (row.on_block_break, Trigger::BlockBreak),
        (row.on_target_block_break, Trigger::TargetBlockBreak),
        (row.on_head_shot, Trigger::HeadShot),
        (row.on_hit_behind, Trigger::HitBehind),
        (
            row.on_hit_taken_while_invulnerable,
            Trigger::HitTakenWhileInvulnerable,
        ),
        (row.on_crit_taken, Trigger::CritTaken),
        (row.on_used_consumable, Trigger::UsedConsumable),
        (row.on_weapon_swap, Trigger::WeaponSwap),
        (row.on_status_effect_applied, Trigger::StatusEffectApplied),
        (row.on_healed, Trigger::Healed),
        (row.on_executed, Trigger::Executed),
        (row.on_contributed_kill, Trigger::ContributedKill),
        (row.on_gathering_complete, Trigger::GatheringComplete),
        (row.on_fatal_damage_taken, Trigger::FatalHit),
        (row.on_proj_passed_through, Trigger::PassedThrough),
        (row.on_in_action_long_enough, Trigger::InActionLongEnough),
    ]
    .into_iter()
    .filter(|(set, _)| *set == Some(true))
    .map(|(_, trigger)| trigger)
    .chain(perform_trigger(row.ability_trigger.as_deref()))
    .collect()
}

/// How a held ability changes how long effects last, with no event ([`Self::of_row`]).
#[derive(Debug, Clone, PartialEq)]
pub struct StandingDuration {
    /// The effects its holder gets and the share of their base duration added
    /// (`StatusEffectDurationReduction`, below 0: shorter; client text of
    /// `Ability_Perk_Armor_DurCC`, -0.1178: "Reduce the base duration of Slow, Stun, and Root").
    pub own: Option<(EffectMatch, f64)>,
    /// The effects its holder applies and that share of theirs (`TargetStatusEffectDurationMult`;
    /// `Ability_Perk_Ring_DurBleed`: "Base duration of Bleeds you apply lasts 12.57% longer").
    pub given: Option<(EffectMatch, f64)>,
    /// `RequiredEquipment`: an item of one of these classes in the hands; empty: any.
    pub equipment: Vec<String>,
    /// Abilities the holder must also hold.
    pub requires: Vec<String>,
    /// How many held copies count.
    pub stack_max: u32,
}

impl StandingDuration {
    /// The change of `row`; `None` for a row with an event (its change is an
    /// [`Effect::Lengthen`]) or without one. The three shield rows of the flail's
    /// `Passive_Flail_Crusader_Passive3` name `OnStatusEffectApplied`, the effect that they
    /// change: they stand too.
    fn of_row(row: &AbilityData) -> Option<Self> {
        let events = events_of(row);
        let own_categories = [
            row.status_effect_duration_cats.as_deref(),
            row.status_effect_categories.as_deref(),
        ]
        .into_iter()
        .map(list_of)
        .find(|categories| !categories.is_empty());
        let own = nonzero(row.status_effect_duration_reduction)
            .zip(own_categories)
            .map(|(share, categories)| (EffectMatch::Categories(categories), share));
        let given = nonzero(row.target_status_effect_duration_mult)
            .and_then(|share| Some((target_duration_match(row)?, share)));
        let stands =
            events.is_empty() || (events == [Trigger::StatusEffectApplied] && own.is_some());
        (stands && row.is_active_ability != Some(true) && (own.is_some() || given.is_some())).then(
            || Self {
                own,
                given,
                equipment: list_of(row.required_equipment.as_deref()),
                requires: [&row.required_ability_id, &row.required_equipped_ability_id]
                    .into_iter()
                    .filter_map(|cell| filled(cell.as_deref()))
                    .map(str::to_owned)
                    .collect(),
                stack_max: stack_max_of(row),
            },
        )
    }
}

/// How many held copies of `row` count (`IsStackableAbility`, `IsStackableMax`).
pub(crate) fn stack_max_of(row: &AbilityData) -> u32 {
    if row.is_stackable_ability == Some(true) {
        row.is_stackable_max
            .and_then(|max| u32::try_from(max).ok())
            .unwrap_or(ONE_COPY)
            .max(ONE_COPY)
    } else {
        ONE_COPY
    }
}

/// The `AbilityTrigger` cell of an ability used: `OnPerform` at the use, `AfterPerform` at its
/// end; `None` for another cell.
fn perform_trigger(cell: Option<&str>) -> Option<Trigger> {
    match filled(cell)? {
        ON_PERFORM => Some(Trigger::Performed),
        AFTER_PERFORM => Some(Trigger::AfterPerformed),
        _ => None,
    }
}

/// The CRC-32 of each lowercase id of a list cell.
fn crcs_of(cell: Option<&str>) -> Vec<u32> {
    list_of(cell).iter().map(|id| lowercase_crc32(id)).collect()
}

/// A non-empty, trimmed cell.
fn filled(cell: Option<&str>) -> Option<&str> {
    cell.map(str::trim).filter(|cell| !cell.is_empty())
}

/// The entries of a list cell, trimmed; empty for an empty cell.
pub(crate) fn list_of(cell: Option<&str>) -> Vec<String> {
    filled(cell).map_or_else(Vec::new, |cell| {
        cell.split(LIST_SEPARATOR)
            .map(str::trim)
            .filter(|entry| !entry.is_empty())
            .map(str::to_owned)
            .collect()
    })
}

/// A number cell that holds something.
fn nonzero(value: Option<f64>) -> Option<f64> {
    value.filter(|value| *value != 0.0)
}

/// Whether `id` is one of `ids`, in any case.
fn named(ids: &[&str], id: &str) -> bool {
    ids.iter().any(|own| own.eq_ignore_ascii_case(id))
}

/// A count cell that holds something.
fn counted(cell: Option<i64>) -> Option<u32> {
    cell.and_then(|cell| u32::try_from(cell).ok())
        .filter(|cell| *cell > 0)
}

/// Who the crowd condition of `row` counts; `named_event`: the row names an event.
fn crowd_of(row: &AbilityData, named_event: bool) -> Crowd {
    let fewer = matches!(
        row.num_around_comparison_type
            .as_deref()
            .and_then(Compare::of),
        Some(Compare::Less | Compare::LessOrEqual)
    );
    Crowd {
        allies: fewer || named(&ALLY_CROWDS, &row.ability_id),
        around_other: !named_event && text(&row.damage_table_row),
        radius_m: CROWD_RADII_M
            .iter()
            .find(|(id, _)| id.eq_ignore_ascii_case(&row.ability_id))
            .map_or(CROWD_RADIUS_M, |(_, radius_m)| *radius_m),
    }
}

/// What multiplies the shares of `row`.
fn per_of(row: &AbilityData) -> Option<Per> {
    let effects = |side, stacks, max: Option<i64>| {
        Some(Per::Effects {
            side,
            stacks,
            max: counted(max).unwrap_or(u32::MAX),
        })
    };
    if let Some(max) = counted(row.max_num_around_me) {
        Some(Per::Near(max))
    } else if row.per_status_effect_on_target == Some(true) {
        effects(Side::Other, false, row.per_status_effect_on_target_max)
    } else if row.per_status_effect_stack_on_self == Some(true) {
        effects(Side::Holder, true, row.per_status_effect_stack_on_self_max)
    } else if row.per_status_effect_on_self == Some(true) {
        effects(Side::Holder, false, row.per_status_effect_on_self_max)
    } else {
        None
    }
}

/// The item classes of the magic weapons.
pub const MAGIC_WEAPON_CLASSES: [&str; 4] = ["FireStaff", "LifeStaff", "IceMagic", "VoidGauntlet"];

/// The `SlayerScriptCondition`s that ask for the kind of the weapon in the hand: `true` a magic
/// one, `false` another; `None` for a row without one.
fn magic_weapon_of(row: &AbilityData) -> Option<bool> {
    match filled(row.slayer_script_condition.as_deref())? {
        "MagicWeaponUnsheathed" => Some(true),
        "NonMagicWeaponUnsheathed" => Some(false),
        _ => None,
    }
}

/// The effect that holds the combo points of the weapon in the hand: up to 6, 10 s, each new point
/// renews them. The `AdjustPointsAccumulatorSelf` cells (3 rows, all the daggers') say
/// `ActiveWeaponComboPoints:1.0`, and `DaggerT2` to `T5` have `MaxNumComboPoints` 6 and
/// `ComboPointsClearDuration` 10: the numbers of this effect.
pub const COMBO_POINT: &str = "Status_Dagger_Combo_Point";
/// The effect that holds the points a skill used up, while it strikes.
pub const COMBO_USED: &str = "Status_Dagger_Combo_Damage_Increase";
/// Every combo point: a full combo.
pub const FULL_COMBO: u32 = 6;
/// The cell of a gained combo point.
const GAINS_COMBO_POINT: &str = "ActiveWeaponComboPoints:1.0";
/// The `SlayerScriptCondition` of a holder without the last ambush upgrade, and that upgrade.
const NO_FINAL_AMBUSH: &str = "Dagger_NotHaveFinalAmbushUpgrade";
const FINAL_AMBUSH_UPGRADE: &str = "Upgrade_Dagger_Ambush_3";

/// Whether the `SlayerScriptCondition` of `row` asks for a full combo (`true`) or for less.
/// `Passive_Dagger_StamRegenGrit`: "If you hit an enemy with an ability while at full combo
/// points": the points in hand or those the skill used up.
fn full_combo_of(row: &AbilityData) -> Option<bool> {
    match filled(row.slayer_script_condition.as_deref())? {
        "Dagger_FullComboTrue" => Some(true),
        "Dagger_FullComboFalse" => Some(false),
        _ => None,
    }
}

/// The conditions of `row` on the moment of its event: what the holder plays, holds and has
/// around it, and the number of the hit.
fn moment_conditions(row: &AbilityData) -> Vec<Condition> {
    let mut conditions = Vec::new();
    let mut names = list_of(row.in_action.as_deref());
    names.extend(list_of(row.in_sequence.as_deref()));
    if !names.is_empty() && !text(&row.damage_table_row) {
        let least_s = row.in_action_time.or(row.in_sequence_time).unwrap_or(0.0);
        conditions.push(Condition::Acting {
            names,
            // A time of at most a few seconds.
            for_ms: (least_s.max(0.0) * MS_PER_SECOND).round() as u64,
        });
    }
    let ended = crcs_of(row.after_action.as_deref());
    if !ended.is_empty() {
        conditions.push(Condition::Ended(ended));
    }
    if row.has_grit_active == Some(true) {
        conditions.push(Condition::Grit(Side::Holder));
    }
    if row.target_has_grit_active == Some(true) {
        conditions.push(Condition::Grit(Side::Other));
    }
    if let Some(magic) = magic_weapon_of(row) {
        conditions.push(Condition::MagicWeapon(magic));
    }
    if let Some(full) = full_combo_of(row) {
        let compare = if full {
            Compare::GreaterOrEqual
        } else {
            Compare::Less
        };
        conditions.push(Condition::Effects {
            side: Side::Holder,
            matched: EffectMatch::Ids(vec![COMBO_POINT.to_owned(), COMBO_USED.to_owned()]),
            stacks: StackRule::Count(compare, FULL_COMBO),
            owned: false,
        });
    }
    let equipment = list_of(row.required_equipment.as_deref());
    if !equipment.is_empty() {
        conditions.push(Condition::Equipment(equipment));
    }
    if filled(row.ability_on_cooldown_options.as_deref()) == Some(ACTIVE_WEAPON_SCOPE) {
        conditions.push(Condition::AllOnCooldown);
    }
    if row.is_in_combat_state == Some(true) {
        conditions.push(Condition::InCombat(true));
    }
    if row.is_not_in_combat_state == Some(true) {
        conditions.push(Condition::InCombat(false));
    }
    if let Some(number) = counted(row.num_around_me) {
        conditions.push(Condition::Crowd {
            compare: row
                .num_around_comparison_type
                .as_deref()
                .and_then(Compare::of)
                .unwrap_or(Compare::GreaterOrEqual),
            count: number,
        });
    }
    if let Some(hits) = counted(row.number_of_tracked_hits) {
        conditions.push(Condition::Count(CountRule::PerAttack {
            // Three rows write `LessthanOrEqual&#160;`.
            compare: row
                .number_of_hits_comparison_type
                .as_deref()
                .and_then(Compare::of)
                .unwrap_or(Compare::LessOrEqual),
            hits,
        }));
    }
    if let Some(hits) = counted(row.num_successful_hits) {
        conditions.push(Condition::Count(CountRule::Every {
            hits,
            one_attack: named(&ONE_ATTACK_ROWS, &row.ability_id),
        }));
    }
    if let Some(hits) = counted(row.num_consecutive_hits) {
        conditions.push(Condition::Count(CountRule::InARow {
            hits,
            same_target: named(&SAME_TARGET_ROWS, &row.ability_id),
        }));
    }
    conditions
}

/// The conditions of `row`.
fn conditions_of(row: &AbilityData) -> Vec<Condition> {
    let mut conditions = moment_conditions(row);
    if let Some(tag) = filled(row.weapon_tag.as_deref()) {
        conditions.push(Condition::WeaponTag(tag.to_owned()));
    }
    let attack_types = list_of(row.attack_type.as_deref());
    if !attack_types.is_empty() {
        conditions.push(Condition::AttackTypes(attack_types));
    }
    let ignored = list_of(row.ignore_disabled_attack_types.as_deref());
    if !ignored.is_empty() {
        conditions.push(Condition::NotAttackTypes(ignored));
    }
    let mut rows = crcs_of(row.damage_table_row.as_deref());
    rows.extend(crcs_of(row.remote_damage_table_row.as_deref()));
    if !rows.is_empty() {
        conditions.push(Condition::DamageRows(rows));
    }
    let applied = crcs_of(row.status_effect_being_applied.as_deref());
    if !applied.is_empty() {
        conditions.push(Condition::BeingApplied(applied));
    }
    let used = crcs_of(row.ability_list.as_deref());
    if !used.is_empty() {
        conditions.push(Condition::Performed(used));
    }
    let consumables = crcs_of(row.is_consumable_ids.as_deref());
    if !consumables.is_empty() {
        conditions.push(Condition::UsedConsumable(consumables));
    }
    let not_consumables = crcs_of(row.is_not_consumable_ids.as_deref());
    if !not_consumables.is_empty() {
        conditions.push(Condition::NotUsedConsumable(not_consumables));
    }
    if row.damage_is_melee == Some(true) {
        conditions.push(Condition::Melee);
    }
    if row.damage_is_ranged == Some(true) {
        conditions.push(Condition::Ranged);
    }
    let damage_types = list_of(row.damage_types.as_deref());
    if !damage_types.is_empty() {
        conditions.push(Condition::DamageTypes(damage_types));
    }
    match filled(row.damage_category.as_deref()) {
        Some("Elemental") => conditions.push(Condition::Elemental(true)),
        Some("Physical") => conditions.push(Condition::Elemental(false)),
        _ => {}
    }
    let vitals = [
        (
            Side::Other,
            Vital::Health,
            &row.target_comparison_type,
            row.target_health_percent,
        ),
        (
            Side::Holder,
            Vital::Health,
            &row.my_comparison_type,
            row.my_health_percent,
        ),
        (
            Side::Holder,
            Vital::Stamina,
            &row.my_stamina_comparison_type,
            row.my_stamina_percent,
        ),
        (
            Side::Holder,
            Vital::Mana,
            &row.my_mana_comparison_type,
            row.my_mana_percent,
        ),
    ];
    for (side, vital, compare, percent) in vitals {
        if let (Some(compare), Some(percent)) = (compare.as_deref().and_then(Compare::of), percent)
        {
            conditions.push(Condition::Vital {
                side,
                vital,
                compare,
                // A percent cell is 0 to 100.
                share: percent as f64 / PERCENT,
            });
        }
    }
    let target_stacks = StackRule::of(
        row.target_status_effect_comparison.as_deref(),
        // One row, the daggers' `Upgrade_Dagger_Flurry_2_Bonus_Trigger` ("hit a target 5 or more
        // times": four hits before this one), gives its number of stacks in the potency column.
        row.target_status_effect_stack_size
            .or(row.target_status_effect_potency),
    );
    let own_stacks = StackRule::of(
        row.status_effect_comparison.as_deref(),
        row.status_effect_stack_size,
    );
    let target_owned = row.check_status_effects_on_target_owned == Some(true);
    let own_owned = row.check_owned_status_effects == Some(true);
    let effect_conditions = [
        (
            Side::Other,
            list_of(row.target_status_effect.as_deref()),
            EffectMatch::Ids as fn(Vec<String>) -> EffectMatch,
            target_stacks,
            target_owned,
        ),
        (
            Side::Other,
            list_of(row.target_status_effect_category.as_deref()),
            EffectMatch::Categories,
            target_stacks,
            target_owned,
        ),
        (
            Side::Holder,
            list_of(row.status_effect.as_deref()),
            EffectMatch::Ids,
            own_stacks,
            own_owned,
        ),
        (
            Side::Holder,
            list_of(row.status_effect_categories.as_deref()),
            EffectMatch::Categories,
            own_stacks,
            own_owned,
        ),
    ];
    for (side, entries, matched, stacks, owned) in effect_conditions {
        if !entries.is_empty() {
            conditions.push(Condition::Effects {
                side,
                matched: matched(entries),
                stacks,
                owned,
            });
        }
    }
    let loads = list_of(row.equip_load_category.as_deref());
    if !loads.is_empty() {
        conditions.push(Condition::EquipLoads(loads));
    }
    let lacks = list_of(row.dont_have_status_effect.as_deref());
    if !lacks.is_empty() {
        conditions.push(Condition::LacksEffects(lacks));
    }
    for (side, cell) in [
        (Side::Other, &row.target_vitals_category),
        (Side::Holder, &row.attacker_vitals_category),
    ] {
        if let Some(category) = filled(cell.as_deref()) {
            conditions.push(Condition::Category {
                side,
                category: category.to_owned(),
            });
        }
    }
    if let (Some(compare), Some(metres)) = (
        row.dist_comparison_type.as_deref().and_then(Compare::of),
        row.dist_from_defender,
    ) {
        conditions.push(Condition::Distance { compare, metres });
    }
    if row.my_marker.as_deref() == Some(BLOCK_EARLY_MARKER) {
        conditions.push(Condition::BlockEarly);
    }
    if row.require_reaction == Some(true) {
        conditions.push(Condition::Reaction);
    }
    let modes = list_of(row.exclude_from_game_modes.as_deref());
    if !modes.is_empty() {
        conditions.push(Condition::NotInGameModes(modes));
    }
    conditions
}

/// The effects of `row`.
fn effects_of(row: &AbilityData) -> Vec<Effect> {
    let mut effects = Vec::new();
    for (side, cell) in [
        (Side::Holder, &row.self_apply_status_effect),
        (Side::Other, &row.other_apply_status_effect),
    ] {
        let ids = list_of(cell.as_deref());
        if !ids.is_empty() {
            effects.push(Effect::Apply { side, ids });
        }
    }
    if filled(row.adjust_points_accumulator_self.as_deref()) == Some(GAINS_COMBO_POINT) {
        effects.push(Effect::Apply {
            side: Side::Holder,
            ids: vec![COMBO_POINT.to_owned()],
        });
    }
    // `AbilitySpecific` (141 of the 150 filled cells of build 25810808) removes the effects of
    // `StatusEffectsList`; the other cells name the effect (Observed, `CATACOMBS3` 948.154 s:
    // `AbilityID_Catacombs_ErosionLv0_v2`, whose list holds `Erosion_lv0_Indicator`, took that
    // indicator off 283 ms after it added the next one).
    let removed = match filled(row.remove_status_effects.as_deref()) {
        Some(ABILITY_SPECIFIC) => list_of(row.status_effects_list.as_deref()),
        cell => list_of(cell),
    };
    if !removed.is_empty() {
        effects.push(Effect::RemoveOwn(removed));
    }
    let shares = [
        (row.base_damage, Effect::DamageShare as fn(f64) -> Effect),
        (row.base_damage_reduction, Effect::TakenShare),
        (row.crit_chance, Effect::CritChance),
        (row.crit_damage, Effect::CritDamage),
        (row.headshot_damage, Effect::HeadshotShare),
        (row.hit_from_behind_damage, Effect::BehindShare),
        (row.armor_penetration, Effect::ArmorPenetration),
        (row.block_damage, Effect::BlockStamina),
        (row.block_damage_reduction, Effect::GuardShare),
        (row.threat_damage, Effect::ThreatShare),
        (row.crit_damage_reduction, Effect::CritTaken),
        (row.heal_scaling_value_multiplier, Effect::HealShare),
        (row.dmg_pct_to_health, Effect::LifeSteal),
        (row.mana, Effect::ManaShare),
        (row.stamina.map(|points| points as f64), Effect::Stamina),
        (row.knockback, Effect::Knockback),
        (row.mana_cost_mult, Effect::ManaCost),
    ];
    effects.extend(
        shares
            .into_iter()
            .filter_map(|(value, effect)| nonzero(value).map(effect)),
    );
    if row.on_fatal_damage_taken == Some(true)
        && let Some(health) = counted(row.set_health_on_fatal_damage_taken)
    {
        effects.push(Effect::SurviveWith(health));
    }
    if let Some(spell) = filled(row.cast_spell.as_deref()) {
        let stands = row.disable_cast_spell_durability == Some(true) && events_of(row).is_empty();
        effects.push(if stands {
            Effect::Aura(spell.to_owned())
        } else {
            Effect::CastSpell(spell.to_owned())
        });
    }
    if let Some(seconds) = row
        .target_status_effect_duration_mod
        .filter(|seconds| *seconds != 0)
        && let Some(matched) = target_duration_match(row)
    {
        // A few seconds.
        effects.push(Effect::LengthenOther {
            matched,
            seconds: seconds as f64,
        });
    }
    if !stands(row) {
        let (physical, elemental) = (
            row.physical_armor.unwrap_or_default(),
            row.elemental_armor.unwrap_or_default(),
        );
        if physical != 0.0 || elemental != 0.0 {
            effects.push(Effect::OwnArmor {
                physical,
                elemental,
            });
        }
    }
    effects.extend(more_effects_of(row));
    if let Some(seconds) = nonzero(row.cooldown_timer) {
        let id = filled(row.cooldown_id.as_deref()).map(str::to_owned);
        let scope = match (filled(row.cdr_immediately_options.as_deref()), id) {
            (Some(ACTIVE_WEAPON_SCOPE), _) => Some(CooldownScope::ActiveWeapon),
            (Some(ALL_SCOPE), _) => Some(CooldownScope::All),
            (Some(ALL_EXCEPT_SCOPE), Some(id)) => Some(CooldownScope::AllExcept(id)),
            (_, Some(id)) => Some(CooldownScope::Ability(id)),
            (_, None) => None,
        };
        if let Some(scope) = scope {
            effects.push(Effect::Cooldown { scope, seconds });
        }
    }
    effects
}

/// The effects of `row` on the effects a side holds, and what its hit deals in place of its own.
fn more_effects_of(row: &AbilityData) -> Vec<Effect> {
    let mut effects = Vec::new();
    let owned = row.only_change_owned_status_effects == Some(true);
    if let Some(share) = nonzero(row.target_status_effect_duration_mult)
        && let Some(matched) = target_duration_match(row)
    {
        effects.push(Effect::Lengthen {
            side: Side::Other,
            matched,
            share,
            owned,
        });
    }
    let own = list_of(row.status_effect_duration_cats.as_deref());
    if let Some(share) = nonzero(row.status_effect_duration_mult)
        && !own.is_empty()
    {
        effects.push(Effect::Lengthen {
            side: Side::Holder,
            matched: EffectMatch::Categories(own),
            share,
            owned,
        });
    }
    let lowercase = |cell: Option<&str>| -> Vec<String> {
        list_of(cell)
            .iter()
            .map(|entry| entry.to_lowercase())
            .collect()
    };
    let cleansed = lowercase(row.status_effect_categories_list.as_deref());
    if let Some(count) = counted(row.num_status_effects_to_remove)
        && !cleansed.is_empty()
    {
        effects.push(Effect::Cleanse {
            side: Side::Holder,
            categories: cleansed,
            count,
        });
    }
    let taken = lowercase(row.remove_target_status_effect_cats.as_deref());
    if !taken.is_empty() {
        effects.push(Effect::Cleanse {
            side: Side::Other,
            categories: taken,
            count: counted(row.num_target_status_effects_to_remove).unwrap_or(1),
        });
    }
    let consumed = list_of(row.remove_target_status_effects_list.as_deref());
    if !consumed.is_empty() {
        effects.push(Effect::Consume {
            ids: consumed,
            share: row.consume_target_status_effect_mult.unwrap_or_default(),
        });
    }
    let moved = lowercase(row.status_effect_category_to_transfer.as_deref());
    if let Some(count) = counted(row.num_status_effects_to_transfer)
        && !moved.is_empty()
    {
        effects.push(Effect::Transfer {
            categories: moved,
            count,
        });
    }
    if let Some(hit_row) = filled(row.damage_table_row_override.as_deref()) {
        effects.push(Effect::HitRow(lowercase_crc32(hit_row)));
    }
    let on_hit = list_of(row.damage_table_status_effect_override.as_deref());
    if !on_hit.is_empty() {
        effects.push(Effect::HitEffects(on_hit));
    }
    effects
}

/// The effects whose duration `row` changes on the other side: those of
/// `TargetStatusEffectDurationList`, else of `TargetStatusEffectDurationCats`; `None` when it
/// names neither.
fn target_duration_match(row: &AbilityData) -> Option<EffectMatch> {
    let ids = list_of(row.target_status_effect_duration_list.as_deref());
    let categories = list_of(row.target_status_effect_duration_cats.as_deref());
    if !ids.is_empty() {
        Some(EffectMatch::Ids(ids))
    } else if !categories.is_empty() {
        Some(EffectMatch::Categories(categories))
    } else {
        None
    }
}

/// The marker of a block's first moments (`MyMarker`; `MySequenceMarker` names the same one).
pub const BLOCK_EARLY_MARKER: &str = "BlockEarly";

/// A column and whether a row fills it.
type Filled = (&'static str, fn(&AbilityData) -> bool);

/// The columns of `row` among `columns` that it fills.
fn unread(row: &AbilityData, columns: &[Filled]) -> Vec<&'static str> {
    columns
        .iter()
        .filter(|(_, fills)| fills(row))
        .map(|(column, _)| *column)
        .collect()
}

fn text(cell: &Option<String>) -> bool {
    filled(cell.as_deref()).is_some()
}

fn count(cell: Option<i64>) -> bool {
    cell.is_some_and(|count| count != 0)
}

/// The condition columns of the combat rows that the engine does not check: slayer script
/// conditions, markers, ammo and mana checks.
const UNREAD_CONDITIONS: &[Filled] = &[
    ("SlayerScriptCondition", |row| {
        text(&row.slayer_script_condition)
            && magic_weapon_of(row).is_none()
            && full_combo_of(row).is_none()
            && filled(row.slayer_script_condition.as_deref()) != Some(NO_FINAL_AMBUSH)
    }),
    ("MyMarker", |row| {
        text(&row.my_marker) && row.my_marker.as_deref() != Some(BLOCK_EARLY_MARKER)
    }),
    ("MySequenceMarker", |row| {
        text(&row.my_sequence_marker) && row.my_marker.as_deref() != Some(BLOCK_EARLY_MARKER)
    }),
    ("TargetMarker", |row| text(&row.target_marker)),
    ("TargetSequenceMarker", |row| {
        text(&row.target_sequence_marker)
    }),
    ("TargetCollisionFilters", |row| {
        text(&row.target_collision_filters)
    }),
    ("UISpellForManaCheck", |row| {
        text(&row.ui_spell_for_mana_check)
    }),
    ("LoadedAmmoCount", |row| count(row.loaded_ammo_count)),
    ("OnEventConditionalActivationChance", |row| {
        row.on_event_conditional_activation_chance == Some(true)
    }),
    ("MyAfflictionType", |row| text(&row.my_affliction_type)),
    // The hits an action made, counted when it ends (`Rapier_Slash_Mod2`).
    ("AfterAction with NumberOfTrackedHits", |row| {
        text(&row.after_action) && count(row.number_of_tracked_hits)
    }),
];

/// The effect columns of the combat rows that the engine does not carry out.
const UNREAD_EFFECTS: &[Filled] = &[("HealthDamageMitigation", |row| {
    text(&row.health_damage_mitigation)
})];

/// What a hit's damage row tells the engine (`DamageData`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HitTraits {
    /// `AttackType` (`Light`, `Heavy`, `Ability`, `Heartgem`, ...).
    pub attack_type: Option<String>,
    /// `IsRanged`.
    pub ranged: bool,
    /// `DamageType` (`Slash`, `Fire`, ...).
    pub damage_type: Option<String>,
}

/// Every passive ability that combat events fire, and the traits of every damage row.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PassiveAbilities {
    abilities: Vec<PassiveAbility>,
    /// The abilities of each lowercase `AbilityID`, by index.
    by_id: HashMap<String, usize>,
    /// The helper abilities of each lowercase `AbilityID`, by index.
    helpers: HashMap<String, Vec<usize>>,
    /// The `AbilityID`s that come with a weapon ([`Self::built_in`]).
    built_in: Vec<String>,
    /// The traits of each damage row.
    hits: HashMap<RowKey, HitTraits>,
    /// The changes of effect durations with no event, by lowercase `AbilityID`.
    durations: HashMap<String, StandingDuration>,
    /// The helper rows among them (`RequiredEquippedAbilityID`), by the ability they help.
    duration_helpers: HashMap<String, Vec<String>>,
}

impl PassiveAbilities {
    /// Whether an ability fires on a shot of damage row `row` (CRC-32 of its lowercase id) that
    /// passes through a friend ([`Trigger::PassedThrough`]).
    pub fn passes_through(&self, row: u32) -> bool {
        self.abilities.iter().any(|ability| {
            ability.fired_by(Trigger::PassedThrough)
                && ability.conditions.iter().any(
                    |condition| matches!(condition, Condition::DamageRows(rows) if rows.contains(&row)),
                )
        })
    }

    /// The abilities of the `AbilityData` rows of `tables` and the hit traits of its
    /// `DamageData` rows.
    pub fn from_tables(tables: &Tables) -> Self {
        let hits = tables.damage_data.iter().flat_map(|table| {
            table.rows.iter().map(move |row| {
                (
                    table.unique_id.as_str(),
                    row.damage_id.as_str(),
                    HitTraits {
                        attack_type: filled(row.attack_type.as_deref()).map(str::to_owned),
                        ranged: filled(row.is_ranged.as_deref()) == Some(RANGED_CELL),
                        damage_type: filled(row.damage_type.as_deref()).map(str::to_owned),
                    },
                )
            })
        });
        Self::build(
            tables.ability_data.iter().flat_map(|table| &table.rows),
            hits,
        )
    }

    /// The abilities of `rows` and the hit traits `hits` (table, damage id, traits).
    pub fn build<'a>(
        rows: impl IntoIterator<Item = &'a AbilityData>,
        hits: impl IntoIterator<Item = (&'a str, &'a str, HitTraits)>,
    ) -> Self {
        let mut abilities = Vec::new();
        let mut by_id = HashMap::new();
        let mut helpers: HashMap<String, Vec<usize>> = HashMap::new();
        let mut durations = HashMap::new();
        let mut duration_helpers: HashMap<String, Vec<String>> = HashMap::new();
        let mut built_in = Vec::new();
        for row in rows {
            if let Some(duration) = StandingDuration::of_row(row) {
                let id = row.ability_id.to_lowercase();
                if let Some(helped) = filled(row.required_equipped_ability_id.as_deref()) {
                    duration_helpers
                        .entry(helped.to_lowercase())
                        .or_default()
                        .push(id.clone());
                }
                durations.entry(id).or_insert(duration);
            }
            let Some(ability) = PassiveAbility::of_row(row) else {
                continue;
            };
            if row.equip_when_unsheathed == Some(true)
                && ability.helps.is_none()
                && text(&row.weapon_tag)
            {
                built_in.push(ability.id.clone());
            }
            by_id
                .entry(ability.id.to_lowercase())
                .or_insert(abilities.len());
            if let Some(helped) = &ability.helps {
                helpers
                    .entry(helped.to_lowercase())
                    .or_default()
                    .push(abilities.len());
            }
            abilities.push(ability);
        }
        let hits = hits
            .into_iter()
            .map(|(table, id, traits)| (RowKey::of(table, id), traits))
            .collect();
        Self {
            abilities,
            by_id,
            built_in,
            helpers,
            hits,
            durations,
            duration_helpers,
        }
    }

    /// What ability `id` (lowercase) changes of effect durations with no event, with the rows
    /// that help it.
    pub fn durations_of(&self, id: &str) -> impl Iterator<Item = (&str, &StandingDuration)> {
        let helpers = self.duration_helpers.get(id).into_iter().flatten();
        self.durations
            .get_key_value(id)
            .into_iter()
            .chain(helpers.filter_map(|helper| self.durations.get_key_value(helper)))
            .map(|(id, duration)| (id.as_str(), duration))
    }

    /// The ability of id `id` (case does not matter).
    pub fn get(&self, id: &str) -> Option<&PassiveAbility> {
        self.by_id
            .get(&id.to_lowercase())
            .and_then(|index| self.abilities.get(*index))
    }

    /// The abilities that come with the weapon in the hand and with no skill, perk or attribute
    /// (`EquipWhenUnsheathed` without a `RequiredEquippedAbilityID`): the daggers' combo points,
    /// the life staff's `Persistent_Lifestaff_DamageBonusToAI`. Each names its weapon
    /// ([`Condition::WeaponTag`]).
    pub fn built_in(&self) -> impl Iterator<Item = &str> {
        self.built_in.iter().map(String::as_str)
    }

    /// The helper abilities of ability `id` (case does not matter).
    pub fn helpers_of(&self, id: &str) -> impl Iterator<Item = &PassiveAbility> {
        self.helpers
            .get(&id.to_lowercase())
            .into_iter()
            .flatten()
            .filter_map(|index| self.abilities.get(*index))
    }

    /// The traits of damage row `row`.
    pub fn hit(&self, row: RowKey) -> Option<&HitTraits> {
        self.hits.get(&row)
    }

    /// Every ability.
    pub fn all(&self) -> &[PassiveAbility] {
        &self.abilities
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(fields: serde_json::Value) -> AbilityData {
        serde_json::from_value(fields).expect("row")
    }

    /// `Ability_Perk_Amulet_DurEmpower` and `Passive_Flail_Crusader_Passive3` with its kite
    /// shield helper (build 25810808), cut to their cells.
    #[test]
    fn a_row_with_no_event_changes_the_durations_of_its_holder_s_and_its_own_effects() {
        let rows = [
            row(serde_json::json!({
                "ability_id": "Amulet", "is_stackable_ability": true, "is_stackable_max": 5,
                "status_effect_duration_cats": "Empower",
                "status_effect_duration_reduction": 0.094,
                "target_status_effect_duration_cats": "Empower",
                "target_status_effect_duration_mult": 0.094
            })),
            row(serde_json::json!({
                "ability_id": "Crusader", "on_status_effect_applied": true,
                "required_equipment": "RoundShield", "status_effect_categories": "Buff",
                "status_effect_duration_reduction": 0.1
            })),
            row(serde_json::json!({
                "ability_id": "Crusader_Helper", "on_status_effect_applied": true,
                "required_equipped_ability_id": "Crusader", "required_equipment": "KiteShield",
                "status_effect_categories": "DoT,Debilitate",
                "status_effect_duration_reduction": -0.1
            })),
            row(serde_json::json!({
                "ability_id": "On_Hit", "on_hit": true,
                "target_status_effect_duration_cats": "Buff",
                "target_status_effect_duration_mult": -0.15
            })),
        ];
        let book = PassiveAbilities::build(&rows, []);
        let categories =
            |names: &[&str]| EffectMatch::Categories(names.iter().map(|&n| n.to_owned()).collect());
        let amulet: Vec<_> = book.durations_of("amulet").collect();
        assert_eq!(amulet.len(), 1);
        assert_eq!(amulet[0].1.own, Some((categories(&["Empower"]), 0.094)));
        assert_eq!(amulet[0].1.given, amulet[0].1.own);
        assert_eq!(amulet[0].1.stack_max, 5);
        let shields: Vec<_> = book.durations_of("crusader").collect();
        assert_eq!(shields.len(), 2, "with its helper");
        assert_eq!(
            shields[1].1.own,
            Some((categories(&["DoT", "Debilitate"]), -0.1))
        );
        assert_eq!(shields[1].1.equipment, ["KiteShield"]);
        assert_eq!(
            book.durations_of("on_hit").count(),
            0,
            "its event changes them"
        );
    }

    #[test]
    fn a_row_without_a_combat_trigger_is_no_passive() {
        assert_eq!(
            PassiveAbility::of_row(&row(serde_json::json!({
                "ability_id": "Foc_Bonus_100_1",
                "max_mana": 0.1
            }))),
            None
        );
    }

    /// Build 25810808 `Passive_Musket_StickyStamina` (Unflinching Walk): an `OnHit` of the
    /// sticky bomb's `RemoteDamageTableRow` alone; a hit of another row does not fire it.
    #[test]
    fn a_remote_damage_row_is_a_condition_on_the_hit_row() {
        const EXPLOSION_ROW: &str = "Musket_StickyBomb_Explosion";
        let ability = PassiveAbility::of_row(&row(serde_json::json!({
            "ability_id": "Passive_Musket_StickyStamina",
            "on_hit": true,
            "weapon_tag": "Rifle",
            "remote_damage_table_row": EXPLOSION_ROW,
            "self_apply_status_effect": "Musket_Sticky_StaminaRegen"
        })))
        .expect("passive");
        assert_eq!(
            ability.conditions,
            [
                Condition::WeaponTag("Rifle".to_owned()),
                Condition::DamageRows(vec![lowercase_crc32(EXPLOSION_ROW)]),
            ]
        );
        assert!(
            ability.unread_effects.is_empty(),
            "{:?}",
            ability.unread_effects
        );
    }

    /// Build 25810808 `Upgrade_Musket_Burn_ExtendBurnOnHeadshot` (Chronic Trauma) lengthens the
    /// burn its list names by 4 s; `Ultimate_Lifestaff_Protection` lengthens the effects of its
    /// categories by 2 s.
    #[test]
    fn a_target_duration_mod_lengthens_the_listed_or_categorized_effects() {
        let trauma = PassiveAbility::of_row(&row(serde_json::json!({
            "ability_id": "Upgrade_Musket_Burn_ExtendBurnOnHeadshot",
            "on_head_shot": true,
            "damage_table_row": "Musket_Damage_PowderBurn",
            "target_status_effect_duration_list": "Musket_PowderBurn_Burn",
            "target_status_effect_duration_mod": 4
        })))
        .expect("passive");
        assert_eq!(
            trauma.effects,
            [Effect::LengthenOther {
                matched: EffectMatch::Ids(vec!["Musket_PowderBurn_Burn".to_owned()]),
                seconds: 4.0,
            }]
        );
        assert!(
            trauma.unread_effects.is_empty(),
            "{:?}",
            trauma.unread_effects
        );
        let protection = PassiveAbility::of_row(&row(serde_json::json!({
            "ability_id": "Ultimate_Lifestaff_Protection",
            "on_healed": true,
            "target_status_effect_duration_cats": "Buff",
            "target_status_effect_duration_mod": 2
        })))
        .expect("passive");
        assert_eq!(
            protection.effects,
            [Effect::LengthenOther {
                matched: EffectMatch::Categories(vec!["Buff".to_owned()]),
                seconds: 2.0,
            }]
        );
    }

    /// Build 25810808: 32 rows set `OnHitTakenWhileInvulnerable`, 12 `OnCritTaken`, 21
    /// `OnUsedConsumable` and 5 `OnWeaponSwap` (probe `abilitycols`, 2026-11-29).
    #[test]
    fn the_dodge_crit_taken_consumable_swap_and_gather_columns_fire_their_rows() {
        for (column, trigger) in [
            (
                "on_hit_taken_while_invulnerable",
                Trigger::HitTakenWhileInvulnerable,
            ),
            ("on_crit_taken", Trigger::CritTaken),
            ("on_used_consumable", Trigger::UsedConsumable),
            ("on_weapon_swap", Trigger::WeaponSwap),
            ("on_gathering_complete", Trigger::GatheringComplete),
        ] {
            let ability = PassiveAbility::of_row(&row(serde_json::json!({
                "ability_id": "Test_Event",
                column: true,
                "stamina": 5
            })))
            .expect("passive");
            assert_eq!(ability.triggers, [trigger], "{column}");
            assert!(!trigger.by_holder(), "{column}: no hit of the holder");
        }
    }

    /// Build 25810808: `Passive_Greatsword_Off_4` (`OnStatusEffectApplied`,
    /// `StatusEffectBeingApplied`), `GlobalPerk_Ability_Rapier_Evade` (`AbilityTrigger`
    /// `OnPerform`, `AbilityList`), `GlobalPerk_Ability_Musket_Traps` (`AfterPerform`), the
    /// healer perks (`OnHealed`), and `RemoveStatusEffects` `AbilitySpecific` with its
    /// `StatusEffectsList` (141 of 150 filled cells).
    #[test]
    fn the_applied_performed_healed_rows_and_the_ability_specific_removal_read() {
        let applied = PassiveAbility::of_row(&row(serde_json::json!({
            "ability_id": "Passive_Greatsword_Off_4",
            "on_status_effect_applied": true,
            "status_effect_being_applied": "Greatsword_Stance_Offense",
            "self_apply_status_effect": "Greatsword_Passive_NextHitCrit"
        })))
        .expect("passive");
        assert_eq!(applied.triggers, [Trigger::StatusEffectApplied]);
        assert_eq!(
            applied.conditions,
            [Condition::BeingApplied(vec![lowercase_crc32(
                "Greatsword_Stance_Offense"
            )])]
        );
        for (cell, trigger) in [
            ("OnPerform", Trigger::Performed),
            ("AfterPerform", Trigger::AfterPerformed),
        ] {
            let used = PassiveAbility::of_row(&row(serde_json::json!({
                "ability_id": "Test_Perform",
                "ability_trigger": cell,
                "ability_list": "Ability_Rapier_Evasion,Rapier_Evasion_Mod3",
                "self_apply_status_effect": "Status_Perk_Rapier_Evade"
            })))
            .expect("passive");
            assert_eq!(used.triggers, [trigger], "{cell}");
            assert_eq!(
                used.conditions,
                [Condition::Performed(vec![
                    lowercase_crc32("Ability_Rapier_Evasion"),
                    lowercase_crc32("Rapier_Evasion_Mod3"),
                ])]
            );
        }
        let potion = PassiveAbility::of_row(&row(serde_json::json!({
            "ability_id": "Test_OnPotion",
            "on_used_consumable": true,
            "is_consumable_ids": "PotionHealthT1,serumregent5",
            "is_not_consumable_ids": "PotionGypsumYellow",
            "self_apply_status_effect": "Status_A"
        })))
        .expect("passive");
        assert_eq!(
            potion.conditions,
            [
                Condition::UsedConsumable(vec![
                    lowercase_crc32("PotionHealthT1"),
                    lowercase_crc32("SerumRegenT5"),
                ]),
                Condition::NotUsedConsumable(vec![lowercase_crc32("PotionGypsumYellow")]),
            ]
        );
        let healed = PassiveAbility::of_row(&row(serde_json::json!({
            "ability_id": "Test_Healed",
            "on_healed": true,
            "remove_status_effects": "AbilitySpecific",
            "status_effects_list": "Status_A,Status_B"
        })))
        .expect("passive");
        assert_eq!(healed.triggers, [Trigger::Healed]);
        let executed = PassiveAbility::of_row(&row(serde_json::json!({
            "ability_id": "Global_Weapon_OnKillHeal",
            "on_executed": true,
            "self_apply_status_effect": "Status_ItemPerk_Weapon_OnKillHeal"
        })))
        .expect("passive");
        assert_eq!(executed.triggers, [Trigger::Executed]);
        let contributed = PassiveAbility::of_row(&row(serde_json::json!({
            "ability_id": "Foc_Bonus_250_1",
            "on_contributed_kill": true,
            "on_executed": true,
            "self_apply_status_effect": "ATB_Foc_Bonus_250_1_Effect"
        })))
        .expect("passive");
        assert_eq!(
            contributed.triggers,
            [Trigger::Executed, Trigger::ContributedKill]
        );
        assert!(
            !Trigger::ContributedKill.by_holder(),
            "an own event: the kill may be another player's"
        );
        assert!(Trigger::Executed.by_holder(), "the holder's kill");
        assert_eq!(
            healed.effects,
            [Effect::RemoveOwn(vec![
                "Status_A".to_owned(),
                "Status_B".to_owned()
            ])]
        );
    }

    #[test]
    fn a_head_shot_and_a_hit_from_behind_fire_their_rows_and_raise_their_hits() {
        let head = PassiveAbility::of_row(&row(serde_json::json!({
            "ability_id": "Test_HeadshotDamage",
            "on_head_shot": true,
            "headshot_damage": 0.1
        })))
        .expect("passive");
        assert_eq!(head.triggers, [Trigger::HeadShot]);
        assert_eq!(head.effects, [Effect::HeadshotShare(0.1)]);
        assert!(head.fires(), "{:?}", head.unread_effects);
        let behind = PassiveAbility::of_row(&row(serde_json::json!({
            "ability_id": "Test_BackstabDamage",
            "hit_from_behind_damage": 0.2
        })))
        .expect("an always-on node");
        assert_eq!(behind.effects, [Effect::BehindShare(0.2)]);
        assert!(Trigger::HitBehind.by_holder() && Trigger::HeadShot.by_holder());
    }

    #[test]
    fn a_tree_node_without_a_trigger_that_changes_hits_fires_on_every_hit() {
        // Retail rows of build 25810808.
        let node = PassiveAbility::of_row(&row(serde_json::json!({
            "ability_id": "Passive_Firestaff_FireMage_CritDmg",
            "crit_damage": 0.15,
            "tree_id": 1,
            "weapon_tag": "FireMagic"
        })))
        .expect("passive");
        assert_eq!(node.triggers, ALWAYS_ON_TRIGGERS);
        assert_eq!(node.effects, [Effect::CritDamage(0.15)]);
        assert!(
            node.conditions
                .contains(&Condition::WeaponTag("FireMagic".to_owned()))
        );
        assert!(node.fires());
        let active = PassiveAbility::of_row(&row(serde_json::json!({
            "ability_id": "Ability_Firestaff_FlameThrower",
            "base_damage": 0.1,
            "is_active_ability": true
        })));
        assert_eq!(active, None, "an active ability's own row");
    }

    #[test]
    fn a_weapon_passive_reads_its_trigger_conditions_and_effects() {
        // Retail row of build 25810808.
        let ability = PassiveAbility::of_row(&row(serde_json::json!({
            "ability_id": "Upgrade_Dagger_Stealth_1_SurprisedSlow",
            "equip_when_unsheathed": true,
            "on_hit": true,
            "other_apply_status_effect": "Status_Dagger_Stealth_Surprised_Slow",
            "require_reaction": true,
            "required_ability_id": "Ability_Dagger_Stealth",
            "required_equipped_ability_id": "Upgrade_Dagger_Stealth_1",
            "target_status_effect": "Status_Dagger_Stealth_Surprised",
            "weapon_tag": "Dagger"
        })))
        .expect("passive");
        assert_eq!(ability.triggers, [Trigger::Hit]);
        assert_eq!(
            ability.requires,
            ["Ability_Dagger_Stealth", "Upgrade_Dagger_Stealth_1"]
        );
        assert_eq!(
            ability.conditions,
            [
                Condition::WeaponTag("Dagger".to_owned()),
                Condition::Effects {
                    side: Side::Other,
                    matched: EffectMatch::Ids(vec!["Status_Dagger_Stealth_Surprised".to_owned()]),
                    stacks: StackRule::Any,
                    owned: false,
                },
                Condition::Reaction,
            ]
        );
        assert_eq!(
            ability.effects,
            [Effect::Apply {
                side: Side::Other,
                ids: vec!["Status_Dagger_Stealth_Surprised_Slow".to_owned()],
            }]
        );
        assert!(ability.fires());
    }

    #[test]
    fn a_cast_spell_row_fires_its_spell() {
        // Retail row: Defensive Strike's second upgrade chains on a hit.
        let ability = PassiveAbility::of_row(&row(serde_json::json!({
            "ability_id": "Upgrade_Flail_DefensiveStrike_Upgrade2",
            "on_hit": true,
            "require_reaction": true,
            "cast_spell": "Spell_Flail_DefensiveStrike_ConnectChain"
        })))
        .expect("passive");
        assert_eq!(
            ability.effects,
            [Effect::CastSpell(
                "Spell_Flail_DefensiveStrike_ConnectChain".to_owned()
            )]
        );
        assert!(ability.unread_effects.is_empty());
        assert!(ability.fires());
    }

    #[test]
    fn a_row_with_an_unread_condition_never_fires() {
        // Retail row: the cooldown cut needs the Clear Out action window. The script
        // condition is added: no row with an event names one this server reads.
        let ability = PassiveAbility::of_row(&row(serde_json::json!({
            "ability_id": "Upgrade_WarHammer_ClearOut_CDRonHit",
            "cdr_immediately_options": "AbilitySpecific",
            "cooldown_id": "Ability_WarHammer_ClearOut",
            "cooldown_timer": -0.05,
            "in_action": "Ability_WarHammer_ClearOut",
            "in_action_time": 0.1,
            "slayer_script_condition": "SetBonus_Enrage1_StacksTracker_NotFullStacks",
            "on_hit": true
        })))
        .expect("passive");
        assert_eq!(
            ability.effects,
            [Effect::Cooldown {
                scope: CooldownScope::Ability("Ability_WarHammer_ClearOut".to_owned()),
                seconds: -0.05,
            }]
        );
        assert_eq!(ability.unread_conditions, ["SlayerScriptCondition"]);
        assert!(!ability.fires());
    }

    #[test]
    fn an_all_cooldown_cut_with_no_cooldown_id_cuts_every_cooldown() {
        // Retail row: a heartrune use cuts every cooldown by 7%.
        let ability = PassiveAbility::of_row(&row(serde_json::json!({
            "ability_id": "Foc_Bonus_350_1",
            "ability_list": "Ability_Rune_BeastMode,Ability_Rune_StoneForm",
            "ability_trigger": "OnPerform",
            "cdr_immediately_options": "All",
            "cooldown_timer": -0.07
        })))
        .expect("passive");
        assert_eq!(
            ability.effects,
            [Effect::Cooldown {
                scope: CooldownScope::All,
                seconds: -0.07,
            }]
        );
        assert!(ability.fires());
    }

    #[test]
    fn comparisons_read_every_spelling_and_stack_rules_follow_them() {
        assert_eq!(
            Compare::of("GreatherThanOrEqual"),
            Some(Compare::GreaterOrEqual)
        );
        assert_eq!(Compare::of("EQUAL"), Some(Compare::Equal));
        assert_eq!(Compare::of("Sometimes"), None);
        assert!(Compare::Less.holds(0.29, 0.3));
        assert!(!Compare::Less.holds(0.3, 0.3));
        assert!(StackRule::of(Some("NotEqual"), None).holds(0));
        assert!(!StackRule::of(Some("NotEqual"), None).holds(1));
        assert!(StackRule::of(Some("GreaterThanOrEqual"), Some(3)).holds(3));
        assert!(!StackRule::of(Some("GreaterThanOrEqual"), Some(3)).holds(2));
        assert!(StackRule::of(None, None).holds(1));
    }

    #[test]
    fn a_stackable_perk_counts_its_copies_and_a_health_cell_is_a_share() {
        let ability = PassiveAbility::of_row(&row(serde_json::json!({
            "ability_id": "Ability_Perk_Executioner",
            "on_hit": true,
            "base_damage": 0.1,
            "target_comparison_type": "LessThan",
            "target_health_percent": 30,
            "is_stackable_ability": true,
            "is_stackable_max": 2
        })))
        .expect("passive");
        assert_eq!(ability.stack_max, 2);
        assert_eq!(
            ability.conditions,
            [Condition::Vital {
                side: Side::Other,
                vital: Vital::Health,
                compare: Compare::Less,
                share: 0.3,
            }]
        );
        assert_eq!(ability.effects, [Effect::DamageShare(0.1)]);
        assert!(ability.effects[0].changes_hit());
    }

    #[test]
    fn the_book_finds_abilities_and_hit_traits_without_case() {
        let rows = [
            row(serde_json::json!({
                "ability_id": "Passive_Flail_Crusader_Passive5",
                "on_blocked_hit_taken": true,
                "self_apply_status_effect": "Status_Flail_Passive_BlockedHit_DurStacking"
            })),
            row(serde_json::json!({
                "ability_id": "Passive_Flail_Crusader_Passive5_Helper1",
                "on_hit_taken": true,
                "required_ability_id": "Passive_Flail_Crusader_Passive5",
                "required_equipped_ability_id": "Passive_Flail_Crusader_Passive5",
                "status_effect": "Status_Flail_Passive_BlockedHit_DurStacking"
            })),
        ];
        let book = PassiveAbilities::build(
            &rows,
            [(
                "DamageTable",
                "Flail_Light1",
                HitTraits {
                    attack_type: Some("Light".to_owned()),
                    ranged: false,
                    damage_type: Some("Strike".to_owned()),
                },
            )],
        );
        assert!(
            book.get("passive_flail_crusader_passive5")
                .is_some_and(|ability| ability.fired_by(Trigger::BlockedHitTaken))
        );
        assert_eq!(
            book.helpers_of("Passive_Flail_Crusader_Passive5")
                .map(|helper| helper.id.as_str())
                .collect::<Vec<_>>(),
            ["Passive_Flail_Crusader_Passive5_Helper1"]
        );
        assert_eq!(
            book.hit(RowKey::of("damagetable", "flail_light1"))
                .and_then(|traits| traits.attack_type.as_deref()),
            Some("Light")
        );
        assert!(!Trigger::BlockedHitTaken.by_holder());
        assert!(Trigger::TargetBlockBreak.by_holder());
    }
}
