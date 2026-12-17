use super::super::phase::PLAYED;
use super::*;
use Phase::{Cast, Cessation, Done, Duration, Impact, Unstarted};

const ALL: &[Phase] = &[Cast, Impact, Duration, Cessation];

/// A tree with clips for the phases named, each 1 s long.
fn tree(phases: &[Phase]) -> (TreeClips, ClipLengths) {
    let has = PLAYED.map(|p| phases.contains(&p));
    (
        TreeClips::new(has),
        ClipLengths::new(has.map(|h| if h { 1.0 } else { 0.0 })),
    )
}

/// An effect of a tree of `phases`, placed, then advanced from outside `advances` times.
fn advanced(phases: &[Phase], held: bool, advances: usize) -> (Phase, bool) {
    let (t, l) = tree(phases);
    let mut life = EffectLife::placed(t, l, held);
    let mut fade = false;
    for _ in 0..advances {
        fade = life.advance().fade_duration;
    }
    (life.phase(), fade)
}

/// `AdvancePhase` (0x007EAC30), asked from outside a clip's end, case by case: the phase it goes to from where it
/// is, and whether the duration's clip fades out. From unstarted it tries the cast (0x007EAC40), then 2, 3, 4
/// (0x007EAC54, 0x007EAC8C, 0x007EACD1); from a phase, only the later ones; from the cessation or done it is done
/// (0x007EAD0F). Only the duration's clip left for the cessation fades (0x007EACFD).
#[test]
fn an_advance_enters_the_next_phase_the_tree_has() {
    let cases: &[(&str, &[Phase], bool, usize, Phase, bool)] = &[
        ("an unstarted effect starts at its cast", ALL, true, 1, Cast, false),
        (
            "a castless one at its impact",
            &[Impact, Duration],
            true,
            1,
            Impact,
            false,
        ),
        (
            "one with a duration alone at its duration",
            &[Duration],
            true,
            1,
            Duration,
            false,
        ),
        (
            "one with a cessation alone at its cessation",
            &[Cessation],
            true,
            1,
            Cessation,
            false,
        ),
        ("from the cast to the impact", ALL, false, 1, Impact, false),
        (
            "from the cast past a missing impact",
            &[Cast, Duration, Cessation],
            false,
            1,
            Duration,
            false,
        ),
        (
            "from the cast to the cessation",
            &[Cast, Cessation],
            false,
            1,
            Cessation,
            false,
        ),
        ("from a lone cast to done", &[Cast], false, 1, Done, false),
        ("from the impact to the duration", ALL, false, 2, Duration, false),
        (
            "from the impact past a missing duration",
            &[Cast, Impact, Cessation],
            false,
            2,
            Cessation,
            false,
        ),
        ("from the impact to done", &[Cast, Impact], false, 2, Done, false),
        (
            "from the duration to the cessation, fading",
            ALL,
            false,
            3,
            Cessation,
            true,
        ),
        (
            "from the duration to done",
            &[Cast, Impact, Duration],
            false,
            3,
            Done,
            false,
        ),
        ("from the cessation to done", ALL, false, 4, Done, false),
        ("done stays done", ALL, false, 5, Done, false),
    ];
    for &(case, phases, held, advances, phase, fade) in cases {
        assert_eq!(advanced(phases, held, advances), (phase, fade), "{case}");
    }
}

/// `StartHeldEffect` (0x0079D810): an unstarted effect is advanced into its first phase; a started one is left
/// (0x0079D827), so a second start does nothing. `EndEffect` (0x00765400) starts it, then advances once more past
/// the phase the start gave.
#[test]
fn a_held_effect_starts_once_at_its_first_phase() {
    let (t, l) = tree(ALL);
    let mut life = EffectLife::placed(t, l, true);
    assert_eq!(life.phase(), Unstarted);
    assert_eq!(life.sound(), None, "an unstarted effect makes no sound");
    assert_eq!(
        life.start_held(),
        Some(PhaseChange {
            to: Cast,
            fade_duration: false
        })
    );
    assert_eq!(life.start_held(), None);
    assert_eq!(life.phase(), Cast);
    life.advance();
    assert_eq!(life.phase(), Impact);
}

/// With no clip, AdvancePhase (0x007EAC30) exhausts the phases without playing a sound
/// or scheduling a clip end. The host (playing/channels.rs) despawns Done effects, so the
/// equivalent live state here is a silent duration, which no clip's end moves on, until StopEffect (0x0079E3E0).
#[test]
fn a_clipless_effect_stays_live_and_silent_until_stopped() {
    let mut life = EffectLife::placed(TreeClips::default(), ClipLengths::default(), false);
    assert_eq!(life.phase(), Duration);
    assert_eq!(life.sound(), None);
    assert_eq!(life.clip_ended(), ClipEnd::Loops);
    assert_eq!(life.stop(), Stop::Destroyed);
    assert_eq!(life.phase(), Done);
}

/// A model kept while its owner lasts starts in its duration where it has one, and past its last phase keeps a
/// duration instead of going; a stop still ends it.
#[test]
fn a_kept_model_keeps_a_duration_while_its_owner_lasts() {
    let (t, l) = tree(ALL);
    assert_eq!(EffectLife::kept(t, l).phase(), Duration);
    let (t, l) = tree(&[Cast]);
    let mut life = EffectLife::kept(t, l);
    assert_eq!(life.phase(), Cast);
    assert_eq!(
        life.clip_ended(),
        ClipEnd::Entered(PhaseChange {
            to: Duration,
            fade_duration: false
        })
    );
    assert_eq!(life.clip_ended(), ClipEnd::Loops);
    assert_eq!(life.stop(), Stop::Destroyed, "no cessation: it goes");
}
