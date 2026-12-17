use super::*;

#[test]
fn buried_spawn_needs_a_walkable_floor_and_no_lower_support() {
    let floor = WALKABLE | 0x20;
    let at = [0.0, 0.0, 6.0];
    let cave = floors(false, &[(26.52, floor)]);
    assert!(near(cave.buried_spawn_floor(at), 26.52));
    assert_eq!(cave.buried_spawn_floor([0.0, 0.0, 26.5]), None);
    assert_eq!(cave.buried_spawn_floor([0.0, 0.0, 30.0]), None);
    for lower in [floor, 0x20, PLACEABLES_GROUP] {
        let bridge = floors(false, &[(26.52, floor), (6.0, lower)]);
        assert_eq!(bridge.buried_spawn_floor(at), None);
    }
    for ceiling in [0x20, floor | NONWALKABLE, WALKABLE | PLACEABLES_GROUP] {
        assert_eq!(floors(false, &[(26.52, ceiling)]).buried_spawn_floor(at), None);
    }
}

/// A .phy capsule is posed as the engine hands it to PhysX: the file's pose with the capsule's own frame inside it
/// (a turn of -pi/2 about x, radius + height / 2 up the file's z: 0x005AF440, 0x005AF750, 0x005AF7E0, 0x0081B420;
/// native/daolib_shim.cpp's `ShapeLocalPose`). The Fade's pedestal (`plc_fade_pedestal_0`: one capsule, r 0.468,
/// h 0.722, at z -0.235, the model 0 to 1.19 m tall and 0.33 m about its axis) stands upright to the model's top,
/// where the capsule along the file's own y lay on its side at z -0.70 to 0.23, reaching 0.83 m to either side.
#[test]
fn a_capsule_stands_along_the_files_z() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let (phy, mmh) = model_shapes(&install, "plc_fade_pedestal_0").expect("the pedestal's shapes");
    let shapes = paragon_assets::physics_shapes(&phy);
    let [capsule] = shapes.as_slice() else {
        panic!("one shape")
    };
    assert_eq!(capsule.kind, paragon_assets::ShapeKind::Capsule);
    // The centre: radius + height / 2 above the file's -0.235, the middle of the model's 0 to 1.19.
    assert!((capsule.position[2] - 0.5935).abs() < 1e-3, "{:?}", capsule.position);
    let g = scene(&[]);
    add(&g, 7, &phy, &mmh, [0.0, 0.0, 0.0], true);
    let meets = |eye: [f32; 3], along: [f32; 3]| g.cursor_hits(eye, along).first().map(|(_, o)| *o) == Some(Some(7));
    // Level with the model's top (1.15 m) and its middle, across its axis: met.
    assert!(meets([0.0, -3.0, 1.15], [0.0, 1.0, 0.0]));
    assert!(meets([-3.0, 0.0, 0.6], [1.0, 0.0, 0.0]));
    // 0.7 m off the axis, beyond the radius, where the capsule on its side reached: not met.
    assert!(!meets([-3.0, 0.7, -0.1], [1.0, 0.0, 0.0]));
    assert!(!meets([0.7, -3.0, 0.6], [0.0, 1.0, 0.0]));
}

/// Ostagar's tower ramp at night (ost000a, #72): walked up from its foot, the walker stays on the ramp's surface
/// (15.8 m at its top). By the ray along the straight line in long steps, as a slow frame or a follower running to
/// catch up takes them; by a hero's controller along the walk grid's path (the straight line runs into the ramp's
/// wall, which the controller does not walk through).
#[test]
fn a_walker_climbs_ostagars_ramp_in_long_steps() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let ground = crate::test_support::shared_ground("ost000a").expect("scene");
    let (start, end) = ([648.0f32, 278.0], [667.0f32, 238.2]);
    let mut at = [start[0], start[1], ground.height([start[0], start[1], 9.1])];
    let steps = 25;
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        let next = [start[0] + (end[0] - start[0]) * t, start[1] + (end[1] - start[1]) * t];
        at = walk_to(&ground, at, next, None);
    }
    assert!((at[2] - 15.8).abs() < 0.5, "the ray ended at {at:?}");
    let grid = crate::movement::walkgrid::read(&install.read("ost000a.arl").expect("arl")).expect("grid");
    let path = grid
        .find_path(
            Vec2::from_array(start).core(),
            Vec2::from_array(end).core(),
            Some(&crate::movement::walkgrid::SceneOf(Some(&ground))),
            &mut paragon_core::random::Randoms::default(),
        )
        .expect("a path up the ramp");
    let capsule = Some(Controller::new(1.7, 0.5));
    let mut at = [start[0], start[1], ground.height([start[0], start[1], 9.1])];
    for point in &path[1..] {
        at = walk_to(&ground, at, [point.x, point.y], capsule);
    }
    assert!((at[2] - 15.8).abs() < 0.5, "the controller ended at {at:?}");
    assert!(
        (at[0] - end[0]).hypot(at[1] - end[1]) < 0.1,
        "the controller ended at {at:?}"
    );
    // Put below the ramp, as the followers of paragon-agent-2's run were (z 0.8 under a surface at
    // 15.75 m), GroundHeight's second ray brings it back onto the ramp.
    let up = ground.height([668.8, 238.3, 0.8]);
    assert!((up - 15.75).abs() < 0.2, "GroundHeight from below gave {up}");
    // Below every layer at (646, 275): upward faces at 9.33, 9.07 and 4.94 (the terrain), and a walkable shape's
    // underside at 2.3. The first ray, from 3 m above the input z, starts above that underside and below the rest: the
    // game's rays answer neither a mesh's back face nor a box they start inside (PhysXCore.dll 2.8.1.21
    // `TriangleMeshShape::raycast` 0x100F7CF0, `BoxShape::raycast` 0x1003A060), so it meets nothing, and of the second
    // ray's hits the nearest to the input z wins: 4.94.
    let low = ground.height([646.0, 275.0, 0.5]);
    assert!((low - 4.94).abs() < 0.2, "GroundHeight from below gave {low}");
}

/// The Circle tower's first floor stair (lak303d, bhm100ar_tower_level_1), walked up by an elf hero in the game
/// (Eluvian, 2026-10-23: an `order` move from (4, 3) to the landing, the position polled; every 12th sample here):
/// a hero's controller walked to the same points keeps to the game's xy and z within centimetres (#72). The ray
/// alone was 2.6 cm off on average along this walk.
#[test]
fn a_hero_climbs_the_tower_stair_as_the_game_has_it() {
    let Some(ground) = crate::test_support::shared_ground("lak303d") else {
        return;
    };
    let track: [[f32; 3]; 15] = [
        [4.017, 3.053, 0.528],
        [4.237, 3.350, 0.319],
        [4.920, 4.224, 0.420],
        [5.510, 4.920, 0.886],
        [6.056, 5.565, 1.319],
        [6.605, 6.214, 1.753],
        [7.151, 6.859, 2.185],
        [7.679, 7.452, 2.593],
        [8.252, 8.067, 3.024],
        [8.830, 8.687, 3.459],
        [9.405, 9.305, 3.892],
        [9.981, 9.923, 4.325],
        [10.559, 10.543, 4.760],
        [11.116, 11.116, 5.170],
        [11.236, 11.236, 5.257],
    ];
    // An elf in the active party: apr_base Height 1.6, PerSpace 0.35.
    let capsule = Some(Controller::new(1.6, 0.35));
    let mut at = track[0];
    let mut sum = 0.0;
    for game in &track[1..] {
        at = walk_to(&ground, at, [game[0], game[1]], capsule);
        let z = at[2];
        assert!((z - game[2]).abs() < 0.12, "at {game:?} the capsule gave {at:?}");
        // Nothing on the stair stops it: its xy is the game's.
        assert!(
            (at[0] - game[0]).hypot(at[1] - game[1]) < 0.02,
            "at {game:?} the capsule was at {at:?}"
        );
        sum += (z - game[2]).abs();
    }
    let mean = sum / (track.len() - 1) as f32;
    assert!(mean < 0.03, "mean |dz| {mean}");
}

/// The Circle tower's first floor (lak303d) is closed by walls: a hero's controller ordered 30 m away along each
/// axis from the foot of the stair stops inside it, its capsule clear of every shape there (#72).
#[test]
fn the_tower_walls_stop_a_walker() {
    let Some(ground) = crate::test_support::shared_ground("lak303d") else {
        return;
    };
    let capsule = Controller::new(1.6, 0.35);
    let start = [4.017, 3.053, 0.528];
    for (dx, dy) in [(30.0, 0.0), (-30.0, 0.0), (0.0, 30.0), (0.0, -30.0)] {
        let end = walk_to(&ground, start, [start[0] + dx, start[1] + dy], Some(capsule));
        let gone = (end[0] - start[0]).hypot(end[1] - start[1]);
        assert!(gone < 29.0, "walked through toward ({dx}, {dy}): {end:?}");
        assert!(
            !ground.overlaps_capsule(end, capsule.radius, capsule.height, capsule.above),
            "ended inside a shape toward ({dx}, {dy}): {end:?}"
        );
    }
}

/// #308: Eluvian's camera.position is the raw orbit. Vanilla's rendered eye,
/// recovered from ten projected world points, is (5.308014, 3.053, 2.539066).
/// The wall pulls the actual camera in; PhysX 5 matches within three centimetres.
#[test]
fn the_tower_stair_camera_matches_vanillas_rendered_eye() {
    let Some(ground) = crate::test_support::shared_ground("lak303d") else {
        return;
    };
    let from = [4.017, 3.053, 2.069175];
    let to = [6.836078, 3.053, 3.095235];
    let hit = ground
        .camera_sweep(from, to, 0.25, 0x1024)
        .expect("the wall pulls the camera in");
    let vanilla = Vec3::new(5.308_014, 3.053, 2.539_066);
    assert!(
        Vec3::from(hit).distance(vanilla) < 0.04,
        "rendered eye {vanilla:?}, PhysX touch {hit:?}"
    );
}

/// WalkLine (0x00685920, #266): the lines from the foot of the Circle tower's first stair 30 m out along each axis
/// meet the tower's walls; a short line across the floor there meets nothing.
#[test]
fn the_physics_walk_line_is_stopped_by_walls() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let ground = crate::test_support::shared_ground("lak303d").expect("scene");
    let grid = crate::movement::walkgrid::read(&install.read("lak303d.arl").expect("arl")).expect("grid");
    let start = Vec3::new(4.017, 3.053, 0.528);
    for (dx, dy) in [(30.0, 0.0), (-30.0, 0.0), (0.0, 30.0), (0.0, -30.0)] {
        let end = start + Vec3::new(dx, dy, 0.0);
        assert!(
            !ground.walk_line(start, end, 0.3, WALK_SEGMENT_LIFT, grid.clearance),
            "a line through the wall toward ({dx}, {dy})"
        );
    }
    let near = Vec3::new(3.8, 2.75, 0.528);
    assert!(ground.walk_line(start, near, 0.3, WALK_SEGMENT_LIFT, grid.clearance));
}

/// `Vector3::DivideScalar` (0x004D47E0) by WalkLine's 2.0 (0x00AE1998) multiplies by the float reciprocal 0.5,
/// exactly a half: the side lines run exactly `radius` / 2 to either side, so a post there blocks the walk and one
/// just beyond it, or at the whole radius, does not.
#[test]
fn divide_scalar_puts_walk_lines_sides_half_the_radius_out() {
    let (from, to) = (Vec3::ZERO, Vec3::new(0.0, 20.0, 0.0));
    let walks = |x: f32| post([x, 10.0]).walk_line(from, to, 1.0, WALK_SEGMENT_LIFT, 1.0);
    assert!(walks(5.0), "a post far aside");
    assert!(!walks(0.5), "on the side at radius / 2");
    assert!(!walks(-0.5), "on the other side at -radius / 2");
    assert!(walks(0.55), "just beyond the half");
    assert!(walks(-0.55));
    assert!(walks(1.0), "at the whole radius");
}

/// 0x004D47E0 scales x, y and z each by the same reciprocal: the side offset keeps the unit perpendicular's
/// direction, its length the radius halved, on a diagonal as on an axis; only the three lines are tested, nothing
/// between them.
#[test]
fn divide_scalar_keeps_the_side_offsets_direction() {
    let (from, to) = (Vec3::ZERO, Vec3::new(10.0, 10.0, 0.0));
    let walks = |x: f32, y: f32| post([x, y]).walk_line(from, to, 2.0, WALK_SEGMENT_LIFT, 1.0);
    let h = std::f32::consts::FRAC_1_SQRT_2;
    // (-dy, dx) of the unit direction, times 2, halved: (-0.7071, 0.7071) and its negation.
    assert!(!walks(5.0, 5.0), "the middle line");
    assert!(!walks(5.0 - h, 5.0 + h), "the left side line");
    assert!(!walks(5.0 + h, 5.0 - h), "the right side line");
    assert!(walks(5.0 - h / 2.0, 5.0 + h / 2.0), "between the middle and a side");
    assert!(walks(5.0 - 2.0 * h, 5.0 + 2.0 * h), "at the whole radius");
}

/// `CCArea::WalkLine` 0x00685920: z is cleared before the direction is made unit (0x00685957) and the offset's z is
/// r * 0.0 (0x006859A8): a line that climbs keeps its side lines radius / 2 aside in x and y, at the centre line's
/// heights, so a post there blocks it and one just beyond does not.
#[test]
fn walk_line_offsets_a_climbing_line_flat() {
    let (from, to) = (Vec3::ZERO, Vec3::new(0.0, 20.0, 1.0));
    let walks = |x: f32| post([x, 10.0]).walk_line(from, to, 1.0, WALK_SEGMENT_LIFT, 1.0);
    assert!(!walks(0.5), "the left side line");
    assert!(!walks(-0.5), "the right side line");
    assert!(walks(0.55), "just beyond the half");
    assert!(walks(-0.55));
}

/// 0x006859DD and 0x00685A1A: the centre, the left and the right lines are cast in turn, the first that fails
/// answering for the walk: a post on any one of them, or on two, fails it; with none it is clear.
#[test]
fn walk_line_fails_on_the_first_blocked_line() {
    let (from, to) = (Vec3::ZERO, Vec3::new(0.0, 20.0, 0.0));
    let posts = |xs: &[f32]| {
        let g = scene(&[]);
        for &x in xs {
            add_post(&g, [x, 10.0, 0.0]);
        }
        g.walk_line(from, to, 1.0, WALK_SEGMENT_LIFT, 1.0)
    };
    assert!(posts(&[]), "nothing on any line");
    assert!(!posts(&[0.0]), "the centre");
    assert!(!posts(&[-0.5]), "the left side alone: (-dy, dx) of +y is -x");
    assert!(!posts(&[0.5]), "the right side alone");
    assert!(!posts(&[-0.5, 0.5]), "both sides");
    assert!(posts(&[-0.25, 0.25]), "between the lines");
}

/// 0x00451A30: ends the same in x and y make a direction of squared length 1e-6 or less, which Normalized answers
/// with (1, 0, 0); the side lines are then radius / 2 out along y and the walk is still cast. A box across the
/// vertical side line at y = radius / 2 fails it; the same box at x = radius / 2 does not.
#[test]
fn walk_line_with_no_flat_length_offsets_along_y() {
    const RADIUS: f32 = 4.0;
    const CLIMB: f32 = 10.0;
    let (from, to) = (Vec3::new(0.0, 0.0, -2.0), Vec3::new(0.0, 0.0, 2.0));
    let walks = |at: [f32; 3]| boxes_at(&[(OWNER, at)]).walk_line(from, to, RADIUS, WALK_SEGMENT_LIFT, CLIMB);
    assert!(!walks([0.0, RADIUS / 2.0, 1.0]), "on the +y side line");
    assert!(!walks([0.0, -RADIUS / 2.0, 1.0]), "on the -y side line");
    assert!(walks([RADIUS / 2.0, 0.0, 1.0]), "where an x offset would be");
}

/// A walk recorded in the game (Eluvian's `creature` position polled while an `order` move runs; a JSON list of
/// [seconds, x, y, z]) walked again here over the same xy from the same first z, by the ray and by a capsule, and
/// the z of each compared with the game's (#72). `PARAGON_TRACK` names the file, `PARAGON_TRACK_LEVEL` the level,
/// and `PARAGON_TRACK_CAPSULE` "height,personal space" the creature's (an active party member's floors applied by
/// the caller). Prints the worst and the mean differences.
#[test]
#[ignore = "a comparison with a recording of the game"]
fn a_recorded_walk_again() {
    let (Ok(track), Ok(level)) = (std::env::var("PARAGON_TRACK"), std::env::var("PARAGON_TRACK_LEVEL")) else {
        return;
    };
    let game = paragon_assets::game_install();
    let install = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).expect("index");
    let ground = Ground::read(&Arc::new(install), &level);
    let samples: Vec<[f32; 4]> = serde_json::from_str(&std::fs::read_to_string(&track).expect("track")).expect("json");
    let (h, r) = std::env::var("PARAGON_TRACK_CAPSULE")
        .ok()
        .and_then(|s| {
            s.split_once(',')
                .map(|(a, b)| (a.trim().parse().ok(), b.trim().parse().ok()))
        })
        .and_then(|(a, b)| a.zip(b))
        .unwrap_or((1.7f32, 0.35f32));
    for (name, capsule) in [("ray", None), ("capsule", Some(Controller::new(h, r)))] {
        let mut at = [samples[0][1], samples[0][2], samples[0][3]];
        let (mut worst, mut sum, mut n) = (0.0f32, 0.0f32, 0u32);
        let mut worst_at = at;
        let mut flat = 0.0f32;
        for s in &samples[1..] {
            at = walk_to(&ground, at, [s[1], s[2]], capsule);
            let z = at[2];
            flat = flat.max((at[0] - s[1]).hypot(at[1] - s[2]));
            let d = (z - s[3]).abs();
            if d > worst {
                worst = d;
                worst_at = [s[1], s[2], s[3]];
            }
            sum += d;
            n += 1;
        }
        println!(
            "{name}: {n} samples, mean |dz| {:.3}, worst {worst:.3} at {worst_at:?}, worst xy {flat:.3}",
            sum / n.max(1) as f32
        );
        if std::env::var_os("PARAGON_TRACK_ALL").is_some() {
            let mut at = [samples[0][1], samples[0][2], samples[0][3]];
            for s in &samples[1..] {
                at = walk_to(&ground, at, [s[1], s[2]], capsule);
                println!(
                    "  {:8.3} {:8.3} game {:7.3} here {:8.3} {:8.3} {:7.3}",
                    s[1], s[2], s[3], at[0], at[1], at[2]
                );
            }
        }
    }
}

/// #288's cost, measured (ignored: a timing, run by hand with --ignored --nocapture): a controller move in
/// Denerim's market with its placeables in, steady, right after the controller scene is dropped (a rebuild of every
/// level mesh actor and solid), and right after a kinematic node's pose changes (a pressure plate's idle bobbing
/// it).
#[test]
#[ignore]
fn controller_move_after_a_reset_and_after_a_node_pose() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let area = crate::world::area::Area::read(&install, "den200ar_market").expect("area");
    let ground = Ground::read(&install, &area.layout);
    let mut props = Vec::new();
    for (id, placed) in area.placeables.iter().enumerate() {
        let Some(model) = crate::world::area::placeable_model(&install, &placed.template) else {
            continue;
        };
        let Some((phy, mmh)) = model_shapes(&install, &model.to_ascii_lowercase()) else {
            continue;
        };
        if let Some(prop) = ground.add_placeable(
            id as u32,
            &phy,
            &mmh,
            placed.at.to_array(),
            placed.turn.to_array(),
            true,
            false,
        ) {
            props.push(prop);
        }
    }
    let feet = area.creatures.first().or(area.waypoints.first()).expect("a place").at;
    // A pressure plate beside the place stands in for any looping kinematic idle.
    let (phy, mmh) = model_shapes(&install, "plc_pressure01_0").expect("the plate");
    let plate = add(&ground, 9999, &phy, &mmh, (feet + Vec3::X * 3.0).to_array(), false);
    let node = ground
        .kinematic_nodes(plate)
        .first()
        .map(|n| n.actor.clone())
        .expect("the plate is kinematic");
    let capsule = Controller::new(1.8, 0.35);
    let step = |ground: &Ground| {
        let mut slide = controller::Slide(0.0);
        let at = std::time::Instant::now();
        ground.controller_step(
            feet.to_array(),
            [feet.x + 0.1, feet.y],
            capsule,
            &[],
            &mut slide,
            1.0 / 30.0,
        );
        at.elapsed().as_secs_f64() * 1000.0
    };
    let median = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    step(&ground);
    let steady = median((0..9).map(|_| step(&ground)).collect());
    let reset = median(
        (0..9)
            .map(|_| {
                if let Ok(mut c) = ground.0.collision.write() {
                    c.set_prop_enabled(plate, false);
                    c.set_prop_enabled(plate, true);
                }
                step(&ground)
            })
            .collect(),
    );
    let posed = median(
        (0..9)
            .map(|i| {
                ground.set_node_pose(plate, &node, Quat::IDENTITY, Vec3::Z * (0.01 * i as f32));
                step(&ground)
            })
            .collect(),
    );
    println!(
        "den200ar_market, {} placeable props: a move {steady:.3} ms steady, {reset:.3} ms after a reset, \
         {posed:.3} ms after a node pose",
        props.len()
    );
}

/// `CCArea::GroundHeight` (0x00685430), an area not chunked: ray 1 under Walkable 0x02000000 (0x00685592) from 3 m
/// up takes its closest hit, Nonwalkable or not (0x006855AF): a Walkable floor in no 0x24 group, which ray 2 could
/// not meet, is the ground, and so is one also Nonwalkable.
#[test]
fn ground_height_0x00685430_an_area_not_chunked_takes_ray_1s_walkable_hit() {
    let walkable = floors(false, &[(0.0, WALKABLE)]);
    assert!(near(ground_z(&walkable, 0.5), 0.0));
    let also_nonwalkable = floors(false, &[(0.0, WALKABLE | NONWALKABLE)]);
    assert!(near(ground_z(&also_nonwalkable, 0.5), 0.0));
    // In a chunked area the same floor is in neither ray's mask (0x24): no ground.
    assert_eq!(ground_z(&floors(true, &[(0.0, WALKABLE)]), 0.5), None);
}

/// 0x00685563-0x0068558B: in a chunked area ray 1 casts under 0x24 and its closest hit is the ground unless it is
/// Nonwalkable; a Nonwalkable one sends it to ray 2, which takes the walkable floor below.
#[test]
fn ground_height_0x00685430_a_chunked_area_takes_ray_1s_hit_unless_nonwalkable() {
    let ground = floors(true, &[(0.0, PLACEABLES_GROUP)]);
    assert!(near(ground_z(&ground, 0.5), 0.0));
    let roofed = floors(true, &[(0.0, PLACEABLES_GROUP | NONWALKABLE), (-2.0, PLACEABLES_GROUP)]);
    assert!(near(ground_z(&roofed, 0.5), -2.0));
}

/// 0x006855B5-0x006856B3: ray 2, from 100 m up under 0x24 in every area, takes of its hits the one whose z is
/// nearest the input z: from 0 the floor at -2 over the one at 5, from 3 the one at 5 over the one at -2.
#[test]
fn ground_height_0x00685430_ray_2_takes_the_hit_nearest_the_input_z() {
    assert_eq!(RAY2_LIFT, 100.0);
    // In no Walkable group: ray 1 of an area not chunked meets neither.
    let two = floors(
        false,
        &[
            (5.0, PLACEABLES_GROUP),
            (-2.0, PLACEABLES_GROUP),
            (-8.0, PLACEABLES_GROUP),
        ],
    );
    assert!(near(ground_z(&two, 0.0), -2.0));
    assert!(near(ground_z(&two, 3.0), 5.0));
    assert!(near(ground_z(&two, -7.0), -8.0));
}

/// 0x0068564D: ray 2 passes over every Nonwalkable hit: the walkable floor far below is taken over a nearer
/// Nonwalkable one, and with Nonwalkable hits alone there is no ground.
#[test]
fn ground_height_0x00685430_ray_2_passes_over_nonwalkable_hits() {
    let nonwalkable = PLACEABLES_GROUP | NONWALKABLE;
    let below = floors(false, &[(0.0, nonwalkable), (-5.0, PLACEABLES_GROUP)]);
    assert!(near(ground_z(&below, 0.0), -5.0));
    assert_eq!(ground_z(&floors(false, &[(0.0, nonwalkable)]), 0.0), None);
    assert_eq!(ground_z(&floors(true, &[(0.0, nonwalkable)]), 0.0), None);
}

/// 0x0068571D-0x0068576D: a ground hit answers its point's z and its normal (a box's top face: up), not the input
/// z.
#[test]
fn ground_height_0x00685430_a_hit_gives_its_z_and_normal() {
    let g = floors(false, &[(1.0, WALKABLE)]);
    let hit = g.ground_height([0.0, 0.0, 2.0]).expect("the floor");
    assert!((hit.point[2] - 1.0).abs() < 1e-3);
    assert!((hit.normal[2] - 1.0).abs() < 1e-3, "{:?}", hit.normal);
    assert!((g.height([0.0, 0.0, 2.0]) - 1.0).abs() < 1e-3);
}

/// 0x0068546A, 0x00685770: with no ground found the input z is answered and no hit (the found flag clear).
#[test]
fn ground_height_0x00685430_no_ground_keeps_the_input_z() {
    for chunked in [false, true] {
        let g = floors(chunked, &[]);
        assert!(g.ground_height([0.0, 0.0, 4.0]).is_none());
        assert_eq!(g.height([0.0, 0.0, 4.0]), 4.0);
    }
    // Beside the floor's column: nothing under the point.
    let g = floors(false, &[(0.0, WALKABLE | PLACEABLES_GROUP)]);
    assert_eq!(g.height([5.0, 0.0, 4.0]), 4.0);
}

/// Ray 1 starts `LIFT` (3 m, 0x00AF0C38) above the point: a walkable floor whose top is more than 3 m above is not
/// met by it, and ray 2 (100 m up) brings a creature below that ground back onto it; one within 3 m is ray 1's.
#[test]
fn ground_height_0x00685430_ray_1_starts_3_m_up() {
    assert_eq!(LIFT, 3.0);
    let floor = WALKABLE | PLACEABLES_GROUP;
    // The box from 4 m to 5 m: above ray 1's start, met by ray 2 alone.
    let above = floors(false, &[(5.0, floor)]);
    assert!(near(ground_z(&above, 0.0), 5.0));
    // With a Walkable floor in no 0x24 group under the point ray 1 meets it and ray 2 is not cast.
    let under = floors(false, &[(5.0, floor), (-1.0, WALKABLE)]);
    assert!(near(ground_z(&under, 0.0), -1.0));
    // Within 3 m (the box from 1.5 m to 2.5 m): ray 1 meets its top.
    let within = floors(false, &[(2.5, floor), (-1.0, WALKABLE)]);
    assert!(near(ground_z(&within, 0.0), 2.5));
}

/// `Actor::TraceGroundHeight` (0x007D8EB0, `GetPhysicsScene` null, JNZ at 0x007D8EF1): a scene with nothing in it
/// gives no height.
#[test]
fn trace_ground_height_0x007d8eb0_an_empty_scene_gives_none() {
    assert_eq!(scene(&[]).trace_ground_height([0.0, 0.0, 0.0], 2.0), None);
    assert_eq!(Ground::empty().trace_ground_height([0.0, 0.0, 0.0], 100.0), None);
}

/// 0x007D8F2D..0x007D8F54: the ray starts `range` above the point, at its x and y, and goes straight down under
/// mask 0x24: a box above the start is not met, one below it is, at its top; the highest of two is the height; a
/// box off to the side is not met.
#[test]
fn trace_ground_height_0x007d8eb0_casts_down_from_range_above_the_point() {
    let g = boxes_at(&[(OWNER, [0.0, 0.0, BOX_HIGH])]);
    let top = BOX_HIGH + HALF_EXTENT;
    assert_eq!(
        g.trace_ground_height([0.0, 0.0, 0.0], 2.0),
        None,
        "the box is above the start"
    );
    let met = g
        .trace_ground_height([0.0, 0.0, 0.0], 10.0)
        .expect("the box below the start");
    assert!((met - top).abs() < 1e-3, "{met}");
    assert_eq!(g.trace_ground_height([3.0, 0.0, 0.0], 10.0), None, "beside the box");
    let two = boxes_at(&[(OWNER, [0.0, 0.0, BOX_HIGH]), (OWNER + 1, [0.0, 0.0, BOX_LOW])]);
    let highest = two.trace_ground_height([0.0, 0.0, 0.0], 10.0).expect("both below");
    assert!((highest - top).abs() < 1e-3, "{highest}");
}

/// `CCArea::RaycastAllSegmentWalk` 0x006851D0: a shape the segment meets answers 0 (0x006853E2), and the walk line
/// fails. The box straddles the line's height, which is the walk's lift of 0.5 over z 0.
#[test]
fn raycast_all_segment_walk_answers_0_on_any_hit() {
    assert!(!walks_past([0.0, 0.0, HALF_EXTENT]));
}

/// 0x0068540A: a segment that meets nothing answers 1. In an empty scene, and beside a box, the line is clear.
#[test]
fn raycast_all_segment_walk_answers_1_with_no_hit() {
    let g = scene(&[]);
    assert!(g.walk_line(
        Vec3::new(-WALK_REACH, 0.0, 0.0),
        Vec3::new(WALK_REACH, 0.0, 0.0),
        0.0,
        WALK_SEGMENT_LIFT,
        0.0
    ));
    assert!(walks_past([0.0, 4.0 * HALF_EXTENT, HALF_EXTENT]), "beside the box");
}

/// 0x00685247: the cast's mask is 0x24, so a placeable's box (group 0x4) blocks the walk line, as the level's
/// statics do.
#[test]
fn raycast_all_segment_walk_casts_under_mask_0x24() {
    assert_eq!(SIGHT_MASK, 0x24);
    assert_ne!(SIGHT_MASK & PLACEABLES_GROUP, 0);
    assert!(!walks_past([0.0, 0.0, HALF_EXTENT]));
}

/// 0x0068525A casts between the two ends alone: a box past `to` or before `from` along the line is not met, and a
/// segment of no length (from = to, too short to cast, 0x0082E4BD) meets nothing, even inside a box.
#[test]
fn raycast_all_segment_walk_meets_only_what_lies_between_the_ends() {
    let beyond = WALK_REACH + 3.0 * HALF_EXTENT;
    assert!(walks_past([beyond, 0.0, HALF_EXTENT]), "past the end");
    assert!(walks_past([-beyond, 0.0, HALF_EXTENT]), "before the start");
    let g = boxes_at(&[(OWNER, [0.0, 0.0, HALF_EXTENT])]);
    assert!(
        g.walk_line(Vec3::ZERO, Vec3::ZERO, 0.0, WALK_SEGMENT_LIFT, 0.0),
        "no length"
    );
}

/// 0x006857F4..0x0068580E: the segment starts at the start raised by the lift. With no ground under the end the
/// line is flat at z 0 + lift: a post reaching just over that height, or standing just under it, blocks it; one
/// ending just below it, or starting just above, does not.
#[test]
fn walk_segment_raises_the_start_by_the_lift() {
    let h = WALK_SEGMENT_LIFT;
    assert!(
        !walks_over(&[], &[h + 0.05 - 2.0 * POST_HALF], 0.0),
        "top just above the lift"
    );
    assert!(
        walks_over(&[], &[h - 0.05 - 2.0 * POST_HALF], 0.0),
        "top just below the lift"
    );
    assert!(!walks_over(&[], &[h - 0.05], 0.0), "foot just below the lift");
    assert!(walks_over(&[], &[h + 0.05], 0.0), "foot just above the lift");
}

/// 0x00685821..0x0068583A: where GroundHeight meets nothing under the end, the end is the end's own z plus the
/// lift, not the probe's raised z (end z + 1.0) plus the lift: the line's middle is at 0.5, not 1.0, so a post
/// whose foot is at 0.6 is passed.
#[test]
fn walk_segment_ends_at_its_own_z_where_no_ground_is_met() {
    let mid_if_probe_z = (WALK_SEGMENT_LIFT + 2.0 * WALK_SEGMENT_LIFT + WALK_SEGMENT_LIFT) / 2.0;
    assert!(walks_over(&[], &[0.6], 10.0));
    assert!(mid_if_probe_z > 0.6, "the probe's z would have met the post");
    assert!(!walks_over(&[], &[0.4], 10.0), "the line at 0.5 meets a post from 0.4");
}

/// 0x00685812..0x0068583A: the end is GroundHeight under it plus the lift. A floor whose top is at -2 under the end
/// brings the end down to -1.5, the line's middle to -0.5: a post from -2.45 to -0.45 blocks it, one ending at -0.6
/// does not. A lower end is not raised by the clearance cap, even a clearance of 0.
#[test]
fn walk_segment_ends_on_the_ground_under_its_end() {
    let floor = [WALK_REACH, 0.0, -2.0 - HALF_EXTENT];
    assert!(
        !walks_over(&[floor], &[-0.45 - 2.0 * POST_HALF], 0.0),
        "the lowered line meets it"
    );
    assert!(
        walks_over(&[floor], &[-0.6 - 2.0 * POST_HALF], 0.0),
        "passes over a post below its middle"
    );
    assert!(
        walks_over(&[], &[-0.45 - 2.0 * POST_HALF], 0.0),
        "the flat line, no floor, passes over it"
    );
}

/// GroundHeight is asked from the end's z raised by twice the lift (0x00685812: lift + lift added to to.z), and its
/// first ray starts 3 m over that: a floor whose top is 3.7 m over the end is under the ray's start (4 m) and is
/// met, so the end climbs onto it. The climb is clear of the cap with clearance 10, and the line rises through a
/// post standing at its middle's height.
#[test]
fn walk_segment_asks_the_ground_twice_the_lift_over_its_end() {
    let floor = [WALK_REACH, 0.0, 3.7 - HALF_EXTENT];
    // End 3.7 + 0.5 = 4.2; start 0.5; middle 2.35.
    assert!(
        !walks_over(&[floor], &[2.2], 10.0),
        "the climbing line meets a post from 2.2"
    );
    assert!(walks_over(&[], &[2.2], 10.0), "with no floor the line stays at 0.5");
}

/// 0x0068584D..0x00685871: an end over the start by more than the clearance is brought down to the start's z plus
/// the clearance. A floor topped at 2 under the end puts the end at 2.5, 2 over the start's 0.5: with clearance 10
/// the line's middle is at 1.5 and meets a post from 1.45; with clearance 1.75 the end is 2.25, the middle 1.375,
/// and the line passes under that post but meets one ending at 1.45.
#[test]
fn walk_segment_caps_a_climb_at_the_clearance() {
    let floor = [WALK_REACH, 0.0, 2.0 - HALF_EXTENT];
    assert!(!walks_over(&[floor], &[1.45], 10.0), "uncapped: the middle is 1.5");
    assert!(walks_over(&[floor], &[1.45], 1.75), "capped: the middle is 1.375");
    assert!(
        !walks_over(&[floor], &[1.45 - 2.0 * POST_HALF], 1.75),
        "capped: meets a post under 1.45"
    );
    assert!(
        walks_over(&[floor], &[1.45 - 2.0 * POST_HALF], 10.0),
        "uncapped: passes over it"
    );
}

/// GroundHeight (0x00685430) beside a placeable with trigger twins (`Ground::set_trigger_twins`): its rays are the
/// SDK's closest and all-shapes rays, which meet a twin as any shape. A placeable's twin has its box's mask, so over a
/// Nonwalkable placeable (an invisible area transition's 0x81000004) ray 1 meets the Nonwalkable twin where it met the
/// Nonwalkable box or, in the margin about the box, the floor, and ray 2 gives the floor either way: the ground of a
/// creature standing in the twin's margin is the floor it stands on.
#[test]
fn ground_height_0x00685430_a_nonwalkable_trigger_twin_is_no_ground() {
    /// The door's box, 1 m on a side, stands on the floor beside the origin's column: the column is in the twin's
    /// margin and clear of the box.
    const DOOR_PROP: u32 = 1;
    let g = floors(true, &[(0.0, PLACEABLES_GROUP)]);
    let door = add(
        &g,
        OWNER + 1,
        &phy_of_actors(&[[0.0; 3]]),
        &[],
        [HALF_EXTENT + TRIGGER_MARGIN * 0.5, 0.0, HALF_EXTENT],
        true,
    );
    assert_eq!(door, DOOR_PROP);
    g.0.collision
        .write()
        .unwrap()
        .set_prop_mask(door, Some(PLACEABLES_GROUP | NONWALKABLE));
    assert!(near(ground_z(&g, 0.0), 0.0));
    g.set_trigger_twins(door, true);
    // From the floor (ray 1 starts inside the twin, which answers nothing) and from over the twin (ray 1 meets its
    // top, Nonwalkable, and ray 2 takes the floor).
    assert!(near(ground_z(&g, 0.0), 0.0));
    assert!(near(ground_z(&g, 2.0), 0.0));
    // The cutscene actors' trace (0x007D8EB0) passes over it too.
    assert_eq!(g.trace_ground_height([0.0, 0.0, 0.0], 5.0), Some(0.0));
}

/// A creature's controller and a trigger twin (`Ground::set_trigger_twins`): the controller's move passes over
/// trigger shapes (nxcharacter.dll skips a shape whose `getFlag(NX_TRIGGER_ENABLE)` answers, 0x10008999), so a walker
/// goes through the twin's margin and is stopped by the box, where it was stopped before the scene had twins; its
/// report capsule overlaps the twin there, which is the collision event's (`Ground::placeable_contacts_into`).
#[test]
fn a_controller_walks_through_a_trigger_twin_to_its_box() {
    let wall = |twins: bool| {
        let g = scene(&[]);
        // A floor 20 m across, its top at 0, and a wall 2 m high across the walker's way, its near face 2 m along x.
        let slab = |half: [f32; 3]| phy_with_box_dimensions(&[(PHY_BOX, [0.0; 3], true)], PHY_MASK_PLACEABLES, half);
        add(&g, OWNER, &slab([10.0, 10.0, 0.5]), &[], [0.0, 0.0, -0.5], true);
        let prop = add(&g, OWNER + 1, &slab([0.25, 2.0, 1.0]), &[], [2.25, 0.0, 1.0], true);
        g.set_trigger_twins(prop, twins);
        g
    };
    let walk = |g: &Ground| {
        let mut feet = [0.0, 0.0, 0.0];
        let mut slide = controller::Slide(0.0);
        for _ in 0..120 {
            let stepped = g.controller_step(feet, [3.0, 0.0], CAPSULE, &[], &mut slide, 1.0 / 30.0);
            feet = stepped.feet.to_array();
        }
        feet[0]
    };
    let bare = walk(&wall(false));
    let twinned = walk(&wall(true));
    assert!((bare - twinned).abs() < 1e-4, "{bare} {twinned}");
    assert!(
        twinned > 2.0 - TRIGGER_MARGIN - CAPSULE.radius + 0.05,
        "in the twin's margin: {twinned}"
    );
    assert!(twinned < 2.0 - CAPSULE.radius + 0.01, "stopped by the box: {twinned}");
}

#[test]
fn proof_ground_fallback_reaches_past_nonwalkable_shapes() {
    // CCArea::GroundHeight 0x00685430 scans the full RaycastAllRay 0x0082E830 report.
    let mut layers: Vec<_> = (1..=64).map(|n| (n as f32, 0x20 | NONWALKABLE)).collect();
    layers.push((0.0, 0x20));
    assert_eq!(ground_z(&floors(false, &layers), 0.0), Some(0.0));
}

#[test]
fn proof_ground_fallback_rejects_distant_floor() {
    // CCArea::GroundHeight 0x00685430 starts ray two with bestDistance = 65505 and requires a strict improvement.
    assert_eq!(ground_z(&floors(false, &[(-66_000.0, 0x20)]), 0.0), None);
}

#[test]
fn proof_walk_line_can_end_at_a_box_face() {
    // CCArea::RaycastAllSegmentWalk 0x006851D0 uses RaycastReportAll::onHit 0x00828400.
    // Ground clearance keeps all three segments level. They touch the box only at the far endpoint.
    let ground = boxes_at(&[(OWNER, [1.5, 0.0, 0.0])]);
    assert!(ground.walk_line(Vec3::ZERO, Vec3::X, 0.4, 0.25, 0.0));
}
