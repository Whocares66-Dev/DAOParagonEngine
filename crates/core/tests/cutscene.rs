//! Contracts of the cutscene player, through core's public API (the exe's address in each name).

use paragon_core::cutscene::{Clock, actor_dependencies, bind_order, speak_line_starts, step_order};

/// CutscenePlayer::Update 0x007E3D30, state 3 (0x007E42A8 not taken): the warm-up count's switch (0x007E42C4, 0x007E42CD,
/// 0x007E42D2): the first update steps by none (0x007E43CC), the second by none too (0x007E42D9), then the seconds add up
/// (0x007E42EB) and the time shown is the nearest frame (0x007E438C). The clock ends at the last frame, the frames a second
/// times the run time truncated (`CutscenePlayer::Load` 0x007E1B27), clamped there once (0x007E43A6); once ended no clamp is
/// made (0x007E439F), so a cut held at its end (+0x110, 0x007E4418: no Skip once ended, 0x007E440F) runs on past its last
/// frame.
#[test]
fn cutscene_player_update_runs_the_clock_past_the_end_once_ended() {
    let mut clock = Clock::new(30.0, 1.0);
    assert_eq!(clock.update(0.5), 0.0, "the first update steps by none");
    assert_eq!(clock.update(0.5), 0.0, "and the second");
    assert_eq!(clock.t, 0.0);
    let step = clock.update(0.5);
    assert!((clock.t - 0.5).abs() < 1e-6 && (step - 0.5).abs() < 1e-6);
    assert!(!clock.ended);
    clock.update(0.7);
    assert!(clock.ended, "at the last frame");
    assert!((clock.t - 1.0).abs() < 1e-6, "clamped to it the first time");
    clock.update(0.5);
    assert!(clock.t > 1.5, "once ended the time shown goes on past the last frame");
}

/// CutscenePlayer::Load 0x007E1910 (0x007E1B27: `_ftol2_sse` of fps * run time): the last frame is truncated, not rounded, so a
/// run time of 0.99 s at 30 frames a second ends at frame 29.
#[test]
fn cutscene_player_update_ends_at_the_truncated_last_frame() {
    let mut clock = Clock::new(30.0, 0.99);
    clock.update(0.0);
    clock.update(0.0);
    clock.update(0.97);
    assert!(clock.ended, "frame 29 (0.9667 s) is the last");
    assert!((clock.t - 29.0 / 30.0).abs() < 1e-6);
}

/// CutscenePlayer::Update 0x007E3D30: state 0 moves the `HENCHMAN ` actors to the end, in the order of their number
/// (`MoveHenchmanActorsToEnd`, 0x007E3DD8), then the crust actors (`MoveCrustActorsToEnd`, 0x007E3DDF); state 1 binds in that
/// order and then sorts the list (`SortActors`, 0x007E3F45): each actor after the actors it waits on (the one its camera aims at,
/// its LinkToActor targets), the master first. Every step advances them in the sorted order, so the later actor's camera,
/// subtitle and fog stand, and a linked actor follows its target's place of the same step.
#[test]
fn cutscene_player_update_orders_the_actors_before_any_step() {
    let tags: Vec<String> = ["a", "HENCHMAN 2", "HENCHMAN 1", "c", "m"]
        .iter()
        .map(|t| t.to_string())
        .collect();
    let bind = bind_order(&tags, &[false, false, false, true, false]);
    assert_eq!(
        bind,
        [0, 4, 2, 1, 3],
        "henchmen by number to the end, then the crust actor"
    );
    // Actor 0 is linked to actor 3 (id 13); actor 1's camera aims at actor 2 (id 12); actor 4 is the master.
    let ids = [10, 11, 12, 13, 14];
    let deps = actor_dependencies(
        &ids,
        &[None, Some(12), None, None, None],
        &[vec![13], vec![], vec![], vec![], vec![99]],
    );
    assert_eq!(
        deps,
        [vec![3], vec![2], vec![], vec![], vec![]],
        "an id no actor has adds nothing"
    );
    let step = step_order(&bind, &deps, &[false, false, false, false, true]);
    let at = |a: usize| step.iter().position(|&s| s == a).unwrap();
    assert_eq!(step[0], 4, "the master first");
    assert!(at(3) < at(0), "a linked actor after its target");
    assert!(at(2) < at(1), "a camera after the actor it aims at");
    assert_eq!(step.len(), 5);
}

/// ActionSpeakLine::Update 0x007CF840 (0x007CF877..0x007CF8B1): the voice starts only at a run within 0.001 s of the action's
/// start that follows one at or before it, and not while the cut seeks.
#[test]
fn action_speak_line_update_starts_the_voice_only_at_its_first_moment() {
    assert!(speak_line_starts(0.0, 0.033, false), "the run at the action's start");
    assert!(speak_line_starts(0.0005, 0.033, false), "within 0.001 s of it");
    assert!(!speak_line_starts(0.001, 0.033, false), "0.001 s in is too late");
    assert!(
        !speak_line_starts(0.2, 0.033, false),
        "a line first run later never sounds"
    );
    assert!(
        !speak_line_starts(0.0005, 0.0001, false),
        "the run before was already inside the action"
    );
    assert!(!speak_line_starts(0.0, 0.033, true), "while seeking it does not sound");
}
