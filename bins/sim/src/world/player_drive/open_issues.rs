// SPDX-License-Identifier: AGPL-3.0-or-later
//! Players' reports, played through the keys on the installed content.

use nw_bus::ItemState;

use super::*;
use crate::world::ItemReason;

/// The first item of the weapon class `part`.
fn weapon(part: &str) -> &'static str {
    let found = installed()
        .weapons
        .iter()
        .find(|(_, class)| class.split('+').any(|word| word == part))
        .unwrap_or_else(|| panic!("no {part} in {:?}", installed().weapons));
    &found.0
}

/// `drive`'s main hand holds `item` with the perks `perks`.
fn holds_with(drive: &mut Drive, item: &str, perks: &[&str]) {
    let kits = &installed().content.kits;
    let item = kits.item(item).expect("item");
    let values = ItemState {
        gear_score: Some(700),
        perks: Some(perks.iter().map(|perk| (*perk).to_owned()).collect()),
        ..ItemState::default()
    };
    drive
        .player_mut()
        .gear
        .as_mut()
        .expect("gear")
        .wear_rolled(kits, (item, &values), slot::MAIN_HAND_OPTION_1)
        .expect("worn");
}

/// Each charged heavy attack with the greatsword of the Crescent Wave perk sends its wave, and
/// none without the perk.
#[test]
fn a_charged_heavy_sends_the_crescent_wave() {
    let item = weapon("GreatSword");
    for (perks, wave) in [
        (&["PerkID_Artifact_Set3_GreatswordPerk"][..], true),
        (&[], false),
    ] {
        let mut drive = Drive::new(&[item], true);
        holds_with(&mut drive, item, perks);
        drive.hold(&[], REST);
        drive.tap(ClientKey::Weapon1, REST);
        let mut flew = false;
        for keys in [&[ClientKey::Attack][..], &[]].repeat(3) {
            for _ in 0..HOLD {
                drive.hold(keys, 1);
                flew |= drive.world.shots_in_air.iter().any(|shot| {
                    format!("{shot:?}").contains("GreatSword_HeavyAttack_CrescentWave")
                });
            }
        }
        assert_eq!(flew, wave, "{perks:?}");
        assert_no_error(&drive.errors);
    }
}

/// A drawn bow stays drawn while its keys are held, standing and walking.
#[test]
fn a_held_bow_does_not_draw_again() {
    let mut drive = Drive::new(&[weapon("Bow")], false);
    drive.tap(ClientKey::Weapon1, REST);
    drive.hold(&[ClientKey::Block], HOLD);
    drive.hold(&[ClientKey::Block, ClientKey::Attack], HOLD);
    drive.started.clear();
    drive.hold(&[ClientKey::Block, ClientKey::Attack], 2 * REST);
    drive.hold(
        &[ClientKey::Block, ClientKey::Attack, ClientKey::Left],
        2 * REST,
    );
    let upper: Vec<_> = drive
        .started
        .iter()
        .filter(|(layer, _)| *layer != 0)
        .collect();
    assert!(upper.is_empty(), "{upper:?}");
    assert_no_error(&drive.errors);
}

/// A bag above its limit slows the run by its weight, and its body goes on without an error.
#[test]
fn an_overweight_player_runs_slower_the_heavier_it_is() {
    let run = |ore: u32| {
        let mut drive = Drive::new(&[], false);
        if ore > 0 {
            let kits = &installed().content.kits;
            let item = kits.item("OreT1").expect("ore");
            drive
                .player_mut()
                .gear
                .as_mut()
                .expect("gear")
                .add(item, ore, ItemReason::GmGive);
        }
        drive.hold(&[], REST);
        let share = drive.world.encumbrance_share(drive.entity);
        drive.hold(&[ClientKey::Forward], TO_FULL_SPEED);
        let from = drive.at();
        drive.hold(&[ClientKey::Forward], REST);
        assert_no_error(&drive.errors);
        (share, from.horizontal_distance(drive.at()))
    };
    let (_, plain) = run(0);
    for (ore, slowed) in [(500, 1.0), (1_250, 0.8), (2_500, 0.4), (20_000, 0.3)] {
        let (share, way) = run(ore);
        let speed = way / plain;
        assert!(
            (speed - slowed).abs() < 0.02,
            "{ore} ore, {share} of the limit: {speed} of the speed"
        );
    }
}
