//! Contracts of the LodManager's pass timing and origin, through core's public API (DAOLib dev/PARTY.md, "The origin is
//! ChunkManager +0x550"; the exe's address in each name).

use paragon_core::BAND_PERIOD;
use paragon_core::performing::{BandCountdown, ChunkOrigin};

/// LodManager::Update 0x00619060: the timer takes dt off at each call and a pass is due when it is below 0, then it
/// reloads from 0x00B03C10 (a third of a second).
#[test]
fn lod_manager_update_is_due_when_the_timer_falls_below_zero_then_reloads() {
    let mut timer = BandCountdown::default();
    assert!(timer.update(0.01), "the first call that takes time is due");
    let step = BAND_PERIOD / 4.0;
    for _ in 0..3 {
        assert!(!timer.update(step), "not due inside the interval");
    }
    assert!(timer.update(step * 1.5), "due once the time taken passes the interval");
    assert!(!timer.update(step), "and reloaded");
}

/// CCObject::SetActive 0x00698DD5, CCParty::Add 0x00637786 and GameMode::Enter 0x00694B99 write -1 to the timer: the
/// next update's pass is due, whatever time it takes.
#[test]
fn lod_manager_timer_set_to_minus_one_is_due_at_the_next_update() {
    let mut timer = BandCountdown::default();
    assert!(timer.update(0.01));
    timer.ask();
    assert!(timer.update(0.0), "-1 is below 0 with no time taken");
    assert!(!timer.update(0.0));
}

/// A cut's start and a conversation line's show call LodManager::Update with a thousand seconds (0x007E3EE4, 0x0068E714):
/// due however fresh the timer.
#[test]
fn lod_manager_update_with_a_thousand_seconds_is_always_due() {
    let mut timer = BandCountdown::default();
    assert!(timer.update(0.01));
    assert!(!timer.update(0.0));
    assert!(timer.update(1000.0));
}

/// GameMode::Update 0x00694640 and ChunkManager::Update 0x005CA1B0: the camera sets this frame's focus, the LOD pass reads
/// +0x550, then the module update copies the focus there. So a pass reads the focus of the frame before.
#[test]
fn game_mode_update_lod_pass_reads_the_previous_frames_focus() {
    let mut origin = ChunkOrigin::default();
    assert_eq!(origin.point(), None, "nothing copied yet");
    let mut frames = Vec::new();
    for x in [1.0, 2.0, 3.0] {
        let focus = [x, 0.0, 0.0];
        // The pass first, the copy after.
        frames.push(origin.point());
        origin.copy_focus(focus);
    }
    assert_eq!(frames, vec![None, Some([1.0, 0.0, 0.0]), Some([2.0, 0.0, 0.0])]);
    assert_eq!(origin.point(), Some([3.0, 0.0, 0.0]));
}
