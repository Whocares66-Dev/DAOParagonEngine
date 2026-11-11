//! `CCCreature::UpdateInteractionMarker` (0x006A52C0): when a creature has its stats floaty.

use paragon_core::floaty_stats::*;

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
