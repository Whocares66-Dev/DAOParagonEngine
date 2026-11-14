//! The move update's host side (`CSSubActionHandler::MoveUpdate` 0x007A9130, with the approach sub-actions 14, 15 and 4 that call
//! it: MoveToLocation 0x007A99B0, ApproachRanged 0x007AA200, ApproachMelee 0x007AA560). The rules are paragon-core's
//! (`paragon_core::approach`: the band, the range clamp, the target's validity, the arrivals); this keeps them over the
//! drawn world's `Vec2`s, and the goal's choice over the walk grid.

use super::ScriptWorld;
use crate::vector::ToCore;
use bevy::prelude::*;

pub(super) use paragon_core::approach::{clamp_range, target_gone};

/// A walk's band: its goal (vector 1) and float 2 ([`paragon_core::approach::Band`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Band {
    pub goal: Vec2,
    pub float2: f32,
}

impl Band {
    /// The band of a walk to `goal` whose floats 0 and 1 are `most` and `least` (`paragon_core::approach::Band::ranged`).
    pub(super) fn ranged(goal: Vec2, most: f32, least: f32) -> Self {
        let band = paragon_core::approach::Band::ranged(goal.core(), most, least);
        Self {
            goal,
            float2: band.float2,
        }
    }

    /// Whether `here` is in it: the walk's one end.
    pub(super) fn holds(&self, here: Vec2) -> bool {
        paragon_core::approach::Band {
            goal: self.goal.core(),
            float2: self.float2,
        }
        .holds(here.core())
    }
}

/// The goal of a plain approach (PlainApproachGoal 0x007A31C0, from SetApproachGoal 0x007A6CA0 with float 1 as the
/// distance and float 0 as the minimum): the place plus the unit vector from it to the creature, in the plane, times
/// `least`; made safe by GetSafeLocation about it within max(most - least, 0.5) (reachable 0, creature check 0); failing,
/// NearestFree toward the creature where it is nearer the place than `least`, away from it where it is farther than
/// `most`, else the point as it is.
pub(super) fn plain_goal(
    grid: &crate::movement::walkgrid::WalkGrid,
    probe: &paragon_core::SafeProbe,
    mover: crate::movement::walkgrid::Mover,
    place: Vec3,
    creature: Vec2,
    most: f32,
    least: f32,
) -> Vec3 {
    let away = creature - place.truncate();
    let length = away.length();
    // `Vector3::Normalized` (0x00451A30, from 0x007A31FE) answers (1, 0, 0) for a vector under 1e-6 squared: a creature on the
    // place is put off along +x.
    let direction = if away.length_squared() < 1e-6 {
        Vec2::X
    } else {
        away.normalize()
    };
    let raw = place.truncate() + direction * least;
    let radius = (most - least).max(0.5);
    let ask = |toward: Option<Vec2>| {
        crate::movement::walk::safe_spot_of(grid, [raw.x, raw.y, place.z], radius, false, toward, probe, mover)
    };
    let found = ask(None).or_else(|| {
        if length < least {
            ask(Some(direction))
        } else if most < length {
            ask(Some(-direction))
        } else {
            None
        }
    });
    found.map_or(Vec3::new(raw.x, raw.y, place.z), Vec3::from_array)
}

/// A walk to a creature that follows it (ApproachRanged 0x007AA200, sub-action 15: a MoveToObject, a talk): on every run after
/// the first it tests the target (ApproachTargetValid 0x007A59C0, -7) and chooses the goal again where the target has moved
/// (ApproachGoalMoved 0x007A50F0), vectors 0 and 3 the target's place then.
#[derive(Clone, Copy, Debug)]
pub(super) struct Follow {
    /// The command it belongs to: a walk outlives no command.
    pub command: u64,
    pub target: u32,
    /// The target's place when the goal was last chosen (vector 3).
    pub seen: Vec2,
    /// Floats 0 and 1 of the move (the most and the least), as given.
    pub range: (f32, f32),
    /// The command's flag 13: a dead target is valid.
    pub allow_dead: bool,
}

/// Slot 33's arrival of a use (`paragon_core::approach::use_arrived`).
pub(super) fn use_arrived(world: &ScriptWorld, target: u32, here: Vec3, spot: Vec3) -> bool {
    paragon_core::approach::use_arrived(&world.0, target, here.core(), spot.core())
}

/// Whether ApproachMelee asks slot 33 of the walker on this run (`paragon_core::approach::reach_asked`).
pub(super) fn reach_asked(world: &ScriptWorld, begun: bool, target: u32) -> bool {
    paragon_core::approach::reach_asked(&world.0, begun, target)
}
