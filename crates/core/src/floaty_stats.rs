//! When a creature has its stats floaty (the name plate with its health bar): the test `CCCreature::UpdateInteractionMarker`
//! (0x006A52C0) makes each explore frame, with the slots it asks of the creature (0x006A52EA, 0x006A5309, 0x006A5319,
//! 0x006A5329, 0x006A5351). The app gathers what it reads; the rule is here.

use crate::world::{ObjectType, World};

/// What `CCCreature::UpdateInteractionMarker` reads of a creature.
#[derive(Clone, Copy, Debug, Default)]
pub struct StatsInputs {
    /// The party's target byte (+0xA10, set by `UpdateSelectedTargetMarker` 0x00712700), the hover byte (+0x42D,
    /// `SetHighlighted`) and the `force` argument (the highlight key held, 0x0070D340): the first test, 0x006A52CA to 0x006A52DA.
    pub target: bool,
    pub hover: bool,
    pub force: bool,
    /// Slot 0x6C (`CCObject::IsActive` 0x00699FA0) true and the byte +0x421 clear (0x006A52EE, 0x006A52F7).
    pub active: bool,
    /// Slot 0x1D0 (`CCCreature::IsDead` 0x006A3660) answers 0 (0x006A530D).
    pub alive: bool,
    /// Interactive (+0x42C), stealthed (+0x7F0 non-zero) and in the active party (+0x4F8), which `CCCreature::IsPickable`
    /// (0x006BA810) reads.
    pub interactive: bool,
    pub stealthed: bool,
    pub in_party: bool,
    /// Slot 0x19C (`CCCreature::CanGlow` 0x006AD200) true (0x006A532D).
    pub can_glow: bool,
    /// In the world (+0x1AC, 0x006A5345).
    pub in_world: bool,
    /// `CCObject::IsWithinCameraRange` (0x00694DF0, 60 m), a party present (`CCCreature::GetParty` 0x006A2CC0) and the byte +0xB80
    /// (seen by the party): slot 0x1A0 (`CCCreature::IsWithinCameraRange` 0x006A3E80, 0x006A3E9B).
    pub camera_range: bool,
    pub party_present: bool,
    pub seen_by_party: bool,
    /// `IsObjectNearCameraFocus` (0x007C4AE0) true (0x006A5362).
    pub near_focus: bool,
}

/// Squared, the 2-D distance under which `IsObjectNearCameraFocus` (0x007C4AE0) is true: the float 2500.0 at 0x00B22B0C (50 m).
const NEAR_FOCUS_SQUARED: f32 = 2500.0;

/// `IsObjectNearCameraFocus` (0x007C4AE0), for `DisplayFloatyMessage` (0x00662180) and `UpdateInteractionMarker`: false for an
/// object whose visible byte (+0x1AC, [`crate::party::Scene::shown`]) is clear (`CMP byte [obj+0x1AC], 0` 0x007C4AF0, `JZ` 0x007C4AF6), for a creature whose byte +0xCFC is
/// clear (0x007C4B14, [`crate::ai_slice::SliceState::is_flagged`]), and with no area for the controlled creature (0x007C4B23) or no
/// layout (0x007C4B2D, [`World::layout_origin`]); else whether the 2-D squared distance from the layout's point to the object is
/// under 2500 (`DistanceSquaredXY`, CALL at 0x007C4B52; a NaN is not, 0x007C4B5A).
pub fn is_object_near_camera_focus(world: &World, object: u32) -> bool {
    let Some(o) = world.get(object).filter(|o| o.scene.shown()) else {
        return false;
    };
    if o.kind == ObjectType::Creature && !world.slice.is_flagged(object) {
        return false;
    }
    if world.get(crate::controlled_area(world)).is_none() {
        return false;
    }
    let Some(origin) = world.layout_origin else {
        return false;
    };
    let (dx, dy) = (origin[0] - o.position[0], origin[1] - o.position[1]);
    dx * dx + dy * dy < NEAR_FOCUS_SQUARED
}

/// `CCCreature::IsPickable` (0x006BA810): interactive and not stealthed, or in the party (0x006BA82F).
pub fn is_pickable(interactive: bool, stealthed: bool, in_party: bool) -> bool {
    (interactive && !stealthed) || in_party
}

/// Whether `UpdateInteractionMarker` makes the stats floaty (at 0x006A5362's fall-through) or destroys it (0x006A536D).
pub fn creature_stats_floaty(i: StatsInputs) -> bool {
    (i.target || i.hover || i.force) // 0x006A52CA, 0x006A52D3, 0x006A52DA
        && i.active // 0x006A5338
        && i.alive // 0x006A530D
        && is_pickable(i.interactive, i.stealthed, i.in_party) // 0x006A531D
        && i.can_glow // 0x006A532D
        && i.in_world // 0x006A5345
        && i.camera_range
        && i.party_present
        && i.seen_by_party // 0x006A5355
        && i.near_focus // 0x006A5362
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: where the hero stands, 50 m from the layout's point at the origin in 2-D (a 3-4-5 triangle times ten).
    const FAR_AT: [f32; 3] = [30.0, 40.0, 100.0];
    /// Fixture: a place just under 50 m from it in 2-D.
    const NEAR_AT: [f32; 3] = [30.0, 39.9, 100.0];

    /// `IsObjectNearCameraFocus` (0x007C4AE0): measured from the layout's point, refused with no layout (0x007C4B2D) or for a creature
    /// whose byte +0xCFC is clear (0x007C4B14), true under 50 m in 2-D (0x00B22B0C) and not at it.
    #[test]
    fn is_object_near_camera_focus_measures_from_the_layouts_point() {
        let mut world = World::default();
        let hero = world.hero();
        let area = world.add(ObjectType::Area, "area", "", crate::vm::value::OBJECT_INVALID, [0.0; 3]);
        world.get_mut(hero).unwrap().area = area;
        world.get_mut(hero).unwrap().position = FAR_AT;
        assert!(!is_object_near_camera_focus(&world, hero), "no layout");
        world.layout_origin = Some([0.0, 0.0, 0.0]);
        assert!(
            !is_object_near_camera_focus(&world, hero),
            "50 m in 2-D is not under 2500"
        );
        world.get_mut(hero).unwrap().position = NEAR_AT;
        assert!(is_object_near_camera_focus(&world, hero));
        world.slice.set_flagged([]);
        assert!(!is_object_near_camera_focus(&world, hero), "+0xCFC clear");
    }
}

#[cfg(test)]
// `CCCreature::UpdateInteractionMarker` (0x006A52C0): when a creature has its stats floaty.
mod floaty_stats_tests {
    use crate::floaty_stats::*;

    fn shown() -> StatsInputs {
        StatsInputs {
            target: true,
            active: true,
            alive: true,
            interactive: true,
            can_glow: true,
            in_world: true,
            camera_range: true,
            party_present: true,
            seen_by_party: true,
            near_focus: true,
            ..StatsInputs::default()
        }
    }

    #[test]
    fn update_interaction_marker_shows_a_creature_passing_every_test() {
        assert!(creature_stats_floaty(shown()));
    }

    /// 0x006A52CA, 0x006A52D3, 0x006A52DA: any one of the target byte, the hover byte and force starts the test; none destroys.
    #[test]
    fn update_interaction_marker_needs_target_hover_or_force() {
        let none = StatsInputs {
            target: false,
            ..shown()
        };
        assert!(!creature_stats_floaty(none));
        assert!(creature_stats_floaty(StatsInputs { hover: true, ..none }));
        assert!(creature_stats_floaty(StatsInputs { force: true, ..none }));
    }

    /// 0x006A5319 (`IsPickable` 0x006BA810): a creature not pickable has no plate; in the party it is pickable whatever else.
    #[test]
    fn update_interaction_marker_needs_a_pickable_creature() {
        let not_interactive = StatsInputs {
            interactive: false,
            ..shown()
        };
        assert!(!creature_stats_floaty(not_interactive));
        assert!(creature_stats_floaty(StatsInputs {
            in_party: true,
            ..not_interactive
        }));
        assert!(!creature_stats_floaty(StatsInputs {
            stealthed: true,
            ..shown()
        }));
    }

    /// 0x006A530D: a dead creature has none.
    #[test]
    fn update_interaction_marker_refuses_the_dead() {
        assert!(!creature_stats_floaty(StatsInputs {
            alive: false,
            ..shown()
        }));
    }

    /// 0x006A5351 (`CCCreature::IsWithinCameraRange` 0x006A3E80): the byte +0xB80 and a party are needed with the camera range.
    #[test]
    fn update_interaction_marker_needs_a_creature_seen_by_the_party() {
        assert!(!creature_stats_floaty(StatsInputs {
            seen_by_party: false,
            ..shown()
        }));
        assert!(!creature_stats_floaty(StatsInputs {
            party_present: false,
            ..shown()
        }));
        assert!(!creature_stats_floaty(StatsInputs {
            camera_range: false,
            ..shown()
        }));
    }

    /// 0x006A5362 (`IsObjectNearCameraFocus` 0x007C4AE0): out of the floaty range, none.
    #[test]
    fn update_interaction_marker_needs_the_creature_near_the_focus() {
        assert!(!creature_stats_floaty(StatsInputs {
            near_focus: false,
            ..shown()
        }));
    }
}
