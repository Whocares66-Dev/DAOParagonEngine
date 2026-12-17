//! The animation base's contract, asked at the area's boundary: what a script, a player or a save sees of what a body
//! plays. One test a property of the page's part 5 (properties 1 to 4, 7 and 9, and the body overlay's weight), each
//! naming the exe functions it stands on. The controllers' properties (5, 6, 8, 10: the movement animation, root
//! motion, the look-at, the sync tie) are their own page's.
//!
//! Exact properties (a row, a state, an order, a count) are compared exactly; weights and speeds, continuous values,
//! to a tolerance.

use crate::animation::clip_end::{AnimationDone, EndedClip, clip_done};
use crate::animation::clip_set::{Sampling, WeightTween};
use crate::animation::play::{Animation, Played, play};
use crate::animation::playing::{MOVEMENT_TREE, PAUSE, PlayingRows};
use crate::animation::trees::{APPLY, AppearanceTrees, Playing, REMOVE, TreeSet};
use crate::math::Vec3;
use crate::tables::GLOBAL_VALUE_COLUMN;
use crate::test_support::{Tables, creature, world};

/// Rows of the Animations table the tests play: a loop, a one-shot that hands to it, a look row (its `Type` bit 1),
/// a row the creature lacks whose `Replacement` it has, and a row the creature lacks with no replacement.
const LOOP: i32 = 600;
const ATTACK: i32 = 601;
const LOOK: i32 = 602;
const MISSING: i32 = 603;
const STAND_IN: i32 = 604;
const ABSENT: i32 = 605;
const ROWS: Tables = Tables {
    ints: &[
        (crate::tables::anim_base::ID, "Type", LOOP, 1),
        (crate::tables::anim_base::ID, "TransitionTo", ATTACK, LOOP),
        (crate::tables::anim_base::ID, "Type", LOOK, 2),
        (crate::tables::anim_base::ID, "Replacement", MISSING, STAND_IN),
    ],
    ..Tables::NONE
};

/// The rows the test creature has a clip for.
fn has(row: i32) -> bool {
    matches!(row, PAUSE | LOOP | ATTACK | LOOK | STAND_IN)
}

/// A play on the test creature at speed 1 and `blend`, every row's step a second long.
fn play_on(w: &mut crate::world::World, c: u32, row: i32, blend: f32) -> Option<Played> {
    let animation = Animation {
        base: true,
        has: &has,
        step_ms: &|_| 1000,
    };
    play(w, &ROWS, c, row, blend, false, &animation)
}

/// Property 1 (`GetPlayingAnimation` 0x006956B0, `AnimBase::SetCurrentAnimation` 0x00A5FCC0, `WeightTween::SetLinear`
/// 0x00815130, `CCObject::Play` 0x0069B3D0, `Animation::BlendLength` 0x00694FE0): a play makes its row the playing one
/// at once and the one before it the previous; its clip's weight rises at `blend` a second (2.5: in 0.4 s) and the
/// previous clip's falls at the same; -1.0 is at once; the code -2.0 fades over a fifth of the row's step (a 1 s step:
/// 0.2 s, the blend 5.0). A loop asked again is still the row played: the previous row is that row too. Exact: the rows
/// and the blend code's rate. Tolerance: the weights.
#[test]
fn a_play_makes_its_row_the_playing_one_at_once_and_blends_at_its_rate() {
    let mut rows = PlayingRows::default();
    rows.play(LOOP, Some(&ROWS));
    rows.play(ATTACK, Some(&ROWS));
    assert_eq!((rows.current(), rows.previous()), (ATTACK, LOOP));
    rows.play(LOOP, Some(&ROWS));
    rows.play(LOOP, Some(&ROWS));
    assert_eq!((rows.current(), rows.previous()), (LOOP, LOOP));

    let (mut rising, mut falling) = (WeightTween::at(0.0), WeightTween::at(1.0));
    rising.set_weight(1.0, 2.5);
    falling.set_weight(0.0, 2.5);
    let (up, down) = (rising.update(0.2), falling.update(0.2));
    assert!((up - 0.5).abs() < 1e-5 && (down - 0.5).abs() < 1e-5, "{up} {down}");
    let (up, down) = (rising.update(0.2), falling.update(0.2));
    assert!((up - 1.0).abs() < 1e-5 && down.abs() < 1e-5, "{up} {down}");
    let mut at_once = WeightTween::at(0.0);
    at_once.set_weight(1.0, -1.0);
    assert_eq!(at_once.weight(), 1.0);

    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let played = play_on(&mut w, c, ATTACK, -2.0).expect("played");
    assert!((played.blend - 5.0).abs() < 1e-5, "{}", played.blend);
}

/// Property 2 (`CCObject::OnAnimEventAnimationDone` 0x00696C50, `SetNextAnimationIfNotLooping` 0x00A5F480,
/// `FadeOutFinishedAnimation` 0x00694E90): a one-shot that is still the row playing hands on at its end to its next
/// row, its `TransitionTo`, and its root motion's targets are let go; the end of a row no longer playing does nothing;
/// a clip played over the body fades out instead. Exact.
#[test]
fn a_one_shot_still_playing_hands_on_to_its_next_row_at_its_end() {
    let mut rows = PlayingRows::default();
    rows.play(ATTACK, Some(&ROWS));
    assert_eq!(rows.next(), LOOP, "the attack's TransitionTo");

    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let attack = EndedClip {
        row: ATTACK,
        looping: false,
        sampling: Sampling::Normal,
    };
    w.creature_data_mut(c).root_motion.run_without_clip();
    assert_eq!(
        clip_done(&mut crate::scripting::delivery::functions(&mut w).game, c, attack, LOOP),
        AnimationDone::Handled,
        "no longer playing"
    );
    assert!(w.creature_data(c).root_motion.is_lunging());
    let done = clip_done(
        &mut crate::scripting::delivery::functions(&mut w).game,
        c,
        attack,
        rows.current(),
    );
    assert_eq!(done, AnimationDone::PlayNext);
    assert!(!w.creature_data(c).root_motion.is_lunging());
    let flinch = EndedClip {
        sampling: Sampling::Override,
        ..attack
    };
    assert_eq!(
        clip_done(
            &mut crate::scripting::delivery::functions(&mut w).game,
            c,
            flinch,
            ATTACK
        ),
        AnimationDone::FadeOut
    );
}

/// Property 3 (`CCObject::Play` 0x0069B3D0, `CCObject::UpdateMovement` 0x00697C90): a row the creature lacks plays its
/// `Replacement` if the creature has that, one hop, else nothing; a look row is queued as a request and plays nothing
/// on the body; the pause's speed is the asked speed plus `(rand() % 90) / 100 - 0.45`, one draw of the C runtime's
/// stream. Exact: the rows, the queue, the draw. Tolerance: the speed.
#[test]
fn a_play_falls_back_to_the_replacement_queues_a_look_row_and_varies_the_pause() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    assert_eq!(play_on(&mut w, c, MISSING, 3.0).map(|p| p.row), Some(STAND_IN));
    assert_eq!(play_on(&mut w, c, ABSENT, 3.0), None);

    assert_eq!(play_on(&mut w, c, LOOK, 3.0), None, "nothing played on the body");
    assert_eq!(w.animation_requests(c).map(|r| r.once.len()), Some(1));

    let mut stream = *w.random();
    let expected = 1.0 + ((f64::from(stream.crt_rand() % 90) / 100.0) - 0.45) as f32;
    let pause = play_on(&mut w, c, PAUSE, 3.0).expect("played");
    assert!((pause.speed - expected).abs() < 1e-6, "{} {expected}", pause.speed);
    assert_eq!(*w.random(), stream, "one draw");
}

/// Property 4 (`AnimBase::FindNodeByAnimationId` 0x00A5E500, `CCCreature::SetCombatTrees` 0x006A7F30,
/// `CCCreature::ApplyAnimationTree` 0x006B5B30): a row plays the clip of the first tree in the creature's order that
/// has it; with the combat trees on the combat tree is searched before the explore tree, off the reverse; removing the
/// tree the playing row's clip comes from plays it again: the row itself if it loops, else the pause. Exact.
#[test]
fn a_row_plays_from_the_first_tree_that_has_it_and_a_removed_tree_replays_the_row() {
    let trees = AppearanceTrees {
        model: "explore".into(),
        combat_model: "combat".into(),
        ..AppearanceTrees::default()
    };
    let mut set = TreeSet::for_appearance(&trees, false, &|_| false);
    let both = |tree: &str, row: i32| (row == ATTACK).then(|| tree.to_owned());
    assert_eq!(set.find_node_by_animation_id(ATTACK, both).as_deref(), Some("explore"));
    set.set_combat_trees(true, &trees, &[]);
    assert_eq!(set.find_node_by_animation_id(ATTACK, both).as_deref(), Some("combat"));
    set.set_combat_trees(false, &trees, &[]);
    assert_eq!(set.find_node_by_animation_id(ATTACK, both).as_deref(), Some("explore"));

    set.apply(APPLY, "lent", None);
    let from_lent = |tree: &str, row: i32| tree == "lent" && row == LOOP;
    let replay = |set: &mut TreeSet, loops: bool| {
        set.apply(
            REMOVE,
            "lent",
            Some(Playing {
                row: LOOP,
                loops,
                has: &from_lent,
            }),
        )
    };
    assert_eq!(replay(&mut set.clone(), true), Some(LOOP));
    assert_eq!(replay(&mut set, false), Some(PAUSE));
    assert_eq!(set.index_of("lent"), None);
}

/// Property 7 (`ClientAIMaster::Update` 0x0064A2D0, `CCObject::DispatchAnimationEvents` 0x0069A600,
/// `CCCreature::OnAnimationEvent` 0x006C0BF0, `CCObject::OnAnimationEvent` 0x00694EE0): a clip's event is heard a frame
/// after it was raised, once, through the creature's reader of its kind, then the movement's animation, then the reader
/// every object has, which hands a BlendStart to the body whose clip it is. Exact: the order.
#[test]
fn a_clip_event_is_heard_a_frame_late_by_its_reader_the_movement_then_every_objects_reader() {
    use crate::game::commands::contract_tests::{FRAME_MS, Stage};
    const HIDE_NODE: u32 = 39;
    const BLEND_START: u32 = 11;
    let mut s = Stage::new();
    let c = s.creature(Vec3::ZERO);
    s.show(c);
    s.raise(c, HIDE_NODE, "hood");
    s.raise(c, BLEND_START, "");
    assert!(s.heard.order.is_empty(), "raised, not yet heard");
    s.frame(FRAME_MS);
    assert_eq!(s.heard.order, ["node", "movement", "movement", "blend start"]);
    assert_eq!(s.heard.blend_starts, [(c, String::new())]);
    s.frame(FRAME_MS);
    assert_eq!(s.heard.order.len(), 4, "heard once");
}

/// Property 9 (`CCCreature::UpdateIdleTwitch` 0x006AB6E0, `ResetTwitchCountdown` 0x006A59D0, `PickPauseTwitchAnimation`
/// 0x006A01E0): a creature standing in its pause out of combat with no command, the party beside it, whose countdown
/// has run out queues a PlayAnimation of row 640 + rand() % 5 with loops -1, a 400 ms lead, played next and
/// interruptible (the exe's ints 2 and 5 and flags 4 and 7), turns its look-at back to neutral and rolls a new
/// countdown of its row's wait plus up to half of it again; standing in any other row, the countdown waits. Exact.
#[test]
fn an_idle_creature_twitches_when_its_countdown_runs_out() {
    use crate::animation::idle_twitch::{Frame, Party, TWITCH_FIRST, base_ms, update};
    use crate::game::commands::PLAY_ANIMATION;
    use crate::game::commands::queue::PLAY_INTERRUPTIBLE_FLAG;
    // The PlayAnimation command's ints as Paragon's queue holds them: [row, loops, play next, blend in, next, lead].
    const LOOPS_INT: usize = 1;
    const PLAY_NEXT_INT: usize = 2;
    const LEAD_INT: usize = 5;
    // globals.gda's idle waits, rows 12 to 15 of its Value column, as shipped.
    let waits = [(12, 12_000.0), (13, 6_000.0), (14, 10_000.0), (15, 5_000.0)]
        .into_iter()
        .fold(crate::test_support::TableRows::default(), |t, (row, ms)| {
            t.float_hashed(crate::TABLE_GLOBAL, GLOBAL_VALUE_COLUMN, row, ms)
        });
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let mode = crate::gui::GameMode::Explore;
    let party = Party {
        controlled: w.hero(),
        mode,
    };
    let wait = base_ms(
        &waits,
        mode,
        false,
        crate::game::combat::hostile_to(&w, c, party.controlled),
    );
    let standing = |playing| Frame {
        elapsed_ms: 1,
        playing: Some(playing),
        combat_trees: false,
        command_ended: false,
    };
    w.insert_twitch_countdown(c, 0);
    update(&mut w, c, &party, &standing(LOOP), &waits);
    assert_eq!(
        w.twitch_countdown(c),
        Some(&crate::animation::idle_twitch::TwitchCountdown(0)),
        "busy: the countdown waits"
    );
    assert!(w.orders(c).unwrap().commands.is_empty());

    update(&mut w, c, &party, &standing(PAUSE), &waits);
    let o = w.orders(c).unwrap();
    let twitch = o.commands.iter().find(|q| q.kind == PLAY_ANIMATION).expect("queued");
    assert!(
        (TWITCH_FIRST..TWITCH_FIRST + 5).contains(&twitch.ints[0]),
        "{}",
        twitch.ints[0]
    );
    assert_eq!(
        (
            twitch.ints[LOOPS_INT],
            twitch.ints[PLAY_NEXT_INT],
            twitch.ints[LEAD_INT]
        ),
        (-1, 1, 400)
    );
    assert!(twitch.flags[PLAY_INTERRUPTIBLE_FLAG]);
    assert!(crate::test_support::look_at_switches(&w, c).contains(&false));
    let next = w.twitch_countdown(c).unwrap().0;
    assert!((wait..wait + wait / 2).contains(&next), "{next}");
}

/// The body overlay (`AnimWeightRequests::Apply` 0x007F4A50): its weight is the largest raise times every scale,
/// clamped to 0..=1. Tolerance.
#[test]
fn the_body_overlay_weighs_the_largest_raise_times_every_scale() {
    use crate::animation::body_overlay::{RequestKind, WeightRequests};
    let mut r = WeightRequests::default();
    r.set_request(0, RequestKind::Raise, 0.2, 0.0, false);
    r.set_request(1, RequestKind::Raise, 0.8, 0.0, false);
    r.set_request(2, RequestKind::Scale, 0.5, 0.0, false);
    assert!((r.combined() - 0.4).abs() < 1e-6, "{}", r.combined());
    r.set_request(3, RequestKind::Scale, 4.0, 0.0, false);
    assert_eq!(r.combined(), 1.0);
}

/// Before its first play a body is in the movement tree and its next row is the pause (`AnimBase::AnimBase`
/// 0x00A60B50): a statue made before any play plays the pause. Exact.
#[test]
fn a_body_before_its_first_play_is_in_the_movement_tree_and_hands_to_the_pause() {
    let rows = PlayingRows::default();
    assert_eq!(
        (rows.current(), rows.previous(), rows.next()),
        (MOVEMENT_TREE, MOVEMENT_TREE, PAUSE)
    );
}

// The contracts below were checked with objdump -d --x86-asm-syntax=intel against
// the GOG DAOrigins.exe, with daodecomp/src/{Animation,Game} as a secondary reference.
// Addresses identify instructions, not merely symbols copied from the Rust module.
mod gog {
    use super::*;
    use crate::animation::look_at::{EyePlacement, Globals, Mode, PartConfig, Slot2, Which};
    use crate::animation::looking::{Heard, Look, LookAt, Track, writes_heard};
    use crate::animation::{body_overlay as overlay, character, clip_end, face, idle_twitch, tilt};
    use crate::gui::GameMode;
    use crate::math::Quat;

    fn looker() -> LookAt {
        LookAt::new(PartConfig::shipped(), [Some(1.0); 3], Globals::shipped())
    }

    fn placement() -> EyePlacement {
        EyePlacement {
            position: Vec3::ZERO,
            rotation: Some(Quat::IDENTITY),
            up: Some(Quat::IDENTITY),
        }
    }

    fn frame(object: u32) -> Look<'static> {
        Look {
            object: Some(object),
            dt: 1.0,
            eye: Vec3::ZERO,
            forward: Vec3::Y,
            dead: false,
            far: false,
            player: object,
            track: None,
            cut_steps: &[],
        }
    }

    fn turns(look: &LookAt) -> [Quat; 3] {
        [Which::Eyes, Which::Head, Which::Body].map(|p| look.part(p).current())
    }

    fn neutral_turns(look: &LookAt) {
        for q in turns(look) {
            assert!(
                q.x.abs() < 1e-5 && q.y.abs() < 1e-5 && q.z.abs() < 1e-5 && (q.w.abs() - 1.0).abs() < 1e-5,
                "{q:?}"
            );
        }
    }

    /// Enable: 0x006CAB08 skips mode 1; 0x006CAB18 sets it and 0x006CAB24 applies dt=0.
    /// SetTargetSlot: 0x006CA961 compares owner, 0x006CA969 stores -1 for self.
    #[test]
    fn looking_starts_automatic_and_cursor_writes_replace_or_clear_only_slot_two() {
        let mut look = looker();
        assert_eq!(look.mode(), Mode::Automatic);
        assert_eq!(look.slots(), [None; 3]);
        neutral_turns(&look);
        look.set_cursor_target(10, Slot2::Set(20));
        assert_eq!(look.slots(), [None, Some(20), None]);
        look.set_cursor_target(10, Slot2::Set(10));
        assert_eq!(look.slots(), [None; 3]);
        look.set_cursor_target(10, Slot2::Set(20));
        look.set_cursor_target(10, Slot2::Clear);
        assert_eq!(look.slots(), [None; 3]);
    }

    /// 0x006CA978 stores a non-self target verbatim; conversation callers use slot 1.
    /// Writes must survive until all figures have heard them, then be drained together.
    #[test]
    fn looking_conversation_writes_are_ordered_owner_local_and_drained() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::Y);
        let mut look = looker();
        w.look_at(b).unwrap().set_conversation_target(Some(a));
        for target in [Some(b), None, Some(a), Some(b)] {
            w.look_at(a).unwrap().set_conversation_target(target);
        }
        look.take_writes(&w, a);
        assert_eq!(look.slots()[0], Some(b));
        assert_eq!(w.look_at_written(a).unwrap().conversation_targets().len(), 4);
        writes_heard(&mut w);
        assert!(w.look_at_written(a).is_none() && w.look_at_written(b).is_none());
        look.take_writes(&w, a);
        assert_eq!(look.slots()[0], Some(b));
    }

    /// Disable: 0x006C9E60 ignores off, else 0x006C9E69 sets returning.
    /// ResumeLookAt: 0x006A0050 skips a missing model; 0x006A0089 preserves returning.
    #[test]
    fn looking_resume_preserves_returning_and_needs_a_model_to_enable_off() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let mut look = looker();
        w.look_at(c).unwrap().disable();
        w.look_at(c).unwrap().resume();
        let mut heard = Heard {
            object: Some(c),
            playing: Some(1),
            ..Heard::default()
        };
        look.hear(&w, &heard);
        assert_eq!(look.mode(), Mode::Returning);
        writes_heard(&mut w);
        look.neutral();
        w.look_at(c).unwrap().resume();
        heard.playing = None;
        look.hear(&w, &heard);
        assert_eq!(look.mode(), Mode::Off);
        heard.playing = Some(1);
        look.hear(&w, &heard);
        assert_eq!(look.mode(), Mode::Automatic);
    }

    /// 0x006A0065-0x006A006F: DisableLookAt wins even over an already automatic look.
    #[test]
    fn looking_resume_of_a_disabling_row_snaps_off() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let mut look = looker();
        look.set_look_at_offset(30.0, 10.0);
        look.look(&mut w, &frame(c));
        w.look_at(c).unwrap().resume();
        look.hear(
            &w,
            &Heard {
                object: Some(c),
                playing: Some(5),
                disables_look_at: true,
                ..Heard::default()
            },
        );
        assert_eq!(look.mode(), Mode::Off);
        neutral_turns(&look);
    }

    /// Enable 0x006CAB00 and Disable 0x006C9E60 are calls in sequence, not a combined boolean.
    #[test]
    fn looking_pause_and_revival_switches_keep_call_order() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        for (switches, expected) in [([false, true], Mode::Automatic), ([true, false], Mode::Returning)] {
            writes_heard(&mut w);
            let mut look = looker();
            for on in switches {
                if on {
                    w.look_at(c).unwrap().enable();
                } else {
                    w.look_at(c).unwrap().disable();
                }
            }
            look.hear(
                &w,
                &Heard {
                    object: Some(c),
                    ..Heard::default()
                },
            );
            assert_eq!(look.mode(), expected);
        }
    }

    /// SetLookAtEnabled: 0x0069EA77 resets before clearing +0x76C; 0x0069EA87 only sets
    /// the byte when already disabled. Update's dead/disabled exits: 0x006CADBB, 0x006CADD3.
    #[test]
    fn looking_script_disable_resets_and_holds_until_reenabled() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let mut look = looker();
        look.set_look_at_offset(30.0, 10.0);
        look.look(&mut w, &frame(c));
        w.look_at(c).unwrap().set_look_at_enabled(false);
        look.hear(
            &w,
            &Heard {
                object: Some(c),
                ..Heard::default()
            },
        );
        neutral_turns(&look);
        writes_heard(&mut w);
        look.look(&mut w, &frame(c));
        neutral_turns(&look);
        w.look_at(c).unwrap().set_look_at_enabled(true);
        look.hear(
            &w,
            &Heard {
                object: Some(c),
                ..Heard::default()
            },
        );
        look.look(&mut w, &frame(c));
        assert_ne!(turns(&look), [Quat::IDENTITY; 3]);
    }

    /// Update's dead branch 0x006CADD3 and far/un-aimed branch 0x006CADFB return
    /// before SetTargetPosition or Apply, so neither may advance an existing turn.
    #[test]
    fn looking_dead_and_far_unaimed_hold_the_pose() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let mut look = looker();
        look.set_look_at_offset(25.0, 5.0);
        look.look(&mut w, &frame(c));
        let before = turns(&look);
        look.set_look_at_offset(-25.0, -5.0);
        for (dead, far) in [(true, false), (false, true)] {
            look.look(&mut w, &Look { dead, far, ..frame(c) });
            assert_eq!(turns(&look), before);
        }
    }

    /// 0x006CAECC composes the eye reference only in mode 1. Other modes, dead and
    /// far owners bypass placement (0x006CAE1A and the preceding early exits).
    #[test]
    fn looking_eye_placement_is_gated_by_mode_life_and_distance() {
        let mut look = looker();
        let eye = EyePlacement {
            rotation: Some(Quat::from_yaw_pitch_roll(90.0, 0.0, 0.0)),
            ..placement()
        };
        assert!((look.place_eyes(&eye, false, false) + Vec3::X).length() < 1e-4);
        assert_eq!(look.place_eyes(&eye, true, false), Vec3::Y);
        assert_eq!(look.place_eyes(&eye, false, true), Vec3::Y);
        look.neutral();
        assert_eq!(look.place_eyes(&eye, false, false), Vec3::Y);
    }

    /// Cut bind ResetToNeutral at 0x007F25CB; teardown resets and resumes at
    /// 0x007F2AB2/0x007F2AE9. The conversation retains the binding until it also ends.
    #[test]
    fn looking_cut_binding_waits_for_both_cut_and_conversation_to_end() {
        let w = crate::world::World::default();
        let mut look = looker();
        look.hear(
            &w,
            &Heard {
                acting: true,
                ..Heard::default()
            },
        );
        assert!(look.is_bound());
        look.hear(
            &w,
            &Heard {
                talking: true,
                ..Heard::default()
            },
        );
        assert!(look.is_bound());
        look.hear(
            &w,
            &Heard {
                playing: Some(1),
                ..Heard::default()
            },
        );
        assert!(!look.is_bound());
        assert_eq!(look.mode(), Mode::Automatic);
    }

    /// ActionHeadtracking calls Apply inside its step loop, 0x007D0E9A, rather than
    /// consuming the creature frame dt. Its Resume is at 0x007D0D48.
    #[test]
    fn looking_cut_tracking_turns_only_on_cut_steps() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let mut look = looker();
        look.hear(
            &w,
            &Heard {
                acting: true,
                ..Heard::default()
            },
        );
        let track = Track {
            start: 0.0,
            speed: 1.0,
            eyes: Some(Vec3::new(-4.0, 4.0, 1.0)),
        };
        look.look(
            &mut w,
            &Look {
                dt: 100.0,
                track: Some(track),
                ..frame(c)
            },
        );
        neutral_turns(&look);
        look.look(
            &mut w,
            &Look {
                dt: 0.0,
                track: Some(track),
                cut_steps: &[0.25, 0.25],
                ..frame(c)
            },
        );
        assert_ne!(turns(&look), [Quat::IDENTITY; 3]);
        let before = turns(&look);
        look.look(&mut w, &Look { dt: 100.0, ..frame(c) });
        assert_eq!(turns(&look), before);
        look.reset_for_cut();
        neutral_turns(&look);
    }

    /// 0x006CAE07 clears an aimed far owner's target and 0x006CAE0C applies 9999 s.
    /// 0x006CB0FF skips stealthed candidates; 0x006CB136 rejects out-of-range slots.
    #[test]
    fn looking_far_target_is_lost_and_neutral_offset_takes_over() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let mut look = looker();
        look.set_look_at_offset(0.0, 0.0);
        let target = creature(&mut w, area, 0, Vec3::new(-3.0, 3.0, 0.0));
        look.set_cursor_target(c, Slot2::Set(target));
        look.look(&mut w, &frame(c));
        assert_ne!(turns(&look), [Quat::IDENTITY; 3]);
        look.look(&mut w, &Look { far: true, ..frame(c) });
        neutral_turns(&look);
        assert_eq!(look.slots()[1], Some(target), "losing aim does not erase the slot");
    }

    /// A shown line writes mutual slot 1; SetTargetSlot's self filter is 0x006CA963.
    /// ResetToNeutralNoRestart (0x006CAB74) stops the look, not the cursor's slot.
    #[test]
    fn looking_line_targets_and_death_neutralization_preserve_cursor() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::Y);
        for me in [a, b] {
            let mut look = looker();
            look.set_cursor_target(me, Slot2::Set(77));
            w.look_at(me)
                .unwrap()
                .set_conversation_target(Some(if me == a { b } else { a }));
            look.hear(
                &w,
                &Heard {
                    object: Some(me),
                    ..Heard::default()
                },
            );
            crate::animation::looking::writes_heard(&mut w);
            assert_eq!(look.slots()[0], Some(if me == a { b } else { a }));
            look.neutral();
            assert_eq!(look.slots(), [None, Some(77), None]);
            assert_eq!(look.mode(), Mode::Off);
            neutral_turns(&look);
        }
    }

    /// Stage clones use the same SetTargetPosition/Apply tail (0x006CB2FC/0x006CB30A).
    /// A missing part must hand its target to the remaining parts, not consume it.
    #[test]
    fn looking_stage_clone_with_missing_clips_and_off_mode() {
        let mut look = LookAt::new(PartConfig::shipped(), [None, Some(1.0), None], Globals::shipped());
        let mut random = crate::random::Randoms::default();
        look.update_as_stage_clone(
            &placement(),
            [Some(Vec3::new(-3.0, 3.0, 0.0)), None, None, None],
            1.0,
            &mut random,
        );
        assert_eq!(look.part(Which::Eyes).current(), Quat::IDENTITY);
        assert_ne!(look.part(Which::Head).current(), Quat::IDENTITY);
        assert_eq!(look.part(Which::Body).current(), Quat::IDENTITY);
        look.start_part_clips();
        look.neutral();
        let before = turns(&look);
        look.update_as_stage_clone(&placement(), [Some(Vec3::X); 4], 10.0, &mut random);
        assert_eq!(turns(&look), before);
    }

    /// Apply's 0x007F4AD7 maximum and 0x007F4B60 positive scale, final clamp at
    /// 0x007F4B9D; missing owner returns at 0x007F4A59 without losing requests.
    #[test]
    fn overlay_sparse_requests_replace_and_retry_until_clip_creation_succeeds() {
        use overlay::{Applied, RequestKind, WeightRequests};
        let mut r = WeightRequests::default();
        assert_eq!(r.set_request(9, RequestKind::Raise, 0.8, 3.0, false), None);
        assert_eq!(
            r.set_request(2, RequestKind::Scale, 0.5, 3.0, true),
            Some(Applied::AddClip {
                weight: 0.4,
                blend: 3.0
            })
        );
        r.clip_added(false);
        assert_eq!(
            r.set_request(0, RequestKind::Raise, 0.2, -1.0, true),
            Some(Applied::AddClip {
                weight: 0.4,
                blend: -1.0
            })
        );
        r.clip_added(true);
        assert_eq!(
            r.set_request(9, RequestKind::Raise, 0.1, 2.0, true),
            Some(Applied::SetWeight {
                weight: 0.1,
                blend: 2.0
            })
        );
        r.set_request(2, RequestKind::Scale, -1.0, 2.0, true);
        assert_eq!(r.combined().to_bits(), 0.0f32.to_bits());
    }

    /// 0x006A6EEC-0x006A6F11 distinguish chest items 9..11 and 12, not overlay-tree
    /// presence, on human females. Slot 1's male global is read at 0x006A6FA8.
    #[test]
    fn overlay_armour_boundaries_and_combat_zero_both_creature_requests() {
        for (base_item, expected) in [(8, 0.1), (9, 0.15), (11, 0.15), (12, 0.2), (13, 0.1), (u16::MAX, 0.1)] {
            let chest = Some(overlay::ChestItem {
                base_item,
                has_overlay_tree: false,
            });
            assert_eq!(overlay::weights(3, 2, chest, false, 0.7, 0.9), (expected, 0.1));
            assert_eq!(overlay::weights(3, 2, chest, true, 0.7, 0.9), (0.0, 0.0));
            assert_eq!(overlay::weights(3, 1, chest, false, 0.7, 0.9), (0.0, 0.9));
        }
        let chest = Some(overlay::ChestItem {
            base_item: 9,
            has_overlay_tree: true,
        });
        assert_eq!(overlay::weights(2, 2, chest, false, 0.7, 0.9), (0.7, 0.0));
        assert_eq!(overlay::weights(3, 2, None, false, 0.7, 0.9), (0.0, 0.1));
    }

    /// 0x0085100C rounds elapsed to f32; strict comparisons at 0x0085101B and
    /// 0x0085102A exclude both endpoints, including the exact stop frame.
    #[test]
    fn face_fade_endpoints_and_float_rounding() {
        for (now, expected) in [
            (9.0, 0.0),
            (10.0, 0.0),
            (10.5, 0.75),
            (11.0, 0.5),
            (12.0, 0.0),
            (13.0, 0.0),
        ] {
            assert_eq!(face::fade_weight(now, 10.0), expected);
        }
        assert_eq!(face::fade_weight(12.0 - 1e-9, 10.0), 0.0, "f32 elapsed rounds to 2");
        assert_eq!(face::fade_weight(f64::NAN, 10.0), 0.0);
    }

    /// FxActorInstance::Tick: clock lead at 0x00A0BC99, position rebasing at
    /// 0x00A0BCE1; end comparison precedes voice-start at 0x00A0BD73/0x00A0BDD2.
    #[test]
    fn face_lead_voice_start_audio_rebase_and_finish_precedence() {
        use face::Tick;
        let mut f = face::Instance::play(-0.5, 2.0);
        assert_eq!(f.tick(10.0, -1.0), Tick::Running);
        assert_eq!(f.local_time(), -0.5);
        assert_eq!(f.tick(10.5, -1.0), Tick::NotStarted);
        assert_eq!(f.tick(11.0, 1.25), Tick::Running);
        assert_eq!(f.local_time(), 1.25);
        assert_eq!(f.tick(11.25, -1.0), Tick::Running);
        assert_eq!(f.local_time(), 1.5);
        assert_eq!(f.tick(12.0, 2.0), Tick::Finished);
        assert!(!f.is_playing());
        assert_eq!(f.tick(0.0, 0.0), Tick::Finished);
        assert_eq!(face::Instance::play(0.0, 0.0).tick(0.0, -1.0), Tick::Finished);
    }

    /// StopAnimation writes rest at 0x0084EC4C even when stopped; a playing stop
    /// copies last update time at 0x0084EC6D. Update consumes rest at 0x0085106E.
    #[test]
    fn face_repeated_stop_preserves_fade_and_rest_is_consumed_once() {
        use face::Update;
        let mut pose = face::FacePose::new([Some(0), Some(2), None]);
        pose.play_animation(false, 0);
        assert_eq!(pose.update(10.0, true), (Update::Face, 0.0));
        assert!(pose.stop_animation(true, false));
        assert_eq!(pose.fade_since(), Some(10.0));
        assert_eq!(pose.update(11.0, false), (Update::Fade, 0.5));
        assert!(!pose.stop_animation(false, true));
        assert_eq!(pose.fade_since(), Some(10.0));
        assert_eq!(pose.update(11.0, false), (Update::Rest, 0.5));
        assert_eq!(pose.update(11.0, false), (Update::Fade, 0.5));
        pose.cancel_fade_out();
        assert_eq!(pose.update(11.0, false), (Update::Nothing, 0.0));
    }

    /// 0x00851165-0x00851188: only a not-started tick starts attached voice;
    /// finished+looping requests restart independently of voice presence.
    #[test]
    fn face_voice_and_restart_decision_matrix() {
        for tick in [face::Tick::NotStarted, face::Tick::Running, face::Tick::Finished] {
            for playing in [false, true] {
                for looping in [false, true] {
                    for voice in [false, true] {
                        let step = face::step(tick, playing, looping, voice);
                        assert_eq!(step.voice_start, tick == face::Tick::NotStarted && playing && voice);
                        assert_eq!(step.restart, tick == face::Tick::Finished && looping);
                    }
                }
            }
        }
    }

    /// SlotOfInventorySlot's jump table 0x007480F8, default 0x007480F5;
    /// MaskToSlot's 20-bit loop bound is 0x00A664A7 (higher bits ignored).
    #[test]
    fn character_inventory_slot_mapping_and_mask_scan_boundaries() {
        for (slot, expected) in [
            (-1, 255),
            (0, 3),
            (1, 4),
            (2, 4),
            (3, 255),
            (4, 0),
            (5, 5),
            (6, 2),
            (7, 1),
            (8, 6),
            (9, 255),
            (i32::MAX, 255),
        ] {
            assert_eq!(character::slot_of_inventory_slot(slot), expected);
        }
        assert_eq!(character::mask_to_slot(0), 255);
        for bit in 0..32 {
            assert_eq!(character::mask_to_slot(1 << bit), if bit < 20 { bit } else { 255 });
        }
        assert_eq!(character::mask_to_slot((1 << 19) | 8), 3);
    }

    /// SetMorphName's signed JG at 0x00747BDE strips only a dot beyond index 0.
    #[test]
    fn character_morph_extension_is_cut_at_first_nonleading_dot() {
        for (input, expected) in [
            ("", ""),
            ("head", "head"),
            ("head.mor", "head"),
            ("head.a.mor", "head"),
            (".head.mor", ".head.mor"),
            ("é.mor", "é"),
        ] {
            assert_eq!(character::set_morph_name(input), expected);
        }
    }

    /// ApplyTattooTintParameters count guards 0x006AB21B-0x006AB269 leave element
    /// zero intact. CopyTintBlockToTintMaskColors 0x006AB2C0/0x006AB2E1 writes alpha only.
    #[test]
    fn character_partial_material_arrays_preserve_unaddressed_channels() {
        let block = [[1.0; 4], [2.0; 4], [3.0; 4], [4.0; 4]];
        for len in 0..=11 {
            let mut tattoo = vec![[9.0; 4]; len];
            character::apply_tattoo_tint_parameters(&mut tattoo, block);
            for (i, v) in tattoo.iter().enumerate() {
                assert_eq!(*v, if (1..=4).contains(&i) { block[i - 1] } else { [9.0; 4] });
            }
            let mut mask = vec![[9.0; 4]; len];
            character::copy_tint_block_to_tint_mask_colors(&mut mask, block);
            for (i, v) in mask.iter().enumerate() {
                assert_eq!(
                    *v,
                    match i {
                        0 => [9.0, 9.0, 9.0, 1.0],
                        1 => [9.0, 9.0, 9.0, 2.0],
                        8 => block[2],
                        9 => block[3],
                        _ => [9.0; 4],
                    }
                );
            }
        }
    }

    /// AnimationDone's loop test 0x00696C6C precedes overlay at 0x00696C86/93,
    /// which precedes row equality 0x00696CB2 and pending deactivation 0x00696CBD.
    #[test]
    fn clip_end_precedence_matrix_and_blend_start_sampling() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        for looping in [false, true] {
            for sampling in [Sampling::Normal, Sampling::Override, Sampling::Additive] {
                for current in [false, true] {
                    for pending in [false, true] {
                        w.activity_mut(c).unwrap().deactivating = pending;
                        let ended = EndedClip {
                            row: 601,
                            looping,
                            sampling,
                        };
                        let expected = if looping {
                            AnimationDone::Handled
                        } else if sampling != Sampling::Normal {
                            AnimationDone::FadeOut
                        } else if !current {
                            AnimationDone::Handled
                        } else if pending {
                            AnimationDone::Deactivated
                        } else {
                            AnimationDone::PlayNext
                        };
                        let mut f = crate::scripting::delivery::functions(&mut w);
                        assert_eq!(
                            clip_done(&mut f.game, c, ended, if current { 601 } else { 600 }),
                            expected
                        );
                    }
                }
                assert_eq!(
                    clip_end::blend_start(sampling),
                    if sampling == Sampling::Normal {
                        clip_end::BlendStart::Done
                    } else {
                        clip_end::BlendStart::Fade
                    }
                );
            }
        }
    }

    /// ResetTwitchCountdown selects GUI before party/hostility (0x006A59E3),
    /// row 12 before 13 (0x006A5A09), truncates the base at 0x006A5A4A.
    #[test]
    fn twitch_base_priority_and_load_offsets() {
        let rows = crate::test_support::TableRows::default()
            .float_hashed(crate::TABLE_GLOBAL, GLOBAL_VALUE_COLUMN, 12, 100.9)
            .float_hashed(crate::TABLE_GLOBAL, GLOBAL_VALUE_COLUMN, 13, 200.9)
            .float_hashed(crate::TABLE_GLOBAL, GLOBAL_VALUE_COLUMN, 14, 300.9)
            .float_hashed(crate::TABLE_GLOBAL, GLOBAL_VALUE_COLUMN, 15, 400.9);
        for party in [false, true] {
            for hostile in [false, true] {
                assert_eq!(idle_twitch::base_ms(&rows, GameMode::Gui, party, hostile), 400);
                assert_eq!(
                    idle_twitch::base_ms(&rows, GameMode::Explore, party, hostile),
                    if party {
                        100
                    } else if hostile {
                        200
                    } else {
                        300
                    }
                );
            }
        }
        assert_eq!(idle_twitch::load_offset_ms(&rows, true, 9999), -200);
        assert_eq!(idle_twitch::load_offset_ms(&rows, false, 9999), 4999);
        for draw in [0, 49, 50, 32767] {
            assert_eq!(idle_twitch::countdown_ms(100, draw, -20), 80 + (draw % 50) as i32);
        }
        for base in [-100, 0] {
            assert_eq!(idle_twitch::countdown_ms(base, 99, 17), 17);
        }
    }

    /// PickPauseTwitchAnimation's mode checks 0x006A01F0-FA take no rand() in
    /// other modes; the remainder is added to 0x280 at 0x006A020A.
    #[test]
    fn twitch_unsupported_modes_do_not_consume_randomness() {
        let mut rng = crate::random::Randoms::default();
        let mut control = crate::random::Randoms::default();
        for mode in [GameMode::Dialog, GameMode::Cutscene] {
            assert_eq!(idle_twitch::pick_pause_twitch_animation(mode, &mut rng), 0);
        }
        assert_eq!(rng.crt_rand(), control.crt_rand());
        for mode in [GameMode::Explore, GameMode::Combat, GameMode::Gui] {
            assert_eq!(
                idle_twitch::pick_pause_twitch_animation(mode, &mut rng),
                640 + (control.crt_rand() % 5) as i32
            );
        }
    }

    /// 0x006AB7EC queues unarmed exit first; 0x006AB866-0x006AB8C5 specifies
    /// twitch nLoops=-1 and lead=400. Both QueueNewCommand calls pass silent=0.
    #[test]
    fn twitch_command_payload_and_optional_exit_are_stable() {
        for combat in [false, true] {
            for row in [0, 640, 644] {
                let commands = idle_twitch::queued_commands(combat, row);
                assert_eq!(commands.len(), usize::from(combat) + usize::from(row != 0));
                if combat {
                    assert_eq!(commands[0].ints, [111]);
                    assert!(commands[0].flags[3] && commands[0].silent);
                }
                if row != 0 {
                    let c = commands.last().unwrap();
                    assert_eq!(c.ints, [row, -1, 1, 1, 0, 400]);
                    assert!(c.flags[7] && c.silent);
                }
            }
        }
    }

    /// UpdateBodyTilt's state tests at 0x006A7AF7/0x006A7B04/0x006A7B11 use
    /// held root motion only at rest; 0x006A7BE0 caps movement by remaining distance.
    #[test]
    fn tilt_movement_rate_precedence_and_slew_never_overshoots() {
        for held in [false, true] {
            for (state, expected) in [
                (0, if held { 0.1 } else { 1.0 }),
                (1, 0.8),
                (2, 0.2),
                (3, 1.0),
                (4, 1.0),
                (255, 1.0),
            ] {
                assert_eq!(tilt::rate(state, held), expected);
                for target in [-50.0, 50.0] {
                    let next = tilt::step(0.0, target, tilt::weight(target), expected, 0.01);
                    assert!(next.abs() > 0.0 && next.abs() <= target.abs());
                    assert_eq!(tilt::step(0.0, target, 720.0, expected, 100.0), target);
                }
            }
        }
        assert_eq!(
            tilt::step(0.0, tilt::ON_TARGET * 0.5, 0.0, 0.0, 0.0),
            tilt::ON_TARGET * 0.5
        );
        assert_eq!(tilt::step(0.0, tilt::ON_TARGET, 0.0, 0.0, 0.0), 0.0);
    }
    /// Slot loop 0x006CB0BB-0x006CB26C stops at its first eligible candidate;
    /// stealth at 0x006CB0FF, distance at 0x006CB136 and side at 0x006CB180 reject.
    #[test]
    fn looking_slot_priority_falls_back_when_conversation_target_is_ineligible() {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        let conversation = creature(&mut w, area, 0, Vec3::new(-3.0, 3.0, 0.0));
        let cursor = creature(&mut w, area, 0, Vec3::new(3.0, 3.0, 0.0));
        let mut target_pose = |target| {
            let mut look = looker();
            look.set_cursor_target(me, Slot2::Set(target));
            look.look(&mut w, &frame(me));
            turns(&look)
        };
        let conversation_pose = target_pose(conversation);
        let cursor_pose = target_pose(cursor);
        assert_ne!(conversation_pose, cursor_pose);
        for rejected in [false, true] {
            let mut look = looker();
            look.set_cursor_target(me, Slot2::Set(cursor));
            w.look_at(me).unwrap().set_conversation_target(Some(conversation));
            look.take_writes(&w, me);
            w.creature_data_mut(conversation).concealment.stealth_mode = i32::from(rejected);
            look.look(&mut w, &frame(me));
            assert_eq!(turns(&look), if rejected { cursor_pose } else { conversation_pose });
            writes_heard(&mut w);
        }
        w.creature_data_mut(conversation).concealment.stealth_mode = 0;
        for position in [Vec3::new(0.0, -3.0, 0.0), Vec3::new(0.0, 300.0, 0.0)] {
            w.place_mut(conversation).unwrap().position = position;
            let mut look = looker();
            look.set_cursor_target(me, Slot2::Set(cursor));
            w.look_at(me).unwrap().set_conversation_target(Some(conversation));
            look.take_writes(&w, me);
            look.look(&mut w, &frame(me));
            assert_eq!(turns(&look), cursor_pose);
            writes_heard(&mut w);
        }
    }

    /// Apply chooses alternate bytes at 0x006CA9C5-0x006CA9CE while a shot is
    /// loaded; combat writes primary eyes/head off and body off (0x006A7FC7/CA).
    #[test]
    fn looking_combat_switches_and_loaded_shot_select_different_part_sets() {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        let mut look = looker();
        look.hear(
            &w,
            &Heard {
                object: Some(me),
                combat_trees: true,
                ..Heard::default()
            },
        );
        assert_eq!(look.parts().switches.in_use(), [false; 3]);
        let shots = w.loaded_shots_mut(me).unwrap();
        shots.look_loaded = true;
        shots.look_parts = [false, false, true];
        look.hear(
            &w,
            &Heard {
                object: Some(me),
                combat_trees: true,
                ..Heard::default()
            },
        );
        assert_eq!(look.parts().switches.in_use(), [false, false, true]);
        w.loaded_shots_mut(me).unwrap().look_loaded = false;
        look.hear(
            &w,
            &Heard {
                object: Some(me),
                ..Heard::default()
            },
        );
        assert_eq!(look.parts().switches.in_use(), [true, true, false]);
    }

    /// Actor reset uses ResetToNeutralNoRestart and StartPartClips on teardown
    /// (0x007D8AE5/0x007D8AEC), except for actors still in its conversation.
    #[test]
    fn looking_actor_reset_leaves_conversation_participants_running() {
        let w = crate::world::World::default();
        for (participant, expected) in [(false, Mode::Off), (true, Mode::Automatic)] {
            let mut look = looker();
            look.hear(
                &w,
                &Heard {
                    actor_reset: Some(participant),
                    ..Heard::default()
                },
            );
            assert_eq!(look.mode(), expected);
        }
    }

    /// Update's nearby mode-0 block reaches SetTargetPosition but Apply returns
    /// at 0x006CA99D. It must leave the look off, even with a neutral offset.
    #[test]
    fn looking_off_frame_does_not_restart_and_returning_frame_reaches_off() {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        let mut look = looker();
        look.set_look_at_offset(30.0, 5.0);
        look.look(&mut w, &frame(me));
        w.look_at(me).unwrap().disable();
        look.hear(
            &w,
            &Heard {
                object: Some(me),
                ..Heard::default()
            },
        );
        look.look(&mut w, &frame(me));
        assert_eq!(look.mode(), Mode::Off);
        neutral_turns(&look);
        look.look(&mut w, &frame(me));
        assert_eq!(look.mode(), Mode::Off);
        neutral_turns(&look);
    }
}

mod gog_events {
    use crate::animation::clip_events::{ClipEvent, ClipEventBody, ClipEventKind, hand_out_clip_events, hand_out_to};
    use crate::math::Vec3;
    use crate::test_support::{creature, world};
    use crate::world::resources::ClipEvents;
    use crate::world::state::object::ObjectType;

    #[derive(Default)]
    struct Body {
        calls: Vec<(u32, &'static str, String)>,
    }

    impl ClipEventBody for Body {
        fn show_node(&mut self, o: u32, name: &str, shown: bool) {
            self.calls
                .push((o, if shown { "show" } else { "hide" }, name.to_owned()));
        }
        fn set_head_node(&mut self, o: u32, name: &str, _: bool) -> bool {
            self.calls.push((o, "head", name.to_owned()));
            false
        }
        fn evade(&mut self, a: u32, _: u32) {
            self.calls.push((a, "evade", String::new()));
        }
        fn movement_animation_hears(&mut self, e: &ClipEvent) {
            self.calls.push((e.owner, "movement", e.text.to_string()));
        }
        fn blend_start(&mut self, o: u32, clip: &str) {
            self.calls.push((o, "blend", clip.to_owned()));
        }
        fn say(&mut self, _: String) {}
    }

    fn event(owner: u32, id: u32, text: &str) -> ClipEvent {
        ClipEvent {
            owner,
            kind: ClipEventKind::of(id),
            text: text.into(),
            clip: "draw_sword".into(),
        }
    }

    /// OnHideShowNodeEvent 0x006A0605 loads event +0x1C and passes it directly
    /// to ECString at 0x006A061F, then lookup at 0x006A0640. ECString's constructor
    /// scans to NUL and copies the entire string (0x004C24D7-0x004C24EA); no trim.
    #[test]
    fn hide_show_event_names_reach_node_lookup_verbatim() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let mut body = Body::default();
        for (id, text) in [(39, "  Hood\t"), (40, "\nHood "), (39, ""), (40, " NéckM1 ")] {
            w.ecs_mut().resource_mut::<ClipEvents>().raise(event(c, id, text));
        }
        hand_out_to(&mut crate::scripting::delivery::functions(&mut w).game, &mut body, c);
        let nodes: Vec<_> = body
            .calls
            .iter()
            .filter(|(_, kind, _)| matches!(*kind, "hide" | "show"))
            .map(|(_, kind, text)| (*kind, text.as_str()))
            .collect();
        assert_eq!(
            nodes,
            [
                ("hide", "  Hood\t"),
                ("show", "\nHood "),
                ("hide", ""),
                ("show", " NéckM1 ")
            ]
        );
        assert_eq!(w.ecs().resource::<ClipEvents>().waiting(), 0);
    }

    /// DispatchAnimationEvents consumes only the selected owner's events at
    /// 0x0069A67C; per-event movement forwarding precedes object fallback
    /// (0x006C0D20 before 0x006C0D2E). BlendStart uses clip name, not event text.
    #[test]
    fn owner_events_are_removed_once_and_blend_start_uses_clip_name() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let b = w.add(ObjectType::Placeable, "box", "", area, Vec3::Y);
        let mut body = Body::default();
        w.ecs_mut()
            .resource_mut::<ClipEvents>()
            .raise(event(b, 11, "ignored text"));
        w.ecs_mut().resource_mut::<ClipEvents>().raise(event(a, 39, "hood"));
        w.ecs_mut()
            .resource_mut::<ClipEvents>()
            .raise(event(b, 39, "not a creature"));
        let mut f = crate::scripting::delivery::functions(&mut w);
        hand_out_to(&mut f.game, &mut body, b);
        assert_eq!(body.calls, [(b, "blend", "draw_sword".to_owned())]);
        assert_eq!(f.game.world.ecs().resource::<ClipEvents>().waiting(), 1);
        hand_out_to(&mut f.game, &mut body, b);
        assert_eq!(body.calls.len(), 1);
        hand_out_to(&mut f.game, &mut body, a);
        assert_eq!(body.calls[1], (a, "hide", "hood".to_owned()));
        assert_eq!(f.game.world.ecs().resource::<ClipEvents>().waiting(), 0);
    }

    /// ClientAIMaster::Update's pause exits at 0x0064A30B; ClearEvents is called
    /// only at the running pass's tail, 0x0064A4A6. Unshown owners lose their events.
    #[test]
    fn paused_event_pass_keeps_all_owners_until_the_running_pass_drops_untaken() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let mut body = Body::default();
        w.ecs_mut().resource_mut::<ClipEvents>().raise(event(c, 39, "hood"));
        w.ecs_mut()
            .resource_mut::<ClipEvents>()
            .raise(event(u32::MAX, 39, "gone"));
        w.set_paused(true, false);
        hand_out_clip_events(&mut crate::scripting::delivery::functions(&mut w).game, &mut body);
        assert_eq!(w.ecs().resource::<ClipEvents>().waiting(), 2);
        assert!(body.calls.is_empty());
        w.set_paused(false, false);
        hand_out_clip_events(&mut crate::scripting::delivery::functions(&mut w).game, &mut body);
        assert_eq!(w.ecs().resource::<ClipEvents>().waiting(), 0);
    }

    /// The creature switch uses IDs 1..40 (0x006C0C29-0x006C0C3E); gaps and
    /// values beyond the table take the default, never alias another kind.
    #[test]
    fn event_kinds_round_trip_gaps_and_full_width_unknown_ids() {
        for id in (0..=64).chain([255, 65535, u32::MAX]) {
            assert_eq!(ClipEventKind::of(id).id(), id);
        }
        for id in [0, 12, 14, 15, 17, 18, 19, 20, 22, 27, 41, u32::MAX] {
            assert_eq!(ClipEventKind::of(id), ClipEventKind::Other(id));
        }
        for id in 3..=6 {
            assert_eq!(ClipEventKind::of(id), ClipEventKind::WeaponMoves(id));
        }
    }
}

mod gog_pose {
    use crate::animation::{character, face, tilt};
    use crate::gui::GameMode;
    use crate::math::{Quat, Vec3};
    use std::cell::RefCell;

    /// SetFacialAnimationPlayer's three binding passes 0x0054BCC0-0x0054C155:
    /// neck search is case-insensitive; subsequent root comparisons are exact.
    #[test]
    fn face_binding_levels_gate_pose_and_leave_unbound_nodes_alone() {
        let names = [
            "root",
            "nEcK",
            "connector",
            "headBase",
            "jaw",
            "mouthBase",
            "lip",
            "arm",
        ];
        let parents = [None, Some(0), Some(1), Some(2), Some(3), Some(4), Some(5), Some(0)];
        let levels = face::bind_levels(&names, &parents).unwrap();
        assert_eq!(levels, [None, None, Some(0), Some(1), Some(1), Some(2), Some(2), None]);
        let mut pose = face::FacePose::new(levels);
        pose.play_animation(false, 1);
        let bone = face::HandedBone {
            turn: Quat::IDENTITY,
            moved: Vec3::new(1.0, 2.0, 3.0),
        };
        let bones = [bone; 8];
        let emotions = [0.25; face::EMOTIONS];
        // ApplyPose's signed level guard at 0x0084FAC6.
        pose.apply_pose(
            true,
            1.0,
            0.0,
            Some(face::FaceFrame {
                bones: &bones,
                emotions: &emotions,
            }),
            false,
        );
        for (i, entry) in pose.bones().iter().enumerate() {
            assert_eq!(
                entry.node,
                if (3..=6).contains(&i) {
                    bone
                } else {
                    face::HandedBone::UNSET
                }
            );
        }
        assert_eq!(pose.emotions(), emotions);
    }

    /// ApplyPose's hidden exit is 0x0084F571; the snapshot-time tail runs anyway
    /// (0x00850788-0x008507A0), retaining the previous pose when the figure is hidden.
    #[test]
    fn face_hidden_finish_starts_fade_without_replacing_bones_or_emotions() {
        let mut pose = face::FacePose::new([Some(2)]);
        pose.play_animation(false, 2);
        let bone = face::HandedBone {
            turn: Quat::IDENTITY,
            moved: Vec3::X,
        };
        let bones = [bone];
        let emotions = [0.75; face::EMOTIONS];
        pose.apply_pose(
            true,
            5.0,
            0.0,
            Some(face::FaceFrame {
                bones: &bones,
                emotions: &emotions,
            }),
            true,
        );
        pose.apply_pose(false, 6.0, 0.0, None, true);
        assert_eq!(pose.bones()[0].node, bone);
        assert_eq!(pose.emotions(), emotions);
        assert_eq!(pose.fade_since(), Some(6.0));
        let (what, w) = pose.update(7.0, false);
        assert_eq!((what, w), (face::Update::Fade, 0.5));
        pose.apply_pose(true, 7.0, w, None, false);
        assert_eq!(pose.bones()[0].node.moved, Vec3::X * 0.5);
        assert_eq!(pose.emotions(), [0.375; face::EMOTIONS]);
    }

    /// ApplyPose adds snapshot movement (0x00850477-0x008504C4), rather than
    /// interpolating between old and new poses; it applies it over a new animation.
    #[test]
    fn face_new_animation_adds_the_old_fade_to_its_own_pose() {
        let mut pose = face::FacePose::new([Some(2)]);
        pose.play_animation(false, 2);
        let old = [face::HandedBone {
            turn: Quat::IDENTITY,
            moved: Vec3::X * 4.0,
        }];
        let old_emotions = [0.8; face::EMOTIONS];
        pose.apply_pose(
            true,
            10.0,
            0.0,
            Some(face::FaceFrame {
                bones: &old,
                emotions: &old_emotions,
            }),
            true,
        );
        assert!(!pose.play_animation(false, 2));
        assert_eq!(pose.fade_since(), Some(10.0));
        let new = [face::HandedBone {
            turn: Quat::IDENTITY,
            moved: Vec3::Y * 2.0,
        }];
        let new_emotions = [0.3; face::EMOTIONS];
        pose.apply_pose(
            true,
            11.0,
            0.5,
            Some(face::FaceFrame {
                bones: &new,
                emotions: &new_emotions,
            }),
            false,
        );
        assert_eq!(pose.bones()[0].node.moved, Vec3::new(2.0, 2.0, 0.0));
        for e in pose.emotions() {
            assert!((e - 0.7).abs() < 1e-6);
        }
    }

    /// GetSlotBaseItem 0x00747CF0, GetSlotVariation 0x00747D30 and material's
    /// 0x00747DC5 use different sentinels. ClearInventorySlot 0x007489C0 clears
    /// the mapped appearance slot, including the shared offhand/ammunition slot.
    #[test]
    fn character_equipping_and_clearing_shared_slots_preserves_other_slots() {
        let mut slots = character::SlotLooks::default();
        slots.set_slot_from_item(0, 10, 1, 2, 3);
        slots.set_slot_from_item(1, 20, 4, 5, 6);
        slots.set_slot_from_item(2, 30, 7, 8, 9);
        assert_eq!(
            (
                slots.get_slot_base_item(4),
                slots.get_slot_variation(4),
                slots.get_slot_material_type(4)
            ),
            (30, 7, 9)
        );
        slots.clear_inventory_slot(1);
        assert_eq!(
            (
                slots.get_slot_base_item(4),
                slots.get_slot_variation(4),
                slots.get_slot_material_type(4)
            ),
            (65535, 255, -1)
        );
        assert_eq!(slots.saved_heraldry()[4], 255);
        assert_eq!(
            (
                slots.get_slot_base_item(3),
                slots.get_slot_variation(3),
                slots.get_slot_material_type(3)
            ),
            (10, 1, 3)
        );
        let before = slots;
        slots.clear_inventory_slot(-1);
        slots.set_slot_from_item(99, 0, 0, 0, 0);
        assert_eq!(slots, before);
        for slot in [7, 255] {
            slots.set_slot_heraldry(slot, 1);
            slots.set_slot_material_type(slot, 1);
            assert_eq!(slots.get_slot_material_type(slot), 255);
            assert_eq!(slots.get_slot_base_item(slot), 65535);
            assert_eq!(slots.get_slot_variation(slot), 255);
        }
        assert_eq!(slots, before);
    }

    /// LoadFromStruct's present-list initializer 0x0074AA19/28/32 resets all
    /// seven heraldry bytes before the setters at 0x0074AA62.
    #[test]
    fn character_loading_short_heraldry_resets_tail_but_absent_list_keeps_state() {
        let mut slots = character::SlotLooks::default();
        slots.set_slot_heraldry(6, 42);
        slots.load_from_struct(&[]);
        assert_eq!(slots.saved_heraldry()[6], 42);
        slots.load_from_struct(&[1, 2]);
        assert_eq!(slots.saved_heraldry(), [1, 2, 255, 255, 255, 255, 255]);
        slots.load_from_struct(&[1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(slots.saved_heraldry(), [1, 2, 3, 4, 5, 6, 7]);
    }

    /// Terrain target precision 1 uses orientation * personal space, elevated
    /// by height (0x006A76DA onward); a failed ray bypasses both samples' average.
    #[test]
    fn tilt_two_probe_positions_and_a_missed_ray_reset_both_axes() {
        let probes = RefCell::new(Vec::new());
        let params = tilt::Params {
            space: 2.0,
            height: 3.0,
            ..tilt::Params::default()
        };
        let at = Vec3::new(10.0, 20.0, 5.0);
        let result = tilt::target(
            |p| {
                probes.borrow_mut().push(p);
                (p.y > at.y).then_some(Vec3::new(0.0, -0.2, 1.0))
            },
            params,
            at,
            Vec3::Y,
            (90.0, 90.0),
            1,
        );
        assert_eq!(
            *probes.borrow(),
            [Vec3::new(10.0, 22.0, 8.0), Vec3::new(10.0, 18.0, 8.0)]
        );
        assert_eq!(result, (0.0, 0.0));
        let flat = tilt::target(|_| Some(Vec3::Z), params, at, Vec3::Y, (90.0, 90.0), 0);
        assert!(flat.0.abs() < 1e-5 && flat.1.abs() < 1e-5);
    }

    /// The failed-front branch at 0x006A7792 jumps to the clamp, bypassing the
    /// rear GroundHeight at 0x006A77D1; the clamp must still run on the zero angles.
    #[test]
    fn tilt_front_miss_skips_rear_probe_but_still_clamps_zero_angles() {
        let calls = RefCell::new(Vec::new());
        let result = tilt::target(
            |at| {
                calls.borrow_mut().push(at);
                None
            },
            tilt::Params {
                space: 2.0,
                height: 3.0,
                ..tilt::Params::default()
            },
            Vec3::ZERO,
            Vec3::Y,
            (-4.0, 10.0),
            1,
        );
        assert_eq!(*calls.borrow(), [Vec3::new(0.0, 2.0, 3.0)]);
        assert_eq!(result, (-4.0, 0.0));
    }

    /// UpdateTerrainTilt's mode gate at 0x006A7548 preserves dirty state; its
    /// tail at 0x006A7ACB clears dirty, not the apply-at-once flag. A later
    /// MarkPlacementDirty(false) (0x0069EE60) replaces that flag and resumes slew.
    #[test]
    fn tilt_build_snap_survives_dialog_and_new_placement_resumes_slew() {
        let mut tilt = tilt::Tilt::built();
        assert_eq!(
            tilt.update(GameMode::Dialog, true, 1.0, 1.0, || panic!("dialog must defer probe")),
            None
        );
        assert_eq!(
            tilt.update(GameMode::Explore, true, 0.0, 0.0, || (20.0, -10.0)),
            Some((20.0, -10.0))
        );
        assert_eq!(
            tilt.update(GameMode::Explore, true, 1.0, 1.0, || panic!("clean placement")),
            None
        );
        tilt.mark_placement_dirty(false);
        let moved = tilt.update(GameMode::Explore, true, 0.2, 0.01, || (0.0, 0.0)).unwrap();
        assert!(moved.0 > 0.0 && moved.0 < 20.0 && moved.1 < 0.0 && moved.1 > -10.0);
        assert_eq!(
            tilt.update(GameMode::Explore, true, 1.0, 100.0, || panic!("target already cached")),
            Some((0.0, 0.0))
        );
    }
}
