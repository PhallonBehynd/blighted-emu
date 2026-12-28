// SPDX-License-Identifier: AGPL-3.0-or-later
//! The passive abilities that combat events fire on players ([`nw_content::passive_abilities`]):
//! a player's hit on a mob (`OnHit`, `OnCrit`, `OnKill`; on a mob whose block stops it,
//! `OnBlockedHit`, and `OnTargetBlockBreak` when it breaks the mob's guard), a mob's hit on a
//! player (`OnHitTaken`; `OnCritTaken` too for a crit of another player), its block
//! (`OnBlockedHitTaken`), its guard break (`OnBlockBreak`) and a hit that its dodge's
//! invulnerable time took (`OnHitTakenWhileInvulnerable`); and the player's own events with no
//! other side: a consumable's use (`OnUsedConsumable`), a weapon swap (`OnWeaponSwap`) and the
//! end of a gather with its harvest (`OnGatheringComplete`).
//!
//! A player holds the abilities of its mastery points, worn perks and attribute thresholds
//! ([`super::abilities::held_abilities`]), and the helpers of those
//! ([`nw_content::passive_abilities::PassiveAbility::helps`]). An event fires each held ability whose trigger it
//! is, whose required abilities the player also holds, whose `ActivationCooldown` ran out and
//! whose conditions the event meets.
//!
//! Two passes, both **Inferred** (no retail capture of a passive): before the hit lands, the
//! fired abilities' hit changes (`BaseDamage`, `BaseDamageReduction`, `CritChance`,
//! `CritDamage`) change it, with the state before the hit; after it lands, the fired abilities'
//! other effects run with the state after it, and their cooldowns start. A stackable ability
//! counts each held copy up to its `IsStackableMax`: its numbers grow with the copies.
//!
//! The other side of an event is a mob or, in PvP, a player of this sim: its view, its status
//! effects and its distance are read the same way, and an ability's effect on the other side
//! goes on that player.
//!
//! A mob holds the abilities that its status effects equip (`EquipAbility`): a player's hit
//! on it fires those of `OnHitTaken` ([`SimWorld::run_mob_hit_taken`]).
//!
//! Not run: the passives of the mobs' own tables (`AIAbilityTable`), a knockback of a player
//! (Unknown), and a hit on a mob of another sim gives no effect to that mob.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bevy_ecs::entity::Entity;
use nw_content::passive_abilities::{
    Condition, CooldownScope, CountRule, Crowd, Effect, EffectMatch, MAGIC_WEAPON_CLASSES,
    PassiveAbilities, PassiveAbility, Per, Side, Trigger, Vital,
};
use nw_content::perk_effects::PerkEffects;
use nw_content::status_effects::{RowKey, StatusEffectRules};
use nw_formats::mannequin::CastKind;
use nw_formats::objectstream::lowercase_crc32;
use nw_sim_core::EquipLoad;
use nw_sim_core::cage_runner::CageRunner;

use super::abilities::held_abilities;
use super::attack::Vitals;
use super::gates::seconds_ms;
use super::gear::Gear;
use super::status_effects::{DurationMods, StatusEffects};
use super::{Body, Player, SimWorld};
use crate::mobs::spawn_index;
use crate::player_content::PlayerContent;

/// The vitals category of every player (`VitalsCategories` of `Player`), lowercase.
const PLAYER_CATEGORY: &str = "player";
/// The potency of an effect a passive applies when no worn perk scales it ([`perk_potency`]).
const PASSIVE_POTENCY: f64 = 1.0;

/// The potency of the effects that passive `ability` applies, from the worn perks `worn` (perk,
/// item gear score): the highest of the perks that turn it on
/// ([`nw_content::perk_effects::PerkEffects::ability_potency`]; Inferred: the highest, when two
/// perks turn one ability on); [`PASSIVE_POTENCY`] for an ability no worn perk turns on.
pub(super) fn perk_potency(perks: &PerkEffects, worn: &[(&str, u32)], ability: &str) -> f64 {
    worn.iter()
        .filter(|(perk, _)| {
            perks
                .abilities_of(perk)
                .any(|held| held.eq_ignore_ascii_case(ability))
        })
        .map(|(perk, gear_score)| perks.ability_potency(perk, *gear_score))
        .fold(PASSIVE_POTENCY, f64::max)
}
/// The copies of a helper ability: one with its helped ability.
const ONE_HELPER: u32 = 1;
/// An `ExcludeFromGameModes` entry that names every mutated instance.
const MUTATION_MODE: &str = "Mutation";
/// The other side of an event that has none (a consumable's use, a weapon swap): no player or
/// mob has this number (the world's entity sequence starts at 1, `nw_db::next_entity_number`),
/// so the other side's conditions do not hold and its effects go nowhere.
const NO_OTHER: u64 = 0;

/// One side of a combat event, as the engine reads it.
#[derive(Debug, Clone)]
pub(super) struct SideView {
    /// Its entity number.
    pub(super) number: u64,
    /// Its health as a share of its max.
    pub(super) health: f64,
    /// Its stamina as a share of its max; `None` for a mob.
    pub(super) stamina: Option<f64>,
    /// Its mana as a share of its max; `None` for a mob.
    pub(super) mana: Option<f64>,
    /// Its vitals categories, lowercase.
    pub(super) categories: Vec<String>,
}

/// One combat event, as the engine reads it.
#[derive(Debug, Clone)]
pub(super) struct PassiveEvent<'a> {
    /// The triggers it is.
    pub(super) triggers: &'a [Trigger],
    /// The hit's damage row.
    pub(super) row: Option<RowKey>,
    /// The hit dealt damage (`RequireReaction`).
    pub(super) dealt: bool,
    /// The distance between the two sides.
    pub(super) distance_m: f32,
    /// The ability's holder.
    pub(super) holder: SideView,
    /// The other side; `None` for a mob of another sim (its conditions do not hold).
    pub(super) other: Option<SideView>,
    /// The stance tags of the holder's weapon.
    pub(super) weapon_tags: &'a [String],
    /// The holder's equip load.
    pub(super) equip_load: Option<EquipLoad>,
    /// The game mode of this sim's instance; `None` in the open world.
    pub(super) game_mode: Option<&'a str>,
    /// This sim's instance is mutated.
    pub(super) mutated: bool,
    /// What the event applied or used.
    pub(super) cause: EventCause,
    /// What the holder does and has around it.
    pub(super) moment: Moment,
}

/// The damage types of the category `Elemental` (`DamageTypeData`, build 25810808).
const ELEMENTAL_TYPES: [&str; 7] = [
    "Arcane",
    "Fire",
    "Lightning",
    "Corruption",
    "Ice",
    "Nature",
    "Acid",
];
/// The artifact charm whose ability row is empty: its text promises an aura in combat (35 % armor
/// for allies around, 20 % more healing and 25 % less armor for the holder). The game's own
/// effects and spell of it, held by its worn perk ([`SimWorld::tick_held_passives`]).
const TANK_AURA_ABILITY: &str = "GlobalPerk_Artifact_Set2_TowerShield";
const TANK_AURA_SPELL: &str = "Spell_Artifact_TowerShield_TankAura";
/// `Radius` of that spell, m; its `IgnoreSelf` is set.
const TANK_AURA_RADIUS_M: f32 = 5.0;
const TANK_AURA_OWN: [&str; 2] = [
    "Status_Perk_Artifact_Set2_TowerShield_SelfDebuff_Rend",
    "Status_Perk_Artifact_Set2_TowerShield_SelfBuff_HealMod",
];

/// What an ability's holder does, holds and has around it at an event.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Moment {
    /// The names of its running actions and their fragments, with how long each action ran, ms.
    pub(super) acting: Vec<(String, u64)>,
    /// Its grit is on, and the other side's.
    pub(super) grit: (bool, bool),
    /// The item classes in its hands.
    pub(super) hand_classes: Vec<String>,
    /// Each ability of its weapon in its slots is on cooldown.
    pub(super) all_on_cooldown: bool,
    /// It is in combat.
    pub(super) in_combat: bool,
    /// Its guard was just raised.
    pub(super) block_early: bool,
    /// How many each crowd rule of its abilities counts, by lowercase `AbilityID`.
    pub(super) crowds: HashMap<String, u32>,
    /// The damage type its weapon's gem turns a share of its own hit into.
    pub(super) converted: Option<String>,
    /// When its newest attack or ability use started: the hits of one attack share it.
    pub(super) attack_ms: u64,
    /// The sim time.
    pub(super) now_ms: u64,
}

/// What an event applied or used, for the rows that name it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct EventCause {
    /// The status effect applied to the holder (`OnStatusEffectApplied`), by CRC-32 of the
    /// lowercase id ([`Condition::BeingApplied`]).
    pub(super) applied: Option<u32>,
    /// The ability the holder used or ended (`AbilityTrigger`), by CRC-32 of the lowercase id
    /// ([`Condition::Performed`]).
    pub(super) performed: Option<u32>,
    /// The consumable item the holder used (`OnUsedConsumable`), by CRC-32 of the lowercase
    /// item id ([`Condition::UsedConsumable`], [`Condition::NotUsedConsumable`]).
    pub(super) consumable: Option<u32>,
    /// The action of the holder that ended (`AfterAction`), by CRC-32 of the lowercase name
    /// ([`Condition::Ended`]).
    pub(super) ended: Option<u32>,
}

impl EventCause {
    /// The use of consumable item `item`.
    pub(super) fn used(item: &str) -> Self {
        Self {
            consumable: Some(lowercase_crc32(item)),
            ..Self::default()
        }
    }
}

/// When each passive ability of a player may fire again.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct PassiveReady {
    /// Server time from which each ability (lowercase id) fires again.
    ready_ms: HashMap<String, u64>,
    /// The hits each count rule of an ability counted, by its lowercase id and the rule's place
    /// among its conditions.
    counts: HashMap<(String, usize), HitCount>,
    /// When its player last used an ability.
    used_ms: u64,
    /// The actions of its player that ran at the last look ([`SimWorld::tick_held_passives`]),
    /// lowercase.
    acting: Vec<String>,
    /// The effects of group auras it holds (their `StatusID`s, [`SimWorld::hold_auras`]).
    auras: HashSet<String>,
}

/// The hits one count rule counted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct HitCount {
    hits: u32,
    /// The attack of the last one ([`Moment::attack_ms`]).
    attack_ms: u64,
    /// Whom the last one hit.
    target: u64,
    /// When it came.
    at_ms: u64,
}

/// Hits in a row further apart than this are not in a row (our choice: the slowest rows, three
/// musket shots with their reloads, take under 10 s).
const IN_A_ROW_MS: u64 = 10_000;

impl HitCount {
    /// The count after one more hit on `target` at `moment`, by `rule`.
    fn with_hit(self, rule: CountRule, target: u64, moment: &Moment) -> Self {
        let same_attack = self.hits > 0 && self.attack_ms == moment.attack_ms;
        let hits = match rule {
            CountRule::PerAttack { .. }
            | CountRule::Every {
                one_attack: true, ..
            } => {
                if same_attack {
                    self.hits.saturating_add(1)
                } else {
                    1
                }
            }
            CountRule::Every {
                one_attack: false, ..
            } => self.hits.saturating_add(1),
            CountRule::InARow { same_target, .. } => {
                let broken = moment.now_ms.saturating_sub(self.at_ms) > IN_A_ROW_MS
                    || (same_target && self.target != target);
                if broken {
                    1
                } else if !same_target && same_attack {
                    // One attack on two targets is one of the hits in a row.
                    self.hits
                } else {
                    self.hits.saturating_add(1)
                }
            }
        };
        Self {
            hits,
            attack_ms: moment.attack_ms,
            target,
            at_ms: moment.now_ms,
        }
    }

    /// Whether `rule` fires at this count.
    fn fires(self, rule: CountRule) -> bool {
        match rule {
            CountRule::PerAttack { compare, hits } => {
                compare.holds(f64::from(self.hits), f64::from(hits))
            }
            CountRule::Every { hits, .. } | CountRule::InARow { hits, .. } => self.hits >= hits,
        }
    }
}

/// What a hit leaves of a count rule's count.
pub(super) type CountStep = ((String, usize), HitCount);

impl PassiveReady {
    fn ready(&self, id: &str, now_ms: u64) -> bool {
        self.ready_ms
            .get(&id.to_lowercase())
            .is_none_or(|ready| *ready <= now_ms)
    }

    /// Keeps the counts a landed hit left.
    fn counted(&mut self, steps: Vec<CountStep>) {
        self.counts.extend(steps);
    }

    fn fired(&mut self, ability: &PassiveAbility, now_ms: u64) {
        if ability.cooldown_ms > 0 {
            self.ready_ms
                .insert(ability.id.to_lowercase(), now_ms + ability.cooldown_ms);
        }
    }
}

/// A fired ability and the copies of it that count.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Fired<'a> {
    pub(super) ability: &'a PassiveAbility,
    pub(super) copies: u32,
    /// What its shares are multiplied by ([`PassiveAbility::per`]); 1 without.
    pub(super) times: u32,
    /// What the gear score of the worn perk that turned it on multiplies its numbers by
    /// ([`perk_potency`]; the texts of all 153 perks with a scale and a number of their own:
    /// `perkMultiplier`).
    pub(super) potency: f64,
}

impl Fired<'_> {
    /// What its numbers are multiplied by.
    fn scale(&self) -> f64 {
        f64::from(self.copies) * f64::from(self.times) * self.potency
    }
}

/// Where a hit met its target: on the head (a ranged head shot), from behind.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct HitAim {
    pub(super) headshot: bool,
    pub(super) behind: bool,
}

impl HitAim {
    /// The passive triggers of a hit so aimed, besides `OnHit`.
    pub(super) fn triggers(self) -> impl Iterator<Item = Trigger> {
        [
            self.headshot.then_some(Trigger::HeadShot),
            self.behind.then_some(Trigger::HitBehind),
        ]
        .into_iter()
        .flatten()
    }
}

/// What the fired abilities change in a hit.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct HitMods {
    /// A share added to the holder's hit.
    pub(super) damage_share: f64,
    /// A share taken from a hit on the holder.
    pub(super) taken_share: f64,
    /// Added to the holder's crit chance.
    pub(super) crit_chance: f64,
    /// Added to the holder's crit multiplier.
    pub(super) crit_damage: f64,
    /// A share added to the holder's head shot.
    pub(super) headshot_share: f64,
    /// A share added to the holder's hit from behind.
    pub(super) behind_share: f64,
    /// A share of the target's armor the holder's hit passes by.
    pub(super) armor_penetration: f64,
    /// A share added to the stamina the holder's blocked hit takes from the guard.
    pub(super) block_stamina: f64,
    /// A share taken from the stamina a blocked hit takes from the holder's guard.
    pub(super) guard_share: f64,
    /// A share added to the threat of the holder's hit.
    pub(super) threat_share: f64,
    /// Taken from the crit multiplier of a crit on the holder.
    pub(super) crit_taken: f64,
    /// Added to the multiple of the holder's armor against a physical hit it takes, and against an
    /// elemental one.
    pub(super) own_armor: (f64, f64),
    /// The damage row the holder's hit deals in place of its own, by CRC-32 of its lowercase id.
    pub(super) hit_row: Option<u32>,
}

impl HitMods {
    /// The changes of the hit-changing effects of `fired`.
    pub(super) fn of(fired: &[Fired<'_>]) -> Self {
        let mut mods = Self::default();
        for fired in fired {
            let copies = fired.scale();
            for effect in &fired.ability.effects {
                match effect {
                    Effect::DamageShare(share) => mods.damage_share += share * copies,
                    Effect::TakenShare(share) => mods.taken_share += share * copies,
                    Effect::CritChance(chance) => mods.crit_chance += chance * copies,
                    Effect::CritDamage(damage) => mods.crit_damage += damage * copies,
                    Effect::HeadshotShare(share) => mods.headshot_share += share * copies,
                    Effect::BehindShare(share) => mods.behind_share += share * copies,
                    Effect::ArmorPenetration(share) => mods.armor_penetration += share * copies,
                    Effect::BlockStamina(share) => mods.block_stamina += share * copies,
                    Effect::GuardShare(share) => mods.guard_share += share * copies,
                    Effect::ThreatShare(share) => mods.threat_share += share * copies,
                    Effect::CritTaken(damage) => mods.crit_taken += damage * copies,
                    Effect::HitRow(row) => mods.hit_row = Some(*row),
                    Effect::OwnArmor {
                        physical,
                        elemental,
                    } => {
                        mods.own_armor.0 += physical * copies;
                        mods.own_armor.1 += elemental * copies;
                    }
                    _ => {}
                }
            }
        }
        mods
    }

    /// The scale of the armor the holder's hit meets: the share its armor penetration leaves.
    pub(super) fn armor_scale(self) -> f64 {
        (1.0 - self.armor_penetration).max(0.0)
    }

    /// The scale of the stamina the holder's blocked hit takes from the guard.
    pub(super) fn block_stamina_scale(self) -> f64 {
        1.0 + self.block_stamina
    }

    /// The share these abilities add to the holder's hit aimed as `aim`: its head shot and
    /// from-behind shares count only on such a hit. It goes into the additive sum of the hit's
    /// modifiers ([`nw_sim_core::player_hit`]; Observed: retail's attribute threshold abilities
    /// and base damage perks add there, as a crit does).
    pub(super) fn dealt_share_for(self, aim: HitAim) -> f64 {
        let headshot = if aim.headshot {
            self.headshot_share
        } else {
            0.0
        };
        let behind = if aim.behind { self.behind_share } else { 0.0 };
        self.damage_share + headshot + behind
    }

    /// The scale of the stamina a blocked hit takes from the holder's guard.
    pub(super) fn guard_scale(self) -> f64 {
        (1.0 - self.guard_share).max(0.0)
    }

    /// `threat` of the holder's hit with its threat share.
    pub(super) fn threat(self, threat: u64) -> u64 {
        // The threat of a hit of a few thousand points.
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss,
            reason = "a threat of some thousands"
        )]
        {
            (threat as f64 * (1.0 + self.threat_share)).max(0.0).round() as u64
        }
    }

    /// What the abilities a hit taken fires add to the multiple of the holder's armor against it.
    pub(super) const fn own_armor_against(self, elemental: bool) -> f64 {
        if elemental {
            self.own_armor.1
        } else {
            self.own_armor.0
        }
    }

    /// The multiple of a hit on the holder.
    pub(super) fn taken_scale(self) -> f64 {
        (1.0 - self.taken_share).max(0.0)
    }
}

/// The abilities of `held` (ids, a copy per entry) that `event` fires at `now_ms` by `book`,
/// with the effects of each side read from `effects` (holder, other) by `rules`.
pub(super) fn fired<'a>(
    book: &'a PassiveAbilities,
    held: &[&str],
    ready: &PassiveReady,
    event: &PassiveEvent<'_>,
    (rules, effects): (
        &StatusEffectRules,
        (Option<&StatusEffects>, Option<&StatusEffects>),
    ),
    now_ms: u64,
) -> (Vec<Fired<'a>>, Vec<CountStep>) {
    let held_set: HashSet<String> = held.iter().map(|id| id.to_lowercase()).collect();
    let mut copies: HashMap<String, u32> = HashMap::new();
    for id in held {
        *copies.entry(id.to_lowercase()).or_default() += 1;
    }
    // A helper ability comes with the ability it helps.
    let helpers: Vec<(String, u32)> = held_set
        .iter()
        .flat_map(|id| book.helpers_of(id))
        .map(|helper| (helper.id.to_lowercase(), ONE_HELPER))
        .collect();
    for (id, count) in helpers {
        copies.entry(id).or_insert(count);
    }
    let mut ids: Vec<&String> = copies.keys().collect();
    ids.sort();
    let mut steps = Vec::new();
    let target = event.other.as_ref().map_or(NO_OTHER, |other| other.number);
    let fired = ids
        .into_iter()
        .filter_map(|id| {
            let ability = book.get(id)?;
            let asked = ability.fires()
                && event
                    .triggers
                    .iter()
                    .any(|trigger| ability.fired_by(*trigger))
                && ready.ready(&ability.id, now_ms)
                && ability
                    .requires
                    .iter()
                    .all(|required| held_set.contains(&required.to_lowercase()))
                && !ability
                    .forbids
                    .iter()
                    .any(|held| held_set.contains(&held.to_lowercase()));
            if !asked {
                return None;
            }
            let crowd = event.moment.crowds.get(id).copied().unwrap_or_default();
            let met = ability.conditions.iter().all(|condition| match condition {
                Condition::Count(_) => true,
                Condition::Crowd { compare, count } => {
                    compare.holds(f64::from(crowd), f64::from(*count))
                }
                _ => holds(condition, event, book, (rules, effects)),
            });
            // Every count rule counts the hit; the ability fires when each says so.
            let mut counts = Vec::new();
            let mut due = met;
            for (place, condition) in ability.conditions.iter().enumerate() {
                let Condition::Count(rule) = condition else {
                    continue;
                };
                let key = (id.clone(), place);
                if met {
                    let before = ready.counts.get(&key).copied().unwrap_or_default();
                    let after = before.with_hit(*rule, target, &event.moment);
                    due &= after.fires(*rule);
                    counts.push((key, *rule, after));
                } else if matches!(rule, CountRule::InARow { .. }) {
                    steps.push((key, HitCount::default()));
                }
            }
            steps.extend(counts.into_iter().map(|(key, rule, after)| {
                let again = due && !matches!(rule, CountRule::PerAttack { .. });
                let hits = if again { 0 } else { after.hits };
                (key, HitCount { hits, ..after })
            }));
            due.then(|| Fired {
                ability,
                copies: copies[id].min(ability.stack_max),
                times: times(ability, crowd, (rules, effects), event.holder.number),
                potency: PASSIVE_POTENCY,
            })
        })
        .collect();
    (fired, steps)
}

/// What the shares of `ability` are multiplied by, with `crowd` counted near and `effects` held
/// (holder, other).
fn times(
    ability: &PassiveAbility,
    crowd: u32,
    (rules, (holder, other)): (
        &StatusEffectRules,
        (Option<&StatusEffects>, Option<&StatusEffects>),
    ),
    number: u64,
) -> u32 {
    match ability.per {
        None => 1,
        Some(Per::Near(max)) => crowd.min(max),
        Some(Per::Effects { side, stacks, max }) => {
            let held = match side {
                Side::Holder => holder,
                Side::Other => other,
            };
            let count: u32 = ability
                .conditions
                .iter()
                .filter_map(|condition| match condition {
                    Condition::Effects {
                        side: whose,
                        matched,
                        owned,
                        ..
                    } if *whose == side => {
                        let source = owned.then_some(number);
                        held.map(|held| {
                            if stacks {
                                held.stacks_of(rules, matched, source)
                            } else {
                                held.count_of(rules, matched, source)
                            }
                        })
                    }
                    _ => None,
                })
                .sum();
            count.min(max)
        }
    }
}

/// Whether `event` meets `condition`.
fn holds(
    condition: &Condition,
    event: &PassiveEvent<'_>,
    book: &PassiveAbilities,
    (rules, (holder_effects, other_effects)): (
        &StatusEffectRules,
        (Option<&StatusEffects>, Option<&StatusEffects>),
    ),
) -> bool {
    let traits = event.row.and_then(|row| book.hit(row));
    let named = |names: &[String], name: Option<&str>| {
        name.is_some_and(|name| names.iter().any(|entry| entry.eq_ignore_ascii_case(name)))
    };
    let side = |side: Side| match side {
        Side::Holder => (Some(&event.holder), holder_effects),
        Side::Other => (event.other.as_ref(), other_effects),
    };
    match condition {
        Condition::WeaponTag(tag) => event
            .weapon_tags
            .iter()
            .any(|own| own.eq_ignore_ascii_case(tag)),
        Condition::AttackTypes(types) => named(
            types,
            traits.and_then(|traits| traits.attack_type.as_deref()),
        ),
        Condition::NotAttackTypes(types) => !named(
            types,
            traits.and_then(|traits| traits.attack_type.as_deref()),
        ),
        Condition::DamageRows(rows) => event.row.is_some_and(|row| rows.contains(&row.row)),
        Condition::Melee => traits.is_some_and(|traits| !traits.ranged),
        Condition::Ranged => traits.is_some_and(|traits| traits.ranged),
        Condition::DamageTypes(types) => {
            named(
                types,
                traits.and_then(|traits| traits.damage_type.as_deref()),
            ) || named(types, event.moment.converted.as_deref())
        }
        Condition::Elemental(elemental) => traits
            .and_then(|traits| traits.damage_type.as_deref())
            .is_some_and(|own| {
                ELEMENTAL_TYPES
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(own))
                    == *elemental
            }),
        Condition::Vital {
            side: which,
            vital,
            compare,
            share,
        } => {
            let (view, _) = side(*which);
            let value = view.and_then(|view| match vital {
                Vital::Health => Some(view.health),
                Vital::Stamina => view.stamina,
                Vital::Mana => view.mana,
            });
            value.is_some_and(|value| compare.holds(value, *share))
        }
        Condition::Effects {
            side: which,
            matched,
            stacks,
            owned,
        } => {
            let (_, effects) = side(*which);
            let source = owned.then_some(event.holder.number);
            let held = effects.map_or(0, |effects| effects.stacks_of(rules, matched, source));
            stacks.holds(held)
        }
        Condition::LacksEffects(ids) => holder_effects.is_none_or(|effects| {
            effects.stacks_of(rules, &EffectMatch::Ids(ids.clone()), None) == 0
        }),
        Condition::Category {
            side: which,
            category,
        } => {
            let (view, _) = side(*which);
            view.is_some_and(|view| {
                view.categories
                    .iter()
                    .any(|own| own.eq_ignore_ascii_case(category))
            })
        }
        Condition::Distance { compare, metres } => {
            compare.holds(f64::from(event.distance_m), *metres)
        }
        Condition::Reaction => event.dealt,
        Condition::BlockEarly => event.moment.block_early,
        Condition::NotInGameModes(modes) => !modes.iter().any(|mode| {
            (event.mutated && mode.eq_ignore_ascii_case(MUTATION_MODE))
                || event.game_mode.is_some_and(|own| {
                    own.eq_ignore_ascii_case(mode)
                        || own.to_lowercase().starts_with(&mode.to_lowercase())
                })
        }),
        Condition::EquipLoads(loads) => event
            .equip_load
            .is_some_and(|load| named(loads, Some(equip_load_name(load)))),
        Condition::BeingApplied(effects) => event
            .cause
            .applied
            .is_some_and(|effect| effects.contains(&effect)),
        Condition::Performed(abilities) => event
            .cause
            .performed
            .is_some_and(|ability| abilities.contains(&ability)),
        Condition::UsedConsumable(items) => event
            .cause
            .consumable
            .is_some_and(|item| items.contains(&item)),
        Condition::NotUsedConsumable(items) => event
            .cause
            .consumable
            .is_some_and(|item| !items.contains(&item)),
        Condition::Acting { names, for_ms } => event
            .moment
            .acting
            .iter()
            .any(|(own, ran_ms)| ran_ms >= for_ms && named(names, Some(own))),
        Condition::Ended(actions) => event
            .cause
            .ended
            .is_some_and(|action| actions.contains(&action)),
        Condition::Grit(Side::Holder) => event.moment.grit.0,
        Condition::Grit(Side::Other) => event.moment.grit.1,
        Condition::MagicWeapon(wanted) => {
            let magic = event.moment.hand_classes.iter().any(|own| {
                MAGIC_WEAPON_CLASSES
                    .iter()
                    .any(|class| class.eq_ignore_ascii_case(own))
            });
            magic == *wanted
        }
        Condition::Equipment(classes) => event
            .moment
            .hand_classes
            .iter()
            .any(|own| named(classes, Some(own))),
        Condition::AllOnCooldown => event.moment.all_on_cooldown,
        Condition::InCombat(wanted) => event.moment.in_combat == *wanted,
        // [`fired`] reads these two with the ability's own counts.
        Condition::Crowd { .. } | Condition::Count(_) => true,
    }
}

/// The `EquipLoadCategory` name of `load`.
pub(super) const fn equip_load_name(load: EquipLoad) -> &'static str {
    match load {
        EquipLoad::Fast => "Fast",
        EquipLoad::Normal => "Normal",
        EquipLoad::Slow => "Slow",
        EquipLoad::Overburdened => "Overburdened",
    }
}

/// The CRC-32s of the lowercase ability ids of the cooldowns of the player grid's action lists
/// of a weapon of the item classes `classes`: the lists on for it that name a class (a list that
/// names none is on for every weapon, such as the heart rune's).
fn weapon_cooldowns(runner: &CageRunner, classes: &[String]) -> HashSet<u32> {
    runner
        .lists_on(classes)
        .filter(|list| !list.weapon_classes.is_empty())
        .flat_map(|list| list.cooldowns_ms.keys())
        .map(|id| lowercase_crc32(id))
        .collect()
}

/// What a player's side of an event is: its view, its abilities (borrowed from the player and
/// the content), its weapon's tags and its equip load.
struct PlayerFacts<'a> {
    view: SideView,
    abilities: Vec<&'a str>,
    weapon_tags: Vec<String>,
    equip_load: Option<EquipLoad>,
}

impl SimWorld {
    /// The view of player `entity`, its abilities by `content` and its weapon's tags.
    fn player_facts<'a>(
        &'a self,
        entity: Entity,
        content: &'a PlayerContent,
    ) -> Option<PlayerFacts<'a>> {
        let player = self.world.get::<Player>(entity)?;
        let vitals = self.world.get::<Vitals>(entity)?;
        let share = |current: f64, max: f64| if max > 0.0 { current / max } else { 0.0 };
        let view = SideView {
            number: player.number,
            health: share(
                f64::from(vitals.health.current()),
                f64::from(vitals.health.max()),
            ),
            stamina: Some(player.stamina.share()),
            mana: Some(share(
                f64::from(player.abilities.mana.current),
                f64::from(player.abilities.mana.max),
            )),
            categories: vec![PLAYER_CATEGORY.to_owned()],
        };
        let mut abilities = held_abilities(
            (
                &player.masteries,
                player.gear.as_ref(),
                &player.attributes,
                &player.status_effects,
            ),
            content,
        );
        // The effects it holds turn on abilities as well (the flail's
        // `Status_Flail_Slam_Lifesteal_Tracker`, the dodge perks' trackers).
        abilities.extend(
            player
                .status_effects
                .equip_abilities_but(&content.status_effects, |crc| content.afflictions.runs(crc)),
        );
        abilities.extend(content.passive_abilities.built_in());
        let weapon_tags = player
            .gear
            .as_ref()
            .and_then(Gear::main_weapon)
            .and_then(|(item, _)| nw_sim_core::cage_sources::weapon_tags(&self.combat.data, item))
            .unwrap_or_default();
        Some(PlayerFacts {
            view,
            abilities,
            weapon_tags,
            equip_load: player.status_effects.equip_load(),
        })
    }

    /// The view of mob `mob` of this sim.
    fn mob_view(&self, mob: u64) -> Option<SideView> {
        let live = self.mobs.get(mob)?;
        let max = f64::from(live.health.max());
        let categories = self
            .mobs
            .vitals_of(mob)
            .and_then(|vitals| self.content.kill_types.of(vitals))
            .map_or_else(Vec::new, |(_, categories)| {
                categories
                    .iter()
                    .map(|category| category.to_lowercase())
                    .collect()
            });
        Some(SideView {
            number: mob,
            health: if max > 0.0 {
                f64::from(live.health.current()) / max
            } else {
                0.0
            },
            stamina: None,
            mana: None,
            categories,
        })
    }

    /// The player of this sim with entity number `number`.
    fn player_entity(&self, number: u64) -> Option<Entity> {
        self.by_connection.values().copied().find(|entity| {
            self.world
                .get::<Player>(*entity)
                .is_some_and(|player| player.number == number)
        })
    }

    /// The view of the other side `other` of an event: a mob of this sim, or a player.
    fn other_view(&self, other: u64, content: &PlayerContent) -> Option<SideView> {
        if spawn_index(other).is_some() {
            return self.mob_view(other);
        }
        let entity = self.player_entity(other)?;
        self.player_facts(entity, content).map(|facts| facts.view)
    }

    /// The status effects the other side `other` of an event holds.
    fn other_effects(&self, other: u64) -> Option<&StatusEffects> {
        if spawn_index(other).is_some() {
            return self.mob_effects.get(&other);
        }
        let entity = self.player_entity(other)?;
        self.world
            .get::<Player>(entity)
            .map(|player| &player.status_effects)
    }

    /// The distance in the ground plane between player `entity` and the other side `other` of
    /// an event (Inferred: the data's distances are a few metres, as reaches are).
    fn distance_to_other(&self, entity: Entity, other: u64) -> f32 {
        let place = |entity: Entity| {
            self.world
                .get::<Body>(entity)
                .map(|body| body.motion.position())
        };
        let other_at = if spawn_index(other).is_some() {
            self.mobs.get(other).map(|live| live.position)
        } else {
            self.player_entity(other).and_then(place)
        };
        place(entity)
            .zip(other_at)
            .map_or(f32::MAX, |(at, other_at)| at.horizontal_distance(other_at))
    }

    /// What player `entity` does, holds and has around it at `now_ms`, for the abilities `held`
    /// of `content` at an event with the other side `other`.
    fn moment_of(
        &self,
        entity: Entity,
        (held, content): (&[&str], &PlayerContent),
        other: u64,
        now_ms: u64,
    ) -> Moment {
        let Some(player) = self.world.get::<Player>(entity) else {
            return Moment::default();
        };
        let mut moment = Moment {
            grit: (player.grit_on(now_ms), self.other_grit(other, now_ms)),
            in_combat: player.combat.in_combat(),
            block_early: player.abilities.blocks_early(),
            attack_ms: player.attack_started_ms().max(player.passives.used_ms),
            now_ms,
            ..Moment::default()
        };
        let book = &content.passive_abilities;
        let needs: HashSet<String> = held.iter().map(|id| id.to_lowercase()).collect();
        for ability in needs
            .iter()
            .flat_map(|id| book.get(id).into_iter().chain(book.helpers_of(id)))
            .filter(|ability| ability.fires())
        {
            for condition in &ability.conditions {
                match condition {
                    Condition::Acting { .. } if moment.acting.is_empty() => {
                        moment.acting = self.cage_runner.acting(player.slayer.cage_state());
                    }
                    Condition::Equipment(_) | Condition::MagicWeapon(_)
                        if moment.hand_classes.is_empty() =>
                    {
                        moment.hand_classes = self.hand_classes(player);
                    }
                    Condition::AllOnCooldown => {
                        moment.all_on_cooldown = self.all_on_cooldown(player, now_ms);
                    }
                    Condition::Crowd { .. } => {
                        if let Some(crowd) = ability.crowd {
                            let near = self.crowd_near(entity, other, crowd);
                            moment.crowds.insert(ability.id.to_lowercase(), near);
                        }
                    }
                    _ => {}
                }
            }
        }
        moment
    }

    /// The item classes of what `player` has in its hands.
    fn hand_classes(&self, player: &Player) -> Vec<String> {
        player.gear.as_ref().map_or_else(Vec::new, |gear| {
            gear.main_weapon()
                .map(|(item, _)| item)
                .into_iter()
                .chain(gear.off_hand_weapon())
                .flat_map(|item| self.combat.data.weapon_item_classes(item))
                .cloned()
                .collect()
        })
    }

    /// What player `number` changes of the durations of the effects it applies; `None` for a
    /// mob and a player not here.
    pub(super) fn duration_mods_of(&self, number: u64) -> Option<Arc<DurationMods>> {
        let entity = self.player_entity(number)?;
        let player = self.world.get::<Player>(entity)?;
        Some(Arc::clone(&player.status_effects.duration_mods))
    }

    /// What the abilities `held` of player `entity` change of effect durations.
    fn standing_durations(
        &self,
        entity: Entity,
        (held, content): (&[&str], &PlayerContent),
    ) -> DurationMods {
        let mut mods = DurationMods::default();
        let mut copies: HashMap<String, u32> = HashMap::new();
        for id in held {
            *copies.entry(id.to_lowercase()).or_default() += 1;
        }
        let Some(player) = self.world.get::<Player>(entity) else {
            return mods;
        };
        let mut ids: Vec<(&String, &u32)> = copies.iter().collect();
        ids.sort();
        for (id, count) in ids {
            for (own_id, duration) in content.passive_abilities.durations_of(id) {
                let met = duration
                    .requires
                    .iter()
                    .all(|required| copies.contains_key(&required.to_lowercase()))
                    && (duration.equipment.is_empty()
                        || self.hand_classes(player).iter().any(|class| {
                            duration
                                .equipment
                                .iter()
                                .any(|wanted| wanted.eq_ignore_ascii_case(class))
                        }));
                if !met {
                    continue;
                }
                let scale = f64::from((*count).min(duration.stack_max))
                    * self.worn_perk_potency(entity, own_id);
                if let Some((matched, share)) = &duration.own {
                    mods.own
                        .push((matched.clone(), share * scale, duration.given.is_some()));
                }
                if let Some((matched, share)) = &duration.given {
                    mods.given.push((matched.clone(), share * scale));
                }
            }
        }
        mods
    }

    /// Whether the grit of the other side `other` of an event is on at `now_ms`.
    fn other_grit(&self, other: u64, now_ms: u64) -> bool {
        if spawn_index(other).is_some() {
            return self.mobs.grit_on(other, now_ms);
        }
        self.player_entity(other)
            .and_then(|entity| self.world.get::<Player>(entity))
            .is_some_and(|player| player.grit_on(now_ms))
    }

    /// Whether each ability of the weapon in the hand of `player` that a slot holds is on
    /// cooldown at `now_ms`; no slotted ability: no.
    fn all_on_cooldown(&self, player: &Player, now_ms: u64) -> bool {
        let Some((item, _)) = player.gear.as_ref().and_then(Gear::main_weapon) else {
            return false;
        };
        let own = weapon_cooldowns(
            &self.cage_runner,
            self.combat.data.weapon_item_classes(item),
        );
        let slotted: Vec<u32> = (0..nw_messages::MAX_MAPPED_SLOTS)
            .flat_map(|key| player.masteries.mapped_to(key))
            .filter(|ability| own.contains(ability))
            .collect();
        !slotted.is_empty()
            && slotted
                .iter()
                .all(|ability| player.abilities.cools(*ability, now_ms))
    }

    /// How many `crowd` counts for player `entity` at an event with the other side `other`.
    fn crowd_near(&self, entity: Entity, other: u64, crowd: Crowd) -> u32 {
        let place = |entity: Entity| {
            self.world
                .get::<Body>(entity)
                .map(|body| body.motion.position())
        };
        let centre = if crowd.around_other {
            self.mobs
                .get(other)
                .map(|mob| mob.position)
                .or_else(|| self.player_entity(other).and_then(place))
        } else {
            place(entity)
        };
        let Some(centre) = centre else {
            return 0;
        };
        let players = self
            .by_connection
            .values()
            .filter(|near| {
                **near != entity
                    && self
                        .world
                        .get::<Vitals>(**near)
                        .is_some_and(|vitals| !vitals.health.is_dead())
                    && place(**near)
                        .is_some_and(|at| at.horizontal_distance(centre) <= crowd.radius_m)
                    && self.pvp_foes(entity, **near) != crowd.allies
            })
            .count();
        let mobs = if crowd.allies {
            0
        } else {
            self.mobs.living_within(centre, crowd.radius_m)
        };
        // A few dozen bodies.
        u32::try_from(players + mobs).unwrap_or(u32::MAX)
    }

    /// The effects that the hit of player `entity` on `target` (damage row `row`, `triggers`)
    /// puts on it in place of its row's (`DamageTableStatusEffectOverride`); `None`: the row's.
    pub(super) fn hit_effects_override(
        &self,
        entity: Entity,
        target: u64,
        (triggers, row): (&[Trigger], RowKey),
        now_ms: u64,
    ) -> Option<Vec<String>> {
        let content = Arc::clone(&self.content);
        let (fired, _) = self.fired_on_player(
            &content,
            (entity, target),
            (triggers, EventCause::default()),
            (Some(row), true),
            now_ms,
        );
        fired
            .iter()
            .flat_map(|fired| &fired.ability.effects)
            .find_map(|effect| match effect {
                Effect::HitEffects(ids) => Some(ids.clone()),
                _ => None,
            })
    }

    /// The multiple the passives of player `healer` give its heal of `target` at `now_ms`
    /// (`HealScalingValueMultiplier` of the `OnHealed` rows). A heal of itself takes it too
    /// (Inferred from the texts: "all outgoing healing is increased by 20%").
    pub(super) fn heal_share(&self, healer: Entity, target: u64, now_ms: u64) -> f64 {
        let content = Arc::clone(&self.content);
        let (fired, _) = self.fired_on_player(
            &content,
            (healer, target),
            (&[Trigger::Healed], EventCause::default()),
            (None, true),
            now_ms,
        );
        let share: f64 = fired
            .iter()
            .flat_map(|fired| {
                let copies = fired.scale();
                fired
                    .ability
                    .effects
                    .iter()
                    .filter_map(move |effect| match effect {
                        Effect::HealShare(share) => Some(share * copies),
                        _ => None,
                    })
            })
            .sum();
        (1.0 + share).max(0.0)
    }

    /// Runs the rows with no event once a tick: an action of a player that ended since the last
    /// tick fires its [`Trigger::ActionEnded`] rows (a dodge), and each [`Trigger::Held`] row
    /// holds its effects while its conditions hold.
    pub(super) fn tick_held_passives(&mut self, now_ms: u64) {
        let content = Arc::clone(&self.content);
        let book = &content.passive_abilities;
        let entities: Vec<Entity> = self.by_connection.values().copied().collect();
        let mut auras: Vec<(Entity, String)> = Vec::new();
        for entity in entities.iter().copied() {
            let Some(facts) = self.player_facts(entity, &content) else {
                continue;
            };
            let tank_aura = facts
                .abilities
                .iter()
                .any(|id| id.eq_ignore_ascii_case(TANK_AURA_ABILITY));
            let asks = |trigger: Trigger| {
                facts
                    .abilities
                    .iter()
                    .flat_map(|id| book.get(id).into_iter().chain(book.helpers_of(id)))
                    .filter(|ability| ability.fires() && ability.fired_by(trigger))
                    .collect::<Vec<_>>()
            };
            let durations = self.standing_durations(entity, (&facts.abilities, &content));
            let held = asks(Trigger::Held);
            let ending = !asks(Trigger::ActionEnded).is_empty();
            let long_acting = !asks(Trigger::InActionLongEnough).is_empty();
            if let Some(mut player) = self.world.get_mut::<Player>(entity)
                && *player.status_effects.duration_mods != durations
            {
                player.status_effects.duration_mods = Arc::new(durations);
            }
            if long_acting {
                let event = (Trigger::InActionLongEnough, EventCause::default());
                self.run_own_passives(entity, event, now_ms);
            }
            let server_now_ms = self.server_ms;
            if let Some(mut player) = self.world.get_mut::<Player>(entity) {
                let player = &mut *player;
                let shields = player.combat.in_combat() && tank_aura;
                let number = player.number;
                for effect in TANK_AURA_OWN {
                    player.status_effects.hold_while(
                        &content.status_effects,
                        effect,
                        shields,
                        number,
                        server_now_ms,
                    );
                }
                if shields {
                    auras.push((entity, TANK_AURA_SPELL.to_owned()));
                }
            }
            if held.is_empty() && !ending {
                if let Some(mut player) = self.world.get_mut::<Player>(entity) {
                    player.abilities.mana_cost_share = 0.0;
                }
                continue;
            }
            let holding: HashSet<String> = if held.is_empty() {
                HashSet::new()
            } else {
                self.fired_on_player(
                    &content,
                    (entity, NO_OTHER),
                    (&[Trigger::Held], EventCause::default()),
                    (None, false),
                    now_ms,
                )
                .0
                .iter()
                .map(|fired| fired.ability.id.clone())
                .collect()
            };
            auras.extend(
                held.iter()
                    .filter(|ability| holding.contains(&ability.id))
                    .flat_map(|ability| &ability.effects)
                    .filter_map(|effect| match effect {
                        Effect::Aura(spell) => Some((entity, spell.clone())),
                        _ => None,
                    }),
            );
            let server_ms = self.server_ms;
            let mut ended = Vec::new();
            if let Some(mut player) = self.world.get_mut::<Player>(entity) {
                let player = &mut *player;
                let number = player.number;
                // A share of a cost: f32 holds it.
                player.abilities.mana_cost_share = held
                    .iter()
                    .filter(|ability| holding.contains(&ability.id))
                    .flat_map(|ability| &ability.effects)
                    .filter_map(|effect| match effect {
                        Effect::ManaCost(share) => Some(*share as f32),
                        _ => None,
                    })
                    .sum();
                for ability in held {
                    let on = holding.contains(&ability.id);
                    for effect in &ability.effects {
                        let Effect::Apply {
                            side: Side::Holder,
                            ids,
                        } = effect
                        else {
                            continue;
                        };
                        for id in ids {
                            player.status_effects.hold_while(
                                &content.status_effects,
                                id,
                                on,
                                number,
                                server_ms,
                            );
                        }
                    }
                    if on {
                        player.passives.fired(ability, now_ms);
                    }
                }
                if ending {
                    let acting: Vec<String> = self
                        .cage_runner
                        .running_names(player.slayer.cage_state())
                        .into_iter()
                        .map(str::to_lowercase)
                        .collect();
                    ended = std::mem::replace(&mut player.passives.acting, acting);
                    ended.retain(|action| !player.passives.acting.contains(action));
                }
            }
            for action in ended {
                let cause = EventCause {
                    ended: Some(lowercase_crc32(&action)),
                    ..EventCause::default()
                };
                self.run_own_passives(entity, (Trigger::ActionEnded, cause), now_ms);
            }
        }
        self.hold_auras(&entities, &auras);
    }

    /// Each of `players` holds the effects of the `auras` (holder, spell) of its group, its own
    /// among them, and loses those of the auras that ended. A dead holder has none, and a player at
    /// death's door takes none (`RemoveOnDeathsDoor`).
    pub(super) fn hold_auras(&mut self, players: &[Entity], auras: &[(Entity, String)]) {
        let data = Arc::clone(&self.combat.data);
        let content = Arc::clone(&self.content);
        let mut in_auras: HashMap<Entity, HashMap<String, u64>> = HashMap::new();
        for (holder, spell) in auras {
            let tank = spell == TANK_AURA_SPELL;
            let place = |entity: Entity| {
                self.world
                    .get::<Body>(entity)
                    .map(|body| body.motion.position())
            };
            let near = |entity: Entity| {
                !tank
                    || entity != *holder
                        && place(entity)
                            .zip(place(*holder))
                            .is_some_and(|(one, other)| {
                                one.horizontal_distance(other) <= TANK_AURA_RADIUS_M
                            })
            };
            let Some(spell) = data.spell_by_id(spell) else {
                continue;
            };
            let living = |entity: Entity| {
                self.world
                    .get::<Vitals>(entity)
                    .is_some_and(|vitals| !vitals.health.is_dead())
            };
            let Some(number) = self
                .world
                .get::<Player>(*holder)
                .filter(|_| living(*holder))
                .map(|player| player.number)
            else {
                continue;
            };
            // Client data: the three other spells have the `TargetTypes` `GroupNoRange`, so their
            // `Radius` does not count.
            let inside: Vec<Entity> = players
                .iter()
                .copied()
                .filter(|player| {
                    living(*player) && self.group_mates(*holder, *player) && near(*player)
                })
                .collect();
            for player in inside {
                let own = in_auras.entry(player).or_default();
                for effect in &spell.row.status_effects {
                    own.entry(effect.clone()).or_insert(number);
                }
            }
        }
        let server_ms = self.server_ms;
        for entity in players {
            let mut stands_in = in_auras.remove(entity).unwrap_or_default();
            if self
                .world
                .get::<Vitals>(*entity)
                .is_none_or(|vitals| vitals.downed())
            {
                stands_in.clear();
            }
            let Some(mut player) = self.world.get_mut::<Player>(*entity) else {
                continue;
            };
            if stands_in.is_empty() && player.passives.auras.is_empty() {
                continue;
            }
            let player = &mut *player;
            let rules = &content.status_effects;
            for left in &player.passives.auras {
                if !stands_in.contains_key(left) {
                    player
                        .status_effects
                        .hold_while(rules, left, false, 0, server_ms);
                }
            }
            for (effect, source) in &stands_in {
                player
                    .status_effects
                    .hold_while(rules, effect, true, *source, server_ms);
            }
            player.passives.auras = stands_in.into_keys().collect();
        }
    }

    /// The abilities of player `entity` that `triggers` of a hit between it and the other side
    /// `mob` (a mob, or a player in PvP; of damage row `row`; `dealt` whether it dealt damage)
    /// fire at `now_ms`, by `content`.
    fn fired_on_player<'a>(
        &self,
        content: &'a PlayerContent,
        (entity, mob): (Entity, u64),
        (triggers, cause): (&[Trigger], EventCause),
        (row, dealt): (Option<RowKey>, bool),
        now_ms: u64,
    ) -> (Vec<Fired<'a>>, Vec<CountStep>) {
        let Some(facts) = self.player_facts(entity, content) else {
            return Default::default();
        };
        if facts.abilities.is_empty() {
            return Default::default();
        }
        let other = self.other_view(mob, content);
        let Some(player) = self.world.get::<Player>(entity) else {
            return Default::default();
        };
        let mut moment = self.moment_of(entity, (&facts.abilities, content), mob, now_ms);
        if row.is_some() && triggers.contains(&Trigger::Hit) {
            moment.converted = self
                .weapon_conversion(entity)
                .map(|conversion| conversion.damage_type);
        }
        let event = PassiveEvent {
            triggers,
            row,
            dealt,
            distance_m: self.distance_to_other(entity, mob),
            holder: facts.view,
            other,
            weapon_tags: &facts.weapon_tags,
            equip_load: facts.equip_load,
            game_mode: self.instance_run.as_ref().map(|run| run.game_mode()),
            mutated: self.instance_mutation().is_some(),
            cause,
            moment,
        };
        let (mut fired, steps) = fired(
            &content.passive_abilities,
            &facts.abilities,
            &player.passives,
            &event,
            (
                &content.status_effects,
                (Some(&player.status_effects), self.other_effects(mob)),
            ),
            now_ms,
        );
        for fired in &mut fired {
            fired.potency = self.worn_perk_potency(entity, &fired.ability.id);
        }
        (fired, steps)
    }

    /// What the passives of player `entity` change in its hit on mob `mob` (damage row `row`)
    /// before it lands at `now_ms`.
    pub(super) fn passive_hit_mods(
        &self,
        entity: Entity,
        mob: u64,
        triggers: &[Trigger],
        row: Option<RowKey>,
        now_ms: u64,
    ) -> HitMods {
        let content = Arc::clone(&self.content);
        let (fired, _) = self.fired_on_player(
            &content,
            (entity, mob),
            (triggers, EventCause::default()),
            (row, true),
            now_ms,
        );
        HitMods::of(&fired)
    }

    /// The health that the abilities of player `entity` which the fatal hit of `other` fires keep
    /// ([`Effect::SurviveWith`]); `None` when none fires.
    pub(super) fn fatal_hit_keeps(&self, entity: Entity, other: u64, now_ms: u64) -> Option<u32> {
        let content = Arc::clone(&self.content);
        let (fired, _) = self.fired_on_player(
            &content,
            (entity, other),
            (&[Trigger::FatalHit], EventCause::default()),
            (None, true),
            now_ms,
        );
        fired
            .iter()
            .flat_map(|fired| &fired.ability.effects)
            .filter_map(|effect| match effect {
                Effect::SurviveWith(health) => Some(*health),
                _ => None,
            })
            .max()
    }

    /// The status effects that the `OnProjPassedThrough` abilities of player `entity` put on
    /// player `friend` when its shot of damage row `row` meets it.
    pub(super) fn passed_through_effects(
        &self,
        entity: Entity,
        (friend, row): (u64, RowKey),
        now_ms: u64,
    ) -> Vec<String> {
        let content = Arc::clone(&self.content);
        let (fired, _) = self.fired_on_player(
            &content,
            (entity, friend),
            (&[Trigger::PassedThrough], EventCause::default()),
            (Some(row), false),
            now_ms,
        );
        fired
            .iter()
            .flat_map(|fired| &fired.ability.effects)
            .filter_map(|effect| match effect {
                Effect::Apply {
                    side: Side::Other,
                    ids,
                } => Some(ids),
                _ => None,
            })
            .flatten()
            .cloned()
            .collect()
    }

    /// The potency of the effects that passive `ability` of player `entity` applies
    /// ([`perk_potency`] of its worn perks).
    fn worn_perk_potency(&self, entity: Entity, ability: &str) -> f64 {
        self.world
            .get::<Player>(entity)
            .and_then(|player| player.gear.as_ref())
            .map_or(PASSIVE_POTENCY, |gear| {
                perk_potency(&self.content.perk_effects, &gear.worn_perks(), ability)
            })
    }

    /// The status effects of `other`, the other side of a passive's event: a mob of this sim, or
    /// a player.
    fn other_effects_mut(&mut self, other: u64) -> Option<&mut StatusEffects> {
        if spawn_index(other).is_some() {
            self.mobs
                .get(other)
                .is_some()
                .then(|| self.mob_effects.entry(other).or_default())
        } else {
            self.player_entity(other)
                .and_then(|entity| self.world.get_mut::<Player>(entity))
                .map(|player| &mut player.into_inner().status_effects)
        }
    }

    /// Runs the passives of player `entity` that `triggers` of a landed hit between it and mob
    /// `mob` fire at `now_ms`: the hit was of damage row `row` and dealt `amount` (0: none). Their
    /// effects other than the hit's changes run, and their cooldowns start.
    pub(super) fn run_passives(
        &mut self,
        (entity, mob): (Entity, u64),
        triggers: &[Trigger],
        (row, amount): (Option<RowKey>, u32),
        now_ms: u64,
    ) {
        self.run_caused_passives(
            (entity, mob),
            (triggers, EventCause::default()),
            (row, amount),
            now_ms,
        );
    }

    /// As [`SimWorld::run_passives`], for an event that applied or used `cause`.
    fn run_caused_passives(
        &mut self,
        (entity, mob): (Entity, u64),
        (triggers, cause): (&[Trigger], EventCause),
        (row, amount): (Option<RowKey>, u32),
        now_ms: u64,
    ) {
        let content = Arc::clone(&self.content);
        let (fired, steps) = self.fired_on_player(
            &content,
            (entity, mob),
            (triggers, cause),
            (row, amount > 0),
            now_ms,
        );
        if !steps.is_empty()
            && let Some(mut player) = self.world.get_mut::<Player>(entity)
        {
            player.passives.counted(steps);
        }
        if fired.is_empty() {
            return;
        }
        let rules = &content.status_effects;
        let server_ms = self.server_ms;
        let data = Arc::clone(&self.combat.data);
        let weapon_cooldowns = self
            .world
            .get::<Player>(entity)
            .and_then(|player| {
                player
                    .gear
                    .as_ref()
                    .and_then(Gear::main_weapon)
                    .map(|(item, _)| {
                        weapon_cooldowns(&self.cage_runner, data.weapon_item_classes(item))
                    })
            })
            .unwrap_or_default();
        let Some(number) = self.world.get::<Player>(entity).map(|player| player.number) else {
            return;
        };
        let by_holder = triggers.iter().any(|trigger| trigger.by_holder());
        let mut knockback_m = 0.0;
        for fired in &fired {
            let ability = fired.ability;
            // What a bleed or a burn it applies takes its share of.
            let hit_base = if ability.weapon_based {
                self.spell_damage_base(entity)
            } else {
                f64::from(amount)
            };
            let copies_f = f64::from(fired.copies) * fired.potency;
            let potency = fired.potency;
            for effect in &ability.effects {
                match effect {
                    Effect::Knockback(metres) => {
                        if by_holder {
                            knockback_m += metres * copies_f;
                        }
                    }
                    Effect::Apply {
                        side: Side::Holder,
                        ids,
                    } => {
                        let given = self.duration_mods_of(number);
                        if let Some(mut player) = self.world.get_mut::<Player>(entity) {
                            player.status_effects.applied_by(given);
                            for id in ids {
                                player
                                    .status_effects
                                    .add_by_id(rules, id, potency, number, server_ms);
                            }
                            player.status_effects.applied_by(None);
                        }
                    }
                    Effect::Apply {
                        side: Side::Other,
                        ids,
                    } if triggers == [Trigger::PassedThrough] => {
                        // On a friend: heals of the weapon's base, as those of a spell.
                        if let Some(friend) = self.player_entity(mob) {
                            let amount = self.spell_heal_base(entity);
                            self.spell_effects_on_player(friend, ids, (number, amount), false);
                        }
                    }
                    Effect::Apply {
                        side: Side::Other,
                        ids,
                    } => {
                        let given = self.duration_mods_of(number);
                        if let Some(effects) = self.other_effects_mut(mob) {
                            effects.applied_by(given);
                            for id in ids {
                                effects.add_by_passive(
                                    rules,
                                    id,
                                    (number, hit_base, potency),
                                    server_ms,
                                );
                            }
                            effects.applied_by(None);
                        }
                    }
                    Effect::LengthenOther { matched, seconds } => {
                        if let Some(effects) = self.other_effects_mut(mob) {
                            effects.lengthen(
                                rules,
                                matched,
                                seconds_ms((seconds * copies_f) as f32),
                                server_ms,
                            );
                        }
                    }
                    Effect::RemoveOwn(ids) => {
                        if let Some(mut player) = self.world.get_mut::<Player>(entity) {
                            for id in ids {
                                player.status_effects.remove(lowercase_crc32(id));
                            }
                        }
                    }
                    Effect::Consume { ids, share } => {
                        if let Some(effects) = self.other_effects_mut(mob) {
                            effects.consume(rules, ids, *share, server_ms);
                        }
                    }
                    Effect::Transfer { categories, count } => {
                        let moved = self
                            .world
                            .get_mut::<Player>(entity)
                            .map_or_else(Vec::new, |mut player| {
                                player.status_effects.take_out(rules, categories, *count)
                            });
                        if let Some(effects) = self.other_effects_mut(mob) {
                            for held in moved {
                                effects.take_in(rules, held, number, server_ms);
                            }
                        }
                    }
                    Effect::LifeSteal(share) => {
                        let healing = self
                            .world
                            .get::<Player>(entity)
                            .map_or(1.0, |player| player.status_effects.lifesteal_scale(rules));
                        if let Some(mut vitals) = self.world.get_mut::<Vitals>(entity)
                            && !vitals.health.is_dead()
                        {
                            // A share of a hit of a few thousand points.
                            let healed =
                                (f64::from(amount) * share * copies_f * healing).round() as u32;
                            vitals.health.heal(healed);
                        }
                    }
                    Effect::ManaShare(share) => {
                        if let Some(mut player) = self.world.get_mut::<Player>(entity) {
                            let max = player.abilities.mana.max;
                            // A share of a mana max of about a hundred.
                            player.abilities.mana.add(max * (share * copies_f) as f32);
                        }
                    }
                    Effect::Stamina(points) => {
                        if let Some(mut player) = self.world.get_mut::<Player>(entity) {
                            // A few dozen stamina points.
                            player.stamina.gain((points * copies_f) as f32);
                        }
                    }
                    Effect::Cooldown { scope, seconds } => {
                        if let Some(mut player) = self.world.get_mut::<Player>(entity) {
                            let cut = |ability: u32| match scope {
                                CooldownScope::Ability(id) => ability == lowercase_crc32(id),
                                CooldownScope::ActiveWeapon => weapon_cooldowns.contains(&ability),
                                CooldownScope::AllExcept(id) => {
                                    weapon_cooldowns.contains(&ability)
                                        && ability != lowercase_crc32(id)
                                }
                                CooldownScope::All => true,
                            };
                            let table_ms = |ability: u32| self.cage_runner.cooldown_ms_of(ability);
                            player.abilities.cut_cooldowns(
                                (cut, table_ms),
                                seconds * copies_f,
                                (now_ms, server_ms),
                            );
                        }
                    }
                    Effect::CastSpell(id) => {
                        // A spell cast by id has no projectile, so its area gives its hits
                        // later ([`SimWorld::tick_spell_areas`]) and the cast returns none.
                        if let Some(spell) = data.spell_by_id(id) {
                            self.cast_ability_spell(
                                entity,
                                &ability.id,
                                &spell.row,
                                CastKind::Plain,
                                now_ms,
                            );
                        }
                    }
                    Effect::Lengthen {
                        side,
                        matched,
                        share,
                        owned,
                    } => {
                        let change = (share * copies_f, owned.then_some(number));
                        match side {
                            Side::Holder => {
                                if let Some(mut player) = self.world.get_mut::<Player>(entity) {
                                    player
                                        .status_effects
                                        .lengthen_share(rules, matched, change, server_ms);
                                }
                            }
                            Side::Other => {
                                if let Some(effects) = self.other_effects_mut(mob) {
                                    effects.lengthen_share(rules, matched, change, server_ms);
                                }
                            }
                        }
                    }
                    Effect::Cleanse {
                        side,
                        categories,
                        count,
                    } => match side {
                        Side::Holder => {
                            if let Some(mut player) = self.world.get_mut::<Player>(entity) {
                                player.status_effects.cleanse(rules, categories, *count);
                            }
                        }
                        Side::Other => {
                            if let Some(effects) = self.other_effects_mut(mob) {
                                effects.cleanse(rules, categories, *count);
                            }
                        }
                    },
                    Effect::DamageShare(_)
                    | Effect::TakenShare(_)
                    | Effect::CritChance(_)
                    | Effect::CritDamage(_)
                    | Effect::HeadshotShare(_)
                    | Effect::BehindShare(_)
                    | Effect::ArmorPenetration(_)
                    | Effect::BlockStamina(_)
                    | Effect::GuardShare(_)
                    | Effect::ThreatShare(_)
                    | Effect::CritTaken(_)
                    | Effect::HitRow(_)
                    | Effect::OwnArmor { .. }
                    | Effect::HitEffects(_)
                    | Effect::SurviveWith(_)
                    | Effect::ManaCost(_)
                    | Effect::Aura(_)
                    | Effect::HealShare(_) => {}
                }
            }
            if let Some(mut player) = self.world.get_mut::<Player>(entity) {
                player.passives.fired(ability, now_ms);
            }
        }
        if knockback_m > 0.0 && spawn_index(mob).is_some() {
            self.knock_back_mob(entity, mob, knockback_m);
        }
    }

    /// The abilities that the status effects mob `mob` holds equip (`EquipAbility`) and that
    /// the hit of player `attacker` (damage row `row`; `dealt` whether it dealt damage) fires as
    /// a hit the mob took (`OnHitTaken`) at `now_ms`, by `content`. Client data (build
    /// 25810808): `VoidGauntlet_EssenceRupture` equips `VoidGauntlet_EssenceRupture_HealAttacker`
    /// (`OnHitTaken`, `OtherApplyStatusEffect` `VoidGauntlet_EssenceRupture_Heal`): each hit on
    /// the ruptured mob heals its attacker.
    fn fired_on_mob<'a>(
        &self,
        content: &'a PlayerContent,
        (mob, attacker): (u64, Entity),
        (row, dealt): (Option<RowKey>, bool),
        now_ms: u64,
    ) -> Vec<Fired<'a>> {
        let Some(effects) = self.mob_effects.get(&mob) else {
            return Vec::new();
        };
        let held = effects.equip_abilities(&content.status_effects);
        if held.is_empty() {
            return Vec::new();
        }
        let (Some(holder), Some(player)) = (self.mob_view(mob), self.world.get::<Player>(attacker))
        else {
            return Vec::new();
        };
        let event = PassiveEvent {
            triggers: &[Trigger::HitTaken],
            row,
            dealt,
            distance_m: self.distance_to_other(attacker, mob),
            holder,
            other: self.player_facts(attacker, content).map(|facts| facts.view),
            weapon_tags: &[],
            equip_load: None,
            game_mode: self.instance_run.as_ref().map(|run| run.game_mode()),
            mutated: self.instance_mutation().is_some(),
            cause: EventCause::default(),
            moment: Moment::default(),
        };
        let unfired = PassiveReady::default();
        fired(
            &content.passive_abilities,
            &held,
            self.mob_passives.get(&mob).unwrap_or(&unfired),
            &event,
            (
                &content.status_effects,
                (Some(effects), Some(&player.status_effects)),
            ),
            now_ms,
        )
        .0
    }

    /// The share of the hit of player `attacker` (damage row `row`) on mob `mob` at `now_ms`
    /// that the abilities of the mob's effects let through ([`Self::fired_on_mob`]).
    pub(super) fn mob_taken_scale(
        &self,
        (mob, attacker): (u64, Entity),
        row: Option<RowKey>,
        now_ms: u64,
    ) -> f64 {
        let content = Arc::clone(&self.content);
        HitMods::of(&self.fired_on_mob(&content, (mob, attacker), (row, true), now_ms))
            .taken_scale()
    }

    /// Runs the abilities of the effects mob `mob` holds that the landed hit of player
    /// `attacker` (damage row `row`, `amount` dealt) fires at `now_ms` ([`Self::fired_on_mob`]):
    /// their effects on the mob and on the attacker (an effect on the attacker takes `amount`
    /// as its hit: the heal of `HealthModifierDamageBased`), the mob effects they end, and
    /// their cooldowns. Their hit changes ran before the hit ([`Self::mob_taken_scale`]).
    pub(super) fn run_mob_hit_taken(
        &mut self,
        (mob, attacker): (u64, Entity),
        (row, amount): (Option<RowKey>, u32),
        now_ms: u64,
    ) {
        let content = Arc::clone(&self.content);
        let fired = self.fired_on_mob(&content, (mob, attacker), (row, amount > 0), now_ms);
        let Some(number) = self
            .world
            .get::<Player>(attacker)
            .map(|player| player.number)
        else {
            return;
        };
        let rules = &content.status_effects;
        let server_ms = self.server_ms;
        let data = Arc::clone(&self.combat.data);
        let hit = (number, f64::from(amount));
        for Fired { ability, .. } in &fired {
            for effect in &ability.effects {
                match effect {
                    Effect::Apply {
                        side: Side::Holder,
                        ids,
                    } => {
                        let effects = self.mob_effects.entry(mob).or_default();
                        for id in ids {
                            effects.add_by_id(rules, id, PASSIVE_POTENCY, mob, server_ms);
                        }
                    }
                    Effect::Apply {
                        side: Side::Other,
                        ids,
                    } => {
                        if let Some(mut player) = self.world.get_mut::<Player>(attacker) {
                            for id in ids {
                                player.status_effects.add_by_hit(rules, id, hit, server_ms);
                            }
                        }
                    }
                    Effect::LengthenOther { matched, seconds } => {
                        if let Some(mut player) = self.world.get_mut::<Player>(attacker) {
                            player.status_effects.lengthen(
                                rules,
                                matched,
                                seconds_ms(*seconds as f32),
                                server_ms,
                            );
                        }
                    }
                    Effect::RemoveOwn(ids) => {
                        if let Some(effects) = self.mob_effects.get_mut(&mob) {
                            for id in ids {
                                effects.remove(lowercase_crc32(id));
                            }
                        }
                    }
                    Effect::CastSpell(id) => {
                        if let Some(spell) = data.spell_by_id(id)
                            && let Some(at) = self.mobs.get(mob).map(|state| state.position)
                        {
                            self.cast_mob_spell(mob, spell, None, (at, now_ms));
                        }
                    }
                    // A mob holds no mana, stamina or cooldowns of the player tables, and a mob's
                    // knockback of its attacker is not run (module text); the hit changes ran
                    // before the hit.
                    Effect::Knockback(_)
                    | Effect::LifeSteal(_)
                    | Effect::ManaShare(_)
                    | Effect::Stamina(_)
                    | Effect::Cooldown { .. }
                    | Effect::DamageShare(_)
                    | Effect::TakenShare(_)
                    | Effect::CritChance(_)
                    | Effect::CritDamage(_)
                    | Effect::HeadshotShare(_)
                    | Effect::BehindShare(_)
                    | Effect::ArmorPenetration(_)
                    | Effect::BlockStamina(_)
                    | Effect::GuardShare(_)
                    | Effect::ThreatShare(_)
                    | Effect::CritTaken(_)
                    | Effect::HitRow(_)
                    | Effect::OwnArmor { .. }
                    | Effect::HitEffects(_)
                    | Effect::SurviveWith(_)
                    | Effect::ManaCost(_)
                    | Effect::Aura(_)
                    | Effect::HealShare(_)
                    // No effect a player puts on a mob equips a row of these two.
                    | Effect::Lengthen { .. }
                    | Effect::Consume { .. }
                    | Effect::Transfer { .. }
                    | Effect::Cleanse { .. } => {}
                }
            }
            self.mob_passives
                .entry(mob)
                .or_default()
                .fired(ability, now_ms);
        }
    }

    /// Runs the passives of player `entity` that `trigger`, an event of its own with no other
    /// side, fires at `now_ms`: a consumable's use (`OnUsedConsumable`), a weapon swap
    /// (`OnWeaponSwap`), a gather's end (`OnGatheringComplete`), a credited kill
    /// (`OnContributedKill`, [`SimWorld::reward_kill`]).
    pub(super) fn run_own_passives(
        &mut self,
        entity: Entity,
        (trigger, cause): (Trigger, EventCause),
        now_ms: u64,
    ) {
        self.run_caused_passives((entity, NO_OTHER), (&[trigger], cause), (None, 0), now_ms);
    }

    /// The use or the end of ability `ability` (CRC-32 of the lowercase id) by player `entity`
    /// at `now_ms` fires its passives of `trigger` (`AbilityTrigger` `OnPerform`,
    /// `AfterPerform`) whose `AbilityList` holds it (or that name none).
    ///
    /// Observed (own status effect maps and ability key presses of 1,220 retail ledgers,
    /// 2026-11-29): the `OnPerform` effects came soon after the press: `Status_SkillPerk_Rapier_
    /// Evade` a median 180 ms (66 times, p90 331 ms), `Status_SkillPerk_Rapier_Flurry_DmgRed`
    /// 202 ms (30), `VoidGauntlet_VoidBlade_Fortify` 220 ms, `Blunderbuss_ClawShot_Mod1`
    /// 443 ms; the `AfterPerform` effect `Status_Perk_Musket_Traps_Haste` later, a median
    /// 1,367 ms (153 times, p10 783, p90 1,517 ms). Inferred: `AfterPerform` is the end of the
    /// ability's action ([`super::abilities::AbilityEvent::Ended`]).
    pub(super) fn performed_passives(
        &mut self,
        entity: Entity,
        (trigger, ability): (Trigger, u32),
        now_ms: u64,
    ) {
        let cause = EventCause {
            performed: Some(ability),
            ..EventCause::default()
        };
        if trigger == Trigger::Performed
            && let Some(mut player) = self.world.get_mut::<Player>(entity)
        {
            player.passives.used_ms = now_ms;
        }
        self.run_own_passives(entity, (trigger, cause), now_ms);
    }

    /// The heal of `healed` points that player `healer` gave player `target` at `now_ms` fires
    /// the healer's `OnHealed` passives, the target being the other side. Observed
    /// (`general-other-01`, findings 2026-10-31 ability use wire): retail sent the healer a
    /// 4298 `OnHealed` 70 to 95 ms after each tick of its Sacred Ground heal, and no 4298 of
    /// 8,991 in 14 ledgers named the player it went to; Inferred: the rows fire at the same
    /// event, for a heal of another player only.
    pub(super) fn healed_passives(
        &mut self,
        (healer, target): (u64, u64),
        healed: u32,
        now_ms: u64,
    ) {
        if healer == target || healed == 0 {
            return;
        }
        let Some(entity) = self.player_entity(healer) else {
            return;
        };
        self.run_passives((entity, target), &[Trigger::Healed], (None, healed), now_ms);
    }

    /// Runs the passives of the players whose status effects were applied since the last call
    /// (`OnStatusEffectApplied`), one event per application, with the effects held after it.
    /// Observed (heavy hold study 2026-11-29, own status effect maps of 1,220 retail ledgers):
    /// `Passive_Greatsword_Off_4` (`StatusEffectBeingApplied` `Greatsword_Stance_Offense`)
    /// added `Greatsword_Passive_NextHitCrit` a median 52 ms after the stance (3,461 times,
    /// p90 230 ms), `Passive_Greatsword_Def_4` `Greatsword_Passive_NextHitReduce` 50 ms after
    /// `Greatsword_Stance_Defense` (1,293). An effect a passive applies here fires the next
    /// call's events.
    pub(super) fn run_applied_passives(&mut self, now_ms: u64) {
        let content = Arc::clone(&self.content);
        let mut query = self.world.query::<(Entity, &mut Player)>();
        let applied: Vec<(Entity, Vec<u32>)> = query
            .iter_mut(&mut self.world)
            .map(|(entity, mut player)| {
                let applied = player.status_effects.take_applied();
                let given: f64 = applied
                    .iter()
                    .map(|crc| {
                        player
                            .status_effects
                            .mana_at_once(&content.status_effects, *crc)
                    })
                    .sum();
                if given != 0.0 {
                    // Mana points of a few dozen.
                    player.abilities.mana.add(given as f32);
                }
                (entity, applied)
            })
            .filter(|(_, applied)| !applied.is_empty())
            .collect();
        for (entity, effects) in applied {
            for effect in effects {
                let cause = EventCause {
                    applied: Some(effect),
                    ..EventCause::default()
                };
                self.run_own_passives(entity, (Trigger::StatusEffectApplied, cause), now_ms);
            }
        }
    }

    /// Mob `mob` goes `metres` back from player `entity`, stopped by the first wall on its way
    /// ([`crate::mobs::Mobs::knock_back`]).
    fn knock_back_mob(&mut self, entity: Entity, mob: u64, metres: f64) {
        let Some(from) = self
            .world
            .get::<Body>(entity)
            .map(|body| body.motion.position())
        else {
            return;
        };
        // A knockback of a few metres.
        #[allow(
            clippy::cast_possible_truncation,
            reason = "a knockback of a few metres"
        )]
        let landed = self
            .mobs
            .knock_back(mob, from, metres as f32, &*self.mob_ground);
        tracing::debug!(mob, metres, ?landed, "mob knocked back");
    }
}

#[cfg(test)]
pub(super) mod tests {
    use nw_content::generated::AbilityData;

    use super::*;

    const NOW: u64 = 10_000;
    const EXECUTE: &str = "Passive_Test_Execute";
    const PARENT: &str = "Passive_Test_Parent";
    const HELPER: &str = "Passive_Test_Parent_Helper";
    const KILL: &str = "Passive_Test_OnKill";

    fn row(fields: serde_json::Value) -> AbilityData {
        serde_json::from_value(fields).expect("row")
    }

    /// An execute (more damage on a target below 30 %, stackable twice, a 2 s cooldown), a
    /// parent and its helper, and a kill passive that needs the parent.
    fn book() -> PassiveAbilities {
        let rows = [
            row(serde_json::json!({
                "ability_id": EXECUTE,
                "on_hit": true,
                "base_damage": 0.1,
                "target_comparison_type": "LessThan",
                "target_health_percent": 30,
                "is_stackable_ability": true,
                "is_stackable_max": 2,
                "activation_cooldown": 2.0
            })),
            row(serde_json::json!({
                "ability_id": PARENT,
                "on_hit_taken": true,
                "stamina": 5
            })),
            row(serde_json::json!({
                "ability_id": HELPER,
                "on_hit_taken": true,
                "required_equipped_ability_id": PARENT,
                "mana": 0.05
            })),
            row(serde_json::json!({
                "ability_id": KILL,
                "on_kill": true,
                "required_ability_id": PARENT,
                "dmg_pct_to_health": 0.1
            })),
        ];
        PassiveAbilities::build(&rows, [])
    }

    fn side(number: u64, health: f64) -> SideView {
        SideView {
            number,
            health,
            stamina: Some(1.0),
            mana: Some(1.0),
            categories: Vec::new(),
        }
    }

    fn event(triggers: &[Trigger], other_health: f64) -> PassiveEvent<'_> {
        PassiveEvent {
            triggers,
            row: None,
            dealt: true,
            distance_m: 1.0,
            holder: side(1, 1.0),
            other: Some(side(2, other_health)),
            weapon_tags: &[],
            equip_load: None,
            game_mode: None,
            mutated: false,
            cause: EventCause::default(),
            moment: Moment::default(),
        }
    }

    fn fired_ids(
        book: &PassiveAbilities,
        held: &[&str],
        ready: &PassiveReady,
        event: &PassiveEvent<'_>,
    ) -> Vec<(String, u32)> {
        fired(
            book,
            held,
            ready,
            event,
            (&StatusEffectRules::default(), (None, None)),
            NOW,
        )
        .0
        .into_iter()
        .map(|fired| (fired.ability.id.clone(), fired.copies))
        .collect()
    }

    /// `PerkID_Weapon_Melee_ChargedHeavy_Rend` (build 25810808, `ScalingPerGearScore`
    /// `0.005,550:0.00`) on an item of gear score 500: its ability's effects take potency 3; an
    /// ability no worn perk turns on keeps potency 1.
    #[test]
    fn a_perk_ability_s_effects_take_the_worn_perk_s_potency() {
        use nw_content::perk_effects::PerkAbility;
        const PERK: &str = "PerkID_Weapon_Melee_ChargedHeavy_Rend";
        const ABILITY: &str = "Global_Weapon_Melee_ChargedHeavy_Rend";
        const GEAR_SCORE: u32 = 500;
        let perks = PerkEffects::build([]).with_abilities(std::collections::HashMap::from([(
            PERK.to_lowercase(),
            PerkAbility::new(ABILITY, Some("0.005,550:0.00")),
        )]));
        let worn = [(PERK, GEAR_SCORE), ("PerkID_Other", GEAR_SCORE)];
        let potency = 1.0 + 0.005 * f64::from(GEAR_SCORE - 100);
        assert!((perk_potency(&perks, &worn, ABILITY) - potency).abs() < 1e-9);
        assert!((perk_potency(&perks, &[], ABILITY) - PASSIVE_POTENCY).abs() < 1e-12);
        assert!((perk_potency(&perks, &worn, EXECUTE) - PASSIVE_POTENCY).abs() < 1e-12);
    }

    #[test]
    fn a_hit_fires_the_held_ability_whose_condition_holds_with_its_copies_capped() {
        let book = book();
        let ready = PassiveReady::default();
        let held = [EXECUTE, EXECUTE, EXECUTE];
        assert!(
            fired_ids(&book, &held, &ready, &event(&[Trigger::Hit], 0.5)).is_empty(),
            "a target above 30 %"
        );
        assert_eq!(
            fired_ids(&book, &held, &ready, &event(&[Trigger::Hit], 0.2)),
            [(EXECUTE.to_owned(), 2)],
            "three copies, at most two count"
        );
        assert!(
            fired_ids(&book, &[], &ready, &event(&[Trigger::Hit], 0.2)).is_empty(),
            "not held"
        );
        assert!(
            fired_ids(&book, &held, &ready, &event(&[Trigger::HitTaken], 0.2)).is_empty(),
            "another trigger"
        );
    }

    /// Build 25810808 `Passive_Musket_Trapper_StamDMGPenetrate` (Weakened Defense): its hit
    /// meets 0.9 of the armor, and its blocked hit takes 1.5 times the guard's stamina.
    #[test]
    fn weakened_defense_passes_armor_and_takes_more_guard_stamina() {
        let row: AbilityData = serde_json::from_value(serde_json::json!({
            "ability_id": "Passive_Musket_Trapper_StamDMGPenetrate",
            "on_hit": true,
            "on_blocked_hit": true,
            "attack_type": "Light",
            "damage_is_ranged": true,
            "weapon_tag": "Rifle",
            "armor_penetration": 0.1,
            "block_damage": 0.5
        }))
        .expect("row");
        let ability = PassiveAbility::of_row(&row).expect("passive");
        assert!(
            ability.unread_effects.is_empty(),
            "{:?}",
            ability.unread_effects
        );
        let mods = HitMods::of(&[Fired {
            ability: &ability,
            copies: 1,
            times: 1,
            potency: PASSIVE_POTENCY,
        }]);
        assert!((mods.armor_scale() - 0.9).abs() < 1e-9);
        assert!((mods.block_stamina_scale() - 1.5).abs() < 1e-9);
        let plain = HitMods::default();
        assert!((plain.armor_scale() - 1.0).abs() < 1e-9);
        assert!((plain.block_stamina_scale() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn a_fired_ability_waits_its_activation_cooldown() {
        let book = book();
        let mut ready = PassiveReady::default();
        let execute = book.get(EXECUTE).expect("execute");
        ready.fired(execute, NOW - 1);
        assert!(
            fired_ids(&book, &[EXECUTE], &ready, &event(&[Trigger::Hit], 0.2)).is_empty(),
            "inside its 2 s"
        );
        ready.fired(execute, NOW - 2_000);
        assert_eq!(
            fired_ids(&book, &[EXECUTE], &ready, &event(&[Trigger::Hit], 0.2)).len(),
            1,
            "after it"
        );
    }

    #[test]
    fn a_helper_comes_with_its_ability_and_a_required_ability_must_be_held() {
        let book = book();
        let ready = PassiveReady::default();
        assert_eq!(
            fired_ids(&book, &[PARENT], &ready, &event(&[Trigger::HitTaken], 1.0)),
            [(PARENT.to_owned(), 1), (HELPER.to_owned(), 1)]
        );
        assert!(
            fired_ids(&book, &[KILL], &ready, &event(&[Trigger::Kill], 0.0)).is_empty(),
            "the kill passive needs its parent"
        );
        assert_eq!(
            fired_ids(
                &book,
                &[KILL, PARENT],
                &ready,
                &event(&[Trigger::Kill], 0.0)
            ),
            [(KILL.to_owned(), 1)]
        );
    }

    #[test]
    fn the_hit_changes_add_up_by_copies() {
        let book = book();
        let execute = book.get(EXECUTE).expect("execute");
        let mods = HitMods::of(&[Fired {
            ability: execute,
            copies: 2,
            times: 1,
            potency: PASSIVE_POTENCY,
        }]);
        assert!((mods.damage_share - 0.2).abs() < 1e-9);
        assert!((mods.dealt_share_for(HitAim::default()) - 0.2).abs() < 1e-9);
        let aimed = HitMods {
            headshot_share: 0.1,
            behind_share: 0.3,
            ..mods
        };
        assert!(
            (aimed.dealt_share_for(HitAim::default()) - 0.2).abs() < 1e-9,
            "a plain hit"
        );
        let head = HitAim {
            headshot: true,
            behind: false,
        };
        assert!((aimed.dealt_share_for(head) - 0.3).abs() < 1e-9);
        assert_eq!(
            head.triggers().collect::<Vec<_>>(),
            [Trigger::HeadShot],
            "its own trigger"
        );
        assert!((mods.taken_scale() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn a_condition_on_a_mob_of_another_sim_does_not_hold() {
        let book = book();
        let mut remote = event(&[Trigger::Hit], 0.2);
        remote.other = None;
        assert!(fired_ids(&book, &[EXECUTE], &PassiveReady::default(), &remote).is_empty());
    }

    /// A weapon's cooldowns are those of the lists that name its class; a list that names no
    /// class (on for every weapon, such as the heart rune's) adds none.
    #[test]
    fn the_weapon_cooldowns_are_those_of_the_lists_of_its_class() {
        use std::collections::BTreeMap;

        use nw_content::player_abilities::AbilityList;
        use nw_content::player_cage::{CageList, PlayerCage};
        const SWORD_CLASS: &str = "Sword";
        const OTHER_CLASS: &str = "Bow";
        const SWORD_ABILITY: &str = "Sword_Ability";
        const RUNE_ABILITY: &str = "Rune_Ability";
        const COOLDOWN_MS: u64 = 1_000;
        let list = |classes: &[&str], ability: &str| CageList {
            list: AbilityList {
                weapon_classes: classes.iter().map(|class| (*class).to_owned()).collect(),
                cooldowns_ms: BTreeMap::from([(ability.to_owned(), COOLDOWN_MS)]),
                ..AbilityList::default()
            },
            ..CageList::default()
        };
        let runner = CageRunner::new(
            Arc::new(PlayerCage {
                lists: vec![list(&[SWORD_CLASS], SWORD_ABILITY), list(&[], RUNE_ABILITY)],
                ..PlayerCage::default()
            }),
            Arc::default(),
            Arc::default(),
        );
        assert_eq!(
            weapon_cooldowns(&runner, &[SWORD_CLASS.to_owned()]),
            HashSet::from([lowercase_crc32(SWORD_ABILITY)])
        );
        assert!(weapon_cooldowns(&runner, &[OTHER_CLASS.to_owned()]).is_empty());
    }

    /// The hits of `held` on targets of the other side: each `(attack start, target, row met)`
    /// gives whether `id` fired, with the counts kept as a landed hit keeps them.
    fn fires_in_turn(book: &PassiveAbilities, id: &str, hits: &[(u64, u64, bool)]) -> Vec<bool> {
        let mut ready = PassiveReady::default();
        hits.iter()
            .map(|(attack_ms, target, light)| {
                let mut event = event(&[Trigger::Hit], 1.0);
                event.other = Some(side(*target, 1.0));
                event.row = Some(RowKey::of("T", if *light { "Light" } else { "Heavy" }));
                event.moment.attack_ms = *attack_ms;
                event.moment.now_ms = *attack_ms;
                let (fired, steps) = fired(
                    book,
                    &[id],
                    &ready,
                    &event,
                    (&StatusEffectRules::default(), (None, None)),
                    NOW,
                );
                ready.counted(steps);
                !fired.is_empty()
            })
            .collect()
    }

    fn one(value: serde_json::Value) -> PassiveAbilities {
        PassiveAbilities::build(&[row(value)], [])
    }

    /// The count columns by their client texts (build 25810808): "max 3 reductions per ability
    /// use", "every third thrown hatchet hit", "3 consecutive shots hit the same target".
    #[test]
    fn hits_count_per_attack_every_third_and_in_a_row() {
        let per_attack = one(serde_json::json!({
            "ability_id": "Capped", "on_hit": true, "stamina": 1,
            "track_hit_count": true, "number_of_tracked_hits": 2,
            "number_of_hits_comparison_type": "LessthanOrEqual&#160;"
        }));
        assert_eq!(
            fires_in_turn(
                &per_attack,
                "Capped",
                &[(1, 5, true), (1, 6, true), (1, 7, true), (2, 5, true)]
            ),
            [true, true, false, true],
            "two of one attack, and the next attack counts again"
        );
        let third = one(serde_json::json!({
            "ability_id": "Third", "on_hit": true, "crit_chance": 1.0, "num_successful_hits": 3
        }));
        assert_eq!(
            fires_in_turn(
                &third,
                "Third",
                &[(1, 5, true), (2, 6, true), (3, 7, true), (4, 5, true)]
            ),
            [false, false, true, false]
        );
        let same_target = one(serde_json::json!({
            "ability_id": "Upgrade_Musket_Shooters_CDROnSameTarget", "on_hit": true,
            "stamina": 1, "num_consecutive_hits": 3, "max_consecutive_hits": 3
        }));
        assert_eq!(
            fires_in_turn(
                &same_target,
                "Upgrade_Musket_Shooters_CDROnSameTarget",
                &[
                    (1, 5, true),
                    (2, 5, true),
                    (3, 6, true),
                    (4, 6, true),
                    (5, 6, true),
                    (6, 6, true)
                ]
            ),
            [false, false, false, false, true, false],
            "another target starts the count again"
        );
        let light = one(serde_json::json!({
            "ability_id": "LightRow", "on_hit": true, "mana": 0.15,
            "damage_table_row": "Light", "num_consecutive_hits": 3
        }));
        assert_eq!(
            fires_in_turn(
                &light,
                "LightRow",
                &[
                    (1, 5, true),
                    (2, 5, true),
                    (3, 5, false),
                    (4, 5, true),
                    (4, 6, true),
                    (5, 5, true),
                    (6, 5, true)
                ]
            ),
            [false, false, false, false, false, false, true],
            "a heavy hit breaks the row, and one attack on two targets counts once"
        );
    }

    /// `Passive_Hatchet_Berserk_DMGPerNearbyEnemy` ("10% for every enemy within 5m, max 5") and
    /// `Upgrade_Greataxe_Whirlwind_DmgWhenFoesNear` ("3 or more foes: 15% for each").
    #[test]
    fn a_crowd_raises_the_damage_for_each_foe_up_to_the_most() {
        const NEAR: &str = "PerFoe";
        let book = one(serde_json::json!({
            "ability_id": NEAR, "base_damage": 0.1, "num_around_me": 3,
            "num_around_comparison_type": "GreaterThanOrEqual", "max_num_around_me": 5
        }));
        let share = |foes: u32| {
            let mut event = event(&[Trigger::Hit], 1.0);
            event.moment.crowds.insert(NEAR.to_lowercase(), foes);
            let (fired, _) = fired(
                &book,
                &[NEAR],
                &PassiveReady::default(),
                &event,
                (&StatusEffectRules::default(), (None, None)),
                NOW,
            );
            HitMods::of(&fired).damage_share
        };
        assert!(share(2).abs() < 1e-9);
        assert!((share(3) - 0.3).abs() < 1e-9);
        assert!((share(9) - 0.5).abs() < 1e-9);
    }

    #[test]
    fn the_moment_s_conditions_hold_by_what_the_holder_does() {
        let fires = |value: serde_json::Value, moment: Moment| {
            let mut value = value;
            value["ability_id"] = "Now".into();
            value["on_hit"] = true.into();
            value["stamina"] = 1.into();
            let mut event = event(&[Trigger::Hit], 1.0);
            event.moment = moment;
            !fired_ids(&one(value), &["Now"], &PassiveReady::default(), &event).is_empty()
        };
        let acting = |ran_ms| Moment {
            acting: vec![("Ability_WarHammer_MightyGavel".to_owned(), ran_ms)],
            ..Moment::default()
        };
        let gavel = serde_json::json!({
            "in_action": "ability_warhammer_mightygavel", "in_action_time": 0.1
        });
        assert!(fires(gavel.clone(), acting(100)));
        assert!(!fires(gavel.clone(), acting(99)), "not long enough");
        assert!(!fires(gavel, Moment::default()));
        let grit = |own, other| Moment {
            grit: (own, other),
            ..Moment::default()
        };
        let own = serde_json::json!({"has_grit_active": true});
        assert!(fires(own.clone(), grit(true, false)) && !fires(own, grit(false, true)));
        let foe = serde_json::json!({"target_has_grit_active": true});
        assert!(fires(foe.clone(), grit(false, true)) && !fires(foe, grit(true, false)));
        let shield = serde_json::json!({"required_equipment": "KiteShield"});
        let hands = |class: &str| Moment {
            hand_classes: vec![class.to_owned()],
            ..Moment::default()
        };
        assert!(fires(shield.clone(), hands("KiteShield")));
        assert!(!fires(shield, hands("TowerShield")));
        let cooling = serde_json::json!({"ability_on_cooldown_options": "ActiveWeapon"});
        assert!(!fires(cooling.clone(), Moment::default()));
        assert!(fires(
            cooling,
            Moment {
                all_on_cooldown: true,
                ..Moment::default()
            }
        ));
    }

    /// A row with a crowd and an own effect and no event holds it; a row after a dodge fires as
    /// the dodge ends.
    #[test]
    fn rows_without_an_event_are_held_or_wait_for_an_action_s_end() {
        let trigger = |value: serde_json::Value| {
            PassiveAbility::of_row(&row(value)).map(|ability| ability.triggers)
        };
        assert_eq!(
            trigger(serde_json::json!({
                "ability_id": "Passive_Greataxe_Mauler_DmgWhenFoesNear",
                "num_around_me": 2, "num_around_comparison_type": "GreaterThan",
                "self_apply_status_effect": "Empower"
            })),
            Some(vec![Trigger::Held])
        );
        assert_eq!(
            trigger(serde_json::json!({
                "ability_id": "Ultimate_Bow_Skirmish",
                "after_action": "Dodge", "self_apply_status_effect": "Empower"
            })),
            Some(vec![Trigger::ActionEnded])
        );
    }

    /// The artifact charms with the tables they come with (design files `ACharm_*`): the numbers
    /// their texts promise, for one copy, five and six. Skipped without those design files.
    #[cfg(feature = "local-data")]
    #[test]
    fn the_artifact_charms_give_what_their_texts_promise() {
        let bundle =
            nw_content::ContentBundle::load(&nw_content::layout::repo_layout()).expect("bundle");
        let tables = &bundle.tables;
        let perks = PerkEffects::from_tables(tables);
        let bonuses = nw_content::attribute_bonuses::AttributeBonuses::from_tables(tables);
        let book = PassiveAbilities::from_tables(tables);
        let hellfire = book
            .get("GlobalPerk_Artifact_Set1_FirestaffPerk")
            .expect("Hellfire's Fury");
        if hellfire.stack_max == ONE_HELPER {
            return;
        }
        let worn = |perk: &str, copies: usize| -> Vec<String> {
            let own: Vec<String> = perks.abilities_of(perk).map(str::to_owned).collect();
            assert!(!own.is_empty(), "{perk}");
            (0..copies).flat_map(|_| own.clone()).collect()
        };
        let standing = |perk: &str, copies: usize, load: &str| {
            let held = worn(perk, copies);
            bonuses.standing_of(held.iter().map(String::as_str), Some(load), |_| 1.0)
        };
        let near = |value: f64, wanted: f64, what: &str| {
            assert!(
                (value - wanted).abs() < 1e-6,
                "{what}: {value}, not {wanted}"
            );
        };
        let foundation = "PerkID_Artifact_Set2_HeavyLegs";
        near(
            standing(foundation, 1, "Normal").max_health,
            0.2,
            "Steady Foundation",
        );
        near(
            standing(foundation, 6, "Fast").max_health,
            1.0,
            "five of them count",
        );
        near(
            standing(foundation, 5, "Slow").max_health,
            0.0,
            "not in a heavy load",
        );
        let thirst = standing("PerkID_Artifact_Set1_Earring1", 2, "Fast");
        near(thirst.consumable_heal, 0.66, "The Thirst");
        let armor = standing("PerkID_Artifact_Set1_HeavyChest", 1, "Slow");
        near(armor.physical_armor, 0.2, "Dark Reinforced");
        near(armor.elemental_armor, 0.2, "Dark Reinforced");
        let refreshing = standing("PerkID_Artifact_Set1_MediumChest", 1, "Fast");
        near(
            refreshing.cooldown_share(7, true),
            -0.08,
            "Highly Refreshing",
        );
        near(refreshing.cooldown_share(7, false), 0.0, "a heart rune");
        let rounded = "PerkID_Artifact_Set1_MediumLegs";
        assert_eq!(perks.copies_of(rounded), Some(5));
        assert_eq!(
            perks
                .all_of(rounded)
                .map(|effect| effect.status_effect.as_str())
                .collect::<Vec<_>>(),
            ["Status_Artifact_Set1_MediumLegs_Attributes"]
        );
        let fury = "PerkID_Artifact_Set1_FirestaffPerk";
        // What a hit from `metres` away gets.
        let share = |perk: &str, copies: usize, metres: f64| {
            let held = worn(perk, copies);
            let held: Vec<&str> = held.iter().map(String::as_str).collect();
            let hit = PassiveEvent {
                distance_m: metres as f32,
                ..event(&[Trigger::Hit], 1.0)
            };
            let ready = PassiveReady::default();
            let none = StatusEffectRules::default();
            HitMods::of(&fired(&book, &held, &ready, &hit, (&none, (None, None)), NOW).0)
                .damage_share
        };
        near(share(fury, 1, 4.0), 0.2, "Hellfire's Fury");
        near(share(fury, 6, 4.0), 1.0, "five of them count");
        near(share(fury, 1, 9.0), 0.0, "past 5 m");
        let power = "PerkID_Artifact_Set1_Firestaff";
        near(share(power, 1, 9.0), 0.15, "Inner Power");
        near(share(power, 1, 16.0), 0.0, "past 15 m");
        for (id, row) in [
            ("Drain", "Set2_LightChest"),
            ("Lava Tip", "Set2_Rapier_AbilityConsume"),
        ] {
            let row = book
                .get(&format!("GlobalPerk_Artifact_{row}"))
                .expect("row");
            assert!(row.fires(), "{id}: {:?}", row.unread_conditions);
            assert!(
                row.unread_effects.is_empty(),
                "{id}: {:?}",
                row.unread_effects
            );
        }
    }

    /// What a dagger hit does.
    #[cfg(feature = "local-data")]
    pub(in crate::world) struct DaggerHit {
        pub(in crate::world) mods: HitMods,
        /// The effects put on the holder, and on the other side.
        pub(in crate::world) own: Vec<String>,
        pub(in crate::world) other: Vec<String>,
    }

    /// A hit of dagger row `row` with the abilities `held` and the built-in ones, each side
    /// holding effects (id, stacks), with the real tables.
    #[cfg(feature = "local-data")]
    pub(in crate::world) fn dagger_hit(
        held: &[&str],
        row: &str,
        triggers: &[Trigger],
        own: &[(&str, u32)],
        theirs: &[(&str, u32)],
    ) -> DaggerHit {
        use std::sync::OnceLock;
        static DATA: OnceLock<(PassiveAbilities, StatusEffectRules, HashMap<String, RowKey>)> =
            OnceLock::new();
        let (book, rules, rows) = DATA.get_or_init(|| {
            let bundle = nw_content::ContentBundle::load(&nw_content::layout::repo_layout())
                .expect("bundle");
            let rows = bundle
                .tables
                .damage_data
                .iter()
                .flat_map(|table| {
                    table
                        .rows
                        .iter()
                        .map(|row| (&table.unique_id, &row.damage_id))
                })
                .filter(|(_, id)| id.starts_with("Dagger_"))
                .map(|(table, id)| (id.clone(), RowKey::of(table, id)))
                .collect();
            (
                PassiveAbilities::from_tables(&bundle.tables),
                StatusEffectRules::from_tables(&bundle.tables),
                rows,
            )
        });
        let effects = |list: &[(&str, u32)]| {
            let mut effects = StatusEffects::default();
            for (id, stacks) in list {
                for _ in 0..*stacks {
                    assert!(effects.add_by_id(rules, id, 1.0, 1, NOW), "{id}");
                }
            }
            effects
        };
        let (own, theirs) = (effects(own), effects(theirs));
        let mut all: Vec<&str> = held.to_vec();
        all.extend(book.built_in());
        let tags = ["1H_Melee".to_owned(), "Dagger".to_owned()];
        let hit = PassiveEvent {
            row: Some(*rows.get(row).unwrap_or_else(|| panic!("no row {row}"))),
            weapon_tags: &tags,
            ..event(triggers, 1.0)
        };
        let (fired, _) = fired(
            book,
            &all,
            &PassiveReady::default(),
            &hit,
            (rules, (Some(&own), Some(&theirs))),
            NOW,
        );
        let put = |wanted: Side| {
            fired
                .iter()
                .flat_map(|fired| &fired.ability.effects)
                .filter_map(|effect| match effect {
                    Effect::Apply { side, ids } if *side == wanted => Some(ids.clone()),
                    _ => None,
                })
                .flatten()
                .collect()
        };
        DaggerHit {
            mods: HitMods::of(&fired),
            own: put(Side::Holder),
            other: put(Side::Other),
        }
    }
}
