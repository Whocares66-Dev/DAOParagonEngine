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
    world.place_mut(hero).unwrap().position = FAR_AT;
    assert!(!is_object_near_camera_focus(&world, hero), "no layout");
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

#[test]
fn update_interaction_marker_shows_a_creature_passing_every_test() {
    assert!(creature_stats_floaty(shown()));
}

/// 0x006A52CA, 0x006A52D3, 0x006A52DA: any one of the target byte, the hover byte and force starts the test; none
/// destroys.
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

/// 0x006BA820: interactive (+0x42C) with no stealth (+0x7F0) answers 1 at 0x006BA834, in the party or not.
///
/// 0x006BA817: not interactive goes to the in-party byte, which answers 0 outside the party (0x006BA831).
///
/// 0x006BA820: stealth (+0x7F0 non-zero) goes to the in-party byte even for an interactive creature.
///
/// 0x006BA82F: the in-party byte (+0x4F8) makes a member pickable through stealth and a cleared interactive byte.
#[test]
fn is_pickable_0x006ba810_by_interactive_stealth_and_party() {
    {
        assert!(is_pickable(true, false, false));
        assert!(is_pickable(true, false, true));
    }
    {
        assert!(!is_pickable(false, false, false));
        assert!(!is_pickable(false, true, false));
    }
    {
        assert!(!is_pickable(true, true, false));
    }
    {
        assert!(is_pickable(true, true, true));
        assert!(is_pickable(false, false, true));
        assert!(is_pickable(false, true, true));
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
    {
        assert!(!creature_stats_floaty(StatsInputs {
            alive: false,
            ..shown()
        }));
    }
    {
        assert!(!creature_stats_floaty(StatsInputs {
            camera_range: false,
            ..shown()
        }));
    }
    {
        let all = StatsInputs {
            hover: true,
            force: true,
            ..shown()
        };
        assert!(!creature_stats_floaty(StatsInputs { active: false, ..all }));
    }
    {
        assert!(!creature_stats_floaty(StatsInputs {
            can_glow: false,
            ..shown()
        }));
    }
    {
        assert!(!creature_stats_floaty(StatsInputs {
            in_world: false,
            ..shown()
        }));
    }
    {
        assert!(!creature_stats_floaty(StatsInputs {
            near_focus: false,
            ..shown()
        }));
    }
}
