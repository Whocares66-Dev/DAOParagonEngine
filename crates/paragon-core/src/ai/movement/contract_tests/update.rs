//! One update of a mover (`MovementController::Update` 0x00A644E0 from `CCCreature::UpdateMovement` 0x006BB890): the
//! step, the anim controller's input (`PushAnimInput` 0x00A63520, `UpdateAnimController` 0x00A63CE0), the stop and its
//! clip (`StopClipTravelLeft` 0x00A636B0, `EnterStop` 0x00A6AD50), the events forwarded (`OnAnimEvent` 0x00A631F0), and
//! the move update's search block (`MoveUpdate` 0x007A9130).

use super::*;
use crate::ai::movement::anim_controller::Mode;
use crate::ai::movement::{SearchBlock, on_anim_event, search_block, stop_clip_travel_left};

/// A named situation: a drawn run along +y from the origin to `end`, set off, its loops playing, its last clip having
/// named the stop clip [`STOP_ROW`].
fn running_to(end: Vec3) -> MovementController<u8> {
    let mut c = MovementController {
        path: vec![Vec3::ZERO, end],
        next: 1,
        ..MovementController::default()
    };
    c.set_off();
    c.anim.set_mode(Mode::Motion);
    c.anim.stop_row = STOP_ROW;
    c.speed = PACE;
    c
}

/// When the movement controller is updated in state 0 with no way, the movement controller shall step nothing and
/// answer so, the frame's place and facing left as they were. [Update 0x00A644E0: its local_11]
#[test]
fn an_idle_controller_updates_nothing() {
    let mut c = MovementController::<()>::default();
    assert_eq!(step_undrawn(&mut c, Vec3::X, FRAME_MS), None, "not drawn");
    let (f, stepped) = step_frame(&mut c, frame(Vec3::X, Vec3::Y, 33));
    assert_eq!(
        (stepped.is_none(), f.position, f.orientation),
        (true, Vec3::X, Vec3::Y),
        "the frame's step"
    );
}

/// When the movement controller steps, it shall turn the frame's facing and answer it, its own facing the one the
/// update began with. [Update 0x00A644E0; TurnTowardMovement 0x00A63B20]
#[test]
fn a_step_turns_the_frame_and_leaves_the_controllers_facing() {
    let mut c = on_path(&[Vec3::ZERO, Vec3::new(5.0, 0.0, 0.0)]);
    c.set_off();
    let (f, stepped) = step_frame(&mut c, frame(Vec3::ZERO, Vec3::Y, 33));
    assert_eq!(stepped.expect("moving").turned, Some(f.orientation));
    assert_ne!(f.orientation, Vec3::Y, "turned toward +x");
    assert_eq!(look(&c).orientation, Vec3::Y);
}

/// FollowPath stores the advanced position before DirectionToTarget selects a strike point
/// (0x00A64476, 0x00A6449C). The desired facing used by the animation must start there too.
#[test]
fn a_path_follower_aims_from_the_waypoint_it_just_reached() {
    let waypoint = Vec3::new(0.25, 0.0, 0.5);
    let mut c = on_path(&[Vec3::ZERO, waypoint, Vec3::new(3.0, 0.0, 0.5)]);
    c.set_off();
    c.move_target = Some(MOVE_TARGET);
    c.speed = 5.0;
    let mut f = Frame {
        pace: 5.0,
        aim: &|from| {
            assert_eq!(from, waypoint);
            Some((waypoint + Vec3::Y - from).normalized())
        },
        ..frame(Vec3::ZERO, Vec3::X, 100)
    };
    c.step_frame(&mut f, None).expect("moving");
    assert_eq!(f.position, waypoint);
    assert_eq!(c.desired_facing, Vec3::Y);
}

/// When a drawn walker comes within its stop clip's travel of its path's end, the movement controller shall begin its
/// stop in that update (state 3); with no stop clip, or farther off, it walks on. [FollowPath 0x00A64350: 0x00A643D5]
#[test]
fn a_drawn_walker_stops_where_its_stop_clip_would_carry_it_to_the_end() {
    struct Case {
        name: &'static str,
        end: Vec3,
        stop_clip: bool,
        stopped: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "within the clip's travel", end: Vec3::new(0.0, 1.0, 0.0), stop_clip: true, stopped: true },
        Case { name: "no stop clip to ask", end: Vec3::new(0.0, 1.0, 0.0), stop_clip: false, stopped: false },
        Case { name: "farther off than the travel", end: Vec3::new(0.0, 5.0, 0.0), stop_clip: true, stopped: false },
    ];
    for case in cases {
        let mut c = running_to(case.end);
        let clips = Clips {
            stop_clip: case.stop_clip,
            ..Default::default()
        };
        let mut f = Frame {
            drawn: true,
            ..frame(Vec3::ZERO, Vec3::Y, 33)
        };
        let stepped = c
            .step_frame(
                &mut f,
                case.stop_clip
                    .then_some(&clips as &dyn crate::ai::movement::frame_step::StopClip),
            )
            .expect("moving");
        assert_eq!(
            (stepped.stopped, look(&c).state == 3),
            (case.stopped, case.stopped),
            "{}",
            case.name
        );
        if !case.stopped {
            assert!(f.position.y > 0.0, "{}: walked on", case.name);
        }
    }
}

/// When a drawn run's stop begins, the movement controller shall stay in state 3 until its stop clip's Done is heard,
/// then be idle in the pause. [FollowPath 0x00A64350; EnterStop 0x00A6AD50: 0x00A6AE1F; Update 0x00A644E0:
/// 0x00A64589; EndTransition 0x00A6BF70]
#[test]
fn a_runs_stop_clip_carries_it_and_the_stop_ends_with_the_clip() {
    let end = Vec3::new(0.0, 1.0, 0.0);
    let start = Vec3::new(0.0, 0.1, 0.0);
    let mut c = running_to(end);
    let mut clips = Clips {
        stop_clip: true,
        ..Default::default()
    };
    let (updated, _) = update_drawn(&mut c, start, &mut clips);
    assert!(updated.clip_began && !updated.moving);
    assert_eq!(clips.stops, vec![0.9], "scaled to the distance at the update's head");
    assert_eq!(
        (state_of(&c), c.anim.stop_row()),
        (3, 0),
        "the stop clip named is forgotten"
    );
    // SetState(3) (0x00A63800) zeroes target_speed while leaving speed intact on the transition frame.
    assert!(c.speed > 0.0 && c.target_speed == 0.0);
    let (updated, _) = update_drawn(&mut c, start, &mut clips);
    assert!(!updated.clip_began);
    assert_eq!(state_of(&c), 3, "the clip still plays");
    assert_eq!(c.speed, 0.0, "the next Update tick in state 3 zeroes speed");
    clips.carried = false;
    // The clip's Done (`OnAnimEvent` 0x00A6BFA0 case 0xD), heard before the update.
    let done = crate::animation::clip_events::ClipEventKind::AnimationDone;
    c.anim.on_anim_event(done, "", |row| row == STOP_ROW, |_| 0);
    update_drawn(&mut c, end, &mut clips);
    assert_eq!((state_of(&c), c.anim.held(), clips.idles), (0, None, 1));
    assert_eq!(c.anim.mode(), &Mode::Idle);
    // With no clip for the row, the stop ends in the update that began it, the name forgotten all the same.
    let mut c = running_to(Vec3::new(0.0, 0.05, 0.0));
    let mut clips = Clips::default();
    let (updated, _) = update_drawn(&mut c, Vec3::ZERO, &mut clips);
    assert!(!updated.clip_began);
    assert_eq!((clips.stops.len(), state_of(&c), c.anim.stop_row()), (1, 0, 0));
    assert_eq!(c.anim.mode(), &Mode::Idle, "a stop with no clip falls to the pause");
}

/// When a new way is given while a stop clip plays, the movement controller shall cut the clip and set off again in
/// that same update, its start entered with the distance left as the update began. [UpdateMotion 0x00A6BD80 from mode
/// 8; ClearTransition 0x00A6A2B0; EnterStart 0x00A6AE30]
#[test]
fn a_new_way_cuts_the_stop_clip_and_sets_off_in_the_same_update() {
    let mut c = running_to(Vec3::new(0.0, 0.5, 0.0));
    let mut clips = Clips {
        stop_clip: true,
        ..Default::default()
    };
    update_drawn(&mut c, Vec3::ZERO, &mut clips);
    assert!(c.anim.held().is_some());
    let far = Vec3::new(0.0, 5.0, 0.0);
    c.path = vec![Vec3::ZERO, far];
    c.next = 1;
    c.set_moving(false);
    let (updated, _) = update_drawn(&mut c, Vec3::ZERO, &mut clips);
    assert_eq!((clips.cleared, c.anim.held()), (1, None));
    assert_eq!(c.anim.mode(), &Mode::Motion, "no start clip: the loops at once");
    assert_eq!((state_of(&c), updated.moving), (1, true));
    assert_eq!(clips.starts, vec![far.y]);
}

/// When a creature not drawn reaches its path's end, the movement controller shall end its stop in that same update,
/// idle on the last waypoint with its speed 0, whatever its clips named. [Update 0x00A644E0: SetState(3) 0x00A644BC,
/// the byte +0x74 at 0x00A64580]
#[test]
fn an_undrawn_creature_ends_its_stop_in_the_update_its_path_ends() {
    let mut c = running_to(Vec3::new(0.0, 0.05, 0.0));
    let mut f = Frame {
        ground_normal: Vec3::ZERO,
        ..frame(Vec3::ZERO, Vec3::Y, 33)
    };
    let updated = c.update(&mut f, None);
    assert!(updated.stepped && !updated.clip_began);
    assert_eq!((state_of(&c), f.position), (0, Vec3::new(0.0, 0.05, 0.0)));
    let end = Vec3::new(0.5, 0.0, 0.0);
    let mut c = on_path(&[Vec3::ZERO, end]);
    assert_eq!(step_undrawn(&mut c, Vec3::ZERO, 1000), Some(end));
    let l = look(&c);
    assert_eq!((l.next, l.state, l.speed), (2, 0, 0.0));
}

/// Whenever the movement controller is in state 3, its stop shall end once the creature is not drawn or its anim
/// controller plays no start, stop or turn clip, and only in state 3. [Update 0x00A644E0: 0x00A64575..0x00A6458D]
#[test]
fn a_stop_ends_not_drawn_or_out_of_its_clip() {
    struct Case {
        name: &'static str,
        drawn: bool,
        clip_playing: bool,
        over: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "not drawn, a clip playing", drawn: false, clip_playing: true, over: true },
        Case { name: "not drawn, no clip", drawn: false, clip_playing: false, over: true },
        Case { name: "drawn, no clip", drawn: true, clip_playing: false, over: true },
        Case { name: "drawn, a clip playing", drawn: true, clip_playing: true, over: false },
    ];
    for case in cases {
        assert_eq!(
            walker_in(3).stop_over(case.drawn, case.clip_playing),
            case.over,
            "{}",
            case.name
        );
    }
    for state in [0, 1, 4] {
        assert!(!walker_in(state).stop_over(false, false), "state {state}");
    }
}

/// When the movement controller sets off, it shall immediately be in state 1 with no turn asked and the stop clip named
/// forgotten, the start's lock kept for the clips' events. [EnterStart 0x00A6AE30; SetState(1) 0x00A63800;
/// OnEnterStartMode 0x00A6B710 leaves +0x6E]
#[test]
fn setting_off_forgets_the_stop_named_and_the_turn_asked() {
    let mut c = MovementController::<()> {
        turning: Some(Vec3::X),
        ..Default::default()
    };
    c.anim.stop_row = STOP_ROW;
    c.anim.start_locked = true;
    c.set_off();
    assert_eq!(
        (state_of(&c), look(&c).turn_asked, c.anim.stop_row, c.anim.start_locked),
        (1, None, 0, true)
    );
}

/// When the movement controller has stepped, it shall give a drawn creature's anim controller one input of what the
/// step left. [PushAnimInput 0x00A63520: 0x00A63530, 0x00A63536, 0x00A635AA..0x00A635C2; SetInput
/// 0x00A6B180..0x00A6B1F6; UpdateAnimController 0x00A63CE0: 0x00A63CF2]
#[test]
fn the_anim_input_is_what_the_step_left() {
    struct Strafe {
        name: &'static str,
        combat: bool,
        target: Option<u32>,
        strafing: bool,
    }

    let running = || {
        let mut c = MovementController::<()> {
            motion: Motion::Moving,
            speed: 4.0,
            move_dir: Vec2::new(0.6, 0.8),
            desired_facing: Vec3::X,
            orientation: Vec3::Y,
            slope: Some(0.5),
            ..Default::default()
        };
        c.anim.z = 1.0;
        c
    };
    let mut c = running();
    assert_eq!(
        (c.push_anim_input(false, 3.0, true), c.anim.z),
        (None, 1.0),
        "not drawn: nothing"
    );
    assert_eq!((c.update_anim_controller(false, 3.0, false), c.anim.z), (None, 1.0));
    let input = c.update_anim_controller(true, 3.0, false).expect("drawn");
    assert_eq!(
        (input.move_direction, input.desired_facing, input.facing),
        (Vec3::new(0.6, 0.8, 0.0), Vec3::X, Vec3::Y)
    );
    assert_eq!((input.speed, input.z, input.previous_z), (2.0, 3.0, 1.0));
    let second = c.push_anim_input(true, 5.0, false).unwrap();
    assert_eq!((second.z, second.previous_z, c.anim.z), (5.0, 3.0, 5.0));
    c.slope = None;
    assert_eq!(
        c.push_anim_input(true, 0.0, false).unwrap().speed,
        4.0,
        "a factor not yet made is 1"
    );
    // Transitioning into state 3 via SetState(3) (0x00A63800) keeps `speed` for that frame's PushAnimInput while
    // `anim_move_flags` suppresses motion in state 3 (`MovementAnimController::Update` 0x00A6BF00); the next Update
    // tick in state 3 (`0x00A644E0`) zeroes `speed`.
    let mut stopped = running();
    stopped.stop_at_end();
    let input = stopped.push_anim_input(true, 0.0, false).unwrap();
    assert_eq!(input.speed, 2.0, "transition frame retains prior moving speed * slope");
    assert!(
        !crate::ai::movement::anim_move_flags(stopped.motion, &input).moves(),
        "state 3 reports no move flags"
    );
    let _ = step_frame(&mut stopped, frame(Vec3::ZERO, Vec3::Y, FRAME_MS));
    let next_input = stopped.push_anim_input(true, 0.0, false).unwrap();
    assert!(
        next_input.speed == 0.0 && !crate::ai::movement::compute_move_flags(&next_input).moves(),
        "next Update tick in state 3 zeroes speed"
    );
    #[rustfmt::skip]
    let strafes = [
        Strafe { name: "out of combat, no target", combat: false, target: None, strafing: false },
        Strafe { name: "in combat, no target", combat: true, target: None, strafing: false },
        Strafe { name: "a target out of combat", combat: false, target: Some(MOVE_TARGET), strafing: false },
        Strafe { name: "a target in combat strafes", combat: true, target: Some(MOVE_TARGET), strafing: true },
    ];
    for case in strafes {
        let mut c = running();
        c.move_target = case.target;
        let strafing = c.push_anim_input(true, 0.0, case.combat).unwrap().strafing;
        assert_eq!(strafing, case.strafing, "{}", case.name);
    }
    // The facing the input carries is the one the update began with, not the turned one.
    let began = Vec3::from_angle(28.0);
    let mut turning = MovementController::<()> {
        orientation: began,
        desired_facing: Vec3::from_angle(30.0),
        motion: Motion::Turning,
        ..Default::default()
    };
    turning.frame_turn(None, 33).expect("state 4 turns");
    assert_eq!(turning.push_anim_input(true, 0.0, false).unwrap().facing, began);
}

/// The movement controller shall measure its stop clip's travel left as the 3-D distance from the playhead to the
/// clip's end, 0 where the row says. [StopClipTravelLeft 0x00A636B0: 0x00A636C8, 0x00A636CE, 0x00A636E3, 0x00A636E5,
/// 0x00A63704, 0x00A6370C, 0x00A63714, 0x00A63733; Vector4f::Distance 0x004519D0]
#[test]
fn the_stop_clips_travel_left_is_the_distance_to_its_end() {
    struct Case {
        name: &'static str,
        drawn: bool,
        speed: f32,
        clip: Option<(Vec3, Option<Vec3>)>,
        travel: f32,
    }
    let end = Vec3::new(0.0, 0.8, 0.0);
    #[rustfmt::skip]
    let cases = [
        Case { name: "at its start, the whole travel", drawn: true, speed: 3.0, clip: Some((end, Some(Vec3::ZERO))), travel: 0.8 },
        Case { name: "further on, less", drawn: true, speed: 3.0, clip: Some((end, Some(Vec3::new(0.0, 0.5, 0.0)))), travel: 0.3 },
        Case { name: "height counts", drawn: true, speed: 3.0, clip: Some((Vec3::new(3.0, 0.0, 4.0), Some(Vec3::ZERO))), travel: 5.0 },
        Case { name: "a speed just above 0", drawn: true, speed: 0.01, clip: Some((end, Some(Vec3::ZERO))), travel: 0.8 },
        Case { name: "no anim controller", drawn: false, speed: 3.0, clip: Some((end, Some(Vec3::ZERO))), travel: 0.0 },
        Case { name: "no speed", drawn: true, speed: 0.0, clip: Some((end, Some(Vec3::ZERO))), travel: 0.0 },
        Case { name: "a negative speed", drawn: true, speed: -1.0, clip: Some((end, Some(Vec3::ZERO))), travel: 0.0 },
        Case { name: "a NaN speed", drawn: true, speed: f32::NAN, clip: Some((end, Some(Vec3::ZERO))), travel: 0.0 },
        Case { name: "no gob track", drawn: true, speed: 3.0, clip: Some((end, None)), travel: 0.0 },
        Case { name: "no clip", drawn: true, speed: 3.0, clip: None, travel: 0.0 },
    ];
    for case in cases {
        assert!(
            (stop_clip_travel_left(case.drawn, case.speed, case.clip) - case.travel).abs() < 1e-6,
            "{}",
            case.name
        );
    }
}

/// `MovementController::StopClipTravelLeft` (0x00A636B0): returns `0.0` immediately without querying clips when
/// `!drawn` (byte +0x74 clear) or `speed <= 0.0` / `NaN`, and reads the named row clip (or root clip while stopping)
/// when `drawn` and `speed > 0.0`.
#[test]
fn stop_clip_travel_left_for_gates_on_drawn_and_positive_speed() {
    use std::cell::Cell;

    struct CountingClips {
        row: Option<(Vec3, Option<Vec3>)>,
        root: Option<(Vec3, Option<Vec3>)>,
        queries: Cell<u32>,
    }

    impl crate::ai::movement::frame_step::StopClip for CountingClips {
        fn row_clip(&self, _: i32) -> Option<(Vec3, Option<Vec3>)> {
            self.queries.set(self.queries.get() + 1);
            self.row
        }

        fn root_clip(&self) -> Option<(Vec3, Option<Vec3>)> {
            self.queries.set(self.queries.get() + 1);
            self.root
        }
    }

    let clips = CountingClips {
        row: Some((Vec3::new(0.0, 1.25, 0.0), Some(Vec3::ZERO))),
        root: Some((Vec3::new(0.0, 0.75, 0.0), Some(Vec3::new(0.0, 0.25, 0.0)))),
        queries: Cell::new(0),
    };

    let mut c = MovementController::<()>::default();
    c.anim.stop_row = STOP_ROW;
    c.speed = 3.0;
    assert_eq!(c.stop_clip_travel_left_for(false, &clips), 0.0);
    assert_eq!(clips.queries.get(), 0, "undrawn short-circuits before querying clips");
    assert!((c.stop_clip_travel_left_for(true, &clips) - 1.25).abs() < 1e-6);
    assert_eq!(clips.queries.get(), 1);

    for non_positive in [0.0, -1.0, f32::NAN] {
        c.speed = non_positive;
        assert_eq!(c.stop_clip_travel_left_for(true, &clips), 0.0);
    }
    assert_eq!(clips.queries.get(), 1, "non-positive speed short-circuits too");

    // In Motion::Stopping with no named stop row, falls back to root_clip when drawn and speed > 0.
    c.anim.stop_row = 0;
    c.motion = Motion::Stopping;
    c.speed = 2.0;
    assert_eq!(c.stop_clip_travel_left_for(false, &clips), 0.0);
    assert!((c.stop_clip_travel_left_for(true, &clips) - 0.5).abs() < 1e-6);
}

/// When a creature is placed by its update, the creature's movement shall place it by its controller only when the
/// controller's update answers that it stepped, its state not idle as the update began, and no root-motion clip holds
/// it: a drawn run whose last frame walks onto its path's end with no stop clip ends its stop in that update, idle
/// after, and is still placed on the last waypoint; an idle controller with no way is not placed. [UpdateMovement
/// 0x006BB890: UpdateController at 0x006BBA39 under Update's answer and IsRootMotionClipHeld 0x00695670; Update
/// 0x00A644E0: its `moving`, the state before the step; #582]
#[test]
fn the_update_places_the_creature_when_its_controller_stepped_this_update() {
    let end = Vec3::new(0.0, 0.05, 0.0);
    let mut c = running_to(end);
    let (updated, at) = update_drawn(&mut c, Vec3::ZERO, &mut Clips::default());
    assert_eq!(
        (state_of(&c), at),
        (0, end),
        "idle after, the frame on the last waypoint"
    );
    assert!(updated.places(false), "placed there");
    assert!(!updated.places(true), "not while a root-motion clip holds it");
    let mut idle = MovementController::<u8>::default();
    let (updated, _) = update_drawn(&mut idle, Vec3::ZERO, &mut Clips::default());
    assert!(!updated.places(false), "an idle controller with no way is not placed");
}

/// When a clip's event reaches a creature, the movement controller shall forward it to the anim controller only while
/// the creature is drawn. [OnAnimEvent 0x00A631F0: the JZ at 0x00A631F5; SetVisible 0x006AA890]
#[test]
fn a_clips_event_reaches_the_anim_controller_only_while_drawn() {
    let mut w = World::default();
    let c = in_area(&mut w, Vec3::ZERO);
    show(&mut w, c);
    assert!(on_anim_event(&w, c), "shown");
    hide(&mut w, c);
    assert!(!on_anim_event(&w, c), "hidden");
    show(&mut w, c);
    assert!(on_anim_event(&w, c), "shown again");
    w.destroy(c);
    assert!(!on_anim_event(&w, c), "gone");
}

/// When the move update decides its search, the move update shall settle on a search chosen or a repath due, and
/// restart the count for a chosen one alone. [MoveUpdate 0x007A9130: 0x007A9240..0x007A92A7]
#[test]
fn a_search_settles_and_a_chosen_one_restarts_the_count() {
    struct Case {
        name: &'static str,
        chosen: bool,
        repath: bool,
        block: SearchBlock,
    }
    #[rustfmt::skip]
    const SETTLES_AND_RESTARTS: SearchBlock = SearchBlock { settles: true, restarts: true };
    #[rustfmt::skip]
    const SETTLES: SearchBlock = SearchBlock { settles: true, restarts: false };
    #[rustfmt::skip]
    const NEITHER: SearchBlock = SearchBlock { settles: false, restarts: false };
    #[rustfmt::skip]
    let cases = [
        Case { name: "a search chosen", chosen: true, repath: false, block: SETTLES_AND_RESTARTS },
        Case { name: "a repath", chosen: false, repath: true, block: SETTLES },
        Case { name: "both", chosen: true, repath: true, block: SETTLES },
        Case { name: "neither", chosen: false, repath: false, block: NEITHER },
    ];
    for case in cases {
        assert_eq!(search_block(case.chosen, case.repath), case.block, "{}", case.name);
    }
}

/// While a creature walks to its path's last waypoint, the movement controller shall, on the update that finds it
/// nearer than the walk's stop radius (0.05 m), put it on the waypoint and stop; at the radius or farther it steps on.
/// [MoveUpdate 0x007A9130: 0x007A92E8, the radius 0x00AF88AC; AdvanceAlongPath 0x00A63F40: 0x00A64131]
#[test]
fn a_walker_within_its_stop_radius_of_the_last_waypoint_is_put_on_it_and_stops() {
    /// A millisecond's update: a step far shorter than the radius.
    const SHORT_MS: i32 = 1;
    let end = Vec3::new(0.0, 1.0, 0.0);
    let from = |y: f32| {
        let mut c = on_path(&[Vec3::ZERO, end]);
        c.set_off();
        let at = Vec3::new(0.0, y, 0.0);
        let (f, stepped) = step_frame(&mut c, frame(at, Vec3::Y, SHORT_MS));
        (f.position, stepped.expect("moving").stopped, look(&c).state)
    };
    assert_eq!(from(0.96), (end, true, 3), "inside the radius");
    let (position, stopped, _) = from(0.94);
    assert!(!stopped && position.y < end.y, "outside the radius: {position:?}");
}

/// When a walking creature's move turns backward or forward again, the movement tree's forward and backward walk
/// weights shall cross at 4 a second (a quarter second from one to the other), not at once; a walk begun stands at its
/// own. [UpdateMotionWeights 0x00A6B7A0: the flags at 0x00A6B933, the bit at 0x00A6B948, the blend 4.0 at 0x00ADEF1C;
/// OnAnimEvent 0x00A6BFA0's event 25 compares the two]
#[test]
fn the_forward_and_backward_walk_weights_cross_over_a_quarter_second() {
    use crate::ai::movement::{MoveFlags, MoveTweens, MoveWeights};
    /// Half the crossing's quarter second.
    const HALF_WAY: f32 = 0.125;
    let mut w = MoveTweens::at_facing(MoveWeights::default(), false);
    assert_eq!(w.walk_direction(), (1.0, 0.0), "a forward walk begun");
    w.set_backward(true);
    w.update(HALF_WAY);
    let (forward, backward) = w.walk_direction();
    assert!(
        (forward - 0.5).abs() < 1e-6 && (backward - 0.5).abs() < 1e-6,
        "{forward} {backward}"
    );
    w.set_backward(true);
    w.update(HALF_WAY);
    assert_eq!(w.walk_direction(), (0.0, 1.0));
    assert_eq!(
        MoveTweens::at_facing(MoveWeights::default(), true).walk_direction(),
        (0.0, 1.0),
        "a backward walk begun"
    );
    // The controller sets them by the flags its update keeps, and its event 25 reads the tweens.
    let mut c = on_path(&[Vec3::ZERO, Vec3::Y]);
    c.anim.update_flags(MoveFlags {
        forward: true,
        ..MoveFlags::NONE
    });
    c.anim.set_move_weights(true, 0.0, None, None);
    c.anim.update_flags(MoveFlags {
        backward: true,
        ..MoveFlags::NONE
    });
    c.anim.set_move_weights(true, 0.0, None, None);
    let at_once = c.anim.loop_weights();
    assert_eq!((at_once.forward, at_once.backward), (1.0, 0.0), "the flip's frame");
    c.anim.step_weights(HALF_WAY);
    let crossing = c.anim.loop_weights();
    assert!((crossing.forward - 0.5).abs() < 1e-6 && (crossing.backward - 0.5).abs() < 1e-6);
}

/// When a facing is asked once of a movement controller that stands idle (a script's SetFacing, SetFacingPosition or
/// SetFacingObject of an active creature), the movement controller shall begin its standing turn at its next update,
/// turn the creature a part of the way each update, and stand idle once it faces the direction; the ask is made that
/// once. [ScriptBackend::SetFacing 0x00655170 calls SetDesiredFacing 0x00A638B0 at 0x006551A8; Update 0x00A644E0:
/// TurnTowardMovement 0x00A63B20 in state 4, the turn's end 0x00A645B3..0x00A645FD]
#[test]
fn a_facing_asked_once_is_turned_to_over_the_following_updates() {
    /// More updates than a quarter turn takes at [`FRAME_MS`].
    const UPDATES: usize = 60;
    let mut c = MovementController::<()> {
        orientation: Vec3::Y,
        facing_asked: Some(Vec3::X),
        ..Default::default()
    };
    step_undrawn(&mut c, Vec3::ZERO, FRAME_MS);
    assert_eq!(c.facing_asked, None, "the ask is the controller's now");
    assert_eq!(state_of(&c), 4);
    let left = c.orientation.angle_between(Vec3::X);
    assert!(
        left > 1.0 && left < 90.0,
        "one update turns a part of the way: {left} degrees left"
    );
    for _ in 0..UPDATES {
        step_undrawn(&mut c, Vec3::ZERO, FRAME_MS);
    }
    assert_eq!(state_of(&c), 0, "faced, it stands idle");
    assert!(c.orientation.angle_between(Vec3::X) < 1.0, "{:?}", c.orientation);
}

/// When the movement controller is updated in state 3 or 4, it shall immediately write its speed 0, with no 8 m/s² ramp
/// toward it, and step the creature neither along its path nor along its drive; in states 1 and 2 it steps, its speed
/// not zeroed. [Update 0x00A644E0: 0x00A64565..0x00A64567, neither StepPosition 0x00A63D50 nor FollowPath 0x00A64350 in
/// 3 and 4]
#[test]
fn states_three_and_four_zero_the_speed_with_no_ramp_and_no_path_step() {
    /// Fixture: a speed well above the frame's ramp, so a ramp would leave it above 0.
    const FAST: f32 = 4.0;
    for state in [3, 4] {
        let mut c = walker_in(state);
        c.speed = FAST;
        let (f, stepped) = step_frame(&mut c, frame(Vec3::ZERO, Vec3::X, FRAME_MS));
        assert!(stepped.is_some(), "state {state}: updated");
        assert_eq!((f.position, look(&c).speed), (Vec3::ZERO, 0.0), "state {state}");
    }
    for state in [1, 2] {
        let mut c = walker_in(state);
        c.speed = FAST;
        let (f, _) = step_frame(&mut c, frame(Vec3::ZERO, Vec3::X, FRAME_MS));
        assert_ne!(f.position, Vec3::ZERO, "state {state}: stepped");
        assert!(
            look(&c).speed > 0.0,
            "state {state}: the speed kept, {}",
            look(&c).speed
        );
    }
}
