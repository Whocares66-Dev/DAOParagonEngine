use super::*;

/// `ReleaseBlockedTactical` (0x0076FBC0) at the end of `Update` (0x007714B0) asks `IsTacticalViewClear` wide: a
/// blocked view is released to -1 only where the 2.5 m sphere at the far place and the ray from it to the pivot
/// are both clear, or in a level of rooms whatever the scene answers.
#[test]
fn release_blocked_tactical_0x0076fbc0_asks_the_wide_test_with_its_ray() {
    for (row, (rooms, sphere_blocked_from, ray_blocked, released)) in [
        // All clear.
        (false, None, false, true),
        // The wide sphere met, the ray clear.
        (false, Some(WIDE_SPHERE_ONLY), false, false),
        // The wide sphere met, the ray blocked.
        (false, Some(WIDE_SPHERE_ONLY), true, false),
        // The sphere clear, the ray blocked.
        (false, None, true, false),
        // A level of rooms, everything met.
        (true, Some(EVERY_SPHERE), true, true),
    ]
    .into_iter()
    .enumerate()
    {
        let mut c = CameraController {
            room_level: rooms,
            ..zoomed(CLOSE_VIEW_ZOOM, true, false, true)
        };
        let mut rig = rig_zoomed(-1.0);
        let stage = level(sphere_blocked_from, ray_blocked);
        c.update(&mut rig, &stage.frame(), STEP);
        let want = if released {
            (-1.0, false)
        } else {
            (CLOSE_VIEW_ZOOM, true)
        };
        assert_eq!((c.setting, c.tactical_blocked), want, "row {row}");
        if !rooms {
            assert_eq!(
                stage.asked()[0],
                Asked::Sphere {
                    at: rig.orbit_place(&stage.around()),
                    radius: WIDE_SCALE * PULL_RADIUS,
                    mask: PULL_MASK,
                },
                "row {row}"
            );
        }
    }
}

/// `IsTacticalViewClear` (0x0076F380): a level of rooms is clear and nothing is asked; else the answer is the
/// sphere's at the far place, and for the wide test the ray's too, cast only where the sphere is clear; with no
/// scene both tests pass.
#[test]
fn is_tactical_view_clear_0x0076f380_answers_by_the_sphere_then_the_ray() {
    // name, rooms, the scene (spheres met from, rays blocked), wide, the answer, spheres and rays asked.
    for (row, (rooms, scene, wide, want, spheres, rays)) in [
        // Rooms, narrow.
        (true, Some((Some(EVERY_SPHERE), true)), false, true, 0, 0),
        // Rooms, wide.
        (true, Some((Some(EVERY_SPHERE), true)), true, true, 0, 0),
        // Narrow, the sphere clear.
        (false, Some((None, true)), false, true, 1, 0),
        // Narrow, the sphere met.
        (false, Some((Some(EVERY_SPHERE), false)), false, false, 1, 0),
        // Wide, the sphere met casts no ray.
        (false, Some((Some(EVERY_SPHERE), false)), true, false, 1, 0),
        // Wide, the ray clear.
        (false, Some((None, false)), true, true, 1, 1),
        // Wide, the ray blocked.
        (false, Some((None, true)), true, false, 1, 1),
        // No scene, narrow.
        (false, None, false, true, 0, 0),
        // No scene, wide.
        (false, None, true, true, 0, 0),
    ]
    .into_iter()
    .enumerate()
    {
        let stage = scene.map_or_else(Stage::default, |(met, blocked)| level(met, blocked));
        let c = CameraController {
            room_level: rooms,
            ..zoomed(-1.0, true, false, false)
        };
        assert_eq!(
            c.is_tactical_view_clear(&rig_zoomed(-1.0), &stage.frame(), wide),
            want,
            "row {row}"
        );
        let asked = stage.asked();
        let count = |sphere: bool| {
            asked
                .iter()
                .filter(|a| matches!(a, Asked::Sphere { .. }) == sphere)
                .count()
        };
        assert_eq!((count(true), count(false)), (spheres, rays), "row {row}");
    }
}

/// `IsTacticalViewClear` (0x0076F380): the sphere is asked at `GetOrbitPlace` (0x006C3270: the orbit's centre
/// plus the far radius at the measured yaw and the pitch kept) whatever the zoom, 0.25 m under 0x1024 for the
/// narrow test and 2.5 m for the wide one, whose ray runs from that place to the pivot (the focus plus the
/// pivot's height) under 0x20.
#[test]
fn is_tactical_view_clear_0x0076f380_asks_at_the_far_orbit_place_and_to_the_pivot() {
    /// Fixture: the orbit's focus and pivot offset, its yaw and pitch, and the controller's focus.
    const ORBIT_FOCUS: Vec3 = Vec3::new(2.0, -3.0, 1.0);
    const PIVOT_OFFSET: Vec3 = Vec3::new(0.0, 0.0, 1.5);
    const YAW: f32 = 0.7;
    const PITCH: f32 = 1.1;
    const FOCUS: Vec3 = Vec3::new(4.0, 1.0, 2.0);
    assert_eq!((PULL_RADIUS, PULL_MASK), (0.25, 0x1024));
    assert_eq!(WIDE_SCALE * PULL_RADIUS, 2.5);
    assert_eq!(TACTICAL_RAY_MASK, 0x20);
    for zoom in [1.0, 0.5, 0.0] {
        let mut rig = CameraRig::default();
        rig.set_zoom(zoom);
        rig.start_orbit(
            NO_OBJECT,
            PIVOT_OFFSET,
            CLOSE_RADIUS,
            FAR_RADIUS,
            1.0,
            Some(ORBIT_FOCUS),
        );
        rig.set_yaw(YAW);
        rig.set_pitch(PITCH);
        let c = CameraController {
            focus: FOCUS,
            ..CameraController::default()
        };
        let narrow = level(None, false);
        let place = rig.orbit_place(&narrow.around());
        let far = ORBIT_FOCUS + PIVOT_OFFSET + from_spherical(FAR_RADIUS, YAW, PITCH);
        assert!((place - far).length() < 1e-5, "zoom {zoom}: {place:?}");
        assert!(c.is_tactical_view_clear(&rig, &narrow.frame(), false));
        assert_eq!(
            narrow.asked(),
            vec![Asked::Sphere {
                at: place,
                radius: PULL_RADIUS,
                mask: PULL_MASK,
            }],
            "zoom {zoom}"
        );
        let wide = level(None, false);
        assert!(c.is_tactical_view_clear(&rig, &wide.frame(), true));
        assert_eq!(
            wide.asked(),
            vec![
                Asked::Sphere {
                    at: place,
                    radius: WIDE_SCALE * PULL_RADIUS,
                    mask: PULL_MASK,
                },
                Asked::Ray {
                    from: place,
                    to: FOCUS + Vec3::new(0.0, 0.0, c.pivot_height(&rig)),
                    mask: TACTICAL_RAY_MASK,
                },
            ],
            "zoom {zoom}"
        );
    }
}

/// `Camera::VectorEase::Update` (0x0076F7F0): the elapsed time adds up to the length at most; the value is
/// `Math::SineEaseVector` (0x0076EE60) of the fraction between the start, which is kept, and the end; at the
/// whole length the value is the end and the ease stops; an ease that does not run is not stepped.
#[test]
fn vector_ease_update_0x0076f7f0_follows_the_sine_to_its_end_and_stops() {
    let started = |to: Vec3| {
        let mut ease = VectorEase::default();
        ease.start(Vec3::ZERO, to, 1.0);
        ease
    };
    // Half the length is halfway, and the ease still runs.
    let mut ease = started(Vec3::new(4.0, 2.0, 0.0));
    ease.update(0.5);
    assert!(
        (ease.current - Vec3::new(2.0, 1.0, 0.0)).length() < 1e-5,
        "{:?}",
        ease.current
    );
    assert!(ease.active);
    // A quarter of the length is (1 - cos(pi / 4)) / 2 of the way: slow at the start.
    let mut ease = started(Vec3::new(10.0, 0.0, 0.0));
    ease.update(0.25);
    let want = 10.0 * (1.0 - std::f32::consts::FRAC_1_SQRT_2) / 2.0;
    assert!((ease.current.x - want).abs() < 1e-4, "{:?}", ease.current);
    assert!(ease.current.x < 1.5);
    // The start is kept across steps, whatever end is written between them.
    let from = Vec3::new(1.0, 2.0, 3.0);
    let mut ease = VectorEase::default();
    ease.start(from, Vec3::new(9.0, 9.0, 9.0), 1.0);
    ease.update(0.3);
    ease.to = Vec3::new(5.0, 5.0, 5.0);
    ease.update(0.3);
    assert_eq!(ease.from, from);
    // At or past the length it is on its end and stops.
    let live = Vec3::new(4.0, 2.0, 1.0);
    for dt in [1.0, 3.0] {
        let mut ease = started(live);
        ease.update(dt);
        assert!(!ease.active, "dt {dt}");
        assert_eq!((ease.current, ease.elapsed), (live, 1.0), "dt {dt}");
    }
    // The steps add up: two halves end it.
    let mut ease = started(live);
    ease.update(0.5);
    assert!(ease.active);
    ease.update(0.5);
    assert!(!ease.active);
    assert_eq!(ease.current, live);
    // An ease that does not run is not stepped.
    let mut idle = VectorEase::default();
    idle.update(0.5);
    assert_eq!(idle, VectorEase::default());
}

/// `StepFocusEase` (0x0076FB60) inside `UpdateFocus` (0x00771250) writes the ease's end from the creature's
/// place each step: the value heads for where the creature is now.
#[test]
fn vector_ease_update_0x0076f7f0_heads_for_the_creature_where_it_is_now() {
    let mut c = CameraController::default();
    c.focus_ease.start(Vec3::ZERO, Vec3::new(4.0, 0.0, 0.0), 1.0);
    let mut rig = rig_zoomed(1.0);
    let mut stage = Stage {
        target: Some(target_at(Vec3::new(4.0, 0.0, 0.0))),
        ..Stage::default()
    };
    c.update_focus(&mut rig, &stage.frame(), 0.25);
    stage.target = Some(target_at(Vec3::new(0.0, 8.0, 0.0)));
    c.update_focus(&mut rig, &stage.frame(), 0.25);
    assert!((c.focus - Vec3::new(0.0, 4.0, 0.0)).length() < 1e-5, "{:?}", c.focus);
}

/// `StepFocusEase` (0x0076FB60) inside `UpdateFocus` (0x00771250) writes the height ramp's end from the eased
/// height each step and advances it (`Math::SineFade::Advance` 0x005CC4D0): the pivot's height follows the sine
/// toward the height as it is now, lands on it at the ramp's length and the ramp stops, after which the pivot's
/// height is the eased height itself.
#[test]
fn step_focus_ease_0x0076fb60_ramps_the_pivot_height_to_the_height_as_it_is_now() {
    // A controller of that eased height whose ramp began at `from`, a second long.
    let ramping = |height: f32, from: f32| {
        let mut c = CameraController {
            height,
            ..CameraController::default()
        };
        c.height_ramp.begin(from, height, 1.0);
        c
    };
    let mut rig = rig_zoomed(1.0);
    let stage = Stage::default();
    // Halfway is the mean of the start and the height; a height changed since is the end it lands on.
    let mut c = ramping(2.0, 1.0);
    c.update_focus(&mut rig, &stage.frame(), 0.5);
    assert!((c.pivot_height(&rig) - 1.5).abs() < 1e-6, "{}", c.pivot_height(&rig));
    c.height = 3.0;
    c.update_focus(&mut rig, &stage.frame(), 0.5);
    assert_eq!(c.pivot_height(&rig), 3.0);
    assert!(!c.height_ramp.active);
    // The height changed mid-ramp is headed for from the start: halfway between 1 and 3.
    let mut c = ramping(5.0, 1.0);
    c.update_focus(&mut rig, &stage.frame(), 0.25);
    c.height = 3.0;
    c.update_focus(&mut rig, &stage.frame(), 0.25);
    assert!((c.pivot_height(&rig) - 2.0).abs() < 1e-6, "{}", c.pivot_height(&rig));
    // A quarter of the way is (1 - cos(pi / 4)) / 2 of the span; at its length the ramp is on the height and
    // stops, and the pivot's height is the eased height from then on.
    let mut c = ramping(2.0, 0.0);
    c.update_focus(&mut rig, &stage.frame(), 0.25);
    let want = 2.0 * (1.0 - std::f32::consts::FRAC_1_SQRT_2) / 2.0;
    assert!((c.pivot_height(&rig) - want).abs() < 1e-5, "{}", c.pivot_height(&rig));
    c.update_focus(&mut rig, &stage.frame(), 0.75);
    assert_eq!(c.pivot_height(&rig), 2.0);
    assert!(!c.height_ramp.active);
    c.height = 4.0;
    c.update_focus(&mut rig, &stage.frame(), 0.1);
    assert_eq!(c.pivot_height(&rig), 4.0);
}

/// `GetPivotOffset` (0x0076F640): the running ramp's value, else the eased height; from 0.5 of the rig's zoom
/// up as it is, under it blended toward 1.8 m by the view's blend, the ramp's value as the height's.
#[test]
fn get_pivot_offset_0x0076f640_is_the_ramp_or_the_height_blended_under_the_close_view() {
    // name, the zoom, the running ramp's value, the eased height, the pivot's height and its tolerance.
    for (row, (z, ramp, height, want, tolerance)) in [
        // The running ramp's value.
        (1.0, Some(3.0), 1.0, 3.0, 0.0),
        // Without a ramp the height.
        (1.0, None, 1.0, 1.0, 0.0),
        // Without a ramp a taller height.
        (1.0, None, 2.5, 2.5, 0.0),
        // Unblended at the close view's edge.
        (CLOSE_VIEW_ZOOM, None, 1.0, 1.0, 0.0),
        // The ramp unblended at the close view's edge.
        (CLOSE_VIEW_ZOOM, Some(3.0), 1.0, 3.0, 0.0),
        // Unblended above the edge.
        (0.8, None, 1.0, 1.0, 0.0),
        // The ramp's value is the tactical height at the end.
        (-1.0, Some(3.0), 1.0, TACTICAL_HEIGHT, 0.0),
        // The ramp's value is blended in the band.
        (-0.25, Some(3.0), 1.0, (3.0 + TACTICAL_HEIGHT) / 2.0, 1e-6),
    ]
    .into_iter()
    .enumerate()
    {
        let c = CameraController {
            height,
            height_ramp: HeightRamp {
                current: ramp.unwrap_or(0.0),
                active: ramp.is_some(),
                ..HeightRamp::default()
            },
            ..CameraController::default()
        };
        let got = c.pivot_height(&rig_zoomed(z));
        assert!((got - want).abs() <= tolerance, "row {row}: {got}");
    }
}

/// A controller for `UpdateFocus`: a pan kept of (1, 2, 1), the party's height at 9.
fn focusing(setting: f32) -> CameraController {
    CameraController {
        pan: Vec3::new(1.0, 2.0, 1.0),
        party_height: 9.0,
        ..zoomed(setting, false, false, false)
    }
}

/// `UpdateFocus` (0x00771250): while the focus's ease runs after its step the focus is the ease's value, at
/// either end of the zoom, the offsets and the party's height left out; an ease that ends in this step gives
/// the creature's place plus the offsets the same frame.
#[test]
fn update_focus_0x00771250_is_the_eases_place_while_it_runs() {
    /// Fixture: the creature's place.
    const LIVE: Vec3 = Vec3::new(4.0, 0.0, 2.0);
    let stage = Stage {
        target: Some(target_at(LIVE)),
        ..Stage::default()
    };
    for z in [1.0, -1.0] {
        let mut c = focusing(z);
        c.focus_ease.start(Vec3::ZERO, LIVE, 1.0);
        c.update_focus(&mut rig_zoomed(z), &stage.frame(), 0.5);
        assert!(
            c.focus.distance(Vec3::new(2.0, 0.0, 1.0)) < 1e-5,
            "zoom {z}: {:?}",
            c.focus
        );
        assert_eq!(c.focus, c.focus_ease.current, "zoom {z}");
    }
    let mut c = focusing(1.0);
    c.focus_ease.start(Vec3::ZERO, LIVE, 1.0);
    c.focus_ease.update(0.9);
    c.update_focus(&mut rig_zoomed(1.0), &stage.frame(), 0.2);
    assert!(!c.focus_ease.active);
    assert_eq!(c.focus, Vec3::new(5.0, 2.0, 3.0));
}

/// `UpdateFocus` (0x00771250) with no ease: the focus is the creature's place plus the kept offset and the
/// drag's (`GetFocusOffset` 0x0076EBB0); from 0.5 of the rig's zoom up with its own height, under it with the
/// height blended toward the party's by the view's blend, read from the rig's zoom and not from the setting.
/// The creature's place is kept as its last (+0x80). The creature stands behind the camera with no party
/// listed, so the tactical step finds no one in view and leaves the offsets as they are.
#[test]
fn update_focus_0x00771250_is_the_creature_plus_the_offsets_blended_to_the_partys_height() {
    /// Fixture: the creature's place, behind a rig as made, and a drag's offset.
    const LIVE: Vec3 = Vec3::new(4.0, -8.0, 2.0);
    const DRAG: Vec3 = Vec3::new(0.5, -0.25, 0.0);
    let stage = Stage {
        target: Some(target_at(LIVE)),
        ..Stage::default()
    };
    // name, the setting, the rig's zoom, whether the offsets are held, the focus.
    for (row, (setting, z, offsets, want)) in [
        // At the close view's edge.
        (-1.0, CLOSE_VIEW_ZOOM, true, Vec3::new(5.5, -6.25, 3.0)),
        // At the close end, the setting already out.
        (-1.0, 1.0, true, Vec3::new(5.5, -6.25, 3.0)),
        // At the tactical end.
        (-1.0, -1.0, true, Vec3::new(5.5, -6.25, 9.0)),
        // Halfway down the band.
        (-1.0, -0.25, true, Vec3::new(5.5, -6.25, 6.0)),
        // The zoom still out, the setting close.
        (1.0, -1.0, false, Vec3::new(4.0, -8.0, 9.0)),
    ]
    .into_iter()
    .enumerate()
    {
        let mut c = focusing(setting);
        if offsets {
            c.drag = DRAG;
        } else {
            c.pan = Vec3::ZERO;
        }
        c.update_focus(&mut rig_zoomed(z), &stage.frame(), STEP);
        assert_eq!(c.focus, want, "row {row}");
        assert_eq!(c.target_was, LIVE, "row {row}");
    }
}

/// A rig placed as the tactical view places it about a focus at the origin: 20 m from the pivot 1.8 m up, the
/// yaw 0 and the pitch 45 degrees, looking at the pivot, 42.5 degrees.
fn tactical_rig() -> CameraRig {
    let pivot = Vec3::new(0.0, 0.0, TACTICAL_HEIGHT);
    let eye = pivot + from_spherical(FAR_RADIUS, 0.0, degrees_to_radians(TACTICAL_PITCH));
    let mut rig = CameraRig::default();
    rig.place = [eye.x, eye.y, eye.z, 0.0];
    rig.orientation = crate::camera_rig::looking_along(pivot - eye);
    rig.fov = FOV_TACTICAL;
    rig
}

/// A stage before the tactical client whose creature stands at `creature`.
fn tactical_stage(creature: Vec3) -> Stage {
    Stage {
        client: TACTICAL_CLIENT,
        target: Some(target_at(creature)),
        ..Stage::default()
    }
}

/// The first y along x 0 on the ground that the rig does not show, found in 1 cm steps.
fn screen_edge(rig: &CameraRig, stage: &Stage) -> f32 {
    /// Fixture: the search's step, metres.
    const EDGE_STEP: f32 = 0.01;
    let mut edge = 0.0;
    while on_screen(rig, &stage.frame(), Vec3::new(0.0, edge, 0.0), NO_MARGIN) {
        edge += EDGE_STEP;
        assert!(edge < 100.0, "no edge found");
    }
    edge
}

/// `PartyInView` (0x00770230) with no place offered: the creature on the screen is enough; with the creature
/// off it any one listed member on the screen answers true, in either order; no one on it answers false; and no
/// one is displaced, whatever its personal space.
#[test]
fn party_in_view_0x00770230_the_creature_or_any_member_on_the_screen() {
    let (c, rig) = (CameraController::default(), tactical_rig());
    let seen = |creature: Vec3, members: Vec<Member>| {
        let mut stage = tactical_stage(creature);
        stage.party.members = members;
        c.party_in_view(&rig, &stage.frame(), &target_at(creature), None)
    };
    let on = member_at(Vec3::ZERO, false);
    let off = member_at(Vec3::new(500.0, 500.0, 0.0), true);
    let other_off = member_at(Vec3::new(-500.0, 0.0, 0.0), true);
    assert!(seen(Vec3::ZERO, Vec::new()), "the creature alone");
    assert!(seen(FAR_OFF, vec![off, on]), "a member, listed last");
    assert!(seen(FAR_OFF, vec![on, off]), "a member, listed first");
    assert!(!seen(FAR_OFF, Vec::new()), "no member");
    assert!(!seen(FAR_OFF, vec![off, other_off]), "every member off");
    let edge = screen_edge(&rig, &tactical_stage(FAR_OFF));
    let wide = Member {
        place: Vec3::new(0.0, edge + 0.1, 0.0),
        selected: true,
        space: 10.0,
    };
    assert!(!seen(FAR_OFF, vec![wide]), "no offer displaces no one");
}

/// `PartyInView` (0x00770230) with a place offered for the focus: each is tested displaced by the flat way from
/// the offered place to the focus, lengthened by its own personal space and 0.5 m, whatever the way's length;
/// a way of no length displaces nothing.
#[test]
fn party_in_view_0x00770230_a_trial_pushes_each_its_space_and_the_margin() {
    let (c, rig) = (CameraController::default(), tactical_rig());
    let stage = tactical_stage(FAR_OFF);
    let edge = screen_edge(&rig, &stage);
    let reach = SPACE + MEMBER_MARGIN;
    // A member `past` metres beyond the edge as the camera moved `way` metres to the offered place would show
    // it, its personal space `space`.
    let seen = |way: f32, past: f32, space: f32| {
        let offered = Vec3::new(0.0, way, 0.0);
        let mut stage = tactical_stage(FAR_OFF);
        stage.party.members = vec![Member {
            place: offered + Vec3::new(0.0, edge + past, 0.0),
            selected: true,
            space,
        }];
        c.party_in_view(&rig, &stage.frame(), &target_at(FAR_OFF), Some(offered))
    };
    for way in [10.0, 1.0, 100.0] {
        assert!(seen(way, reach - 0.05, SPACE), "way {way}: inside its reach");
        assert!(!seen(way, reach + 0.05, SPACE), "way {way}: past its reach");
    }
    assert!(seen(10.0, reach + 0.05, SPACE + 0.1), "a wider space reaches further");
    // A way of no length (the offered place is the focus): nothing is pushed.
    assert!(!seen(0.0, 0.1, 10.0));
    assert!(seen(0.0, -edge, SPACE), "a member at the focus is seen");
}

/// `PartyInView` (0x00770230) pushes each member by its own personal space (its slot +0x9C), not the controlled
/// creature's: with the camera offered a metre off, a narrow member at the offered place is seen and one wide
/// enough is pushed off the screen.
#[test]
fn camera_controller_explore_party_in_view_0x00770230_pushes_each_by_its_own_personal_space() {
    /// Fixture: a personal space wide enough to push a member off any screen, metres.
    const WIDE: f32 = 1000.0;
    let (c, rig) = (CameraController::default(), tactical_rig());
    let offered = Vec3::new(0.0, -1.0, 0.0);
    let seen = |space: f32| {
        let mut stage = tactical_stage(FAR_OFF);
        stage.party.members = vec![Member {
            place: offered,
            selected: false,
            space,
        }];
        c.party_in_view(&rig, &stage.frame(), &target_at(FAR_OFF), Some(offered))
    };
    assert!(seen(SPACE));
    assert!(!seen(WIDE));
}

/// Whether `KeepInView` holds the view still for a creature at the middle of a flat screen of `client` that
/// moved a metre along x, with only those hostile targets and no member: as the creature is on the screen, it
/// holds exactly when `IsHostileTargetInCentre` answers true, and the kept offset then takes the move.
fn view_holds(client: [f32; 2], hostile: Vec<Vec3>) -> bool {
    /// Fixture: the creature's move since last frame, and how far off the focus stands, so the kept offset is
    /// not cut to the way.
    const MOVED: Vec3 = Vec3::new(1.0, 0.0, 0.0);
    const FOCUS_OFF: Vec3 = Vec3::new(5.0, 0.0, 0.0);
    let creature = pixel_point(client, client[0] / 2.0, client[1] / 2.0);
    let mut stage = Stage {
        client,
        target: Some(target_at(creature)),
        ..Stage::default()
    };
    stage.party.hostile_targets = hostile;
    let mut c = CameraController {
        target_was: creature + MOVED,
        focus: creature + FOCUS_OFF,
        ..CameraController::default()
    };
    c.keep_in_view(&CameraRig::default(), &stage.frame(), &target_at(creature));
    c.pan == MOVED
}

/// `IsHostileTargetInCentre` (0x00770A10) inside `KeepInView` (0x00770BB0): a hostile target counts only inside
/// 33% of the client's width and height from each edge, the margins truncated to whole pixels (264 and 132 of
/// 801 by 401); one target in the centre is enough, wherever it stands in the list.
#[test]
fn is_hostile_target_in_centre_0x00770a10_counts_a_target_inside_whole_pixel_margins() {
    /// Fixture: a client whose 33% is not whole pixels.
    const ODD_CLIENT: [f32; 2] = [801.0, 401.0];
    assert!(view_holds(FLAT_CLIENT, vec![pixel_point(FLAT_CLIENT, 400.0, 200.0)]));
    let (rig, stage) = (
        CameraRig::default(),
        Stage {
            client: FLAT_CLIENT,
            ..Stage::default()
        },
    );
    for (px, py) in [(100.5, 200.5), (700.5, 200.5), (400.5, 50.5), (400.5, 350.5)] {
        let p = pixel_point(FLAT_CLIENT, px, py);
        assert!(
            on_screen(&rig, &stage.frame(), p, NO_MARGIN),
            "({px}, {py}) on the screen"
        );
        assert!(!view_holds(FLAT_CLIENT, vec![p]), "({px}, {py}) in the outer band");
    }
    assert_eq!(
        [
            (ODD_CLIENT[0] * HOSTILE_MARGIN).trunc(),
            (ODD_CLIENT[1] * HOSTILE_MARGIN).trunc()
        ],
        [264.0, 132.0]
    );
    for (name, px, py, want) in [
        ("x 264", 264.25, 200.5, true),
        ("x 263", 263.75, 200.5, false),
        ("y 132", 400.5, 132.25, true),
        ("y 131", 400.5, 131.75, false),
    ] {
        assert_eq!(
            view_holds(ODD_CLIENT, vec![pixel_point(ODD_CLIENT, px, py)]),
            want,
            "{name}"
        );
    }
    let (behind, centre) = (Vec3::new(0.0, -5.0, 0.0), pixel_point(FLAT_CLIENT, 400.0, 200.0));
    assert!(view_holds(FLAT_CLIENT, vec![behind, centre]));
    assert!(view_holds(FLAT_CLIENT, vec![centre, behind]));
    assert!(!view_holds(FLAT_CLIENT, vec![behind]));
}

/// `GameModeExplore::UpdateCamera` (0x0070B6C0, [`crate::update`]): `UpdateFieldOfView` (0x0076F120)
/// runs in the controller's update, before the rig eases the zoom, so the frame's field of view is of the zoom
/// as the frame found it.
#[test]
fn update_field_of_view_0x0076f120_reads_the_zoom_before_the_frames_ease() {
    let mut c = CameraController::default();
    let mut rig = rig_zoomed(0.0);
    rig.start_orbit(NO_OBJECT, Vec3::ZERO, CLOSE_RADIUS, FAR_RADIUS, 1.0, Some(Vec3::ZERO));
    rig.start_look_at(NO_OBJECT, [0.0; 4], Some([0.0; 4]));
    let fov_of = |z: f32| {
        let t = get_view_blend(z);
        (1.0 - t) * FOV_CLOSE + t * FOV_TACTICAL
    };
    let found = c.zoom(&rig);
    assert_eq!(found, 0.0);
    crate::update(&mut c, &mut rig, &Stage::default().frame(), 0.1);
    assert!(c.zoom(&rig) > found, "the zoom eased, {}", c.zoom(&rig));
    assert_eq!(rig.fov, fov_of(found));
    assert_ne!(rig.fov, fov_of(c.zoom(&rig)));
}

/// `GameModeExplore::UpdateCamera` (0x0070B6C0, [`crate::update`]): the rig's update orbits the pivot
/// the controller's update made this frame: two creatures apart give cameras apart by the same way, each within
/// the close radius of its focus on the ground.
#[test]
fn update_camera_0x0070b6c0_the_rig_orbits_this_frames_pivot() {
    /// Fixture: the second creature's place, and a frame at 60 a second.
    const OTHER: Vec3 = Vec3::new(10.0, -6.0, 0.0);
    const FRAME: f32 = 1.0 / 60.0;
    let placed = |creature: Vec3| {
        let (mut c, mut rig) = (CameraController::default(), CameraRig::default());
        let stage = Stage {
            target: Some(target_at(creature)),
            ..Stage::default()
        };
        crate::update(&mut c, &mut rig, &stage.frame(), FRAME);
        (Vec3::new(rig.place[0], rig.place[1], rig.place[2]), c.focus())
    };
    let (eye_a, focus_a) = placed(Vec3::ZERO);
    let (eye_b, focus_b) = placed(OTHER);
    assert_eq!((focus_a, focus_b), (Vec3::ZERO, OTHER));
    let moved = eye_b - eye_a;
    assert!(
        (moved.x - OTHER.x).abs() < 1e-4 && (moved.y - OTHER.y).abs() < 1e-4,
        "{moved:?}"
    );
    let off = eye_a - focus_a;
    assert!((off.x * off.x + off.y * off.y).sqrt() <= CLOSE_RADIUS + 1e-4);
}
