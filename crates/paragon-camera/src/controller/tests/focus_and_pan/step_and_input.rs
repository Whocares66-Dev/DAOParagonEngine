use super::*;

/// `TacticalStep` (0x00771060): while the focus ease runs nothing of the step runs: the offsets, the pull's
/// speed, the anchor and the ease are left, whatever the input.
#[test]
fn tactical_step_leaves_everything_while_the_focus_eases() {
    let before = CameraController {
        setting: -1.0,
        tactical: true,
        pan: Vec3::new(2.0, 1.0, 0.0),
        drag: Vec3::new(0.5, 0.0, 0.0),
        drag_anchor: Some(ANCHOR),
        pull_speed: SPEED_HELD,
        focus: creature().place,
        ..easing_at(Vec3::new(1.0, 2.0, 0.0))
    };
    let stage = Stage {
        input: Input {
            pan_right: true,
            ..Input::default()
        },
        target: Some(creature()),
        ..Stage::default()
    };
    let mut c = before.clone();
    c.tactical_step(&mut rig_seeing(), &stage.frame(), &creature(), FRAME);
    assert_eq!(c, before);
}

/// `TacticalStep` (0x00771060): the party's height (`EaseTacticalHeight` 0x00770030) eases before the test of
/// the focus ease, so it moves while the focus eases.
#[test]
fn the_party_height_eases_while_the_focus_eases() {
    let stage = Stage {
        party: Party {
            members: vec![member_at(Vec3::new(0.0, 0.0, 10.0), true)],
            hostile_targets: Vec::new(),
        },
        ..Stage::default()
    };
    let mut c = easing_at(Vec3::ZERO);
    c.tactical_step(&mut CameraRig::default(), &stage.frame(), &target_at(Vec3::ZERO), FRAME);
    let goal = party_height(&stage.party.members).expect("a party of one");
    let expected = (goal / PARTY_EASE * FRAME).min(goal);
    assert_eq!(c.party_height, expected);
    assert!(expected > 0.0);
}

/// `TacticalStep` (0x00771060) calls `ReadInput` (0x007EDC60, through its member pointer) after `PullToParty`
/// only at -1, with no focus ease running and the party in view: the step says whether it read, for the host's
/// second step of the look latch ([`Told::read_again`]).
#[test]
fn tactical_step_0x00771060_reads_the_input_again_only_at_minus_one_with_the_party_in_view() {
    let stage = Stage::default();
    let step =
        |mut c: CameraController, target: Target| c.tactical_step(&mut rig_seeing(), &stage.frame(), &target, FRAME);
    let tactical = CameraController {
        setting: -1.0,
        tactical: true,
        ..CameraController::default()
    };
    assert!(step(tactical.clone(), creature()), "at -1 with the creature in view");
    assert!(!step(tactical.clone(), creature_behind()), "the party out of view");
    let off = CameraController {
        setting: CLOSE_VIEW_ZOOM,
        ..tactical
    };
    assert!(!step(off, creature()), "off -1");
    let easing = CameraController {
        setting: -1.0,
        tactical: true,
        ..easing_at(Vec3::ZERO)
    };
    assert!(!step(easing, creature()), "the focus easing");
}

/// `TacticalStep` (0x00771060): off -1 with no offset held, no ease starts and the pull's speed is left.
#[test]
fn tactical_step_off_the_far_end_without_a_pan_does_nothing() {
    let before = CameraController {
        setting: CLOSE_VIEW_ZOOM,
        pull_speed: SPEED_HELD,
        ..CameraController::default()
    };
    let stage = Stage::default();
    let mut c = before.clone();
    c.tactical_step(&mut CameraRig::default(), &stage.frame(), &target_at(Vec3::ZERO), FRAME);
    assert_eq!(c, before);
}

/// A tactical step at -1 for a creature and one member at `target`'s place, an offset of 1 m kept and
/// [`SPEED_HELD`] of pull: the pull's speed after.
fn pull_speed_after_step(target: Target) -> f32 {
    let pan = Vec3::new(0.0, 1.0, 0.0);
    let mut c = CameraController {
        setting: -1.0,
        tactical: true,
        pan,
        pull_speed: SPEED_HELD,
        focus: target.place + pan,
        target_was: target.place,
        ..CameraController::default()
    };
    let stage = Stage {
        target: Some(target),
        party: Party {
            members: vec![member_at(target.place, true)],
            hostile_targets: Vec::new(),
        },
        ..Stage::default()
    };
    c.tactical_step(&mut rig_seeing(), &stage.frame(), &target, FRAME);
    c.pull_speed
}

/// `TacticalStep` (0x00771060): `PartyInView`'s answer (0x00770230) is what `PullToParty` (0x0076FDD0) is
/// given: in view the speed falls, out of view it grows.
#[test]
fn tactical_step_hands_the_party_in_view_to_the_pull() {
    assert_eq!(
        pull_speed_after_step(creature()),
        (SPEED_HELD - PARTY_PULL * PARTY_PULL * FRAME).max(0.0)
    );
    assert_eq!(
        pull_speed_after_step(creature_behind()),
        SPEED_HELD + PARTY_PULL * FRAME
    );
}

/// `TacticalStep` (0x00771060): with no member on the screen the player's pan is skipped: a pan key held
/// moves nothing, and only the pull moves the kept offset, toward the member.
#[test]
fn tactical_step_drops_the_asked_pan_with_no_member_on_the_screen() {
    let target = creature_behind();
    let pan = Vec3::new(0.0, 5.0, 0.0);
    let mut c = CameraController {
        setting: -1.0,
        tactical: true,
        pan,
        focus: target.place + pan,
        target_was: target.place,
        ..CameraController::default()
    };
    let stage = Stage {
        input: Input {
            pan_right: true,
            ..Input::default()
        },
        target: Some(target),
        party: Party {
            members: vec![member_at(target.place, true)],
            hostile_targets: Vec::new(),
        },
        ..Stage::default()
    };
    c.tactical_step(&mut rig_seeing(), &stage.frame(), &target, FRAME);
    let pull = PARTY_PULL * FRAME;
    assert_eq!(c.pull_speed, pull);
    assert_eq!(c.pan.x, 0.0);
    assert!(close(c.pan.y, pan.y - pull * FRAME, 1e-6), "{}", c.pan.y);
}

// `PullToParty` (0x0076FDD0).

/// Fixture: a kept offset that leaves the party far behind the focus.
fn pan_far() -> Vec3 {
    Vec3::new(0.0, 60.0, 0.0)
}

/// One `PullToParty` of a frame for those offsets, the focus and the members, [`SPEED_HELD`] held.
fn pulled(pan: Vec3, drag: Vec3, focus: Vec3, places: &[Vec3], in_view: bool) -> CameraController {
    let stage = Stage {
        party: Party {
            members: places.iter().map(|&place| member_at(place, true)).collect(),
            hostile_targets: Vec::new(),
        },
        ..Stage::default()
    };
    let mut c = CameraController {
        setting: -1.0,
        tactical: true,
        pan,
        drag,
        focus,
        pull_speed: SPEED_HELD,
        ..CameraController::default()
    };
    c.pull_to_party(&stage.frame(), in_view, FRAME);
    c
}

/// `PullToParty` (0x0076FDD0): the member pulled toward is the nearest the focus by x and y alone, member 0
/// unless another is strictly nearer than it and than 65505 squared metres (0x0076FE46, 0x0076FECA), so a tie
/// keeps the earlier member.
#[test]
fn pull_to_party_0x0076fdd0_picks_the_nearest_member_by_xy_from_member_zero() {
    let focus = pan_far();
    for (row, (places, toward_plus_x)) in [
        // Nearer in x and y though farther in 3D.
        ([Vec3::new(-30.0, 60.0, 0.0), Vec3::new(20.0, 60.0, 100.0)], true),
        // Every member 256 m or more off: member 0.
        ([Vec3::new(300.0, 60.0, 0.0), Vec3::new(0.0, -200.0, 0.0)], true),
        // A tie keeps the earlier, east first.
        ([Vec3::new(100.0, 60.0, 0.0), Vec3::new(-100.0, 60.0, 0.0)], true),
        // A tie keeps the earlier, west first.
        ([Vec3::new(-100.0, 60.0, 0.0), Vec3::new(100.0, 60.0, 0.0)], false),
    ]
    .into_iter()
    .enumerate()
    {
        let c = pulled(pan_far(), Vec3::ZERO, focus, &places, false);
        assert!(
            c.pan.x != 0.0 && (c.pan.x > 0.0) == toward_plus_x,
            "row {row}: {:?}",
            c.pan
        );
    }
}

/// `PullToParty` (0x0076FDD0): a kept offset under 1e-6 squared zeroes the speed and moves nothing, the test
/// reading the kept offset (+0x100) without a drag's (+0xF0); with no member the speed and the offset stay.
#[test]
fn pull_to_party_0x0076fdd0_a_pan_under_the_least_or_no_member_moves_nothing() {
    let tiny = Vec3::new(1e-4, 0.0, 0.0);
    assert!(tiny.length_squared() < PAN_MIN_SQ);
    let drag = Vec3::new(2.0, 1.0, 0.0);
    for (name, pan, drag, places, speed) in [
        ("a pan under the least", tiny, Vec3::ZERO, &[Vec3::ZERO][..], 0.0),
        ("no pan", Vec3::ZERO, Vec3::ZERO, &[Vec3::ZERO][..], 0.0),
        ("no pan under a drag", Vec3::ZERO, drag, &[Vec3::ZERO][..], 0.0),
        ("no member", Vec3::new(0.0, 60.0, 1.0), Vec3::ZERO, &[][..], SPEED_HELD),
    ] {
        let c = pulled(pan, drag, pan_far(), places, false);
        assert_eq!(c.pull_speed, speed, "{name}");
        assert_eq!((c.pan, c.drag), (pan, drag), "{name}");
    }
}

/// `PullToParty` (0x0076FDD0): the least-offset test counts the offset's height, so a height alone still
/// pulls.
#[test]
fn pull_to_party_0x0076fdd0_a_pan_height_alone_still_pulls() {
    let c = pulled(
        Vec3::new(0.0, 0.0, 1.0),
        Vec3::ZERO,
        Vec3::new(0.0, 60.0, 1.0),
        &[Vec3::ZERO],
        false,
    );
    assert_eq!(c.pull_speed, SPEED_HELD + PARTY_PULL * FRAME);
    assert!(c.pan.y < 0.0, "{:?}", c.pan);
}

/// `PullToParty` (0x0076FDD0), the party in view: the speed falls by 900 a second, to 0 at least, and at 0
/// nothing moves; a speed the fall leaves still moves the offset.
#[test]
fn pull_to_party_0x0076fdd0_the_falling_speed_stops_at_zero_and_moves_nothing() {
    /// Fixture: a speed above one frame's fall of 900 / 60.
    const FAST: f32 = 40.0;

    let pan = Vec3::new(0.0, 1.0, 0.5);
    let focus = Vec3::new(0.0, 2.0, 0.0);
    let stopped = pulled(pan, Vec3::ZERO, focus, &[Vec3::ZERO], true);
    assert_eq!((stopped.pull_speed, stopped.pan), (0.0, pan));
    let stage = Stage {
        party: Party {
            members: vec![member_at(Vec3::ZERO, true)],
            hostile_targets: Vec::new(),
        },
        ..Stage::default()
    };
    let mut rest = CameraController {
        pan,
        focus,
        pull_speed: FAST,
        ..CameraController::default()
    };
    rest.pull_to_party(&stage.frame(), true, FRAME);
    assert_eq!(rest.pull_speed, FAST - PARTY_PULL * PARTY_PULL * FRAME);
    assert!(rest.pull_speed > 0.0);
    assert_ne!(rest.pan, pan);
}

/// `PullToParty` (0x0076FDD0), the party out of view: the speed grows by 30 m/s a second and the kept offset
/// moves along the normalised three-dimensional way from the focus to the member, its height too, by the speed
/// times the frame; a drag's offset is left.
#[test]
fn pull_to_party_0x0076fdd0_moves_the_pan_and_its_height_along_the_3d_way() {
    let member = Vec3::new(0.0, 0.0, -80.0);
    let drag = Vec3::new(2.0, 1.0, 0.0);
    let c = pulled(pan_far(), drag, pan_far(), &[member], false);
    let speed = SPEED_HELD + PARTY_PULL * FRAME;
    assert_eq!(c.pull_speed, speed);
    let way = (member - pan_far()).normalized();
    assert_eq!(c.pan, pan_far() + way * (speed * FRAME));
    assert!(c.pan.z < 0.0);
    assert_eq!(c.drag, drag);
}

// `ReadInput` (0x007EDC60).

/// One `ReadInput` of a frame for a new controller in the close view, with the pan asked.
fn read(input: Input, options: Options) -> Read {
    let stage = Stage {
        input,
        options,
        ..Stage::default()
    };
    CameraController::default().read_input(&mut CameraRig::default(), &stage.frame(), FRAME, true)
}

/// A latched look drag that moved the mouse by `mouse`.
fn look_drag(mouse: [i32; 2]) -> Input {
    Input {
        look: true,
        latched: true,
        mouse,
        ..Input::default()
    }
}

fn pan_keys(left: bool, right: bool, up: bool, down: bool) -> Input {
    Input {
        pan_left: left,
        pan_right: right,
        pan_up: up,
        pan_down: down,
        ..Input::default()
    }
}

/// `ReadInput` (0x007EDC60), the pan keys (inputs 19 to 22): each alone its own sign, left over right and up
/// over down.
#[test]
fn read_input_pan_takes_left_and_up_first() {
    for (name, input, want) in [
        ("left", pan_keys(true, false, false, false), [-1.0, 0.0]),
        ("right", pan_keys(false, true, false, false), [1.0, 0.0]),
        ("up", pan_keys(false, false, true, false), [0.0, 1.0]),
        ("down", pan_keys(false, false, false, true), [0.0, -1.0]),
        ("all four", pan_keys(true, true, true, true), [-1.0, 1.0]),
        ("none", pan_keys(false, false, false, false), [0.0, 0.0]),
    ] {
        let got = read(input, options());
        assert_eq!(got.pan, want, "{name}");
        assert_eq!(got.pan_key, name != "none", "{name}");
    }
}

/// `ReadInput` (0x007EDC60), the screen's edge: any pan key down keeps the edge out, the cursor in the
/// client's corner; with no key the corner pans both axes; with the edge on and no cursor the pan is nothing.
#[test]
fn an_arrow_down_keeps_the_screens_edge_out() {
    let edge_on = Options {
        edge_panning: true,
        ..options()
    };
    let corner = Some(([0.0, 0.0], CLIENT));
    for keys in [
        [true, false, false, false],
        [false, true, false, false],
        [false, false, true, false],
        [false, false, false, true],
        [true, true, false, false],
        [false, false, true, true],
    ] {
        let input = pan_keys(keys[0], keys[1], keys[2], keys[3]);
        let plain = read(input, options());
        let at_corner = read(Input { edge: corner, ..input }, edge_on);
        assert_ne!(plain.pan, [0.0; 2], "{keys:?}");
        assert_eq!(at_corner.pan, plain.pan, "{keys:?}");
        assert!(at_corner.pan_key, "{keys:?}");
    }
    let free = read(
        Input {
            edge: corner,
            ..Input::default()
        },
        edge_on,
    );
    assert_eq!((free.pan, free.pan_key), ([-1.0, 1.0], true));
    let no_cursor = read(Input::default(), edge_on);
    assert_eq!((no_cursor.pan, no_cursor.pan_key), ([0.0; 2], false));
}

/// `ReadInput` (0x007EDC60), the zoom: nothing while the drag's vertical movement is read; else the held key,
/// `MouseZoomSensitivity` x dt x 5, in before out, a key dropping the wheel; with no key the wheel's notches.
#[test]
fn read_input_0x007edc60_the_zoom_by_case() {
    let key = ZOOM_SENSITIVITY * FRAME * ZOOM_KEY_RATE;
    let with = |base: Input, wheel: i32, zoom_in: bool, zoom_out: bool| Input {
        wheel,
        zoom_in,
        zoom_out,
        ..base
    };
    let (still, tilting) = (Input::default(), look_drag([0, 5]));
    for (name, input, want) in [
        ("tilting drops the wheel", with(tilting, 2, false, false), 0.0),
        ("tilting drops the zoom-in key", with(tilting, 0, true, false), 0.0),
        ("tilting drops the zoom-out key", with(tilting, 0, false, true), 0.0),
        ("the zoom-in key", with(still, 0, true, false), key),
        ("the zoom-out key", with(still, 0, false, true), -key),
        ("both keys: in first", with(still, 0, true, true), key),
        ("the zoom-in key drops the wheel", with(still, 3, true, false), key),
        ("the zoom-out key drops the wheel", with(still, 3, false, true), -key),
        ("the wheel in", with(still, 3, false, false), 3.0),
        ("the wheel out", with(still, -1, false, false), -1.0),
    ] {
        assert_eq!(read(input, options()).zoom, want, "{name}");
    }
}

/// One `ReadInput` of `dt` for a controller whose key turn's rate is `rate`: the yaw read and the rate after.
fn key_turn_after(rate: f32, input: Input, dt: f32) -> (f32, f32) {
    let stage = Stage {
        input,
        ..Stage::default()
    };
    let mut c = CameraController {
        key_turn: rate,
        ..CameraController::default()
    };
    let got = c.read_input(&mut CameraRig::default(), &stage.frame(), dt, false);
    (got.yaw, c.key_turn)
}

/// `ReadInput` (0x007EE26D-0x007EE3F9), the turn keys' rate (+0x6C): a mouse turn leaves it; with no mouse
/// turn a latched drag or no key puts it on 0; a key takes it 0.1 at once, 3 a second, to 1 at most, left
/// negative, and the other key from a rate of the far sign starts at 0.1.
#[test]
fn read_input_0x007edc60_the_key_turns_rate_by_case() {
    let left = Input {
        turn_left: true,
        ..Input::default()
    };
    let right = Input {
        turn_right: true,
        ..Input::default()
    };
    let mouse_turn = Input {
        turn_right: true,
        ..look_drag([5, 0])
    };
    let (yaw, rate) = key_turn_after(0.5, mouse_turn, FRAME);
    assert_eq!(rate, 0.5, "a mouse turn leaves the rate");
    assert!(yaw != 0.0 && yaw != 0.5, "the yaw is the mouse's: {yaw}");
    let latched = Input {
        turn_right: true,
        ..look_drag([0, 0])
    };
    for (name, was, input, dt, want) in [
        ("a latched drag with a key", 0.5, latched, FRAME, 0.0),
        ("no key", -0.5, Input::default(), FRAME, 0.0),
        ("left from rest", 0.0, left, 0.01, -0.1),
        ("right from rest", 0.0, right, 0.01, 0.1),
        ("right grows three a second", 0.5, right, 0.1, 0.5 + 3.0 * 0.1),
        ("right stops at one", 0.9, right, 0.1, 1.0),
        ("left stops at minus one", -0.9, left, 0.1, -1.0),
        ("right after left starts at a tenth", -0.5, right, 0.1, 0.1),
    ] {
        assert_eq!(key_turn_after(was, input, dt), (want, want), "{name}");
    }
}

/// `ReadInput` (0x007EDC60): in the tactical view the drag's vertical movement is dropped, so there is no
/// pitch from it and the wheel still zooms during the drag.
#[test]
fn read_input_reads_no_vertical_mickeys_in_the_tactical_view() {
    let input = Input {
        wheel: 3,
        ..look_drag([0, 4])
    };
    let stage = Stage {
        input,
        ..Stage::default()
    };
    let mut c = CameraController {
        tactical: true,
        ..CameraController::default()
    };
    let got = c.read_input(&mut CameraRig::default(), &stage.frame(), FRAME, false);
    assert_eq!((got.pitch, got.zoom), (0.0, 3.0));
    let close_view = read(input, options());
    assert!(close_view.pitch != 0.0 && close_view.zoom == 0.0);
}

/// `ReadInput` (0x007EDC60, at 0x007EE460): the rig's trail is cleared on a latched drag or in the tactical
/// view, and left otherwise.
#[test]
fn read_input_clears_the_trail_latched_or_tactical() {
    let mut armed = Trail::default();
    armed.arm();
    for (name, tactical, latched, want) in [
        ("close and not latched", false, false, armed),
        ("close and latched", false, true, Trail::default()),
        ("tactical and not latched", true, false, Trail::default()),
    ] {
        let stage = Stage {
            input: Input {
                latched,
                ..Input::default()
            },
            ..Stage::default()
        };
        let mut c = CameraController {
            tactical,
            ..CameraController::default()
        };
        let mut rig = rig_zoomed(1.0);
        rig.trail = armed;
        c.read_input(&mut rig, &stage.frame(), FRAME, false);
        assert_eq!(rig.trail, want, "{name}");
    }
}

/// `ReadInput` (0x007EDC60): `InvertXAxis` negates the yaw's rate and `InvertYAxis` the pitch's, each alone.
#[test]
fn read_input_inverts_the_turn_and_the_tilt() {
    let drag = look_drag([3, 4]);
    let plain = read(drag, options());
    assert!(plain.yaw != 0.0 && plain.pitch != 0.0);
    for (invert_x, invert_y) in [(true, false), (false, true), (true, true)] {
        let got = read(
            drag,
            Options {
                invert_x,
                invert_y,
                ..options()
            },
        );
        let want = (
            if invert_x { -plain.yaw } else { plain.yaw },
            if invert_y { -plain.pitch } else { plain.pitch },
        );
        assert_eq!((got.yaw, got.pitch), want, "x {invert_x}, y {invert_y}");
    }
}

/// `ReadInput` (0x007EDC60): the pitch keys add 0.4 (0x00AE7128) to the pitch's rate after the inversion, up
/// before down.
#[test]
fn read_input_adds_the_tilt_keys_after_the_invert() {
    let inverted = Options {
        invert_y: true,
        ..options()
    };
    let tilt = |base: Input, up: bool, down: bool| Input {
        pitch_up: up,
        pitch_down: down,
        ..base
    };
    let drag = look_drag([0, 4]);
    let mouse = read(drag, options()).pitch;
    assert!(mouse != 0.0);
    for (row, (input, options, want)) in [
        // Up on the mouse's.
        (tilt(drag, true, false), options(), mouse + TILT_KEY_RATE),
        // Down on the mouse's.
        (tilt(drag, false, true), options(), mouse - TILT_KEY_RATE),
        // Both keys: up.
        (tilt(Input::default(), true, true), options(), TILT_KEY_RATE),
        // Up after the inversion.
        (tilt(drag, true, false), inverted, -mouse + TILT_KEY_RATE),
        // Down is not inverted.
        (tilt(Input::default(), false, true), inverted, -TILT_KEY_RATE),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(read(input, options).pitch, want, "row {row}");
    }
}

// `ApplyOrbit` (0x0076EFA0).

/// `ApplyOrbit` (0x0076EFA0) over `CameraRig::StartOrbit` (0x006C4790): with no orbit on the rig the orbit
/// and the look-at are started about the focus: the record's pitch and the pitch kept for the far place are
/// the rig's measured pitch, its speeds 0, its zoom target the rig's zoom, its radii 3 and 20 m.
#[test]
fn apply_orbit_0x0076efa0_starts_the_orbit_anew_when_the_rig_has_none() {
    let c = CameraController {
        focus: Vec3::new(1.0, 2.0, 3.0),
        height: TALL,
        ..CameraController::default()
    };
    let mut rig = rig_zoomed(1.0);
    rig.set_pitch(0.7);
    c.apply_orbit(&mut rig);
    assert!(rig.has_look_at());
    assert_eq!(
        rig.orbit().copied(),
        Some(crate::camera_rig::Orbit {
            object: NO_OBJECT,
            pivot_offset: Vec3::new(0.0, 0.0, TALL),
            focus: c.focus,
            close: CLOSE_RADIUS,
            far: FAR_RADIUS,
            close_pitch: c.close_pitch,
            pitch: 0.7,
            yaw_speed: 0.0,
            pitch_speed: 0.0,
            zoom_target: 1.0,
            zoom_speed: 0.0,
        })
    );
    let around = Around::nothing();
    let far = rig.orbit_place(&around) - rig.orbit_centre(&around);
    assert!(close(far.z, FAR_RADIUS * 0.7f32.cos(), 1e-4), "{}", far.z);
}

/// `ApplyOrbit` (0x0076EFA0) over `CameraRig::SetOrbit` (0x006C30D0): with both records held nothing is
/// started again: the record's pitch, speeds and zoom target stay, and its pivot and focus are refreshed.
#[test]
fn apply_orbit_0x0076efa0_with_the_orbit_held_restarts_nothing() {
    let mut c = CameraController {
        focus: Vec3::new(1.0, 2.0, 3.0),
        height: TALL,
        ..CameraController::default()
    };
    let mut rig = rig_zoomed(1.0);
    rig.set_pitch(0.7);
    c.apply_orbit(&mut rig);
    // One substep of a turn, a tilt and a zoom out leaves every speed of the record off 0.
    rig.set_zoom(0.5);
    rig.set_input(false, 1.0, 2.0);
    rig.update_around(0.01, &Around::nothing());
    let before = rig.orbit().copied().expect("the orbit started");
    assert!(before.yaw_speed != 0.0 && before.pitch_speed != 0.0 && before.zoom_speed != 0.0);
    c.focus = Vec3::new(5.0, 5.0, 5.0);
    c.apply_orbit(&mut rig);
    let after = rig.orbit().copied().expect("the orbit held");
    assert_eq!(
        (
            after.pitch,
            after.yaw_speed,
            after.pitch_speed,
            after.zoom_speed,
            after.zoom_target
        ),
        (
            before.pitch,
            before.yaw_speed,
            before.pitch_speed,
            before.zoom_speed,
            before.zoom_target
        )
    );
    assert_eq!(after.focus, c.focus);
    assert_eq!(after.pivot_offset, Vec3::new(0.0, 0.0, c.pivot_height(&rig)));
    assert_eq!(rig.behaviours().len(), 2);
}
