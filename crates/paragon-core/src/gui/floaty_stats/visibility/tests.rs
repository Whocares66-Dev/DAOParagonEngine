use super::*;
use crate::math::Vec3;

/// Fixture: where the hero stands, 50 m from the layout's point at the origin in 2-D (a 3-4-5 triangle times ten).
const FAR_AT: Vec3 = Vec3::new(30.0, 40.0, 100.0);
/// Fixture: a place just under 50 m from it in 2-D.
const NEAR_AT: Vec3 = Vec3::new(30.0, 39.9, 100.0);

/// `IsObjectNearCameraFocus` (0x007C4AE0): measured from the layout's point, refused with no layout (0x007C4B2D) or
/// for a creature whose byte +0xCFC is clear (0x007C4B14), true under 50 m in 2-D (0x00B22B0C) and not at it.
#[test]
fn is_object_near_camera_focus_measures_from_the_layouts_point() {
    let mut world = World::default();
    let hero = world.hero();
    let area = world.add(
        ObjectType::Area,
        "area",
        "",
        crate::scripting::value::OBJECT_INVALID,
        Vec3::ZERO,
    );
    world.put_in_area(hero, area);
    world.place_mut(hero).unwrap().position = NEAR_AT;
    assert!(!is_object_near_camera_focus(&world, hero), "no layout");
    world.place_mut(hero).unwrap().position = FAR_AT;
    *world.layout_origin_mut() = Some(Vec3::new(0.0, 0.0, 0.0));
    assert!(
        !is_object_near_camera_focus(&world, hero),
        "50 m in 2-D is not under 2500"
    );
    world.place_mut(hero).unwrap().position = NEAR_AT;
    assert!(is_object_near_camera_focus(&world, hero));
    world.slice_mut().set_flagged([]);
    assert!(!is_object_near_camera_focus(&world, hero), "+0xCFC clear");
}

fn shown() -> StatsInputs {
    StatsInputs {
        target: true,
        active: true,
        alive: true,
        interactive: true,
        can_glow: true,
        in_world: true,
        camera_range: true,
        near_focus: true,
        ..StatsInputs::default()
    }
}

/// UpdateInteractionMarker (0x006A52C0) accepts any one of target, hover or force.
#[test]
fn update_interaction_marker_needs_target_hover_or_force() {
    for (target, hover, force, expected) in [
        (false, false, false, false),
        (true, false, false, true),
        (false, true, false, true),
        (false, false, true, true),
    ] {
        let inputs = StatsInputs {
            target,
            hover,
            force,
            ..shown()
        };
        assert_eq!(creature_stats_floaty(inputs), expected, "{inputs:?}");
    }
}

/// IsPickable (0x006BA810) accepts party members even in stealth or with interaction disabled.
#[test]
fn is_pickable_0x006ba810_by_interactive_stealth_and_party() {
    for (interactive, stealthed, outside_party) in [
        (true, false, true),
        (false, false, false),
        (false, true, false),
        (true, true, false),
    ] {
        assert_eq!(is_pickable(interactive, stealthed, false), outside_party);
        assert!(is_pickable(interactive, stealthed, true));
    }
}

/// 0x006A5319 (`IsPickable` 0x006BA810): a creature not pickable has no plate; in the party it is pickable whatever
/// else.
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
///
/// 0x006A5351 (`CCCreature::IsWithinCameraRange` 0x006A3E80): out of the camera's range, none.
///
/// 0x006A52EA-0x006A52F7: slot 0x6C (`CCObject::IsActive` 0x00699FA0) false or the pending deactivation byte
/// (+0x421) set, none, though targeted, hovered and forced.
///
/// 0x006A532D (slot 0x19C, `CCCreature::CanGlow` 0x006AD200): a creature that cannot glow has no plate.
///
/// 0x006A533E: the visible byte (+0x1AC) clear, no plate.
///
/// 0x006A5362 (`IsObjectNearCameraFocus` 0x007C4AE0): out of the floaty range, none.
#[test]
fn update_interaction_marker_0x006a52c0_refuses_a_creature_failing_one_test() {
    let all = StatsInputs {
        hover: true,
        force: true,
        ..shown()
    };
    for inputs in [
        StatsInputs {
            alive: false,
            ..shown()
        },
        StatsInputs {
            camera_range: false,
            ..shown()
        },
        StatsInputs { active: false, ..all },
        StatsInputs {
            can_glow: false,
            ..shown()
        },
        StatsInputs {
            in_world: false,
            ..shown()
        },
        StatsInputs {
            near_focus: false,
            ..shown()
        },
    ] {
        assert!(!creature_stats_floaty(inputs), "{inputs:?}");
    }
}
