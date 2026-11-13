//! The scene camera's contracts, through core's public API. Each test is named for the exe function whose behaviour it holds
//! and cites the instruction that sets it.

use paragon_core::animation::quat::Quat;
use paragon_core::camera::{CameraShake, MANAGER_STEP, SUBSTEP, ease_zoom, lag, substeps};
use paragon_core::camera_rig::{LOOK_AT, LOOK_AT_KEY, Rig, sine_ease_lookup};

/// Math::SineEaseLookup 0x004EDF40: the table entry at trunc(t x 1000) (0x004EDF59 keeps an index of 0 to 1000), a negative one
/// is entry 0 and one above 1000 is entry 1000 (0x004EDF6C), and the end entries are the table's 0 and 1.
#[test]
fn math_sine_ease_lookup_0x004edf40_clamps_the_index() {
    assert_eq!(sine_ease_lookup(0.0), 0.0);
    assert_eq!(sine_ease_lookup(-0.5), 0.0);
    assert_eq!(sine_ease_lookup(0.5), 0.5);
    assert_eq!(sine_ease_lookup(1.0), 1.0);
    assert_eq!(sine_ease_lookup(1.5), 1.0);
    // Entry 1 of the table at 0x00AF16A8 is 0x3625959C (2.46740e-6), within 3e-8 of the closed form.
    assert!((sine_ease_lookup(0.001) - f32::from_bits(0x3625_959c)).abs() < 3e-8);
}

/// Math::SineEaseLookup 0x004EDF40, 0x004EDF4E: `CVTTSS2SI` of a NaN or of a value past the int range is 0x80000000, a negative
/// index, which is entry 0; a large positive t is not entry 1000.
#[test]
fn math_sine_ease_lookup_0x004edf40_int_conversion_overflow_is_entry_zero() {
    assert_eq!(sine_ease_lookup(f32::NAN), 0.0);
    assert_eq!(sine_ease_lookup(3.0e6), 0.0);
    assert_eq!(sine_ease_lookup(-3.0e6), 0.0);
    assert_eq!(sine_ease_lookup(2.0e6), 1.0);
}

/// Math::SineEaseLookup 0x004EDF73: the table's values are within 3e-8 of (1 - cos(pi i / 1000)) / 2 (the closed form core
/// computes; the furthest, entry 572, is 3e-8 away, read at 0x00AF16A8 + 4 x 572).
#[test]
fn math_sine_ease_lookup_0x004edf73_follows_the_cosine_ease() {
    for i in 0..=1000 {
        let closed = ((1.0 - (std::f64::consts::PI * f64::from(i) / 1000.0).cos()) / 2.0) as f32;
        // Past entry 0 the argument is nudged up so the float product of i x 0.001 does not fall below the index.
        let got = sine_ease_lookup((i as f32 + 0.25) / 1000.0);
        assert!((got - closed).abs() < 3e-8, "{i}: {got} {closed}");
    }
}

fn blend(ease: u32, dt: f32) -> f32 {
    let mut rig = Rig::default();
    rig.place = [0.0, 0.0, 0.0, 0.0];
    rig.set_position([1.0, 0.0, 0.0, 0.0], 1.0, ease);
    rig.update_blends(dt);
    rig.place[0]
}

/// CameraRig::UpdatePositionBlend 0x006C2580, 0x006C2663: `Vector3::Lerp` is (1 - t) a + t b in floats, not a + (b - a) t.
#[test]
fn camera_rig_update_position_blend_0x006c2580_lerps_as_vector3_lerp() {
    let mut rig = Rig::default();
    rig.place = [-19.5, 0.0, 0.0, 0.0];
    rig.set_position([-19.75, 0.0, 0.0, 0.0], 1.0, 0);
    // One substep (under 0.015 s), the progress 0.0125 / 1 in floats.
    rig.update_blends(0.0125);
    let t = 0.0125_f32 / 1.0;
    assert_eq!(rig.place[0], (1.0 - t) * -19.5 + t * -19.75);
    assert_eq!(rig.place[0], -19.503_126);
}

/// CameraRig::UpdatePositionBlend 0x006C2580: the ease kind (+0x90) is 1 the sine table at 0x006C25E3, 2 the mean of it and the
/// progress at 0x006C25E8, 3 the second half of it stretched at 0x006C25ED (the jump past it is the linear), and the progress
/// advances only for kinds below 4 (0x006C2599).
#[test]
fn camera_rig_update_position_blend_0x006c2580_eases_by_kind() {
    let t = 0.01_f32;
    assert_eq!(blend(0, t), t);
    assert_eq!(blend(1, t), sine_ease_lookup(t));
    assert_eq!(blend(2, t), t * 0.5 + sine_ease_lookup(t) * 0.5);
    let s = sine_ease_lookup(t * 0.5 + 0.5);
    assert_eq!(blend(3, t), (s - 0.5) + (s - 0.5));
    // A kind of 4 or more never advances: the blend stays at its start.
    assert_eq!(blend(4, t), 0.0);
}

/// CameraRig::UpdatePositionBlend 0x006C25BD: from a progress of 1 the target is the place and the record is over.
#[test]
fn camera_rig_update_position_blend_0x006c2580_ends_on_the_target() {
    let mut rig = Rig::default();
    rig.set_position([3.0, 4.0, 5.0, 0.0], 0.1, 0);
    for _ in 0..3 {
        rig.update_blends(0.1);
    }
    assert_eq!(rig.place, [3.0, 4.0, 5.0, 0.0]);
    assert!(!rig.is_position_blending());
}

fn z_turn(degrees: f32) -> Quat {
    Quat::from_yaw_pitch_roll(degrees, 0.0, 0.0)
}

fn near(a: Quat, b: Quat) -> bool {
    a.dot(b).abs() > 0.999_999
}

/// CameraRig::UpdateLookAt 0x006C3010, 0x006C309E: the rig turns to the object's place plus the record's offset, seen from the
/// blended place (yaw the bearing atan2(-x, y), pitch the elevation, no roll), the record staying (it never finishes).
#[test]
fn camera_rig_update_look_at_0x006c3010_turns_the_rig_to_the_object() {
    let mut rig = Rig::default();
    rig.place = [0.0, 0.0, 0.0, 0.0];
    rig.start_look_at(5, [0.0; 4], None);
    // The object at -x is 90 degrees about z; at +z, pitched 90 degrees.
    rig.update(0.01, &|id| (id == 5).then_some([-10.0, 0.0, 0.0, 0.0]));
    assert!(near(rig.orientation, z_turn(90.0)), "{:?}", rig.orientation);
    rig.update(0.01, &|id| (id == 5).then_some([0.0, 0.0, 10.0, 0.0]));
    assert!(
        near(rig.orientation, Quat::from_yaw_pitch_roll(0.0, 90.0, 0.0)),
        "{:?}",
        rig.orientation
    );
    assert!(rig.has_behaviour(LOOK_AT, LOOK_AT_KEY));
    // The offset is added to the object's place.
    rig.start_look_at(5, [-10.0, 0.0, -10.0, 0.0], None);
    rig.update(0.01, &|id| (id == 5).then_some([0.0, 0.0, 10.0, 0.0]));
    assert!(near(rig.orientation, z_turn(90.0)), "{:?}", rig.orientation);
}

/// CameraRig::UpdateLookAt 0x006C302E: with no object found the record's own focus stands in for its place; the (1, 0, 0) of `normalized`
/// for an aim of no length turns the rig to -90 degrees.
#[test]
fn camera_rig_update_look_at_0x006c3010_without_an_object_uses_the_focus() {
    let mut rig = Rig::default();
    rig.place = [0.0, 0.0, 0.0, 0.0];
    rig.start_look_at(5, [0.0; 4], Some([0.0, -10.0, 0.0, 0.0]));
    rig.update_blends(0.01);
    assert!(near(rig.orientation, z_turn(180.0)), "{:?}", rig.orientation);
    rig.start_look_at(5, [0.0; 4], Some([0.0; 4]));
    rig.update_blends(0.01);
    assert!(near(rig.orientation, z_turn(-90.0)), "{:?}", rig.orientation);
}

/// CameraRig::Update 0x006C4C60, 0x006C4CB2: a frame of dt is 1 + trunc(dt / 0.015) substeps, so a whole multiple of 0.015 has a
/// last one of no length (the float 0.15 is a little over the double 0.15: 11 substeps, the last of 6e-9 s).
#[test]
fn camera_rig_update_0x006c4c60_substep_count_is_one_plus_the_truncated_quotient() {
    assert_eq!(substeps(0.0).count(), 1);
    assert_eq!(substeps(0.01).count(), 1);
    assert_eq!(substeps(0.02).count(), 2);
    assert_eq!(substeps(MANAGER_STEP).count(), 11);
}

/// CameraRig::Update 0x006C4C60, 0x006C4CDB: each substep is 0.015 while that much is left, and the remainder after.
#[test]
fn camera_rig_update_0x006c4c60_substeps_are_fifteen_milliseconds_then_the_remainder() {
    let steps: Vec<f32> = substeps(0.02).collect();
    assert_eq!(steps[0], SUBSTEP);
    assert!((steps[1] - 0.005).abs() < 1e-6, "{steps:?}");
    let last = substeps(MANAGER_STEP).last().unwrap();
    assert!(last.abs() < 1e-6, "{last}");
}

/// CameraRig::Update 0x006C4C60: the orbit's lag takes the same substeps, v += (60 rate - 20 v) h then the angle by v h, so at
/// dt = 0.02 it is 0.015 then 0.005, not 0.01 twice.
#[test]
fn camera_rig_update_0x006c4c60_the_orbit_lag_runs_in_the_substeps() {
    let mut speed = 0.0;
    let moved = lag(&mut speed, 1.0, 0.02);
    let (mut v, mut m) = (0.0_f32, 0.0_f32);
    for h in [SUBSTEP, 0.005] {
        v += (60.0 * 1.0 - 20.0 * v) * h;
        m += v * h;
    }
    assert!(
        (speed - v).abs() < 1e-6 && (moved - m).abs() < 1e-7,
        "{speed} {v} {moved} {m}"
    );
}

/// CameraRig::Update 0x006C4C60: the zoom's ease takes the same substeps and ends on the goal.
#[test]
fn camera_rig_update_0x006c4c60_the_zoom_ease_runs_in_the_substeps() {
    let (mut zoom, mut speed) = (0.0_f32, 0.0_f32);
    ease_zoom(&mut zoom, &mut speed, 1.0, 0.02);
    let (mut z, mut v) = (0.0_f32, 0.0_f32);
    for h in [SUBSTEP, 0.005] {
        let d = (1.0 - z) / 2.0;
        v = (v + 20.0 * d * h).min(2.0);
        z += (v * h).min(d) * 2.0;
    }
    assert!(
        (zoom - z).abs() < 1e-6 && (speed - v).abs() < 1e-6,
        "{zoom} {z} {speed} {v}"
    );
}

/// CameraRig::Update 0x006C4C60, 0x006C4C80, 0x006C4C82, 0x006C4E90: the shake is stepped last with the frame's time capped at
/// 0.15 s (a longer step is the cap, a shorter one is kept): a frame of 5 s moves it no further than one of 0.15 s.
#[test]
fn camera_rig_update_0x006c4c60_the_shake_is_stepped_with_the_capped_time() {
    let run = |dt: f32| {
        let mut shake = CameraShake::default();
        assert!(shake.start([3.0, 2.0], [1.0, 1.0], 1.0));
        shake.update(dt);
        shake.update(dt);
        shake.offset()
    };
    assert_eq!(run(5.0), run(MANAGER_STEP));
    assert_ne!(run(0.05), run(MANAGER_STEP));
}

/// CameraRig::Update 0x006C4C60, 0x006C4CB6, 0x006C4CF4, 0x006C4D04, 0x006C4D0C, 0x006C4D18, 0x006C4D37, 0x006C4D39: a frame
/// with no records, or whose records are of a kind with no updater (above 5), runs its substeps and changes nothing; the kinds
/// with one (0 the position blend, 1 the rotation blend, 3 the look-at, 5 the scalar blend) are each run on their record.
#[test]
fn camera_rig_update_0x006c4c60_dispatches_each_record_by_its_kind() {
    let mut rig = Rig::default();
    rig.update_blends(0.0);
    assert!(rig.behaviours().is_empty());
    // A kind with no updater stays and does nothing.
    rig.add_behaviour(6, 9);
    rig.update_blends(0.1);
    assert_eq!(rig.behaviours().len(), 1);
    rig.release_all_behaviours();
    rig.set_position([1.0, 0.0, 0.0, 0.0], 1.0, 0);
    rig.set_orientation(z_turn(90.0), 1.0, true);
    rig.set_fov(30.0, 1.0, 0);
    rig.start_look_at(5, [0.0; 4], Some([0.0, 10.0, 0.0, 0.0]));
    assert_eq!(rig.behaviours().len(), 4);
    rig.update_blends(0.1);
    assert!(rig.place[0] > 0.0 && rig.fov > 0.0 && rig.fov < 30.0);
    assert!(!near(rig.orientation, Quat::IDENTITY));
    assert!(rig.is_position_blending());
}

/// CameraRig::Update 0x006C4C60, 0x006C4DB3, 0x006C4DF1: a record whose updater answers true is removed and the substeps go on
/// over the rest: a blend that ends in the frame's first substep is gone, and the others still ran every substep.
#[test]
fn camera_rig_update_0x006c4c60_removes_a_finished_record_and_goes_on() {
    let mut rig = Rig::default();
    rig.set_position([1.0, 0.0, 0.0, 0.0], 0.001, 0);
    rig.set_fov(30.0, 1.0, 0);
    rig.update_blends(0.1);
    assert!(!rig.is_position_blending());
    assert_eq!(rig.place[0], 1.0);
    // The field of view's blend ran all seven substeps, which sum to 0.1 s: a tenth of the way.
    assert!((rig.fov - 3.0).abs() < 1e-4, "{}", rig.fov);
}

/// CameraRig::Update 0x006C4C60, 0x006C4E02, 0x006C4E09: the collision modes (1 the pull-in, 3 the tactical test) are the explore
/// camera's (camera.rs, `Camera::pull_in`), which this rig does not run; with neither the final place is the blended place.
#[test]
fn camera_rig_update_0x006c4c60_the_final_place_is_the_blended_place_without_a_pull() {
    let mut rig = Rig::default();
    rig.set_position([1.0, 2.0, 3.0, 0.0], 1.0, 0);
    rig.update_blends(0.05);
    assert_eq!(rig.place, rig.blended);
}

/// CameraRig::UpdateLookAt 0x006C3010, 0x006C3027, 0x006C302E: the look-at finds its object in the world as `FindObject` 0x006C2850
/// does (an object, not an area or the module) and aims at its place; an id the world has no object for aims at the focus.
#[test]
fn camera_rig_update_look_at_0x006c3010_aims_at_an_object_of_the_world() {
    use paragon_core::{ObjectType, World};
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "area", "", 0, [0.0; 3]);
    let object = world.add(ObjectType::Placeable, "plc", "plc_x", area, [-10.0, 0.0, 0.0]);
    let mut rig = Rig::default();
    rig.start_look_at(object, [0.0; 4], Some([0.0, 10.0, 0.0, 0.0]));
    rig.update_in_world(0.01, &world);
    assert!(near(rig.orientation, z_turn(90.0)), "{:?}", rig.orientation);
    // An area is not an object: the focus (+y, bearing 0) is aimed at.
    rig.start_look_at(area, [0.0; 4], Some([0.0, 10.0, 0.0, 0.0]));
    rig.update_in_world(0.01, &world);
    assert!(near(rig.orientation, z_turn(0.0)), "{:?}", rig.orientation);
}

/// A scene that records what the pull-in sweeps and answers no hit.
struct Recorder(std::cell::RefCell<Vec<(f32, u32)>>);

impl paragon_core::camera::Sweeps for Recorder {
    fn camera_sweep(&self, _: [f32; 3], _: [f32; 3], radius: f32, mask: u32) -> Option<[f32; 3]> {
        self.0.borrow_mut().push((radius, mask));
        None
    }
    fn ray_clear(&self, _: [f32; 3], _: [f32; 3], _: u32) -> bool {
        true
    }
    fn sphere_clear(&self, _: [f32; 3], _: f32, _: u32) -> bool {
        true
    }
}

/// 0x006C3710: the pull-in sweeps a capsule of radius 0.25 under mask 0x1024 (placeables, statics, trees); no hit skips the
/// pull (0x006C377B), so the camera stays at the orbit's place, as in a level whose scene holds no placeable in the way. With
/// no scene at all the camera is likewise left at the orbit's place: nothing else (walk grid, terrain) is swept.
#[test]
fn camera_rig_pull_in_0x006c3710_sweeps_0x1024_and_no_hit_leaves_the_orbit_place() {
    use paragon_core::camera::Camera;
    let (pivot, raw) = ([0.0, 0.0, 1.8], [0.0, 3.0, 1.8]);
    let mut camera = Camera {
        zoom: 1.0,
        ..Camera::default()
    };
    let scene = Recorder(Default::default());
    assert_eq!(camera.pull_in(Some(&scene), raw, pivot, 1.0 / 30.0), raw);
    assert_eq!(scene.0.borrow().first(), Some(&(0.25, 0x1024)));
    assert_eq!(camera.pull_in(None, raw, pivot, 1.0 / 30.0), raw);
}

/// CameraControllerExplore::PartyInView 0x00770230: each creature (the controlled one and every member) is pushed along the way
/// from the trial focus to the last by its own radius, vslot 0x9C (`CCCreature::PersonalSpace` 0x006A21A0, PerSpace) plus the
/// margin (0x00770294, 0x00770310 call the slot per creature), so a wide creature is pushed off the screen and a narrow one not.
#[test]
fn camera_controller_explore_party_in_view_0x00770230_pushes_each_by_its_own_personal_space() {
    use paragon_core::camera::{AREA_NEAR, FAR_RADIUS, FOV_TACTICAL, TACTICAL_HEIGHT, TACTICAL_PITCH, View};
    /// Fixture: a place far off the screen, for the controlled creature.
    const OFF_SCREEN: [f32; 3] = [0.0, -500.0, 0.0];
    /// Fixture: the window's size.
    const WINDOW: [f32; 2] = [1600.0, 900.0];
    /// Fixture: a narrow creature's PerSpace.
    const NARROW: f32 = 0.35;
    /// Fixture: a creature wide enough to be pushed off any screen.
    const WIDE: f32 = 1000.0;
    /// Fixture: the last focus, one metre from the trial.
    const LAST: [f32; 2] = [0.0, 1.0];
    let view = |space: f32| View {
        // The controlled creature far off the screen, so that only the member can be seen.
        at: OFF_SCREEN,
        height: TACTICAL_HEIGHT,
        radius: FAR_RADIUS,
        pitch: TACTICAL_PITCH.to_radians(),
        yaw: 0.0,
        fov: FOV_TACTICAL.to_radians(),
        near: AREA_NEAR,
        size: WINDOW,
        focus_z: 0.0,
        space,
    };
    let member = [([0.0; 3], false)];
    let seen = |space: f32| view(NARROW).party_in_view(LAST, Some([0.0; 2]), &member, &[space]);
    assert!(seen(NARROW));
    assert!(!seen(WIDE));
}

/// CameraControllerExplore::ResetBehind 0x00770FF0 (with `OnTargetChanged` 0x007709B0 for a first creature): neither writes the
/// focus ease's flag +0x188 or the height ramp's +0x1AC, so an ease that runs goes on through a reset.
#[test]
fn camera_controller_explore_reset_behind_0x00770ff0_leaves_a_running_ease() {
    use paragon_core::camera::Camera;
    /// Fixture: a focus ease under way (from, time done, length).
    const EASE: ([f32; 3], f32, f32) = ([1.0, 2.0, 3.0], 0.1, 0.5);
    /// Fixture: a height ramp under way (from, time done, length).
    const RAMP: (f32, f32, f32) = (1.8, 0.1, 0.5);
    /// Fixture: the creature's height.
    const TALL: f32 = 1.75;
    let mut camera = Camera {
        easing: Some(EASE),
        height_ramp: Some(RAMP),
        ..Camera::default()
    };
    camera.target_entered(0.0, TALL);
    assert_eq!(camera.easing, Some(EASE));
    assert_eq!(camera.height_ramp, Some(RAMP));
}
