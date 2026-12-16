use super::*;
use crate::math::Vec3;
use crate::world::state::object::ObjectType;

/// 0x0060BE08-0x0060BE10: unless 0 < radius (0, below 0, NaN: the full map passes 0), the place stays, inside,
/// heading 0.
#[test]
fn no_radius_keeps_everything_where_it_is_and_inside() {
    for radius in [0.0, -73.0, f32::NAN] {
        assert_eq!(
            clamp_to_map_radius((900.0, 30.0), (0.0, 0.0), 7.0, radius),
            ((900.0, 30.0, 0.0), true)
        );
    }
}

/// 0x0060BE97-0x0060BEA8: a scaled distance under the radius plus 5 keeps the place, inside, heading 0.
#[test]
fn a_creature_within_the_radius_and_its_margin_is_where_it_is() {
    // 10 map pixels at 7 screen pixels each is 70, under 73 + 5.
    assert_eq!(
        clamp_to_map_radius((10.0, 0.0), (0.0, 0.0), 7.0, MINIMAP_RADIUS),
        ((10.0, 0.0, 0.0), true)
    );
    assert_eq!(
        clamp_to_map_radius((77.9, 0.0), (0.0, 0.0), 1.0, MINIMAP_RADIUS),
        ((77.9, 0.0, 0.0), true)
    );
    // Under the margin, past the radius itself: still inside.
    assert!(clamp_to_map_radius((13.0, 17.0), (10.0, 10.0), 10.0, MINIMAP_RADIUS).1);
}

/// TEST AH,0x41 at 0x0060BEA3: radius + 5 equal to the distance clamps.
#[test]
fn a_distance_of_exactly_the_radius_plus_five_is_clamped() {
    let ((x, y, heading), inside) = clamp_to_map_radius((78.0, 0.0), (0.0, 0.0), 1.0, 73.0);
    assert!(!inside);
    assert_eq!((x, y), (73.0, 0.0));
    assert!((heading - 90.0).abs() < 1e-3);
}

/// 0x0060BE9D: radius + 5 is not rounded to a float before the compare. 2^24 + 5 as a float is 2^24 + 4, the
/// distance; the exe compares 2^24 + 5 and keeps the place inside.
#[test]
fn the_radius_plus_five_is_compared_unrounded() {
    let p = (16_777_220.0, 0.0);
    assert_eq!(
        clamp_to_map_radius(p, (0.0, 0.0), 1.0, 16_777_216.0),
        ((p.0, p.1, 0.0), true)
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
    assert!(x.abs() < 1e-6 && (y - 20.0 * 73.0 / 140.0).abs() < 1e-5);
}

/// 0x0060BEE0-0x0060BF13: the heading is atan2(dy, dx) times the degrees factor (0x00B02CC8) plus 90 (0x00B02CC0).
#[test]
fn a_clamped_places_heading_is_its_angle_in_degrees_plus_ninety() {
    let heading = |p| clamp_to_map_radius(p, (0.0, 0.0), 1.0, MINIMAP_RADIUS).0.2;
    assert!((heading((200.0, 0.0)) - 90.0).abs() < 1e-3);
    assert!((heading((0.0, 200.0)) - 180.0).abs() < 1e-3);
    assert!((heading((-200.0, 0.0)) - 270.0).abs() < 1e-3);
    assert!(heading((0.0, -200.0)).abs() < 1e-3);
    // The factor is the double at 0x00B02CC8, 180 over the float pi, each step rounded to a float.
    assert_eq!(MAP_RIM_DEGREES_PER_RADIAN.to_bits(), 0x404C_A5DC_0D03_CF26);
    let angle = std::f32::consts::FRAC_PI_4;
    let expected = ((f64::from(angle) * MAP_RIM_DEGREES_PER_RADIAN) as f32 as f64 + MAP_RIM_HEADING_TURN) as f32;
    assert_eq!(heading((200.0, 200.0)), expected);
}

/// SUBPS 0x0060BE4B and the float stores at 0x0060BE71-0x0060BE8C: the distance is taken from float differences.
/// x - cx = 2^24 + 3 is the float 2^24 + 4, so the distance is 2^24 + 4, which a radius of 2^24 - 1 plus 5 reaches:
/// clamped. The rim's own x - cx (0x0060BEB6) is unrounded: 16777215 * (2^24 + 3) / (2^24 + 4) - 1 is the
/// float 16777213.
#[test]
fn the_distance_is_taken_from_float_differences() {
    let ((x, y, heading), inside) = clamp_to_map_radius((16_777_218.0, 0.0), (-1.0, 0.0), 1.0, 16_777_215.0);
    assert!(!inside);
    assert_eq!((x, y), (16_777_213.0, 0.0));
    assert!((heading - 90.0).abs() < 1e-3);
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

/// The sum is the GUI system's, not the movie's: a minimap made again after a load (its own clock back at zero
/// after minutes of play) is sent the batch within 1/15 s, as the first one was. With the send's time taken against
/// the new movie's clock, it waited as long as the old movie had run, the disc black meanwhile.
#[test]
fn a_minimap_made_again_is_sent_the_batch_within_the_period() {
    let mut since = 0.0;
    for _ in 0..(300.0 / FRAME) as usize {
        shared_map_batch_due(&mut since, FRAME, true);
    }
    let first = (1..=8).find(|_| shared_map_batch_due(&mut since, FRAME, true).is_some());
    assert!(first.is_some_and(|n| n as f32 * FRAME <= MINIMAP_PERIOD + FRAME));
}

/// 0x006A948B-0x006A9494 and 0x006A95B3: a negative or NaN dt answers the real place and leaves the stored one as
/// it was.
#[test]
fn a_negative_or_nan_dt_gives_the_real_place_and_keeps_the_stored_one() {
    for dt in [-1.0, f32::NAN] {
        let mut shown = Some((1.0, 0.0));
        assert_eq!(update_map_icon_position(&mut shown, (3.0, 0.0), dt, false), (3.0, 0.0));
        assert_eq!(shown, Some((1.0, 0.0)));
    }
}

/// TEST AH,0x41 at 0x006A9491: dt 0 is not the negative path. The share is 0 and the icon stays; with the icon
/// already there, 0/0 is NaN and is taken as 0 (0x006A9574), so the place stays a number.
#[test]
fn a_zero_dt_keeps_the_icon_where_it_is() {
    let mut shown = Some((1.0, 0.0));
    assert_eq!(update_map_icon_position(&mut shown, (2.0, 0.0), 0.0, false), (1.0, 0.0));
    assert_eq!(shown, Some((1.0, 0.0)));
    let mut shown = Some((2.0, 0.0));
    assert_eq!(update_map_icon_position(&mut shown, (2.0, 0.0), 0.0, false), (2.0, 0.0));
    assert_eq!(shown, Some((2.0, 0.0)));
}

/// 0x006A94F8-0x006A9510: more than 10 m away the icon snaps to the real place, and that is stored.
#[test]
fn an_icon_past_ten_metres_snaps_and_stores_the_place() {
    let mut shown = Some((0.0, 0.0));
    assert_eq!(
        update_map_icon_position(&mut shown, (MAP_ICON_SNAP_DISTANCE, 0.5), 0.01, false),
        (MAP_ICON_SNAP_DISTANCE, 0.5)
    );
    assert_eq!(shown, Some((MAP_ICON_SNAP_DISTANCE, 0.5)));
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
        ("exactly ten metres does not snap", false, MAP_ICON_SNAP_DISTANCE, 1.0),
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
    let (from, to) = ((1000.1f32, 0.0f32), (1003.3f32, 0.0f32));
    let mut shown = Some(from);
    let got = update_map_icon_position(&mut shown, to, 0.1, true);
    let d = ((f64::from(from.0 - to.0)).powi(2) as f32).sqrt();
    let t = (f64::from(MAP_ICON_PAUSED_SPEED) * f64::from(0.1f32) / f64::from(d)) as f32;
    let want = Vec3::new(from.0, from.1, 0.0).lerp(Vec3::new(to.0, to.1, 0.0), t);
    assert_eq!(got, (want.x, want.y));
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
    w.party_state_mut().selection.put(&[hero]);
    let foe = w.add(ObjectType::Creature, "f", "f", area, Vec3::new(300.0, 200.0, 0.0));
    w.standing_mut(foe).unwrap().allegiance.group = 1;
    w.creature_data_mut(hero).perception.insert(foe);
    // Tracked too, so it is listed whether or not the default world counts the hero a member.
    w.tracking_mut().tracked = vec![foe];
    (w, hero, foe)
}

fn build(w: &World, minimap: bool, dt: f32, shown: &mut HashMap<u32, Option<(f32, f32)>>) -> super::Built {
    update_shared_map_creatures(w, &batch_map(), (PIVOT, 37.0), dt, 1.0, minimap, shown)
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
    assert_eq!(
        shared_map_batch_due(&mut at, MINIMAP_PERIOD, true),
        Some(MINIMAP_PERIOD)
    );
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

/// 0x00610F29-0x00611022: element 0 is the camera: id 0, flags 0 (no inside flag), the pivot's map place and the
/// orientation given, on either scene.
#[test]
fn update_shared_map_creatures_0x00610d50_element_zero_is_the_camera() {
    let (w, _, _) = batch_world();
    for minimap in [true, false] {
        let b = build(&w, minimap, 0.0, &mut HashMap::new());
        assert_eq!(b.ids[0], 0);
        assert_eq!(b.flags[0], 0);
        assert_eq!(&b.positions[..3], &[200.0, 200.0, 37.0]);
    }
}

/// 0x006110BB-0x0061110A: the Minimap scene clamps with radius 73, so a creature 100 pixels out is put on the rim
/// with its arrow's heading; any other scene passes 0, so the same creature stays where it is with turn 0.
#[test]
fn update_shared_map_creatures_0x00610d50_only_the_minimap_puts_creatures_on_its_rim() {
    let (w, _, _) = batch_world();
    let mini = build(&w, true, 0.0, &mut HashMap::new());
    let ((rx, ry, heading), inside) = clamp_to_map_radius((300.0, 200.0), PIVOT, 1.0, MINIMAP_RADIUS);
    assert!(!inside);
    assert_eq!(&mini.positions[3..6], &[rx, ry, heading]);
    assert_eq!(rx, 200.0 + MINIMAP_RADIUS);
    assert!((heading - 90.0).abs() < 1e-4);
    let full = build(&w, false, 0.0, &mut HashMap::new());
    assert_eq!(&full.positions[3..6], &[300.0, 200.0, 0.0]);
}

/// 0x00611201-0x00611234: a creature's flags are `GetMinimapFlags`, plus 0x10 when it is inside the rim: the
/// hostile on the minimap's rim gets none, on the full map it does, and the hero at the pivot gets it on both.
#[test]
fn update_shared_map_creatures_0x00610d50_flags_add_the_inside_bit_inside_the_rim() {
    let (w, hero, foe) = batch_world();
    let (foe_flags, hero_flags) = (
        crate::world::creature::minimap::get_minimap_flags(&w, foe, hero),
        crate::world::creature::minimap::get_minimap_flags(&w, hero, hero),
    );
    let mini = build(&w, true, 0.0, &mut HashMap::new());
    assert_eq!(mini.ids[1..], [foe as i32, hero as i32]);
    assert_eq!(mini.flags[1..], [foe_flags, hero_flags + MINIMAP_INSIDE]);
    let full = build(&w, false, 0.0, &mut HashMap::new());
    assert_eq!(
        full.flags[1..],
        [foe_flags + MINIMAP_INSIDE, hero_flags + MINIMAP_INSIDE]
    );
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
    assert_eq!(
        b.flags[1],
        crate::world::creature::minimap::get_minimap_flags(&w, foe, hero) + MINIMAP_INSIDE
    );
}

/// 0x0072F4C4: the show sets each pinned object's `MapNoteVisible` from the explored cells
/// (`UpdateMapNoteVisibility` 0x007C9E30): a note by an explored cell is visible, one far from any is not, and a
/// plot destination with PlotAssist above [`PLOT_ASSIST_DESTINATIONS_SHOWN`] is visible without the test.
#[test]
fn gui_map_on_show_0x0072f410_updates_the_notes_visibility_from_the_explored_cells() {
    use crate::gui::panels::fog::{Grid, PLOT_ASSIST_DESTINATIONS_SHOWN};
    let (mut w, hero, _) = batch_world();
    let area = w.place(hero).unwrap().area;
    let near = w.add(ObjectType::Waypoint, "n", "n", area, Vec3::new(100.0, 100.0, 0.0));
    let far = w.add(ObjectType::Waypoint, "f", "f", area, Vec3::new(380.0, 380.0, 0.0));
    let mut grid = Grid::new(0.0, 0.0, 400.0, 400.0);
    grid.mark_position(100.0, 100.0);
    let v = grid.update_map_note_visibility(&w, &[near, far], &[], &[], PLOT_ASSIST_DESTINATIONS_SHOWN);
    assert!(v[&near]);
    assert!(!v[&far]);
    let v = grid.update_map_note_visibility(&w, &[], &[], &[far], PLOT_ASSIST_DESTINATIONS_SHOWN + 1);
    assert!(v[&far]);
}

/// 0x006112B2: one element per listed creature plus the camera, three floats each, in the list's order.
#[test]
fn update_shared_map_creatures_0x00610d50_one_element_per_creature_and_the_camera() {
    let (w, hero, foe) = batch_world();
    let b = build(&w, true, 0.0, &mut HashMap::new());
    assert_eq!(b.ids, [0, foe as i32, hero as i32]);
    assert_eq!(b.flags.len(), b.ids.len());
    assert_eq!(b.positions.len(), 3 * b.ids.len());
    assert_eq!(&b.positions[6..8], &[200.0, 200.0]);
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
    assert_eq!(
        (&second.ids, &second.positions, &second.flags),
        (&first.ids, &first.positions, &first.flags),
        "the hero stood still"
    );
    assert_ne!(second.serial, first.serial, "a new batch, sent though it repeats");
    let map = batches
        .update(0.0, false, same)
        .expect("the full map's batch is built when asked");
    assert_ne!(map.serial, second.serial);
}
