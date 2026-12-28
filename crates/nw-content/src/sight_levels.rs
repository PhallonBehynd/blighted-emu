// SPDX-License-Identifier: AGPL-3.0-or-later
//! How the level gap between a mob and a player changes how far the mob sees it
//! (`LevelDisparityData`, `VisionDistanceAdjustment`): a mob 10 levels or more below the player
//! sees 10 m less far, one 10 or more above it 10 m farther (Observed rows of build 25810808).
//!
//! The game modes say whether they use it (`AILevelAdjustedPerceptionEnabled`; every mode of the
//! build says no), so it counts in the open world only (Inferred). The gap is the mob's level
//! less the player's, as the table's other columns take the attacker's or killer's less its
//! target's (Inferred for this column).

use std::collections::{BTreeMap, HashSet};

use crate::Tables;

/// The sight changes by level gap.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SightLevels {
    by_gap: BTreeMap<i64, i64>,
    /// The game modes that use it, lowercase.
    modes: HashSet<String>,
}

impl SightLevels {
    /// The changes of `tables`.
    pub fn from_tables(tables: &Tables) -> Self {
        let rows = tables.level_disparity_data.iter().flat_map(|t| &t.rows);
        let modes = tables.game_mode_data.iter().flat_map(|t| &t.rows);
        Self {
            by_gap: rows
                .map(|row| (row.level_disparity, row.vision_distance_adjustment))
                .collect(),
            modes: modes
                .filter(|row| row.ai_level_adjusted_perception_enabled == Some(true))
                .map(|row| row.game_mode_id.to_lowercase())
                .collect(),
        }
    }

    /// The changes of `rows` (level gap, metres), in the open world only.
    pub fn build(rows: impl IntoIterator<Item = (i64, i64)>) -> Self {
        Self {
            by_gap: rows.into_iter().collect(),
            modes: HashSet::new(),
        }
    }

    /// Whether it counts in game mode `mode` (`None`: the open world).
    pub fn counts_in(&self, mode: Option<&str>) -> bool {
        mode.is_none_or(|mode| self.modes.contains(&mode.to_lowercase()))
    }

    /// How much farther (m) a mob of level `mob` sees a player of level `player`; a gap past the
    /// table's ends takes its last row, one with no row 0.
    pub fn shift_m(&self, mob: u32, player: u32) -> f32 {
        let (Some((first, _)), Some((last, _))) =
            (self.by_gap.first_key_value(), self.by_gap.last_key_value())
        else {
            return 0.0;
        };
        let gap = (i64::from(mob) - i64::from(player)).clamp(*first, *last);
        // A few metres.
        #[allow(clippy::cast_precision_loss, reason = "a few metres")]
        let metres = self.by_gap.get(&gap).copied().unwrap_or_default() as f32;
        metres
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_low_mob_sees_a_high_player_less_far_and_a_high_mob_a_low_player_farther() {
        let levels = SightLevels::build([(-20, -10), (-10, -10), (3, 0), (10, 10), (20, 10)]);
        assert!((levels.shift_m(20, 30) + 10.0).abs() < f32::EPSILON);
        assert!(
            (levels.shift_m(5, 65) + 10.0).abs() < f32::EPSILON,
            "past the table"
        );
        assert!(levels.shift_m(25, 30).abs() < f32::EPSILON, "no row");
        assert!((levels.shift_m(65, 20) - 10.0).abs() < f32::EPSILON);
        assert!(levels.counts_in(None) && !levels.counts_in(Some("DungeonAmrine")));
        assert!(SightLevels::default().shift_m(1, 60).abs() < f32::EPSILON);
    }
}
