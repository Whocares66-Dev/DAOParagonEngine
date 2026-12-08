use crate::categories::ALL_CATEGORIES;
use crate::event_properties::decibels_to_gain;

use super::*;

#[test]
fn an_order_reads_as_the_engine_parses_it() {
    let o = parse_duck_order("#duck:music, 1000,0,2000,-6").unwrap();
    assert_eq!(o.category, "music");
    assert!((o.attack - 1.0).abs() < 1e-6 && o.hold == 0.0 && (o.release - 2.0).abs() < 1e-6);
    assert!((o.gain - 0.501_187).abs() < 1e-4);
    assert_eq!(parse_duck_order("#duck:ambient,500,0,1000,-60").unwrap().gain, 0.0);
    assert_eq!(parse_duck_order("#duck:ambient,500,0,1000,0").unwrap().gain, 1.0);
    // A positive dB is capped at 1 by DecibelsToGain (0x005B6110): a duck never boosts.
    assert_eq!(parse_duck_order("#duck:ambient,500,0,1000,6").unwrap().gain, 1.0);
    assert!(parse_duck_order("#music:bhm_mage_end").is_none());
    // 0x005B9AB8: the field after the release is a dB, given as a gain by `DecibelsToGain`; junk after the number
    // is ignored.
    let gain = |order: &str| parse_duck_order(order).unwrap().gain;
    assert_eq!(gain("#duck:music,1,1,1,-12 x"), decibels_to_gain(-12.0));
    assert_eq!(gain("#duck:music,1,1,1,"), decibels_to_gain(0.0));
}

/// `ParseEventParameters` 0x005B9750: a negative release (0x005B9B26), hold (0x005B9B30) or attack (0x005B9B3A)
/// drops the order instead of keeping it on the instance; zero is kept. The optional sixth field (the pitch)
/// changes nothing kept.
#[test]
fn an_order_with_a_negative_time_is_dropped() {
    assert!(parse_duck_order("#duck:music,500,0,-1,-6").is_none(), "release");
    assert!(parse_duck_order("#duck:music,500,-1,500,-6").is_none(), "hold");
    assert!(parse_duck_order("#duck:music,-1,0,500,-6").is_none(), "attack");
    assert!(parse_duck_order("#duck:music,0,0,0,-6").is_some());
    assert_eq!(
        parse_duck_order("#duck:footsteps,1,1,1,-20,-0.2"),
        parse_duck_order("#duck:footsteps,1,1,1,-20")
    );
}

/// 0x005B98A4..0x005B9922: the category is the rest before the first comma with its spaces removed; other blanks
/// stay.
#[test]
fn a_duck_category_is_the_rest_before_the_first_comma_without_spaces() {
    assert_eq!(parse_duck_order("#duck: mu sic ,1,1,1,-6").unwrap().category, "music");
    assert_eq!(parse_duck_order("#duck:\tmusic,1,1,1,-6").unwrap().category, "\tmusic");
    assert_eq!(parse_duck_order("#duck:,1,1,1,-6").unwrap().category, ALL_CATEGORIES);
    assert_eq!(parse_duck_order("x#duck:music,1,1,1,-6").unwrap().category, ":music");
}

/// 0x005B997B, 0x005B99E1, 0x005B9A47: each time is the number its field starts with (`wcstod`: blanks skipped,
/// junk after it ignored, 0 for none) times 0.001 (0x00AE7118).
#[test]
fn a_duck_time_is_the_number_its_field_starts_with_in_thousandths() {
    let o = parse_duck_order("#duck:music,  500ms,x,1e3 ,-6").unwrap();
    assert_eq!(o.attack, 500.0 * MS_TO_SECONDS);
    assert_eq!(o.hold, 0.0);
    assert_eq!(o.release, 1000.0 * MS_TO_SECONDS);
}

/// 0x005B9994: a missing comma keeps the rest, which is read again: the last number present fills the fields after
/// it.
#[test]
fn a_missing_duck_field_reads_the_last_number_again() {
    let o = parse_duck_order("#duck:music,500,250").unwrap();
    assert_eq!(o.attack, 500.0 * MS_TO_SECONDS);
    assert_eq!(o.hold, 250.0 * MS_TO_SECONDS);
    assert_eq!(o.release, 250.0 * MS_TO_SECONDS);
    assert_eq!(o.gain, decibels_to_gain(250.0));
    // No comma at all: the category is the whole rest and every field reads it, which starts with no number.
    let bare = parse_duck_order("#duck:music").unwrap();
    assert_eq!(bare.category, "music");
    assert_eq!((bare.attack, bare.hold, bare.release), (0.0, 0.0, 0.0));
    assert_eq!(bare.gain, decibels_to_gain(0.0));
    // A negative number repeated into the later fields drops the order (0x005B9B26).
    assert!(parse_duck_order("#duck:music,-5").is_none());
}

/// An envelope of attack A, hold H, release R (seconds) down to gain G.
pub(super) fn envelope(attack: f32, hold: f32, release: f32, gain: f32) -> DuckEnvelope {
    DuckEnvelope::new(DuckOrder {
        category: "music".into(),
        attack,
        hold,
        release,
        gain,
    })
}

/// An envelope taken to its release's start (timer 0) by its own updates.
pub(super) fn released(attack: f32, hold: f32, release: f32, gain: f32) -> DuckEnvelope {
    let mut e = envelope(attack, hold, release, gain);
    e.step(attack + 1.0, false);
    e.step(hold + 1.0, false);
    assert_eq!((e.stage, e.t), (DuckStage::Release, 0.0));
    e
}

// 0x005B6327..0x005B634D: t += dt, gain = 1 - t·(1 - G)/A.
#[test]
fn the_attack_lowers_the_gain_from_1_by_its_timer() {
    let mut e = envelope(1.0, 0.5, 2.0, 0.5);
    assert_eq!(e.step(0.25, true), Some(0.875));
    assert_eq!(e.step(0.25, true), Some(0.75));
    assert_eq!((e.stage, e.t), (DuckStage::Attack, 0.5));
}

// 0x005B635F..0x005B6366: the attack ends only when the timer is strictly past it.
#[test]
fn the_attack_ends_only_strictly_past_its_length() {
    let mut e = envelope(1.0, 0.5, 2.0, 0.5);
    assert_eq!(e.step(1.0, true), Some(0.5));
    assert_eq!((e.stage, e.t), (DuckStage::Attack, 1.0));
    e.step(0.25, true);
    assert_eq!(e.stage, DuckStage::Hold);
}

// 0x005B6368..0x005B6380: into the hold at exactly G, the timer zeroed, nothing carried over, no further stage.
#[test]
fn the_attack_ends_into_the_hold_at_the_gain_from_0() {
    let mut e = envelope(1.0, 0.0, 2.0, 0.5);
    e.stopped = true;
    // Far past the attack and a zero hold: still only the hold on this update.
    assert!(!e.update(5.0));
    assert_eq!((e.stage, e.t, e.gain), (DuckStage::Hold, 0.0, 0.5));
}

// 0x005B62EE..0x005B62F2: with the stopped flag clear the hold does nothing.
#[test]
fn the_hold_waits_while_the_event_plays() {
    let mut e = envelope(1.0, 0.5, 2.0, 0.5);
    e.step(2.0, true);
    for _ in 0..4 {
        assert_eq!(e.step(10.0, true), Some(0.5));
    }
    assert_eq!((e.stage, e.t), (DuckStage::Hold, 0.0));
}

// 0x005B62F8..0x005B6322: stopped, the hold counts; at t >= H (equality too) the release begins from 0, gain still
// G.
#[test]
fn the_hold_counts_once_stopped_and_releases_at_its_length() {
    let mut e = envelope(1.0, 0.5, 2.0, 0.5);
    e.step(2.0, true);
    assert_eq!(e.step(0.25, false), Some(0.5));
    assert_eq!((e.stage, e.t), (DuckStage::Hold, 0.25));
    assert_eq!(e.step(0.25, false), Some(0.5));
    assert_eq!((e.stage, e.t), (DuckStage::Release, 0.0));
}

// 0x005B6327 reads no stopped flag: a stop in the attack lets it end, then the hold counts from 0.
#[test]
fn a_stop_in_the_attack_does_not_cut_it_short() {
    let mut e = envelope(1.0, 0.5, 2.0, 0.5);
    assert_eq!(e.step(0.5, false), Some(0.75));
    assert_eq!(e.stage, DuckStage::Attack);
    assert_eq!(e.step(0.75, false), Some(0.5));
    assert_eq!((e.stage, e.t), (DuckStage::Hold, 0.0));
    e.step(0.25, false);
    assert_eq!((e.stage, e.t), (DuckStage::Hold, 0.25));
    e.step(0.25, false);
    assert_eq!(e.stage, DuckStage::Release);
}

// 0x005B628A..0x005B62B5: t += dt, gain = G + t·(1 - G)/R.
#[test]
fn the_release_raises_the_gain_from_g_by_its_timer() {
    let mut e = released(1.0, 0.5, 2.0, 0.5);
    assert_eq!(e.step(0.5, false), Some(0.625));
    assert_eq!(e.step(1.0, false), Some(0.875));
    assert_eq!((e.stage, e.t), (DuckStage::Release, 1.5));
}

// 0x005B62C5..0x005B62EB: over only strictly past the release, at gain 1, and that update alone returns true.
#[test]
fn the_release_ends_strictly_past_its_length_at_gain_1_returning_true() {
    let mut e = released(1.0, 0.5, 2.0, 0.5);
    assert!(!e.update(2.0));
    assert_eq!((e.stage, e.gain), (DuckStage::Release, 1.0));
    assert!(e.update(0.25));
    assert_eq!((e.stage, e.gain), (DuckStage::Finished, 1.0));
    assert_eq!(e.step(0.0, false), None);
}

// 0x005B6322, 0x005B6380: the attack's and the hold's ends, and every other update, return false.
#[test]
fn only_the_release_end_returns_true() {
    let mut e = envelope(1.0, 0.5, 2.0, 0.5);
    e.stopped = true;
    assert!(!e.update(0.5));
    assert!(!e.update(1.0)); // into the hold
    assert_eq!(e.stage, DuckStage::Hold);
    assert!(!e.update(0.25));
    assert!(!e.update(0.25)); // into the release
    assert_eq!(e.stage, DuckStage::Release);
    assert!(!e.update(1.0));
    assert!(e.update(1.5));
}

// 0x005B6284 → 0x005B6380: a finished duck does nothing.
#[test]
fn a_finished_duck_does_nothing() {
    let mut e = released(1.0, 0.5, 2.0, 0.5);
    assert!(e.update(3.0));
    let t = e.t;
    for _ in 0..3 {
        assert!(!e.update(5.0));
        assert_eq!((e.stage, e.t, e.gain), (DuckStage::Finished, t, 1.0));
        assert_eq!(e.step(5.0, false), None);
    }
}

// 0x005B6363 (t > A), 0x005B6311 (t >= H), 0x005B62CF (t > R) with zero lengths.
#[test]
fn zero_lengths_pass_on_the_next_update() {
    let mut e = envelope(0.0, 0.0, 0.0, 0.5);
    assert_eq!(e.step(0.01, true), Some(0.5));
    assert_eq!(e.stage, DuckStage::Hold);
    // A zero hold: the stopped update with dt 0 starts the release.
    assert_eq!(e.step(0.0, false), Some(0.5));
    assert_eq!(e.stage, DuckStage::Release);
    assert!(e.update(0.01));
    assert_eq!(e.stage, DuckStage::Finished);
}

/// `SoundDuck::OnStart` 0x005B6240 in each stage, the stopped flag cleared in every one (0x005B6246):
/// - 0x005B624A: in the attack the timer is kept and the stage stays the attack;
/// - 0x005B624C, 0x005B6251..0x005B625D: in the hold the timer is zeroed and it stays held, at the gain while the
///   event plays;
/// - 0x005B624C, 0x005B6254 → 0x005B625F: a release is zeroed and goes to the attack;
/// - 0x005B624C, 0x005B625D → 0x005B625F: a finished duck is zeroed and goes to the attack.
///
/// Then Update: from the release or the end the attack runs again from 0.
#[test]
fn a_start_clears_the_stopped_flag_and_zeroes_all_but_the_attack() {
    let mut e = envelope(1.0, 0.5, 2.0, 0.5);
    e.step(0.5, false);
    assert!(e.stage == DuckStage::Attack && e.stopped);
    e.on_start();
    assert_eq!((e.stage, e.t, e.stopped), (DuckStage::Attack, 0.5, false));
    assert_eq!(e.step(0.25, true), Some(0.625));
    // The attack with its event playing, the stopped flag clear: the timer kept all the same.
    let mut e = envelope(1.0, 0.5, 2.0, 0.5);
    e.step(0.5, true);
    e.on_start();
    assert_eq!((e.stage, e.t), (DuckStage::Attack, 0.5));
    assert_eq!(e.step(0.25, true), Some(0.625));

    let mut e = envelope(1.0, 0.5, 2.0, 0.5);
    e.step(2.0, true);
    e.step(0.25, false);
    assert_eq!((e.stage, e.t, e.stopped), (DuckStage::Hold, 0.25, true));
    e.on_start();
    assert_eq!((e.stage, e.t, e.stopped), (DuckStage::Hold, 0.0, false));
    assert_eq!(e.step(10.0, true), Some(0.5));
    assert_eq!((e.stage, e.t), (DuckStage::Hold, 0.0));
    // The hold entered by a stopped step: the flag cleared as well.
    let mut e = envelope(1.0, 0.5, 2.0, 0.5);
    e.step(2.0, false);
    assert!(e.stage == DuckStage::Hold && e.stopped);
    e.on_start();
    assert!(!e.stopped);
    // A release just made, not yet stepped: the flag cleared.
    let mut e = released(1.0, 0.5, 2.0, 0.5);
    assert!(e.stopped);
    e.on_start();
    assert!(!e.stopped);

    for finished in [false, true] {
        let mut e = released(1.0, 0.5, 2.0, 0.5);
        e.step(if finished { 3.0 } else { 1.0 }, false);
        let stage = [DuckStage::Release, DuckStage::Finished][usize::from(finished)];
        assert!(e.stage == stage && e.stopped && e.t != 0.0);
        if !finished {
            assert_eq!((e.stage, e.t), (DuckStage::Release, 1.0));
        }
        e.on_start();
        assert_eq!((e.stage, e.t, e.stopped), (DuckStage::Attack, 0.0, false));
        assert_eq!(e.step(0.5, true), Some(0.75));
        assert_eq!((e.stage, e.t, e.stopped), (DuckStage::Attack, 0.5, false));
    }
}
