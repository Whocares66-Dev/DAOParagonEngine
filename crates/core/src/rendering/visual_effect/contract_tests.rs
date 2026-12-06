//! The visual effects' contract (the area's page, part 5), one test a property, at core's boundary: what a player sees
//! of an effect's life. Two properties are the host's alone and have no test here: a handle already live answered as
//! itself (`VfxManager::Place` 0x0079EDC0; render/vfx/start.rs keeps the live keys) and every effect destroyed at a
//! load or an area's unload (0x006C5E40, 0x00684760; the level's entities despawned).

use super::ending::{EffectObjects, Ending, Endings};
use super::phases::{ClipEnd, ClipLengths, EffectLife, PLAYED, Phase, PhaseChange, PhaseSound, Stop, TreeClips};
use super::placement::{OwnerAttach, Place, UNTURNED, add_effect_to_scene, attach_to_owner_model, follow_owner, tint};
use crate::math::Vec3;

/// A tree with clips for the phases named, each `seconds` long.
fn tree(phases: &[Phase], seconds: f32) -> (TreeClips, ClipLengths) {
    let has = PLAYED.map(|p| phases.contains(&p));
    (
        TreeClips::new(has),
        ClipLengths::new(has.map(|h| if h { seconds } else { 0.0 })),
    )
}

use Phase::{Cast, Cessation, Done, Duration, Impact, Unstarted};
const ALL: &[Phase] = &[Cast, Impact, Duration, Cessation];

/// Property 1 (0x0079E8A0, 0x007EA550, 0x0079D9F0): an effect whose owner's model cannot take it, or a crust row with
/// no target (one an area places: its target is in no scene), is not placed: no scene, or no join.
#[test]
fn an_effect_with_nowhere_to_go_is_not_placed() {
    let shown = 1;
    assert_eq!(
        add_effect_to_scene(Some(shown), Some(None), None),
        None,
        "a crust row the area places"
    );
    assert_eq!(
        add_effect_to_scene(Some(shown), None, None),
        Some(shown),
        "any other row the area places"
    );
    assert_eq!(
        attach_to_owner_model::<u32>(Some(None), None, true, false, false),
        None,
        "an owner with no model"
    );
    assert_eq!(
        attach_to_owner_model::<u32>(None, None, true, false, false),
        None,
        "an owner not found"
    );
    assert_eq!(
        attach_to_owner_model(Some(Some(5)), None, false, false, false),
        None,
        "no effect model"
    );
    assert_eq!(
        attach_to_owner_model(Some(Some(5)), None, true, false, false),
        Some(OwnerAttach::Bound(5))
    );
}

/// Property 2 (0x0079D9F0, 0x007EAC30, 0x0079D810): placed not held, an effect is in the first of cast, impact,
/// duration and cessation its tree has; placed held, it is in none and silent until started, which starts it the same
/// way.
#[test]
fn a_placed_effect_starts_at_its_first_phase_unless_held() {
    for (phases, first) in [
        (ALL, Cast),
        (&[Impact, Duration][..], Impact),
        (&[Duration, Cessation][..], Duration),
    ] {
        let (t, l) = tree(phases, 1.0);
        assert_eq!(EffectLife::placed(t, l, false).phase(), first, "{phases:?}");
        let mut held = EffectLife::placed(t, l, true);
        assert_eq!((held.phase(), held.sound()), (Unstarted, None), "{phases:?}");
        held.start_held();
        assert_eq!(held.phase(), first, "{phases:?}");
    }
}

/// Property 3 (0x0079E3A0, 0x007EAC30): a cast's or an impact's clip ends into the next phase the tree has; the
/// cessation's end, or an end with no later phase, destroys the effect; a duration does not end by itself.
#[test]
fn an_effect_moves_on_as_its_clips_end_and_goes_after_its_last() {
    let (t, l) = tree(ALL, 1.0);
    let mut life = EffectLife::placed(t, l, false);
    let entered = |to| {
        ClipEnd::Entered(PhaseChange {
            to,
            fade_duration: false,
        })
    };
    assert_eq!(life.clip_ended(), entered(Impact));
    assert_eq!(life.clip_ended(), entered(Duration));
    assert_eq!(life.clip_ended(), ClipEnd::Loops, "the duration lasts");
    assert_eq!(life.phase(), Duration);
    let (t, l) = tree(&[Cast, Cessation], 1.0);
    let mut life = EffectLife::placed(t, l, false);
    assert_eq!(life.clip_ended(), entered(Cessation));
    assert_eq!(life.clip_ended(), ClipEnd::Destroyed, "the cessation's end");
    let (t, l) = tree(&[Impact], 1.0);
    assert_eq!(
        EffectLife::placed(t, l, false).clip_ended(),
        ClipEnd::Destroyed,
        "no later phase"
    );
}

/// Property 4 (0x0079E3E0, 0x007E9AD0): a stop that is not immediate, phase by phase and tree by tree.
#[test]
fn a_stop_plays_the_cessation_or_lets_the_effect_play_out() {
    // (case, the tree's phases, advances after placing, held, the stop's answer, the phase after)
    type Case = (&'static str, &'static [Phase], usize, bool, Stop, Phase);

    let cessation = |fade_duration| {
        Stop::Entered(PhaseChange {
            to: Cessation,
            fade_duration,
        })
    };
    let cases: &[Case] = &[
        (
            "an impact without a duration plays out",
            &[Cast, Impact, Cessation],
            0,
            false,
            Stop::PlaysOut,
            Cast,
        ),
        (
            "the cast stops into the cessation",
            ALL,
            0,
            false,
            cessation(false),
            Cessation,
        ),
        (
            "the impact stops into the cessation",
            ALL,
            1,
            false,
            cessation(false),
            Cessation,
        ),
        (
            "the duration fades into the cessation",
            ALL,
            2,
            false,
            cessation(true),
            Cessation,
        ),
        (
            "no cessation: gone at once",
            &[Cast, Duration],
            1,
            false,
            Stop::Destroyed,
            Done,
        ),
        (
            "in the cessation: nothing changes",
            ALL,
            3,
            false,
            Stop::PlaysOut,
            Cessation,
        ),
        ("not started: gone at once", ALL, 0, true, Stop::Destroyed, Done),
        ("done: gone at once", ALL, 4, false, Stop::Destroyed, Done),
    ];
    for &(case, phases, advances, held, answer, after) in cases {
        let (t, l) = tree(phases, 1.0);
        let mut life = EffectLife::placed(t, l, held);
        for _ in 0..advances {
            life.advance();
        }
        assert_eq!(life.stop(), answer, "{case}");
        assert_eq!(life.phase(), after, "{case}");
    }
    let (t, l) = tree(ALL, 1.0);
    let mut stopped = EffectLife::placed(t, l, false);
    stopped.stop();
    assert_eq!(
        stopped.clip_ended(),
        ClipEnd::Destroyed,
        "the cessation's end after a stop"
    );
}

/// Property 5 (0x007EA220, 0x007E9B80, 0x007E9910): entering a phase plays its row's sound: the impact's and the
/// cessation's once, the duration's as an instance that follows the effect; the cast and an unstarted or clipless phase
/// play none.
#[test]
fn each_phase_entered_plays_its_rows_sound() {
    let (t, l) = tree(ALL, 1.0);
    let mut life = EffectLife::placed(t, l, false);
    let mut heard = vec![life.sound()];
    for _ in 0..3 {
        life.advance();
        heard.push(life.sound());
    }
    assert_eq!(
        heard,
        [
            None,
            Some(PhaseSound::Impact),
            Some(PhaseSound::Duration),
            Some(PhaseSound::Cessation)
        ]
    );
    assert!(PhaseSound::Duration.follows_the_effect());
    assert!(!PhaseSound::Impact.follows_the_effect() && !PhaseSound::Cessation.follows_the_effect());
    let clipless = EffectLife::placed(TreeClips::default(), ClipLengths::default(), false);
    assert_eq!((clipless.phase(), clipless.sound()), (Duration, None));
}

/// Property 6 (0x0079EC20 and its callers 0x0069A140, 0x006BAFE0, 0x006978C0, 0x0068A7E0): an object destroyed stops
/// its effects gracefully; a creature destroyed, an object made inactive or an area left ends them at once.
#[test]
fn an_objects_end_ends_its_effects() {
    const CREATURE: u32 = 1;
    const PLACEABLE: u32 = 2;
    const AREA: u32 = 3;
    let on = |object| EffectObjects::create(object, false, None);
    let mut endings = Endings::new(vec![(PLACEABLE, true), (CREATURE, false)], &[], [], None);
    assert_eq!(
        endings.ending(on(PLACEABLE), Some((PLACEABLE, 1)), None),
        Some(Ending::Stop)
    );
    assert_eq!(
        endings.ending(on(CREATURE), Some((CREATURE, 1)), None),
        Some(Ending::Destroy)
    );
    let mut endings = Endings::new(vec![], &[(PLACEABLE, false)], [], Some(AREA));
    assert_eq!(
        endings.ending(on(PLACEABLE), Some((PLACEABLE, 1)), None),
        Some(Ending::Destroy)
    );
    assert_eq!(endings.ending(on(AREA), Some((AREA, -1)), None), Some(Ending::Destroy));
}

/// Property 7 (0x0079EE20, 0x007EA550, 0x005502D0): while the game is paused an effect of a `PauseAnimate` row runs on
/// the real clock (its model's flag 0x2000); any other stands, its game clock giving no time.
#[test]
fn a_pause_animate_effect_goes_on_while_the_game_is_paused() {
    use crate::rendering::scene_object::{ANIMATION_SPEED, PAUSE_ANIMATE, frame_delta};
    let (paused_game, real) = (0.0, 0.05);
    assert_eq!(frame_delta(PAUSE_ANIMATE, paused_game, real, ANIMATION_SPEED), real);
    assert_eq!(frame_delta(0, paused_game, real, ANIMATION_SPEED), 0.0);
}

/// Property 8 (0x007EA550): of a row's models by size, an owner of size s takes the nearest (the smaller on a tie, the
/// first below the first size, the last above the last), scaled by s over its size; the tint is the caller's, else the
/// row's.
#[test]
fn an_effect_takes_the_model_nearest_its_owners_size() {
    use crate::rendering::emitter::model_for_size;
    let sizes = [
        ("small".to_owned(), 1.0),
        ("medium".to_owned(), 2.0),
        ("large".to_owned(), 4.0),
    ];
    let chose = |s| model_for_size(&sizes, s);
    assert_eq!(chose(0.5), Some(("small".to_owned(), 0.5)));
    assert_eq!(chose(1.5), Some(("small".to_owned(), 1.5)), "a tie takes the smaller");
    assert_eq!(chose(1.6), Some(("medium".to_owned(), 0.8)));
    assert_eq!(chose(8.0), Some(("large".to_owned(), 2.0)));
    assert_eq!(
        chose(0.0),
        Some(("small".to_owned(), 1.0)),
        "no size: the first at the caller's scale"
    );
    assert_eq!(tint(None, "0xFF00FF00"), Some([0.0, 1.0, 0.0, 1.0]));
    assert_eq!(tint(Some([1.0; 4]), "0xFF00FF00"), Some([1.0; 4]));
}

/// Property 9 (0x0079D580, 0x0079D690, 0x00543BD0): an effect that is not crust-bound stands at its owner's position
/// and, unless its row is `FixedOrientation`, turns with its owner; a fixed one keeps the orientation it was made with.
#[test]
fn an_effect_follows_its_owner_and_a_fixed_one_does_not_turn() {
    let owner = Place {
        position: Vec3::new(4.0, 5.0, 0.5),
        orientation: Vec3::new(1.0, 0.0, 0.0),
    };
    let effect = Place {
        position: Vec3::ZERO,
        orientation: UNTURNED,
    };
    assert_eq!(follow_owner(effect, owner, false), owner);
    assert_eq!(
        follow_owner(effect, owner, true),
        Place {
            position: owner.position,
            orientation: UNTURNED
        }
    );
    assert!(
        OwnerAttach::Crust(1).crust_bound(),
        "a crust-bound effect moves with the owner's hooks instead"
    );
}
