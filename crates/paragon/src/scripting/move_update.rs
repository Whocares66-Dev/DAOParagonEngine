//! The move update's host side (`CSSubActionHandler::MoveUpdate` 0x007A9130, with the approach sub-actions 14, 15 and 4 that call
//! it: MoveToLocation 0x007A99B0, ApproachRanged 0x007AA200, ApproachMelee 0x007AA560). The rules are paragon-core's
//! (`paragon_core::approach`: the band, the range clamp, the target's validity, the arrivals; `paragon_core::move_update`: the
//! goal's choice over the walk grid); this keeps them over the drawn world's `Vec2`s.

use super::ScriptWorld;
use crate::vector::ToCore;
use bevy::prelude::*;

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
