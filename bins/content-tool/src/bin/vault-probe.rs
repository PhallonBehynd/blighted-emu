// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local add-on: one body starts a climb at a logged place and its way is printed step by step.
//! Args: <content dir> <x> <y> <z> <yaw> <vault|mantle|stepup|none> [records]
use nw_formats::mannequin_motion::Traversal;
use nw_sim_core::{
    Character, CharacterInput, Ground, Intent, Position, TraversalClip, player_level_ground,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (ground, sea) = player_level_ground(
        &nw_content::layout::ContentLayout::new(&args[0], "25810808"),
        "newworld_vitaeeterna",
    )?;
    let number = |at: usize| args[at].parse::<f32>();
    let from = Position {
        x: number(1)?,
        y: number(2)?,
        z: number(3)?,
    };
    let yaw = number(4)?;
    let kind = match args[5].as_str() {
        "vault" => Some(Traversal::Vault),
        "mantle" => Some(Traversal::Mantle),
        "stepup" => Some(Traversal::StepUp),
        _ => None,
    };
    let clip = if args[5] == "mantle" {
        TraversalClip::MantleLow
    } else {
        TraversalClip::VaultLow
    };
    let records = args.get(6).map_or(Ok(60), |text| text.parse::<u32>())?;
    let mut body = Character::new(from);
    body.set_traversal(kind, clip);
    let mut climbing = kind.is_some();
    for record in 0..records {
        body.step(
            CharacterInput {
                intent: Intent {
                    forward: 1,
                    ..Intent::default()
                },
                yaw,
                dt_s: 1.0 / 30.0,
            },
            &ground,
            sea,
        );
        if climbing && !body.is_stepping_up() {
            body.set_traversal(None, TraversalClip::VaultLow);
            climbing = false;
        }
        let at = body.position();
        println!(
            "{record} {:.2} {:.2} {:.2} climbing {climbing} grounded {} floor {:?} round {:?} inside {}",
            at.x,
            at.y,
            at.z,
            body.is_grounded(),
            ground.floor_at(at.x, at.y, at.z + 0.1),
            ground.round_floor_at(at.x, at.y, at.z + 0.1, 0.41, 0.376),
            ground.inside_solid(Position {
                z: at.z + 0.4,
                ..at
            }),
        );
    }
    Ok(())
}
