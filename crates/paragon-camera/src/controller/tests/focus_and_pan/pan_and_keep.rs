use super::*;

// `PlayerPan` (0x007703F0) and `PanClearsLevel` (0x0076F420).

/// The tactical view over [`creature`] with those offsets, the focus where they put it.
fn panning(pan: Vec3, drag: Vec3, anchor: Option<[i32; 2]>) -> CameraController {
    CameraController {
        setting: -1.0,
        tactical: true,
        pan,
        drag,
        drag_anchor: anchor,
        focus: creature().place + pan + drag,
        target_was: creature().place,
        ..CameraController::default()
    }
}

/// The frame of a pan over [`creature`]: a scene whose spheres all meet the level or none, the cursor.
fn pan_stage(level_blocked: bool, cursor: Option<[i32; 2]>) -> Stage {
    Stage {
        input: Input {
            cursor,
            ..Input::default()
        },
        target: Some(creature()),
        scene: Some(Scene {
            sphere_blocked_from: level_blocked.then_some(0.0),
            ..Scene::default()
        }),
        ..Stage::default()
    }
}

/// What `ReadInput` answers for the pan keys, and for a drag whose pan input is (x, y).
fn keys(x: f32, y: f32) -> Read {
    Read {
        pan: [x, y],
        pan_key: true,
        ..Read::default()
    }
}

fn dragged(x: f32, y: f32) -> Read {
    Read {
        pan: [x, y],
        ..Read::default()
    }
}

/// `PanClearsLevel` (0x0076F420) under `PlayerPan` (0x007703F0): in a level of rooms the pan is kept and no
/// sphere is asked.
#[test]
fn pan_clears_level_0x0076f420_a_level_of_rooms_clears() {
    let mut c = CameraController {
        room_level: true,
        ..panning(Vec3::ZERO, Vec3::ZERO, None)
    };
    let stage = pan_stage(true, None);
    c.player_pan(&rig_seeing(), &stage.frame(), &creature(), &keys(0.0, 1.0), QUARTER);
    assert_eq!(c.pan, Vec3::new(0.0, 5.0, 0.0));
    assert!(stage.asked().is_empty());
}

/// `PanClearsLevel` (0x0076F420) under `PlayerPan` (0x007703F0): one sphere is asked, the narrow one (0.25 m
/// under 0x1024), at the camera's place moved by the change of the offsets, not by the whole offset, its
/// height kept.
#[test]
fn pan_clears_level_0x0076f420_asks_one_narrow_sphere_at_the_camera_moved_by_the_pans_change() {
    let mut c = panning(Vec3::new(1.0, 0.0, 0.0), Vec3::ZERO, None);
    let stage = pan_stage(false, None);
    c.player_pan(&rig_seeing(), &stage.frame(), &creature(), &keys(0.0, 1.0), QUARTER);
    assert_eq!(c.pan, Vec3::new(1.0, 5.0, 0.0));
    assert_eq!(
        stage.asked(),
        vec![Asked::Sphere {
            at: Vec3::new(eye().x, eye().y + 5.0, eye().z),
            radius: PULL_RADIUS,
            mask: PULL_MASK,
        }]
    );
}

/// `PanClearsLevel` (0x0076F420) under `PlayerPan` (0x007703F0): with no scene the pan is kept.
#[test]
fn pan_clears_level_0x0076f420_no_world_clears() {
    let mut c = panning(Vec3::ZERO, Vec3::ZERO, None);
    let stage = Stage {
        target: Some(creature()),
        ..Stage::default()
    };
    c.player_pan(&rig_seeing(), &stage.frame(), &creature(), &keys(0.0, 1.0), QUARTER);
    assert_eq!(c.pan, Vec3::new(0.0, 5.0, 0.0));
}

/// `PlayerPan` (0x007703F0): a pan refused, by the level (`PanClearsLevel` 0x0076F420) or because no party
/// member would stay on the screen, by keys or by a drag, with or without a drag anchored: the anchor becomes
/// the cursor and the present drag is folded into the kept offset, so the two offsets' sum stays.
#[test]
fn player_pan_0x007703f0_a_refused_pan_anchors_the_grab_at_the_cursor() {
    /// Fixture: a frame long enough for a key pan of 200 m, which leaves the creature behind the camera.
    const OUT_OF_SIGHT: f32 = 10.0;
    let pan = Vec3::new(1.0, 0.0, 0.0);
    let held = Vec3::new(0.5, 0.0, 0.0);
    for (row, (anchor, read, level_blocked, dt)) in [
        // Keys into the level, no drag.
        (None, keys(0.0, 1.0), true, QUARTER),
        // Keys into the level, a drag held.
        (Some([1, 2]), keys(0.0, 1.0), true, QUARTER),
        // Keys out of sight.
        (Some([1, 2]), keys(0.0, 1.0), false, OUT_OF_SIGHT),
        // A new drag into the level.
        (None, dragged(3.0, 3.0), true, QUARTER),
        // A held drag into the level.
        (Some([1, 2]), dragged(3.0, 3.0), true, QUARTER),
    ]
    .into_iter()
    .enumerate()
    {
        let drag = if anchor.is_some() { held } else { Vec3::ZERO };
        let mut c = panning(pan, drag, anchor);
        let stage = pan_stage(level_blocked, Some(CURSOR));
        c.player_pan(&rig_seeing(), &stage.frame(), &creature(), &read, dt);
        assert_eq!(c.drag_anchor, Some(CURSOR), "row {row}");
        assert_eq!((c.pan, c.drag), (pan + drag, Vec3::ZERO), "row {row}");
    }
}

/// `PlayerPan` (0x007703F0): the pan button held with a still mouse starts no drag and leaves one under way.
#[test]
fn player_pan_0x007703f0_a_still_mouse_leaves_the_drag() {
    for (anchor, drag) in [(None, Vec3::ZERO), (Some([50, 50]), Vec3::new(1.0, 1.0, 0.0))] {
        let mut c = panning(Vec3::new(2.0, 1.0, 0.0), drag, anchor);
        let stage = pan_stage(false, Some([60, 40]));
        c.player_pan(&rig_seeing(), &stage.frame(), &creature(), &Read::default(), FRAME);
        assert_eq!((c.drag_anchor, c.drag), (anchor, drag));
        assert_eq!(c.pan, Vec3::new(2.0, 1.0, 0.0));
    }
}

/// `PlayerPan` (0x007703F0), the keys and the screen's edge: the kept offset moves at 20 m/s along the
/// camera's flat right (+x here) and forward (+y), each axis by itself, so a diagonal is not normalised.
#[test]
fn player_pan_0x007703f0_the_arrows_pan_each_axis_at_the_pan_speed() {
    let held = Vec3::new(2.0, 1.0, 0.0);
    let step = PAN_SPEED * QUARTER;
    for (name, way, want) in [
        ("right", [1.0, 0.0], Vec3::new(step, 0.0, 0.0)),
        ("up", [0.0, 1.0], Vec3::new(0.0, step, 0.0)),
        ("left and down", [-1.0, -1.0], Vec3::new(-step, -step, 0.0)),
        ("right and up", [1.0, 1.0], Vec3::new(step, step, 0.0)),
    ] {
        let mut c = panning(held, Vec3::ZERO, None);
        let stage = pan_stage(false, None);
        c.player_pan(
            &rig_seeing(),
            &stage.frame(),
            &creature(),
            &keys(way[0], way[1]),
            QUARTER,
        );
        assert_eq!(c.pan, held + want, "{name}");
    }
}

/// `PlayerPan` (0x007703F0): a key pan with a drag anchored leaves the anchor and the drag's offset and moves
/// the kept one.
#[test]
fn player_pan_0x007703f0_the_arrows_leave_a_grab_and_move_its_pan() {
    let drag = Vec3::new(0.5, 0.0, 0.0);
    let mut c = panning(Vec3::new(1.0, 0.0, 0.0), drag, Some(ANCHOR));
    let stage = pan_stage(false, None);
    c.player_pan(&rig_seeing(), &stage.frame(), &creature(), &keys(1.0, 0.0), QUARTER);
    assert_eq!((c.drag_anchor, c.drag), (Some(ANCHOR), drag));
    assert_eq!(c.pan, Vec3::new(1.0 + PAN_SPEED * QUARTER, 0.0, 0.0));
}

/// The drag's offset for an anchor and a cursor: the ground under the first less the ground under the second.
fn ground_between(anchor: [i32; 2], cursor: [i32; 2]) -> Vec3 {
    let held = ground(anchor, 0.0).expect("the fixture's ground is everywhere");
    let under = ground(cursor, 0.0).expect("the fixture's ground is everywhere");
    Vec3::new(held.x - under.x, held.y - under.y, 0.0)
}

/// `PlayerPan` (0x007703F0): a drag's first frame anchors at the cursor less the pan input, which is the
/// cursor before the movement, and the drag's offset is the ground under the anchor less the ground under the
/// cursor; the kept offset is not moved.
#[test]
fn player_pan_0x007703f0_anchors_a_new_grab_past_the_cursor_by_the_movement() {
    let held = Vec3::new(2.0, 1.0, 0.0);
    let cursor = [100, 100];
    let mut c = panning(held, Vec3::ZERO, None);
    let stage = pan_stage(false, Some(cursor));
    // The mouse moved by (4, -2): the pan input is the movement negated.
    c.player_pan(&rig_seeing(), &stage.frame(), &creature(), &dragged(-4.0, 2.0), FRAME);
    assert_eq!(c.drag_anchor, Some([104, 98]));
    assert_eq!(c.drag, ground_between([104, 98], cursor));
    assert_eq!(c.pan, held);
}

/// `PlayerPan` (0x007703F0): a drag under way measures from its anchor whatever this frame's movement, and an
/// accepted drag is stored as the drag's offset (+0xF0) beside the kept one, its anchor kept.
#[test]
fn player_pan_0x007703f0_drags_from_the_anchor_and_keeps_the_drag_beside_the_pan() {
    let held = Vec3::new(2.0, 1.0, 0.0);
    let (anchor, cursor) = ([50, 50], [58, 42]);
    let mut c = panning(held, Vec3::new(1.0, 1.0, 0.0), Some(anchor));
    let stage = pan_stage(false, Some(cursor));
    c.player_pan(&rig_seeing(), &stage.frame(), &creature(), &dragged(-1.0, -1.0), FRAME);
    assert_eq!(c.drag, ground_between(anchor, cursor));
    assert_eq!((c.pan, c.drag_anchor), (held, Some(anchor)));
}

/// `PlayerPan` (0x007703F0): the trial's kept offset takes the creature's move since last frame, its last
/// place less its place, x and y only.
#[test]
fn player_pan_0x007703f0_the_trial_takes_the_creatures_move() {
    let mut c = CameraController {
        target_was: creature().place + Vec3::new(0.5, -1.0, 5.0),
        ..panning(Vec3::new(1.0, 0.0, 0.0), Vec3::ZERO, None)
    };
    let stage = pan_stage(false, None);
    c.player_pan(&rig_seeing(), &stage.frame(), &creature(), &keys(0.0, 1.0), QUARTER);
    assert_eq!(c.pan, Vec3::new(1.5, 4.0, 0.0));
}

/// `PlayerPan` (0x007703F0): the level is asked only for a trial that keeps the party in view.
#[test]
fn player_pan_0x007703f0_asks_the_level_only_for_a_trial_that_shows_the_party() {
    let mut lost = panning(Vec3::ZERO, Vec3::ZERO, None);
    let stage = pan_stage(false, None);
    // Ten seconds of the pan speed: 200 m, the creature behind the camera.
    lost.player_pan(&rig_seeing(), &stage.frame(), &creature(), &keys(0.0, 1.0), 10.0);
    assert_eq!(lost.pan, Vec3::ZERO);
    assert!(stage.asked().is_empty());
    let mut shown = panning(Vec3::ZERO, Vec3::ZERO, None);
    shown.player_pan(&rig_seeing(), &stage.frame(), &creature(), &keys(0.0, 1.0), QUARTER);
    assert_eq!(stage.asked().len(), 1);
}

// `KeepInView` (0x00770BB0).

/// The kept offset after `KeepInView` for [`creature`], on the screen's centre, that moved by `moved` since
/// last frame, the focus where the creature was: `moved` where the view held still, zero where it followed.
fn kept_after_move(moved: Vec3, party: Party) -> Vec3 {
    let stage = Stage {
        target: Some(creature()),
        party,
        ..Stage::default()
    };
    let mut c = CameraController {
        setting: -1.0,
        tactical: true,
        focus: creature().place + moved,
        target_was: creature().place + moved,
        ..CameraController::default()
    };
    c.keep_in_view(&rig_seeing(), &stage.frame(), &creature());
    c.pan
}

/// A hostile target on the screen's centre and those members.
fn fought(members: Vec<Member>) -> Party {
    Party {
        members,
        hostile_targets: vec![creature().place],
    }
}

/// `KeepInView` (0x00770BB0) over `IsHostileTargetInCentre` (0x00770A10): a hostile target on the screen but
/// outside the 33% margins does not hold the view; one inside them does.
#[test]
fn a_hostile_target_in_the_centre_holds_the_view() {
    let moved = Vec3::new(1.0, 0.0, 0.0);
    assert_eq!(kept_after_move(moved, fought(Vec::new())), moved);
    let outer = Party {
        members: Vec::new(),
        hostile_targets: vec![at_pixel(100.5, 360.5)],
    };
    assert_eq!(kept_after_move(moved, outer), Vec3::ZERO);
}

/// `KeepInView` (0x00770BB0): a creature off the screen holds the view, the kept offset taking its move.
#[test]
fn a_creature_off_the_screen_leaves_the_view_where_it_is() {
    let target = creature_behind();
    let stage = Stage {
        target: Some(target),
        ..Stage::default()
    };
    let mut c = CameraController {
        setting: -1.0,
        tactical: true,
        pan: Vec3::new(0.0, 5.0, 0.0),
        focus: creature().place,
        target_was: target.place + Vec3::new(0.0, 1.0, 0.0),
        ..CameraController::default()
    };
    c.keep_in_view(&rig_seeing(), &stage.frame(), &target);
    assert_eq!(c.pan, Vec3::new(0.0, 6.0, 0.0));
}

/// `KeepInView` (0x00770BB0): a hostile target in the centre and every selected member on the screen hold the
/// view for a creature on the screen that moved along both of the camera's axes.
#[test]
fn keep_in_view_0x00770bb0_a_hostile_target_and_the_selected_in_view_hold() {
    let moved = Vec3::new(1.0, 1.0, 0.0);
    let party = fought(vec![
        member_at(creature().place, true),
        member_at(at_pixel(400.5, 300.5), true),
    ]);
    assert_eq!(kept_after_move(moved, party), moved);
}

/// `KeepInView` (0x00770BB0): only selected members are tested: a selected one behind the camera breaks the
/// hold, an unselected one there does not.
#[test]
fn keep_in_view_0x00770bb0_only_selected_members_are_tested() {
    let moved = Vec3::new(1.0, 0.0, 0.0);
    let with = |selected: bool| fought(vec![member_at(creature_behind().place, selected)]);
    assert_eq!(kept_after_move(moved, with(true)), Vec3::ZERO);
    assert_eq!(kept_after_move(moved, with(false)), moved);
}

/// `KeepInView` (0x00770BB0): the selected members' margins are a quarter of the client in whole pixels (320
/// and 180 of 1280 by 720), the width's only for a move along the camera's right and the height's only for one
/// along its forward; a pixel on the margin is inside, the one before it outside.
#[test]
fn keep_in_view_0x00770bb0_quarter_margins_only_along_the_move() {
    assert_eq!(
        [
            (CLIENT[0] * SELECTED_MARGIN).trunc(),
            (CLIENT[1] * SELECTED_MARGIN).trunc()
        ],
        [320.0, 180.0]
    );
    let (right, forward) = (Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0));
    for (row, (pixel, moved, holds)) in [
        // Above the height's margin, along the right only.
        ([640.5, 179.5], right, true),
        // Above the height's margin, along the forward.
        ([640.5, 179.5], forward, false),
        // On the height's margin, along the forward.
        ([640.5, 180.5], forward, true),
        // Left of the width's margin, along the forward only.
        ([319.5, 360.5], forward, true),
        // Left of the width's margin, along the right.
        ([319.5, 360.5], right, false),
        // On the width's margin, along the right.
        ([320.5, 360.5], right, true),
    ]
    .into_iter()
    .enumerate()
    {
        let party = fought(vec![member_at(at_pixel(pixel[0], pixel[1]), true)]);
        let want = if holds { moved } else { Vec3::ZERO };
        assert_eq!(kept_after_move(moved, party), want, "row {row}");
    }
}

/// `KeepInView` (0x00770BB0), for a creature at rest on the screen with the focus 1 m from it: a drag left
/// over is ended, its anchor cleared and its offset folded into the kept one; then a kept offset longer than
/// the creature's flat distance from the focus, its own height counted, is cut to that way with no height,
/// and one no longer is kept, its height too.
#[test]
fn keep_in_view_0x00770bb0_folds_a_drag_and_cuts_the_offset_to_the_way() {
    let way = Vec3::new(1.0, 0.0, 0.0);
    for (row, (pan, drag, anchor, want)) in [
        // Ends a grab.
        (Vec3::new(0.5, 0.0, 0.0), Vec3::new(0.5, 0.0, 0.0), Some(ANCHOR), way),
        // The cut measures the folded drag.
        (way, Vec3::new(2.0, 0.0, 0.0), Some(ANCHOR), way),
        // A longer pan is cut to the way.
        (Vec3::new(3.0, 0.0, 0.0), Vec3::ZERO, None, way),
        // The cut counts and zeroes the pan height.
        (Vec3::new(1.0, 0.0, 0.5), Vec3::ZERO, None, way),
        // A pan as long as the way is kept.
        (way, Vec3::ZERO, None, way),
        // A shorter pan is kept with its height.
        (Vec3::new(0.5, 0.0, 0.5), Vec3::ZERO, None, Vec3::new(0.5, 0.0, 0.5)),
    ]
    .into_iter()
    .enumerate()
    {
        let stage = Stage {
            target: Some(creature()),
            ..Stage::default()
        };
        let mut c = CameraController {
            setting: -1.0,
            tactical: true,
            pan,
            drag,
            drag_anchor: anchor,
            focus: creature().place + way,
            target_was: creature().place,
            ..CameraController::default()
        };
        c.keep_in_view(&rig_seeing(), &stage.frame(), &creature());
        assert_eq!((c.pan, c.drag, c.drag_anchor), (want, Vec3::ZERO, None), "row {row}");
    }
}

// `IsPanDragging` (0x0076EF60) and `IsTacticalView` (0x0076EF10).

/// `IsPanDragging` (0x0076EF60): any anchor is a drag, the pixel (0, 0) and the axes' pixels included.
#[test]
fn is_pan_dragging_0x0076ef60_an_anchored_grab_is_dragging() {
    for anchor in [ANCHOR, [0, 0], [0, 7], [7, 0]] {
        let c = CameraController {
            drag_anchor: Some(anchor),
            ..CameraController::default()
        };
        assert!(c.is_pan_dragging(), "anchor {anchor:?}");
    }
}

/// `IsTacticalView` (0x0076EF10) answers the view flag (+0x90), set as well as clear.
#[test]
fn is_tactical_view_answers_the_view_flag() {
    for tactical in [true, false] {
        let c = CameraController {
            tactical,
            ..CameraController::default()
        };
        assert_eq!(c.is_tactical_view(), tactical);
    }
}

// `SyncZoomToScene` (0x0076FD70, over the base's 0x007EE980).

/// `SyncZoomToScene` (0x007EE980) puts the rig's zoom on the normalised setting and leaves the setting.
#[test]
fn sync_zoom_to_scene_0x007ee980_leaves_the_setting() {
    let mut c = CameraController {
        setting: -0.5,
        ..CameraController::default()
    };
    let mut rig = rig_zoomed(0.75);
    c.sync_zoom_to_scene(&mut rig, false, None);
    assert_eq!(c.setting, -0.5);
    assert_eq!(rig.zoom(), 0.25);
}

/// `SyncZoomToScene` (0x0076FD70) stores the creature's place as its last (+0x80), so the next `KeepInView`
/// sees no move, and the level's kind (+0x9D); with no creature the last place stays.
#[test]
fn sync_zoom_to_scene_0x0076fd70_the_next_step_sees_the_target_not_moved() {
    let was = Vec3::new(-1.0, 0.0, 0.0);
    let mut c = CameraController {
        target_was: was,
        ..CameraController::default()
    };
    c.sync_zoom_to_scene(&mut rig_zoomed(1.0), true, None);
    assert_eq!((c.target_was, c.room_level), (was, true));
    c.sync_zoom_to_scene(&mut rig_zoomed(1.0), false, Some(creature().place));
    assert_eq!((c.target_was, c.room_level), (creature().place, false));
}

// `TacticalStep` (0x00771060) and `EaseFocusBackToTarget` (0x0076F470).

/// A controller off the tactical end with a kept offset and a drag's anchor, its focus at `focus`, after one
/// `TacticalStep` for a creature at the origin: `EaseFocusBackToTarget` has run.
fn eased_back(focus: Vec3) -> CameraController {
    let mut c = CameraController {
        setting: CLOSE_VIEW_ZOOM,
        pan: Vec3::new(1.0, 0.0, 0.0),
        drag_anchor: Some(ANCHOR),
        focus,
        ..CameraController::default()
    };
    let stage = Stage::default();
    c.tactical_step(&mut CameraRig::default(), &stage.frame(), &target_at(Vec3::ZERO), FRAME);
    c
}

/// `EaseFocusBackToTarget` (0x0076F470): the length is max(0.3, 0.6 x (1 - d / 60)) for the distance d from
/// the focus to the creature in three dimensions.
#[test]
fn ease_focus_back_to_target_0x0076f470_the_length_by_the_3d_distance() {
    for (name, focus, want) in [
        ("no distance", Vec3::ZERO, 0.6),
        ("12 m", Vec3::new(12.0, 0.0, 0.0), 0.48),
        ("24 m", Vec3::new(24.0, 0.0, 0.0), 0.36),
        (
            "3 m across and 4 m up",
            Vec3::new(3.0, 0.0, 4.0),
            FOCUS_EASE_SECONDS * (1.0 - 5.0 / BACK_FAR),
        ),
    ] {
        let seconds = eased_back(focus).focus_ease.seconds;
        assert!(close(seconds, want, 1e-6), "{name}: {seconds}");
    }
    for d in [30.0, 45.0, 59.0, BACK_FAR] {
        let seconds = eased_back(Vec3::new(d, 0.0, 0.0)).focus_ease.seconds;
        assert_eq!(seconds, FOCUS_EASE_MIN_SECONDS, "d {d}");
    }
}

/// `EaseFocusBackToTarget` (0x0076F470): past 60 m there is no ease; exactly 60 m eases.
#[test]
fn ease_focus_back_to_target_0x0076f470_past_60_m_no_ease() {
    assert!(!eased_back(Vec3::new(0.0, 0.0, 60.5)).focus_ease.active);
    assert!(eased_back(Vec3::new(0.0, BACK_FAR, 0.0)).focus_ease.active);
}

/// `EaseFocusBackToTarget` (0x0076F470): the ease starts from the focus with nothing elapsed and its value on
/// the focus; past the cut the ease is not written at all.
#[test]
fn ease_focus_back_to_target_0x0076f470_eases_from_the_focus() {
    let focus = Vec3::new(2.0, -3.0, 1.0);
    let ease = eased_back(focus).focus_ease;
    assert!(ease.active);
    assert_eq!((ease.from, ease.elapsed, ease.current), (focus, 0.0, focus));
    assert_eq!(eased_back(Vec3::new(0.0, 0.0, 61.0)).focus_ease, VectorEase::default());
}

/// `EaseFocusBackToTarget` (0x0076F470): both offsets are cleared whether it eases or cuts, and a drag's
/// anchor stays.
#[test]
fn ease_focus_back_to_target_0x0076f470_clears_the_pan_either_way() {
    for focus in [Vec3::new(10.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 61.0)] {
        let c = eased_back(focus);
        assert_eq!((c.pan, c.drag), (Vec3::ZERO, Vec3::ZERO), "focus {focus:?}");
        assert_eq!(c.drag_anchor, Some(ANCHOR), "focus {focus:?}");
    }
}

/// `TacticalStep` (0x00771060): `EaseFocusBackToTarget` runs only with the setting off -1, an offset held and
/// no ease running.
#[test]
fn ease_focus_back_to_target_0x0076f470_runs_only_for_a_held_pan_off_the_far_end() {
    let stage = Stage::default();
    let step = |c: &mut CameraController| {
        c.tactical_step(&mut CameraRig::default(), &stage.frame(), &target_at(Vec3::ZERO), FRAME);
    };
    let mut far = CameraController {
        setting: -1.0,
        pan: Vec3::new(1.0, 0.0, 0.0),
        focus: Vec3::new(1.0, 0.0, 0.0),
        ..CameraController::default()
    };
    step(&mut far);
    assert!(!far.focus_ease.active);
    let mut still = CameraController {
        setting: CLOSE_VIEW_ZOOM,
        focus: Vec3::new(1.0, 0.0, 0.0),
        ..CameraController::default()
    };
    step(&mut still);
    assert!(!still.focus_ease.active);
    let mut running = eased_back(Vec3::new(10.0, 0.0, 0.0));
    let ease = running.focus_ease;
    running.pan = Vec3::new(2.0, 0.0, 0.0);
    step(&mut running);
    assert_eq!(running.focus_ease, ease);
    assert_eq!(running.pan, Vec3::new(2.0, 0.0, 0.0));
}

/// `TacticalStep` (0x00771060): with the party out of view neither `PlayerPan` nor `KeepInView` runs, so a
/// drag's anchor and offset stay through a frame of the pan button and a moved mouse.
#[test]
fn keep_in_view_0x00770bb0_out_of_sight_the_grab_stays() {
    let target = creature_behind();
    let drag = Vec3::new(0.5, 0.0, 0.0);
    let mut c = CameraController {
        setting: -1.0,
        tactical: true,
        drag,
        drag_anchor: Some(ANCHOR),
        focus: target.place + drag,
        target_was: target.place,
        ..CameraController::default()
    };
    let stage = Stage {
        input: Input {
            pan: true,
            latched: true,
            mouse: [5, 5],
            cursor: Some(CURSOR),
            ..Input::default()
        },
        target: Some(target),
        ..Stage::default()
    };
    c.tactical_step(&mut rig_seeing(), &stage.frame(), &target, FRAME);
    assert_eq!((c.drag_anchor, c.drag), (Some(ANCHOR), drag));
}

/// PlayerPan 0x007703F0 subtracts the movement from the axis pair even at (-1, -1).
#[test]
fn proof_camera_drag_anchors_from_the_absent_cursor_axis_pair() {
    let mut c = panning(Vec3::ZERO, Vec3::ZERO, None);
    let stage = pan_stage(false, None);
    c.player_pan(&rig_seeing(), &stage.frame(), &creature(), &dragged(-4.0, 2.0), FRAME);
    assert_eq!(c.drag_anchor, Some([3, -3]));
}

/// PlayerPan 0x007703F0 starts both hits at zero. A parallel IntersectSegment (0x004D4300) leaves them there.
#[test]
fn proof_camera_parallel_drag_uses_zero_hits_instead_of_the_previous_offset() {
    let mut c = panning(Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), Some([50, 50]));
    let stage = pan_stage(false, Some([58, 50]));
    let mut frame = stage.frame();
    frame.ground_under = &|_, _| None;
    c.player_pan(&rig_seeing(), &frame, &creature(), &dragged(-1.0, 0.0), FRAME);
    assert_eq!(c.drag, Vec3::ZERO);
}
