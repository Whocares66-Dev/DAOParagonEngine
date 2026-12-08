use super::*;
use crate::conversation::cutscene::actor::live;
use crate::conversation::cutscene::actor_list::keep_created_actions;
use crate::conversation::cutscene::actor_list::step_times;
use crate::conversation::cutscene::player;
use crate::conversation::cutscene::step;
use crate::conversation::cutscene::tests_support::near_turn;
use crate::math::{Quat, Vec3};

/// Fixture: an action of `kind` of the cut's first actor, as made, its file stop `file_stop`.
fn made_actor(kind: ActionKind, start: f32, file_stop: f32) -> step::Actor {
    step::Actor {
        id: 1,
        origin_position: Vec3::ZERO,
        origin_orientation: Quat::IDENTITY,
        pose: None,
        previous_pose: None,
        camera_target: None,
        actions: vec![step::Action {
            kind_type: kind as u8,
            start,
            stop: made_stop(kind as u8, file_stop),
            text: 7,
            ..Default::default()
        }],
    }
}

/// A spoken line's and a face's stop is the constructor's 1e10, whatever the file wrote (FSTP [ESI+0x8] at
/// 0x007DC3EC, and at 0x007DD367), a line with NoVOIngame too (the jump past the voice, JNZ 0x007DC3DF at
/// 0x007DC2E3, lands on the FLD of the stop); `Action::Action` (0x007DA530) leaves the file's stop on every other
/// kind, a movie's included (`ActionPlayMovie::ActionPlayMovie` 0x007DCF20 writes nothing to +0x8).
#[test]
fn action_speak_line_0x007dc0d0_and_animate_face_0x007dd1b0_keep_1e10_whatever_the_file_wrote() {
    for kind in [ActionKind::SpeakLine, ActionKind::AnimateFace] {
        for file_stop in [0.0, 2.0, 30.0] {
            assert_eq!(made_stop(kind as u8, file_stop), MADE_STOP, "{kind:?}");
        }
    }
    for kind in [ActionKind::PlayAnimation, ActionKind::Sound, ActionKind::PlayMovie] {
        assert_eq!(made_stop(kind as u8, 2.0), 2.0, "{kind:?}");
    }
}

/// 0x007DC2E3: NoVOIngame (field 5565) set skips the event; clear, a line with a Text and a bank asks for its
/// voice. A line with no Text field (JZ at 0x007DC312) builds no event name, so no instance is made (0x007DC33D).
#[test]
fn action_speak_line_0x007dc0d0_asks_for_a_voice_only_with_text_and_in_game_voice() {
    assert!(action_speak_line_voice(7, "vo_bank", false));
    assert!(!action_speak_line_voice(7, "vo_bank", true));
    assert!(!action_speak_line_voice(u32::MAX, "vo_bank", false));
    assert!(!action_speak_line_voice(u32::MAX, "vo_bank", true));
}

/// The made stop with `ActionSpeakLine::Update`'s and `ActionAnimateFace::Update`'s gates ([`player::starts`]): a
/// line or a face whose file stop lies before its start would never be live, yet with the constructor's stop it
/// begins at its first run in the window, and is still live well past where the file had it stop.
#[test]
fn a_line_or_a_face_begins_whatever_its_file_stop() {
    for (kind, begun) in [
        (ActionKind::SpeakLine, player::Started::Line(0, 0)),
        (ActionKind::AnimateFace, player::Started::Face(0, 0)),
    ] {
        let actors = [made_actor(kind, 1.0, 0.5)];
        let mut started = std::collections::HashSet::new();
        assert_eq!(player::starts(&actors, &[1.0], 0.9, 1.0, true, &mut started), [begun]);
        assert!(live(actors[0].actions[0].start, actors[0].actions[0].stop, 100.0));
    }
}

/// `CutscenePlayer::CollectStepTimes` (0x007DA0F0) reads each action's +0x8: a line's or a face's file stop,
/// overwritten by the constructor, is never one of the step's times, while another kind's stop is.
#[test]
fn a_lines_or_a_faces_file_stop_is_no_step_time() {
    let made = |kind: ActionKind| (1.0, made_stop(kind as u8, 2.0));
    for kind in [ActionKind::SpeakLine, ActionKind::AnimateFace] {
        assert_eq!(step_times([made(kind)], [], 1.5, 3.0), [3.0], "{kind:?}");
    }
    assert_eq!(step_times([made(ActionKind::PlayMovie)], [], 1.5, 3.0), [2.0, 3.0]);
}

/// `~ActionAnimateFace` 0x007D98D0 asks nothing of the face it stops (no test of the face between the player's
/// fetch at 0x007D990A and the CALL at 0x007D9932): the stop is decided by the player's two bytes alone, and is
/// always made. Its rest flag is never set (`PUSH 0x0` at 0x007D992E); the voice is stopped where the skipped byte
/// +0x119 is clear (`CMP [player+0x119], 0` / `SETZ CL`, 0x007D991E-0x007D992A); `CancelFadeOut` only where +0x1B4
/// is set, whatever +0x119 (`CMP [player+0x1B4], 0` / `JZ` at 0x007D9944).
#[test]
fn action_animate_face_destructor_stops_whatever_face_by_the_players_bytes_alone() {
    for skipped in [false, true] {
        for stop_on_release in [false, true] {
            let stop = action_animate_face_destructor(skipped, stop_on_release);
            assert_eq!(
                stop,
                FaceStop {
                    rest: false,
                    stop_voice: !skipped,
                    cancel_fade: stop_on_release,
                }
            );
        }
    }
}

/// `~ActionSpeakLine` 0x007D9760: a cut skipped to its end (+0x1B4 set) frees its line's voice, one let go
/// otherwise pins it to play out; its face is stopped as a face action's destructor stops it, whatever the bytes.
#[test]
fn action_speak_line_destructor_0x007d9760_frees_the_voice_only_of_a_cut_skipped_to_its_end() {
    for played_through in [false, true] {
        for stop_on_release in [false, true] {
            let stop = action_speak_line_destructor(played_through, stop_on_release);
            assert_eq!(stop.stop_voice, stop_on_release);
            assert_eq!(
                stop.face,
                action_animate_face_destructor(played_through, stop_on_release)
            );
        }
    }
}

/// The face's voice is stopped only with a face still playing (`StopAnimation` 0x0084EC40 answers whether it
/// stopped one): a second face action's destructor finds the face stopped, so it stops no voice and its fade goes
/// on as the first stop began it.
#[test]
fn action_animate_face_destructor_twice_stops_the_face_once() {
    let mut pose = crate::animation::face::FacePose::new([Some(0)]);
    let stop = action_animate_face_destructor(false, false);
    assert!(pose.stop_animation(true, stop.rest), "the first stops a playing face");
    let fade = pose.fade_since();
    assert!(fade.is_some());
    assert!(
        !pose.stop_animation(false, stop.rest),
        "the second finds it stopped: no voice to stop"
    );
    assert_eq!(pose.fade_since(), fade);
}

/// `~ActionSound` 0x007D91A0: a cut with no sound instance (+0x28 null, JZ at 0x007D91DE) stops nothing, whatever
/// the player's +0x1B4 byte.
#[test]
fn action_sound_destructor_with_no_instance_stops_nothing() {
    for stop in [false, true] {
        let mut kept: Vec<(u32, bool)> = Vec::new();
        assert!(action_sound_destructor(&mut kept, stop, |s| s.1).is_empty());
        assert!(kept.is_empty());
    }
}

/// 0x007D9209 taken (+0x1B4 set): each instance is destroyed (`~SoundEventInstance` 0x005BA350, its stop): every
/// sound is answered to be stopped, a loop or not, in the cut's order.
#[test]
fn action_sound_destructor_with_the_byte_set_stops_every_sound() {
    let mut kept = vec![(1u32, false), (2, true), (3, false)];
    assert_eq!(
        action_sound_destructor(&mut kept, true, |s| s.1),
        vec![(1, false), (2, true), (3, false)]
    );
}

/// 0x007D9209 not taken (+0x1B4 clear): `PinProject(true)` (CALL 0x007D9210) and no stop: no sound that ends by
/// itself is answered, each plays out. Only the host's loops, which would not end, are stopped with the cut.
#[test]
fn action_sound_destructor_with_the_byte_clear_pins_and_stops_none() {
    let mut kept = vec![(1u32, false), (2, false)];
    assert!(action_sound_destructor(&mut kept, false, |s| s.1).is_empty());
    let mut kept = vec![(1u32, false), (2, true), (3, false)];
    assert_eq!(action_sound_destructor(&mut kept, false, |s| s.1), vec![(2, true)]);
}

/// The instance leaves the cut on both branches (`VectorRemoveValue` 0x007D91F4 before the +0x1B4 test, +0x28
/// zeroed at 0x007D922E after either), each action's destructor reading the same player's +0x1B4 (0x007D91FC), so a
/// cut's sounds are all stopped or all left playing: the cut holds none after, the pinned ones too, so a second
/// release stops nothing and a later cut's release, with the byte set, does not reach a sound an earlier cut left
/// playing.
#[test]
fn action_sound_destructor_takes_every_sound_off_the_cuts_list() {
    let mut kept = vec![(7u32, false), (8, false)];
    assert_eq!(action_sound_destructor(&mut kept, true, |s| s.1).len(), 2);
    assert!(kept.is_empty());
    assert!(action_sound_destructor(&mut kept, true, |s| s.1).is_empty());

    let mut kept = vec![(7u32, false), (8, false)];
    assert!(action_sound_destructor(&mut kept, false, |s| s.1).is_empty());
    assert!(kept.is_empty(), "pinned: playing, but the cut's no more");
    kept.push((9, false)); // the next cut's sound
    assert_eq!(action_sound_destructor(&mut kept, true, |s| s.1), vec![(9, false)]);
}

/// `ActionMakeActiveCamera::Update` (0x007D11E0): an id of -1 (0x007D11E8) keeps the active camera, whatever it is.
#[test]
fn make_active_camera_keeps_the_camera_for_minus_one() {
    let ids = [10, 11, (-2i32).cast_unsigned()];
    assert_eq!(make_active_camera(Some(11), &ids, -1), Some(11));
    assert_eq!(make_active_camera(Some(10), &ids, -1), Some(10));
    assert_eq!(make_active_camera(None, &ids, -1), None);
}

/// `ActionMakeActiveCamera::Update` (0x007D11E0): another id replaces the camera with the first actor of that id
/// (`FindActorById` CALL 0x007D11F4), from none too.
#[test]
fn make_active_camera_sets_the_first_actor_of_the_id() {
    let ids = [10, 11, 11, (-2i32).cast_unsigned()];
    assert_eq!(make_active_camera(Some(10), &ids, 11), Some(11));
    assert_eq!(make_active_camera(None, &ids, 10), Some(10));
    assert_eq!(
        make_active_camera(Some(11), &ids, -2),
        Some((-2i32).cast_unsigned()),
        "only -1 keeps it"
    );
}

/// `ActionMakeActiveCamera::Update` (0x007D11E0): an id no actor has stores `FindActorById`'s null, clearing the
/// camera.
#[test]
fn make_active_camera_clears_the_camera_for_a_missing_id() {
    assert_eq!(make_active_camera(Some(11), &[10, 11], 99), None);
    assert_eq!(make_active_camera(None, &[10, 11], 99), None);
    assert_eq!(make_active_camera(Some(10), &[], 10), None);
}

/// `UndoAppliedGad` (0x007D10B0): a clip with ExtendGad (0x007D10D5) gives nothing back; one without gives its
/// record.
#[test]
fn undo_applied_gad_not_for_an_extended_clip() {
    let applied = (Vec3::new(1.0, 0.0, 0.0), Quat::from_yaw_pitch_roll(30.0, 0.0, 0.0));
    let (place, turn) = (Vec3::new(3.0, 3.0, 3.0), Quat::IDENTITY);
    assert!(undo_applied_gad(false, applied, place, turn).is_some());
    assert!(undo_applied_gad(true, applied, place, turn).is_none());
}

/// `UndoAppliedGad` (0x007D10B0): the place less the applied delta (`SUBPS` at 0x007D10F8), every component.
#[test]
fn undo_applied_gad_takes_the_delta_off_the_place() {
    let applied = (Vec3::new(1.0, -2.0, 0.5), Quat::IDENTITY);
    let (place, _) = undo_applied_gad(false, applied, Vec3::new(3.0, 3.0, 3.0), Quat::IDENTITY).unwrap();
    assert_eq!(place, Vec3::new(2.0, 5.0, 2.5));
}

/// `UndoAppliedGad` (0x007D10B0): the turn is `cur x conj(applied)`, the current turn the left operand of
/// `Multiply` (CALL 0x007D112B), so it undoes a step that multiplied the applied turn on the right.
#[test]
fn undo_applied_gad_multiplies_the_conjugate_on_the_right() {
    let before = Quat::from_yaw_pitch_roll(40.0, 10.0, -5.0);
    let applied = Quat::from_yaw_pitch_roll(25.0, -15.0, 20.0);
    let (_, turn) = undo_applied_gad(false, (Vec3::ZERO, applied), Vec3::ZERO, before * applied).unwrap();
    assert!(near_turn(turn, before), "{turn:?}");
    assert_eq!(turn, (before * applied) * applied.conjugate());
    let swapped = applied.conjugate() * (before * applied);
    assert!(!near_turn(turn, swapped), "the current turn is the left operand");
}

/// `UndoAppliedGad` (0x007D10B0) takes the turn back by `Quaternion::Conjugate` (0x004CBCB0, x, y and z negated),
/// not the inverse: an applied turn that is not unit is not cancelled, the result scaled by its squared length.
#[test]
fn undo_applied_gad_uses_the_conjugate_not_the_inverse() {
    let applied = (Vec3::ZERO, Quat::from_xyzw(0.0, 0.0, 0.0, 2.0));
    let before = Quat::from_yaw_pitch_roll(40.0, 10.0, -5.0);
    let (_, turn) = undo_applied_gad(false, applied, Vec3::ZERO, before).unwrap();
    let doubled = Quat::from_xyzw(before.x * 2.0, before.y * 2.0, before.z * 2.0, before.w * 2.0);
    assert!(near_turn(turn, doubled), "{turn:?}");
}

/// Fixture for `ActionChangeVisibility::Reset` (0x007D44D0): a world with one object of `kind` in an area, its
/// active byte and its pending deactivation as given.
fn reset_world(
    kind: crate::world::state::object::ObjectType,
    active: bool,
    deactivating: bool,
) -> (crate::world::World, u32) {
    let mut w = crate::world::World::default();
    let area = w.add(
        crate::world::state::object::ObjectType::Area,
        "area",
        "area",
        w.module(),
        Vec3::ZERO,
    );
    let object = w.add(kind, "c", "c", area, Vec3::ZERO);
    let o = w.activity_mut(object).unwrap();
    o.active = active;
    o.deactivating = deactivating;
    (w, object)
}

/// 0x007D44E7, 0x007D44EC: a mapped creature's `IsActive` (0x00699FA0) is what `SetVisible` is given: an active
/// creature with no deactivation pending is set visible, one whose active byte is clear (0x00699FA0 answers 0 at
/// 0x00699FA7) or with a deactivation pending (0x00699FA9) not. With nothing mapped (`GetMappedCreature` 0x007CDD10
/// none, 0x007D44DD), an object that is no creature (`GetCreatureById` 0x005D58C0's type test at 0x005D58EF)
/// whatever its activity, or an id of no object (0x005D58EA), the actor is set visible (0x007D44F7).
#[test]
fn action_change_visibility_reset_0x007d44d0_is_a_mapped_creatures_activity() {
    use crate::world::state::object::ObjectType::{Creature, Placeable};
    for (kind, active, deactivating, visible) in [
        (Creature, true, false, true),
        (Creature, false, false, false),
        (Creature, true, true, false),
        (Placeable, false, false, true),
        (Placeable, true, true, true),
        (Placeable, true, false, true),
    ] {
        let (w, o) = reset_world(kind, active, deactivating);
        assert_eq!(
            action_change_visibility_reset(&w, Some(o)),
            visible,
            "{kind:?} {active} {deactivating}"
        );
    }
    let (mut w, c) = reset_world(Creature, false, false);
    assert!(action_change_visibility_reset(&w, None), "nothing mapped");
    w.destroy(c);
    assert!(action_change_visibility_reset(&w, Some(c)), "no object");
}

/// 0x007CFCA0 with a creature mapped (`GetMappedCreature` 0x007CDD10 non-null, 0x007CFCAE): the creature's
/// appearance takes the level (`CAppearance::SetGore` at 0x007CFCC3), whatever names the actor's file gives it.
#[test]
fn action_set_gore_update_0x007cfca0_a_mapped_creatures_appearance_takes_the_level() {
    let (w, c) = reset_world(crate::world::state::object::ObjectType::Creature, true, false);
    assert_eq!(
        action_set_gore_update(&w, Some(c), "", ""),
        Some(GoreTaker::Appearance(c))
    );
    assert_eq!(
        action_set_gore_update(&w, Some(c), "", "template"),
        Some(GoreTaker::Appearance(c)),
        "not its own model"
    );
    assert_eq!(
        action_set_gore_update(&w, Some(c), "model", "template"),
        Some(GoreTaker::Appearance(c))
    );
}

/// 0x007CFCC3 hands the level to `CAppearance::SetGore` (0x00747C40): within 0 and 1 it is stored as given, below 0
/// as 0, above 1 as 1.
#[test]
fn action_set_gore_update_0x007cfca0_the_appearance_stores_the_level_within_0_and_1() {
    let (mut w, c) = reset_world(crate::world::state::object::ObjectType::Creature, true, false);
    for (level, stored) in [(0.25, 0.25), (-0.5, 0.0), (2.0, 1.0), (1.0, 1.0)] {
        let Some(GoreTaker::Appearance(taker)) = action_set_gore_update(&w, Some(c), "", "") else {
            panic!("the mapped creature takes it");
        };
        w.set_gore(taker, level);
        assert_eq!(w.model_state(c).unwrap().gore, stored, "level {level}");
    }
}

/// 0x007CFCB0 then 0x007CFCE5: an object id that names no creature (`GetCreatureById` 0x005D58C0 answers none) has
/// `GetEntity` (0x007CF410) repeat the lookup and answer null, so nothing takes the level, not even a figure the
/// actor's names would give.
#[test]
fn action_set_gore_update_0x007cfca0_an_id_that_names_no_creature_takes_nothing() {
    let (w, placeable) = reset_world(crate::world::state::object::ObjectType::Placeable, true, false);
    assert_eq!(action_set_gore_update(&w, Some(placeable), "", "template"), None);
    let missing = placeable + 1000;
    assert!(w.get(missing).is_none());
    assert_eq!(action_set_gore_update(&w, Some(missing), "", "template"), None);
}

/// 0x007CFCDE: an actor with no object id has `GetEntity` answer its +0x1E0, the figure `Actor::Bind` (0x007E36B0)
/// assembles from the creature template of an actor that names no model (0x007E3889, 0x007E3902, 0x007E3941): that
/// model takes the level (`SetModelGoreThreshold` at 0x007CFCEF).
#[test]
fn action_set_gore_update_0x007cfca0_an_unmapped_actors_template_figure_takes_the_level() {
    let (w, _) = reset_world(crate::world::state::object::ObjectType::Creature, true, false);
    assert_eq!(action_set_gore_update(&w, None, "", "template"), Some(GoreTaker::Model));
}

/// An unmapped actor that names a model has the bare model at +0x154 (0x007E38B5, 0x007E38F7) and no figure at
/// +0x1E0, template or not (the JZ at 0x007E388D skips the template): `GetEntity` answers null and nothing takes
/// the level.
#[test]
fn action_set_gore_update_0x007cfca0_an_unmapped_actor_that_names_a_model_takes_nothing() {
    let (w, _) = reset_world(crate::world::state::object::ObjectType::Creature, true, false);
    assert_eq!(action_set_gore_update(&w, None, "model", ""), None);
    assert_eq!(action_set_gore_update(&w, None, "model", "template"), None);
}

/// An unmapped actor with no model name and no template (+0x1D8 zero, the JZ at 0x007E3909) has no figure: nothing
/// takes the level.
#[test]
fn action_set_gore_update_0x007cfca0_an_unmapped_actor_with_no_names_takes_nothing() {
    let (w, _) = reset_world(crate::world::state::object::ObjectType::Creature, true, false);
    assert_eq!(action_set_gore_update(&w, None, "", ""), None);
}

/// 0x007D44D0 writes nothing itself: the creature's activity is as it was after the ask (its effects are
/// `SetVisible`'s, which it only answers for).
#[test]
fn action_change_visibility_reset_0x007d44d0_changes_nothing() {
    let (w, c) = reset_world(crate::world::state::object::ObjectType::Creature, true, true);
    action_change_visibility_reset(&w, Some(c));
    let o = w.activity(c).unwrap();
    assert!(o.active && o.deactivating);
}

/// `Actor::CreateAction` 0x007DDAA0, the jump table at 0x007DDB06/0x007DDB0D: each of the 27 cases makes the action
/// of its own class, number for number.
#[test]
fn create_action_0x007ddaa0_makes_each_kind_of_its_number() {
    let cases: [(u8, ActionKind); 27] = [
        (4, ActionKind::PlayAnimation),
        (11, ActionKind::MakeActiveCamera),
        (13, ActionKind::CameraFov),
        (17, ActionKind::MoveSpline),
        (18, ActionKind::Rotate),
        (19, ActionKind::FrameBufferEffect),
        (20, ActionKind::Shake),
        (23, ActionKind::SpeakLine),
        (24, ActionKind::JumpToCamera),
        (25, ActionKind::JumpToPlace),
        (27, ActionKind::LinkToActor),
        (28, ActionKind::Headtracking),
        (31, ActionKind::Sound),
        (32, ActionKind::ChangeVisibility),
        (33, ActionKind::LightRadius),
        (34, ActionKind::LightIntensity),
        (35, ActionKind::LightColor),
        (36, ActionKind::TogglePhysics),
        (38, ActionKind::SnapToWalkmesh),
        (39, ActionKind::OrientationFollowsCurve),
        (41, ActionKind::DrawWeapon),
        (42, ActionKind::PlayMovie),
        (43, ActionKind::AutoAdjustHeight),
        (44, ActionKind::AnimateFace),
        (45, ActionKind::SetGore),
        (46, ActionKind::SetFog),
        (47, ActionKind::SkipMarker),
    ];
    for (n, kind) in cases {
        assert_eq!(ActionKind::from_number(n), Some(kind), "{n}");
    }
}

/// 0x007DDAFA..0x007DDB00 (`ADD EAX,-4`, `CMP EAX,0x2B`, `JA` to the null answer) and the table's default: below 4,
/// above 47 and every gap inside make no action; of all 256 bytes exactly the 27 cases make one.
#[test]
fn create_action_0x007ddaa0_makes_nothing_of_any_other_byte() {
    for n in [0u8, 1, 2, 3, 48, 49, 100, 255] {
        assert_eq!(ActionKind::from_number(n), None, "outside the table: {n}");
    }
    for n in [5u8, 6, 7, 8, 9, 10, 12, 14, 15, 16, 21, 22, 26, 29, 30, 37, 40] {
        assert_eq!(ActionKind::from_number(n), None, "a gap: {n}");
    }
    let made = (0..=255u8).filter(|&n| ActionKind::from_number(n).is_some()).count();
    assert_eq!(made, ActionKind::ALL.len());
}

/// 0x007DDADA: the type byte read with a default of 0, so an action with no type field makes nothing and leaves the
/// list.
#[test]
fn create_action_0x007ddaa0_an_action_with_no_type_makes_nothing() {
    assert_eq!(ActionKind::from_number(0), None);
    let mut list: Vec<Option<u8>> = vec![None, Some(ActionKind::Sound as u8)];
    keep_created_actions(&mut list, |x| x.unwrap_or(0));
    assert_eq!(list, [Some(ActionKind::Sound as u8)]);
}

/// `ActionPlayMovie::Update` 0x007CE740 (an action just made has its started byte +0x44 clear,
/// `ActionPlayMovie::ActionPlayMovie` 0x007DCF20 at 0x007DD031): not started, the movie starts only where `tLocal <
/// 0.001` (0x007CE795) and `tLocal - dt <= 0` (0x007CE7AA); out of that window the run only moves it on (0x007CE841
/// -> 0x007CE80D).
#[test]
fn play_movie_update_starts_only_in_its_first_run_window() {
    assert_eq!(movie_step(false, 0.0, 0.1, 5.0), MovieStep::StartAndAdvance);
    assert_eq!(movie_step(false, 0.0005, 0.1, 5.0), MovieStep::StartAndAdvance);
    assert_eq!(
        movie_step(false, 0.0005, 0.0005, 5.0),
        MovieStep::StartAndAdvance,
        "tLocal - dt == 0"
    );
    assert_eq!(
        movie_step(false, 0.001, 0.1, 5.0),
        MovieStep::Advance,
        "tLocal at 0.001"
    );
    assert_eq!(
        movie_step(false, 0.0005, 0.0001, 5.0),
        MovieStep::Advance,
        "tLocal - dt > 0"
    );
    assert_eq!(movie_step(false, 2.0, 0.1, 5.0), MovieStep::Advance);
}

/// `ActionPlayMovie::Update` 0x007CE740: started, a run with `stop - start <= tLocal` (FCOMPP, `JP` not taken at
/// 0x007CE85E) calls the action's Stop and returns without moving the movie on; exactly at the length stops it too.
#[test]
fn play_movie_update_stops_at_or_past_its_length() {
    assert_eq!(movie_step(true, 5.0, 0.1, 5.0), MovieStep::Stop);
    assert_eq!(movie_step(true, 6.0, 0.1, 5.0), MovieStep::Stop);
}

/// `ActionPlayMovie::Update` 0x007CE740: started, a run before its length moves the movie on (slot 0x24 at
/// 0x007CE82C) and does not stop it, the start window not looked at again.
#[test]
fn play_movie_update_advances_before_its_length() {
    assert_eq!(movie_step(true, 2.0, 0.1, 5.0), MovieStep::Advance);
    assert_eq!(movie_step(true, 4.999, 0.1, 5.0), MovieStep::Advance);
    assert_eq!(movie_step(true, 0.0, 0.1, 5.0), MovieStep::Advance, "not started again");
}

/// `ActionPlayMovie::ActionPlayMovie` 0x007DCF20: a name with a '.' anywhere (`find('.', 0)` at 0x007DCFB3 searches
/// the whole name, so it is at least 0 and the `JGE` at 0x007DCFBA skips the append) is asked for as written; with
/// none, ".bik" (0x00B235F8) is appended to the end (operator+ at 0x007DCFC8, assigned back at 0x007DCFD5), so an
/// empty name (the read's default at 0x00ADEF14) becomes the bare extension.
#[test]
fn action_play_movie_0x007dcf20_appends_the_extension_only_to_a_name_with_no_dot() {
    for name in ["intro.bik", "intro.BIK", "intro.wmv", "a.b_c", ".intro", "intro."] {
        assert_eq!(action_play_movie(name), name);
    }
    assert_eq!(MOVIE_EXTENSION, ".bik");
    assert_eq!(action_play_movie("intro"), format!("intro{MOVIE_EXTENSION}"));
    assert_eq!(action_play_movie(""), MOVIE_EXTENSION);
}
