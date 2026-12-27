use super::*;
use crate::math::Vec3;
use crate::world::state::object::ObjectType;

fn shared_map_batch_due(sum: &mut f32, dt: f32, minimap: bool) -> Option<f32> {
    let mut batches = SharedMapBatches {
        since: *sum,
        ..Default::default()
    };
    let mut elapsed = None;
    batches.update(dt, minimap, |step| {
        elapsed = Some(step);
        Built::default()
    });
    *sum = batches.since;
    elapsed
}

/// ClampToMapRadius (0x0060BDE0) skips nonpositive or unordered radii. With a positive radius
/// the icon keeps its unscaled position and zero heading strictly inside the five-pixel margin.
#[test]
fn the_minimap_keeps_unclamped_positions_and_headings() {
    for (point, centre, scale, radius) in [
        ((900.0, 30.0), (0.0, 0.0), 7.0, 0.0),
        ((900.0, 30.0), (0.0, 0.0), 7.0, -73.0),
        ((900.0, 30.0), (0.0, 0.0), 7.0, f32::NAN),
        ((10.0, 0.0), (0.0, 0.0), 7.0, 73.0),
        ((77.9, 0.0), (0.0, 0.0), 1.0, 73.0),
        ((13.0, 17.0), (10.0, 10.0), 10.0, 73.0),
    ] {
        assert_eq!(
            clamp_to_map_radius(point, centre, scale, radius),
            ((point.0, point.1, 0.0), true),
            "{point:?}, radius {radius}"
        );
    }
}

/// TEST AH,0x41 at 0x0060BEA3: radius + 5 equal to the distance clamps.
#[test]
fn a_distance_of_exactly_the_radius_plus_five_is_clamped() {
    let ((x, y, heading), inside) = clamp_to_map_radius((78.0, 0.0), (0.0, 0.0), 1.0, 73.0);
    assert!(!inside);
    assert_eq!((x, y), (73.0, 0.0));
    assert!((heading - 90.0).abs() < 1e-3);
}

/// ClampToMapRadius (0x0060BDE0) adds the margin with x87 FADD at 0x0060BE9D. On the game
/// thread (0x00865610, no D3DCREATE_FPU_PRESERVE) 2^24 + 5 rounds to 2^24 + 4, so the
/// distance equals the limit and the icon goes on the rim.
#[test]
fn the_radius_plus_five_rounds_before_the_rim_test() {
    assert_eq!(
        clamp_to_map_radius((16_777_220.0, 0.0), (0.0, 0.0), 1.0, 16_777_216.0),
        ((16_777_216.0, 0.0, 90.0), false)
    );
}

/// 0x0060BEAC-0x0060BEDC: a clamped place is c + (p - c) / distance * radius, the distance being the scaled one.
#[test]
fn a_clamped_place_goes_onto_the_rim_along_its_line_from_the_centre() {
    // (6, 8) from the centre is 10 at scale 1; radius 2 puts it 2 along the line.
    let ((x, y, _), inside) = clamp_to_map_radius((16.0, 18.0), (10.0, 10.0), 1.0, 2.0);
    assert!(!inside);
    assert!((x - 11.2).abs() < 1e-5 && (y - 11.6).abs() < 1e-5);
    // 20 map pixels at 7 screen pixels each is 140: 73 / 140 of the way.
    let ((x, y, _), inside) = clamp_to_map_radius((0.0, 20.0), (0.0, 0.0), 7.0, MINIMAP_RADIUS);
    assert!(!inside);
    assert!(x.abs() < 1e-6 && (y - 10.428_572).abs() < 1e-5);
}

/// 0x0060BEE0-0x0060BF13: the heading is atan2(dy, dx) times the degrees factor (0x00B02CC8) plus 90 (0x00B02CC0).
#[test]
fn a_clamped_places_heading_is_its_angle_in_degrees_plus_ninety() {
    for (p, expected) in [
        ((200.0, 0.0), 90.0),
        ((0.0, 200.0), 180.0),
        ((-200.0, 0.0), 270.0),
        ((0.0, -200.0), 0.0),
        ((200.0, 200.0), 135.0),
    ] {
        let ((_, _, heading), inside) = clamp_to_map_radius(p, (0.0, 0.0), 1.0, 73.0);
        assert!(!inside);
        assert_eq!(heading, expected, "{p:?}");
    }
}

/// ClampToMapRadius (0x0060BDE0) subtracts with SUBPS at 0x0060BE4B and again with FSUBRP
/// at 0x0060BEB6. Both round 2^24 + 3 to 2^24 + 4 on the game thread (0x00865610).
/// The rim direction is consequently exactly 1, then the centre subtracts one from the radius.
#[test]
fn the_rim_and_distance_use_the_same_rounded_offset() {
    let ((x, y, heading), inside) = clamp_to_map_radius((16_777_218.0, 0.0), (-1.0, 0.0), 1.0, 16_777_215.0);
    assert!(!inside);
    assert_eq!((x, y, heading), (16_777_214.0, 0.0, 90.0));
}

/// An unordered compare at 0x0060BE9F sets C0 and C3: a NaN distance (a NaN scale) takes the clamp, not inside.
#[test]
fn a_nan_distance_is_clamped() {
    assert!(!clamp_to_map_radius((10.0, 0.0), (0.0, 0.0), f32::NAN, MINIMAP_RADIUS).1);
}

/// A frame's time, the game at 60 frames a second.
const FRAME: f32 = 1.0 / 60.0;

/// 0x00610E70-0x00610E97: the minimap's call adds the frame's time and goes on once 1/15 s has gathered, then the
/// sum is zeroed (0x006114C6), so at 60 frames a second every fourth frame sends.
#[test]
fn minimap_sends_once_a_fifteenth_of_a_second_has_gathered() {
    let mut since = 0.0;
    let sent: Vec<bool> = (0..8)
        .map(|_| shared_map_batch_due(&mut since, FRAME, true).is_some())
        .collect();
    assert_eq!(sent, [false, false, false, true, false, false, false, true]);
}

/// UpdateMapIconPosition (0x006A9480) bypasses storage for negative or unordered dt.
/// At zero dt the icon stays put, even when the distance is zero (0/0 clamps to zero).
#[test]
fn zero_and_invalid_steps_keep_the_stored_position() {
    for (dt, start, actual, returned) in [
        (-1.0, 1.0, 3.0, 3.0),
        (f32::NAN, 1.0, 3.0, 3.0),
        (0.0, 1.0, 2.0, 1.0),
        (0.0, 2.0, 2.0, 2.0),
    ] {
        let mut shown = Some((start, 0.0));
        assert_eq!(
            update_map_icon_position(&mut shown, (actual, 0.0), dt, false),
            (returned, 0.0),
            "dt {dt}"
        );
        assert_eq!(shown, Some((start, 0.0)));
    }
}

/// 0x006A94F8-0x006A9510: more than 10 m away the icon snaps to the real place, and that is stored.
#[test]
fn an_icon_past_ten_metres_snaps_and_stores_the_place() {
    let mut shown = Some((0.0, 0.0));
    assert_eq!(
        update_map_icon_position(&mut shown, (10.0, 0.5), 0.01, false),
        (10.0, 0.5)
    );
    assert_eq!(shown, Some((10.0, 0.5)));
}

/// The icon's speed in m/s, its step the share `speed * dt / distance` of the way:
/// - FCOM, TEST AH,5 at 0x006A9504: only 10 < d snaps. At exactly 10 m the icon moves by the speed rule: unpaused,
///   10/10*5 + 5 = 10 m/s, a tenth of the way in 0.1 s.
/// - 0x006A9533: paused, the icon moves at 10 m/s whatever the distance: 4 m in 0.1 s is a quarter of the way.
/// - 0x006A9535-0x006A9547: unpaused, 4 m away the speed is 4/10*5 + 5 = 7 m/s: 0.7 m in 0.1 s; at 2 m, 6 m/s: 0.6
///   m.
#[test]
fn the_icons_speed_is_ten_paused_else_half_the_distance_over_ten_plus_five() {
    for (case, paused, distance, step) in [
        ("exactly ten metres does not snap", false, 10.0, 1.0),
        ("paused", true, 4.0, 1.0),
        ("unpaused, 4 m", false, 4.0, 0.7),
        ("unpaused, 2 m", false, 2.0, 0.6),
    ] {
        let mut shown = Some((0.0, 0.0));
        let (x, y) = update_map_icon_position(&mut shown, (distance, 0.0), 0.1, paused);
        assert!((x - step).abs() < 1e-5 && y == 0.0, "{case}: {x}");
        assert_eq!(shown, Some((x, y)), "{case}");
    }
}
/// 0x006A9565-0x006A9581: the share is at most 1, so a long wait lands on the real place exactly, not past it.
#[test]
fn a_step_that_would_overshoot_lands_on_the_real_place() {
    let mut shown = Some((1000.1, -3.7));
    assert_eq!(
        update_map_icon_position(&mut shown, (1003.3, 2.9), 5.0, false),
        (1003.3, 2.9)
    );
    assert_eq!(shown, Some((1003.3, 2.9)));
    // A zero distance with dt above 0: the share is infinite, taken as 1, and the icon stays on the real place.
    assert_eq!(
        update_map_icon_position(&mut shown, (1003.3, 2.9), 0.1, true),
        (1003.3, 2.9)
    );
    assert_eq!(shown, Some((1003.3, 2.9)));
}

/// 0x006A959C: the step is `Vector3::Lerp`, a*(1-t) + b*t with the share rounded to a float, not a + (b-a)*t.
#[test]
fn the_step_is_vector3_lerp_by_the_share() {
    // The second step distinguishes the two weighted products at 0x005B0DB0 from
    // adding a scaled delta, which gives the adjacent float 0x447A0CCC.
    for (target, dt, expected) in [(1003.3, 0.1, 0x447A_4666), (1000.6, 0.01, 0x447A_0CCD)] {
        let mut shown = Some((1000.1, 0.0));
        let got = update_map_icon_position(&mut shown, (target, 0.0), dt, true);
        assert_eq!(got, (f32::from_bits(expected), 0.0), "{target}");
        assert_eq!(shown, Some(got));
    }
}

/// The distance is on the ground, x and y (FLDZ squared for z at 0x006A94D9): (6, 8) is 10 m, so it does not snap,
/// and paused it is a tenth of the way in 0.1 s.
#[test]
fn the_distance_is_taken_on_the_ground() {
    let mut shown = Some((0.0, 0.0));
    let (x, y) = update_map_icon_position(&mut shown, (6.0, 8.0), 0.1, true);
    assert!((x - 0.6).abs() < 1e-5 && (y - 0.8).abs() < 1e-5);
    assert_eq!(shown, Some((x, y)));
}

/// A 400 by 400 map, one world unit a pixel: x as it is, y from the top (400) down.
fn batch_map() -> AreaMap {
    AreaMap {
        left: 0.0,
        right: 400.0,
        bottom: 0.0,
        top: 400.0,
        width: 1.0,
        height: 1.0,
        pixels: (400.0, 400.0),
        ..Default::default()
    }
}

/// The pivot (200, 200), which is pixel (200, 200).
const PIVOT: (f32, f32) = (200.0, 200.0);

/// The controlled hero at the pivot and a hostile it perceives 100 units (pixels) to the east, both in one area.
fn batch_world() -> (World, u32, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let hero = w.hero();
    w.put_in_area(hero, area);
    w.place_mut(hero).unwrap().position = Vec3::new(200.0, 200.0, 0.0);
    crate::game::party::membership::join_new_game(&mut w);
    let foe = w.add(ObjectType::Creature, "f", "f", area, Vec3::new(300.0, 200.0, 0.0));
    w.standing_mut(foe).unwrap().allegiance.group = 1;
    w.creature_data_mut(foe).hostility.is_hostile = true;
    w.creature_data_mut(hero).perception.insert(foe);
    // A tracked hostile perceived by the hero must appear only once.
    w.tracking_mut().tracked = vec![foe];
    (w, hero, foe)
}

fn build(w: &World, minimap: bool, dt: f32, shown: &mut HashMap<u32, Option<(f32, f32)>>) -> super::Built {
    update_shared_map_creatures(
        w,
        &batch_map(),
        (PIVOT, 37.0),
        dt,
        1.0,
        if minimap { super::MINIMAP_RADIUS } else { 0.0 },
        shown,
    )
}

/// 0x00610E70-0x00610E81: each call adds its dt to the accumulator as a float sum and stores it, so calls that send
/// nothing gather, and the next send's step is all of them with its own dt.
#[test]
fn update_shared_map_creatures_0x00610d50_each_call_adds_its_dt_to_the_accumulator() {
    let mut sum = 0.0_f32;
    assert_eq!(shared_map_batch_due(&mut sum, 0.02, true), None);
    assert_eq!(sum, 0.02);
    assert_eq!(shared_map_batch_due(&mut sum, 0.03, true), None);
    assert_eq!(sum, 0.02_f32 + 0.03);
    assert_eq!(
        shared_map_batch_due(&mut sum, 0.25, false),
        Some(0.02_f32 + 0.03 + 0.25)
    );
}

/// 0x00610E70-0x00610E97: the Minimap scene's call adds its dt and goes on only at a sum of at least 1/15 s; below
/// it, or with a NaN sum, nothing is sent and the sum is kept.
#[test]
fn update_shared_map_creatures_0x00610d50_minimap_waits_for_its_period_and_keeps_the_sum() {
    let mut sum = 0.0;
    assert_eq!(shared_map_batch_due(&mut sum, 0.05, true), None);
    assert_eq!(sum, 0.05);
    assert_eq!(
        shared_map_batch_due(&mut sum, MINIMAP_PERIOD, true),
        Some(0.05 + MINIMAP_PERIOD)
    );
    assert_eq!(sum, 0.0);
    let mut nan = f32::NAN;
    assert_eq!(shared_map_batch_due(&mut nan, 1.0, true), None);
    assert!(nan.is_nan());
    let mut at = 0.0;
    assert_eq!(shared_map_batch_due(&mut at, 0.066_666_67, true), Some(0.066_666_67));
}

/// 0x00610E94: any scene but the Minimap goes on at every call, whatever the sum: the full map's show with -1 s
/// too.
#[test]
fn update_shared_map_creatures_0x00610d50_the_full_map_goes_on_at_every_call() {
    let mut sum = 0.0;
    assert_eq!(shared_map_batch_due(&mut sum, 0.001, false), Some(0.001));
    assert_eq!(shared_map_batch_due(&mut sum, MAP_ON_SHOW_DT, false), Some(-1.0));
    let mut nan = f32::NAN;
    assert!(shared_map_batch_due(&mut nan, 0.0, false).is_some());
}

/// 0x006114C6: the sum is zeroed after a send whichever scene sent, so a full map's send restarts the minimap's
/// wait.
#[test]
fn update_shared_map_creatures_0x00610d50_a_send_zeroes_the_shared_sum() {
    let mut sum = 0.0;
    assert_eq!(shared_map_batch_due(&mut sum, 0.05, true), None);
    assert!(shared_map_batch_due(&mut sum, MAP_ON_SHOW_DT, false).is_some());
    assert_eq!(sum, 0.0);
    assert_eq!(shared_map_batch_due(&mut sum, 0.05, true), None);
    let mut sum = 0.0;
    assert!(shared_map_batch_due(&mut sum, 0.1, true).is_some());
    assert_eq!(sum, 0.0);
}

/// 0x0061108F: the icons step by +0x158 with this call's dt in it. The full map's show passes -1, a negative step:
/// the icon is drawn at the creature's own place and its followed place is left as it was.
#[test]
fn update_shared_map_creatures_0x00610d50_icons_step_by_the_sum_and_the_shows_minus_one_leaves_them() {
    let (w, _, foe) = batch_world();
    let mut sum = 0.03;
    let step = shared_map_batch_due(&mut sum, MAP_ON_SHOW_DT, false).unwrap();
    assert_eq!(step, 0.03 + MAP_ON_SHOW_DT);
    let mut shown = HashMap::from([(foe, Some((299.0, 200.0)))]);
    let b = build(&w, false, step, &mut shown);
    assert_eq!(&b.positions[3..5], &[300.0, 200.0]);
    assert_eq!(shown[&foe], Some((299.0, 200.0)));
    // A positive step moves the icon from its followed place toward the real one, not onto it.
    let b = build(&w, false, 0.01, &mut shown);
    assert!(b.positions[3] > 299.0 && b.positions[3] < 300.0);
    assert_eq!(shown[&foe], Some((b.positions[3], 200.0)));
}

/// UpdateSharedMapCreatures (0x00610D50) sends the camera first and three floats per element.
/// GetMinimapFlags (0x006A4270) supplies 1 for the hostile and 2 + 8 for the controlled party
/// member. The 0x10 inside bit excludes the minimap's rim and the camera on either scene.
#[test]
fn the_map_batches_send_the_camera_and_creatures_with_scene_specific_rim_flags() {
    let (w, hero, foe) = batch_world();
    for (minimap, x, heading, foe_flags) in [(true, 273.0, 90.0, 1), (false, 300.0, 0.0, 17)] {
        let b = build(&w, minimap, 0.0, &mut HashMap::new());
        assert_eq!(b.ids, [0, foe as i32, hero as i32]);
        assert_eq!(b.positions, [200.0, 200.0, 37.0, x, 200.0, heading, 200.0, 200.0, 0.0]);
        assert_eq!(b.flags, [0, foe_flags, 26]);
    }
}

/// 0x0072F49C-0x0072F4AF: the show builds the full map's batch with -1.0 (0x00AE2E00). The full map is always due,
/// so whatever the minimap had gathered is spent and the sum ends at 0; the step is negative, so each icon is at
/// its creature's own place, inside (no rim on the full map), and its followed place is left as it was.
#[test]
fn gui_map_on_show_0x0072f410_sends_the_full_map_once_with_minus_one() {
    let (w, hero, foe) = batch_world();
    let mut sum = 0.0;
    assert_eq!(shared_map_batch_due(&mut sum, 0.05, true), None);
    let step = shared_map_batch_due(&mut sum, MAP_ON_SHOW_DT, false).expect("the full map is always due");
    assert_eq!(sum, 0.0);
    assert!(step < 0.0);
    let mut shown = HashMap::from([(foe, Some((250.0, 200.0)))]);
    let b = build(&w, false, step, &mut shown);
    assert_eq!(b.ids, [0, foe as i32, hero as i32]);
    assert_eq!(&b.positions[3..6], &[300.0, 200.0, 0.0]);
    assert_eq!(shown[&foe], Some((250.0, 200.0)));
    assert_eq!(b.flags[1], 17);
}

/// `UpdateSharedMapCreatures` (0x00610D50) sends every batch it builds, the minimap's each period: a batch that repeats
/// the last is numbered anew and so sent (a movie made again by a load, told its tokens after its first batch, lays
/// itself out at the next), and a period not yet due builds none.
#[test]
fn update_shared_map_creatures_0x00610d50_sends_each_periods_batch_though_it_repeats_the_last() {
    let same = |_step| Built {
        ids: vec![0, 3],
        positions: vec![171.9, 453.9, -139.5, 171.9, 453.9, 0.0],
        flags: vec![0, 0x10],
        serial: 0,
    };
    let mut batches = SharedMapBatches::default();
    let first = batches.update(MINIMAP_PERIOD, true, same).expect("a period is due");
    let part = MINIMAP_PERIOD * 0.6;
    assert!(batches.update(part, true, same).is_none(), "not yet due");
    let second = batches.update(part, true, same).expect("the next period is due");
    assert_ne!(second.serial, first.serial, "a new batch, sent though it repeats");
    let map = batches
        .update(0.0, false, same)
        .expect("the full map's batch is built when asked");
    assert_ne!(map.serial, second.serial);
}
