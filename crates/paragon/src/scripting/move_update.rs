//! The move update's rules (`CSSubActionHandler::MoveUpdate` 0x007A9130, with the approach sub-actions 14, 15 and 4 that call
//! it: MoveToLocation 0x007A99B0, ApproachRanged 0x007AA200, ApproachMelee 0x007AA560), one model for every walk a command
//! asks of a creature.
//!
//! A walk ends in one place only: after the controller's update each frame, `WithinBand(position, vector 1, float 2, 0)`
//! (0x007A964C), the flat distance at most float 2 + 0.05, and then `StopMovement(true)` (0x006A9430) and the answer 1,
//! whatever the path or the speed (0x007A9770). Vector 1 is the goal SetApproachGoal 0x007A6CA0 chose, not the target; float 2
//! is set once, to `most - least` (floats 0 and 1 after ClampRangeFloats 0x007A2270) at the first run of 14 and 15, to 0
//! at that of 4. A walk that ends outside the band stands, and the standing counter fails it with -4 (`paragon_script::Stall`).
//! The sub-actions do not cut the path: they walk toward the goal and the band stops them.

use super::ScriptWorld;
use bevy::prelude::*;

/// A walk's band: its goal (vector 1) and float 2.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Band {
    pub goal: Vec2,
    pub float2: f32,
}

impl Band {
    /// The band of a walk to `goal` whose floats 0 and 1 are `most` and `least`: float 2 = max(most - least, 0)
    /// (0x007A99E5, 0x007AA2B5: the difference kept only where it is not below 0).
    pub(super) fn ranged(goal: Vec2, most: f32, least: f32) -> Self {
        let (most, least) = clamp_range(most, least);
        Self {
            goal,
            float2: if most - least >= 0.0 { most - least } else { 0.0 },
        }
    }

    /// Whether `here` is in it (WithinBand 0x007A3090 with least 0): the walk's one end.
    pub(super) fn holds(&self, here: Vec2) -> bool {
        paragon_script::within_band(here.to_array(), self.goal.to_array(), self.float2, 0.0)
    }
}

/// The move handlers' clamp of a range's floats (ClampRangeFloats 0x007A2270, called by sub-actions 14, 15 and 52): a
/// negative float 1 (the least) becomes 0, a negative float 0 (the most) becomes 0, then float 0 is raised to float 1 when
/// below it. Returns (most, least).
pub(super) fn clamp_range(most: f32, least: f32) -> (f32, f32) {
    let least = if least < 0.0 { 0.0 } else { least };
    let most = if most < 0.0 { 0.0 } else { most };
    (if most < least { least } else { most }, least)
}

/// ApproachTargetValid (0x007A59C0) answering false for an existing target: dead and not allowed (flag 13), or the creature
/// itself with no away distance (float 4). The exe tests it on every update of the approach.
pub(super) fn target_gone(dead: bool, allow_dead: bool, itself: bool, away: f32) -> bool {
    (dead && !allow_dead) || (itself && away == 0.0)
}

/// The goal of a plain approach (PlainApproachGoal 0x007A31C0, from SetApproachGoal 0x007A6CA0 with float 1 as the
/// distance and float 0 as the minimum): the place plus the unit vector from it to the creature, in the plane, times
/// `least`; made safe by GetSafeLocation about it within max(most - least, 0.5) (reachable 0, creature check 0); failing,
/// NearestFree toward the creature where it is nearer the place than `least`, away from it where it is farther than
/// `most`, else the point as it is.
pub(super) fn plain_goal(
    grid: &crate::movement::walkgrid::WalkGrid,
    probe: &paragon_script::SafeProbe,
    mover: crate::movement::walkgrid::Mover,
    place: Vec3,
    creature: Vec2,
    most: f32,
    least: f32,
) -> Vec3 {
    let away = creature - place.truncate();
    let length = away.length();
    let direction = away.normalize_or_zero();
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

/// Slot 33's arrival of a use (0x0074D0A0, the later runs of ApproachMelee 0x007AA893): within 1.0 of the placeable's centre,
/// or no farther from it than the spot is. Only a placeable that is no door asks it on a later run (the object's byte
/// +0x638 is not 1); a door's walk ends by the band alone. The door is taken from the object's `base_type` state where the
/// host gives one (INFERRED).
pub(super) fn use_arrived(world: &ScriptWorld, target: u32, here: Vec2, spot: Vec2) -> bool {
    let Some(o) = world.0.get(target) else { return false };
    if o.state.get("base_type").copied() == Some(1) {
        return false;
    }
    let centre = Vec2::new(o.position[0], o.position[1]);
    here.distance(centre) <= 1.0 || here.distance(centre) <= spot.distance(centre)
}

/// Whether ApproachMelee asks slot 33 (InMeleeReach, 0x006A3D00) of the walker on this run (0x007AA200..0x007AA8A0): at the first
/// run for any target; on a later run only for a target that is no creature and whose +0x24 object's byte +0x638 is not 1
/// (the placeable that is no door, as [`use_arrived`]); a creature's later runs end by the band of its ring place alone.
pub(super) fn reach_asked(world: &ScriptWorld, begun: bool, target: u32) -> bool {
    !begun
        || world.0.get(target).is_some_and(|o| {
            o.kind != paragon_script::ObjectType::Creature && o.state.get("base_type").copied() != Some(1)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_floats_are_clamped_as_the_exe_does() {
        assert_eq!(clamp_range(-1.0, -2.0), (0.0, 0.0));
        assert_eq!(clamp_range(2.0, -1.0), (2.0, 0.0));
        // Float 0 is raised to float 1, not float 1 lowered.
        assert_eq!(clamp_range(1.0, 3.0), (3.0, 3.0));
        assert_eq!(clamp_range(-5.0, 1.5), (1.5, 1.5));
    }

    #[test]
    fn an_approach_target_is_valid_unless_dead_or_oneself() {
        assert!(target_gone(true, false, false, 0.0));
        assert!(!target_gone(true, true, false, 0.0));
        assert!(target_gone(false, false, true, 0.0));
        assert!(!target_gone(false, false, true, 3.0));
    }

    #[test]
    fn the_band_is_float_two_and_five_centimetres_about_the_goal() {
        let band = Band::ranged(Vec2::new(10.0, 0.0), 0.1, 0.0);
        assert!((band.float2 - 0.1).abs() < 1e-6);
        assert!(band.holds(Vec2::new(10.14, 0.0)));
        assert!(!band.holds(Vec2::new(10.16, 0.0)));
        // Float 2 is the difference of the floats, and 0 where float 1 is the greater (raised, so 0).
        assert!((Band::ranged(Vec2::ZERO, 5.0, 2.0).float2 - 3.0).abs() < 1e-6);
        assert_eq!(Band::ranged(Vec2::ZERO, 1.0, 3.0).float2, 0.0);
        assert!(Band::ranged(Vec2::ZERO, 0.0, 0.0).holds(Vec2::new(0.05, 0.0)));
    }
}
