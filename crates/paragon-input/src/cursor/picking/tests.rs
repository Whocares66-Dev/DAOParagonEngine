use super::*;

/// `GameModeExplore::Update` (0x00712F90, 0x0071302D to 0x00713071): the frame's dt is taken off the countdown;
/// below 0 the cursor is picked and the countdown is set to 1/15 s (0x00B16148); while it is 0 or more nothing is
/// picked.
#[test]
fn game_mode_explore_update_0x00712f90_picks_once_the_countdown_runs_below_zero() {
    let mut countdown = PickCountdown::default();
    let pointer = (10, 20);
    // The timer is loaded from 0x00B16148.
    let interval = 0.066_666_67;
    // From 0, any frame takes it below 0: the first frame picks.
    assert!(countdown.explore_update(0.01, false, pointer));
    // Now at the interval: frames adding up to less than it pick nothing.
    assert!(!countdown.explore_update(interval / 2.0, false, pointer));
    assert!(!countdown.explore_update(interval / 4.0, false, pointer));
    // Left at exactly 0: not below it (`TEST AH, 0x5` / `JNP`, 0x0071304C), no pick.
    let mut at_zero = PickCountdown::default();
    assert!(!at_zero.explore_update(0.0, false, pointer));
    // The rest of the interval and a little more: below 0, a pick, and the countdown back at the interval.
    assert!(countdown.explore_update(interval / 2.0, false, pointer));
    assert!(!countdown.explore_update(interval * 0.9, false, pointer));
    assert!(countdown.explore_update(interval * 0.2, false, pointer));
}

/// 0x0071304E to 0x0071305A: while an ability is aimed (`g_abilityTargeting` not 0) the cursor is picked every
/// frame, the countdown being set back to the interval each time, so the frame after the aim ends does not pick.
#[test]
fn game_mode_explore_update_0x00712f90_picks_every_frame_while_an_ability_is_aimed() {
    let mut countdown = PickCountdown::default();
    let pointer = (10, 20);
    assert!(countdown.explore_update(0.01, false, pointer));
    for _ in 0..5 {
        assert!(countdown.explore_update(0.001, true, pointer));
    }
    assert!(
        !countdown.explore_update(0.001, false, pointer),
        "set back to 1/15 s by the last aimed pick"
    );
}

/// 0x00713094 to 0x007130A6: with the cursor position (input 0x2B) at -1 on both axes, the countdown is set to -1
/// after the pick's test, so the next frame picks whatever its dt; at -1 on only one axis it is not.
#[test]
fn game_mode_explore_update_0x00712f90_a_pointer_at_minus_one_picks_the_next_frame() {
    let mut countdown = PickCountdown::default();
    assert!(countdown.explore_update(0.01, false, (10, 20)));
    // This frame's test came first: within the interval, no pick now.
    assert!(!countdown.explore_update(0.0, false, NO_POINTER));
    // The next frame picks even with no time gone.
    assert!(countdown.explore_update(0.0, false, (10, 20)));
    assert!(!countdown.explore_update(0.0, false, (10, 20)));
    // One axis at -1 only: the countdown stands.
    assert!(!countdown.explore_update(0.0, false, (-1, 20)));
    assert!(!countdown.explore_update(0.0, false, (10, -1)));
    assert!(!countdown.explore_update(0.0, false, (10, 20)));
}

/// `GameModeController::Initialize` (0x00641870) makes the explore and combat modes two objects, each with its own
/// countdown (+0x6E4, `GameModeExplore::Update` 0x00712F90), which `Enter` 0x0070E820 leaves as it stands: after a
/// switch the combat mode picks by its own countdown, not by the one explore ran down, and back in explore
/// explore's goes on where it was.
#[test]
fn game_mode_explore_update_0x00712f90_explore_and_combat_count_down_apart() {
    use paragon_types::GameMode;
    let mut countdowns = PickCountdowns::default();
    let pointer = (10, 20);
    assert!(countdowns.of(GameMode::Explore).explore_update(0.01, false, pointer));
    assert!(
        countdowns.of(GameMode::Combat).explore_update(0.01, false, pointer),
        "combat's own countdown, still at 0 as made: it picks"
    );
    assert!(
        !countdowns
            .of(GameMode::Explore)
            .explore_update(PICK_INTERVAL_SECONDS / 2.0, false, pointer),
        "explore's is where explore left it"
    );
}

/// CastCursorRay (0x0070B590) rejects either negative coordinate but casts from row and column zero.
#[test]
fn cursor_ray_includes_the_first_pixel_and_rejects_negative_coordinates() {
    for (point, cast) in [
        ((-1, -1), false),
        ((-1, 20), false),
        ((10, -1), false),
        ((-5, 20), false),
        ((10, i32::MIN), false),
        ((0, 0), true),
        ((0, 20), true),
        ((10, 0), true),
        ((1919, 1079), true),
    ] {
        assert_eq!(cast_cursor_ray(point), cast, "{point:?}");
    }
}

/// 0x00713045 to 0x0071304C: the compare with 0 is unordered for a NaN countdown and the parity jump takes it to
/// the targeting test: no pick unless an ability is aimed.
#[test]
fn game_mode_explore_update_0x00712f90_a_nan_countdown_does_not_pick() {
    let mut countdown = PickCountdown::default();
    assert!(!countdown.explore_update(f32::NAN, false, (10, 20)));
    assert!(
        countdown.explore_update(0.0, true, (10, 20)),
        "the aim still picks, and sets the interval"
    );
    assert!(!countdown.explore_update(0.0, false, (10, 20)));
}
