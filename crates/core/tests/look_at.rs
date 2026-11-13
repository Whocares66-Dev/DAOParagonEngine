//! The look-at's contracts, through core's public API. Each test is named for the exe function whose behaviour it holds.

use paragon_core::angle::{elevation, normalized, to_angle};
use paragon_core::animation::look_at::{
    Aim, AimInfo, Globals, Mode, ModelPose, PartConfig, Parts, attack_slot, clamp_degrees, eyes_of,
    model_eye_placement, model_eye_rotation, model_level_at_most_2_or_null, object_eye_placement, pick,
};
use paragon_core::animation::quat::Quat;
use paragon_core::{Flying, OBJECT_INVALID, ObjectType, Projectile, World, current_area};

fn pose(ids: &[i32]) -> ModelPose {
    ModelPose {
        hooks: ids.iter().map(|&i| (i, [i as f32, 0.0, 1.7], Quat::IDENTITY)).collect(),
        turn: Quat::IDENTITY,
    }
}

/// Lod::IsModelLevelAtMost2OrNull 0x007C4970: a far-LOD creature (level above 2) skips the look-at; no object and a model not made
/// run it.
#[test]
fn lod_is_model_level_at_most_2_or_null_0x007c4970() {
    assert!(model_level_at_most_2_or_null(None));
    assert!(model_level_at_most_2_or_null(Some(-1)));
    assert!(model_level_at_most_2_or_null(Some(2)));
    assert!(!model_level_at_most_2_or_null(Some(3)));
}

/// LookAt::RecomputeTargetRotation 0x006CA250: the reference is on the left of the aim; a target on the eyes aims along (1, 0, 0).
#[test]
fn look_at_recompute_target_rotation_0x006ca250_takes_the_reference_on_the_left() {
    let reference = Quat::from_yaw_pitch_roll(40.0, 25.0, 10.0);
    let mut aim = Aim::default();
    aim.mode = Mode::Automatic;
    aim.set_eye_placement(Some([0.0; 3]), Some(reference), Some(Quat::IDENTITY));
    aim.set_target_position(Some([0.0, 5.0, 2.0]));
    let d = normalized([0.0, 5.0, 2.0]);
    let wanted = (reference.conjugate() * Quat::from_yaw_pitch_roll(to_angle(d), elevation(d), 0.0)).normalize();
    let wrong = (Quat::from_yaw_pitch_roll(to_angle(d), elevation(d), 0.0) * reference.conjugate()).normalize();
    let got = aim.recompute_target_rotation();
    let (yaw, _, _) = got.to_euler_zxy();
    let (wanted_yaw, _, _) = wanted.to_euler_zxy();
    let (wrong_yaw, _, _) = wrong.to_euler_zxy();
    assert!((yaw - wanted_yaw).abs() < (yaw - wrong_yaw).abs());
}

/// LookAt::RecomputeTargetRotation 0x006CA250: a target within a millimetre of the eyes is aimed at along (1, 0, 0), yaw -90.
#[test]
fn look_at_recompute_target_rotation_0x006ca250_aims_along_unit_x_at_the_eyes() {
    let mut aim = Aim::default();
    aim.mode = Mode::Automatic;
    aim.set_target_position(Some([0.0; 3]));
    let (yaw, pitch, _) = aim.recompute_target_rotation().to_euler_zxy();
    assert!((yaw + std::f32::consts::FRAC_PI_2).abs() < 1e-5 && pitch.abs() < 1e-5);
}

/// LookAt::RecomputeTargetRotation 0x006CA250: the yaw and pitch are held to [-90, 90] degrees, a NaN being -90 (0x006CA343).
#[test]
fn look_at_recompute_target_rotation_0x006ca250_holds_the_angles_to_ninety() {
    assert_eq!(clamp_degrees(f32::NAN), -90.0);
    assert_eq!(clamp_degrees(-95.0), -90.0);
    assert_eq!(clamp_degrees(95.0), 90.0);
    assert_eq!(clamp_degrees(12.0), 12.0);
}

/// LookAt::GetModelEyePlacement 0x006CA450: the eyes are hook 5, else 6, else 1; the hook `aimInfo` names is tried first; its point
/// beats any model (0x006CA46C).
#[test]
fn look_at_get_model_eye_placement_0x006ca450_tries_the_hooks_in_order() {
    let at = |p: &ModelPose, aim: Option<&AimInfo>| model_eye_placement(Some(p), None, aim).map(|e| e.position);
    assert_eq!(at(&pose(&[1, 6, 5]), None), Some([5.0, 0.0, 1.7]));
    assert_eq!(at(&pose(&[1, 6]), None), Some([6.0, 0.0, 1.7]));
    assert_eq!(at(&pose(&[2]), None), None);
    let named = AimInfo { hook: 6, point: None };
    assert_eq!(at(&pose(&[1, 6, 5]), Some(&named)), Some([6.0, 0.0, 1.7]));
    let point = AimInfo {
        hook: 6,
        point: Some([3.0; 3]),
    };
    assert_eq!(at(&pose(&[1, 6, 5]), Some(&point)), Some([3.0; 3]));
    assert_eq!(
        model_eye_placement(None, None, Some(&point)).map(|e| e.position),
        Some([3.0; 3])
    );
}

/// LookAt::GetModelEyePlacement 0x006CA450: from hook 5, with the body part off, the eye offset is
/// conj(model) * ((hook * s_modelEyeRotation) * conj(head)); from another hook, none.
#[test]
fn look_at_get_model_eye_placement_0x006ca450_turns_the_offset_through_the_models_rotation() {
    let model = Quat::from_yaw_pitch_roll(30.0, 0.0, 0.0);
    let hook = Quat::from_yaw_pitch_roll(10.0, 20.0, 5.0);
    let posed = |id: i32| ModelPose {
        hooks: vec![(id, [1.0, 2.0, 3.0], hook)],
        turn: model,
    };
    let parts = Parts::new(PartConfig::shipped(), [Some(6.0), Some(6.0), None]);
    let head = parts.head.current();
    let got = model_eye_placement(Some(&posed(5)), Some(&parts), None).unwrap();
    assert_eq!(got.rotation, Some(model));
    assert_eq!(
        got.up,
        Some(model.conjugate() * ((hook * model_eye_rotation()) * head.conjugate()))
    );
    assert_eq!(
        model_eye_placement(Some(&posed(6)), Some(&parts), None).unwrap().up,
        Some(Quat::IDENTITY)
    );
    assert_eq!(model_eye_rotation(), Quat::from_yaw_pitch_roll(-180.0, 0.0, -90.0));
}

/// LookAt::GetObjectEyePlacement 0x006CABF0: with no model placement, the object's own place and the orientation of its facing,
/// pitch included.
#[test]
fn look_at_get_object_eye_placement_0x006cabf0_falls_back_to_the_facing() {
    let tilted = normalized([0.0, 1.0, 1.0]);
    let eyes = object_eye_placement(None, [4.0, 5.0, 6.0], tilted, None, None);
    assert_eq!(eyes.position, [4.0, 5.0, 6.0]);
    assert_eq!(
        eyes.rotation,
        Some(Quat::from_yaw_pitch_roll(0.0, elevation(tilted), 0.0))
    );
    assert_eq!(eyes.up, Some(Quat::IDENTITY));
}

/// LookAt::FillAttackTargetSlot 0x006CACD0: a loaded projectile with a target (even one gone from the world, 0x006CAD05 tests only -1)
/// fills the slot with it and its hook; one with none, the creature itself and the projectile's point.
#[test]
fn look_at_fill_attack_target_slot_0x006cacd0() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), [0.0; 3]);
    let archer = world.add(ObjectType::Creature, "archer", "", area, [0.0; 3]);
    let foe = world.add(ObjectType::Creature, "foe", "", area, [5.0, 0.0, 0.0]);
    assert_eq!(attack_slot(&world, archer).slot, None);
    world.get_mut(archer).unwrap().creature.attack_target = Some(foe);
    assert_eq!(attack_slot(&world, archer).slot, Some(foe));
    let arrow = world.add(ObjectType::Projectile, "", "", OBJECT_INVALID, [0.0; 3]);
    let shot = |target| Projectile {
        kind: 1,
        point: [7.0, 7.0, 1.0],
        target,
        crust: 0,
        hook: 6,
        wide_angle: false,
        event_target: OBJECT_INVALID,
        owner: OBJECT_INVALID,
        base_item: 0,
        launched: false,
        impact: None,
        flight: None,
        flying: Flying::new([0.0; 3]),
        hits: Vec::new(),
        last: 0.0,
        landed: false,
        marked_for_removal: false,
    };
    world.get_mut(arrow).unwrap().projectile = Some(shot(OBJECT_INVALID));
    world
        .get_mut(archer)
        .unwrap()
        .creature
        .loaded
        .on_anim_event_projectile_load(arrow);
    let point = attack_slot(&world, archer);
    assert_eq!((point.slot, point.aim.point), (Some(archer), Some([7.0, 7.0, 1.0])));
    world.get_mut(arrow).unwrap().projectile = Some(shot(foe));
    let object = attack_slot(&world, archer);
    assert_eq!((object.slot, object.aim.hook, object.aim.point), (Some(foe), 6, None));
    world.get_mut(arrow).unwrap().projectile = Some(shot(4_000));
    assert_eq!(attack_slot(&world, archer).slot, Some(4_000));
    assert_eq!(eyes_of(&world, foe, None), Some([5.0, 0.0, 0.0]));
}

/// LookAt::Update 0x006CAD80: a candidate is chosen when under its squared limit and in front: the dot of the forward and the unit
/// direction above 0 (0x006CB0A8), a direction under a millimetre being (1, 0, 0).
#[test]
fn look_at_update_0x006cad80_picks_the_first_candidate_in_front_and_in_range() {
    let eye = [0.0, 0.0, 1.6];
    let ahead = [0.0, 1.0, 0.0];
    let limits = Globals::shipped().slot_limits();
    let found = pick(
        eye,
        ahead,
        [None, Some([0.0, -2.0, 1.6]), None, Some([0.0, 3.0, 1.6])],
        limits,
    );
    assert_eq!(found, Some([0.0, 3.0, 1.6]));
    assert!(pick(eye, ahead, [None, None, None, Some([0.0, 6.0, 1.6])], limits).is_none());
    assert!(
        pick(eye, ahead, [Some([-3.0, 0.0, 1.6]), None, None, None], limits).is_none(),
        "dot 0 is not in front"
    );
    assert!(pick(eye, [1.0, 0.0, 0.0], [Some(eye), None, None, None], limits).is_some());
}

/// LookAt::Update 0x006CAD80: the forward the candidates are tested against is (0, 1, 0) turned by orientation * eye offset; a kept
/// offset is none there.
#[test]
fn look_at_update_0x006cad80_forwards_orientation_times_offset() {
    let mut aim = Aim::default();
    let orientation = Quat::from_yaw_pitch_roll(90.0, 0.0, 0.0);
    let offset = Quat::from_yaw_pitch_roll(0.0, 90.0, 0.0);
    assert_eq!(
        aim.place([0.0; 3], orientation, offset),
        (orientation * offset).rotate([0.0, 1.0, 0.0])
    );
    aim.hold_clear_offset();
    assert_eq!(
        aim.place([0.0; 3], orientation, offset),
        orientation.rotate([0.0, 1.0, 0.0])
    );
}

/// CCModule::CurrentArea 0x005FE470: the switched-to character stage first, else the controlled creature's area.
#[test]
fn ccmodule_current_area_0x005fe470_answers_the_stage_while_it_is_switched_to() {
    let mut world = World::default();
    let hero = world.hero();
    let area = world.get(hero).unwrap().area;
    assert_eq!(current_area(&world), Some(area));
    let stage = world.add(ObjectType::Area, "char_stage", "char_stage", 0, [0.0; 3]);
    world.stage_area = Some(stage);
    assert_eq!(current_area(&world), Some(stage));
    world.stage_area = None;
    assert_eq!(current_area(&world), Some(area));
}

/// LookAt::Disable 0x006C9E60: a look-at that is on goes to returning (mode 2) with its aim dirty; one that is off stays off.
#[test]
fn look_at_disable_0x006c9e60_sends_an_active_look_at_back_to_neutral() {
    let mut aim = Aim::default();
    aim.mode = Mode::Automatic;
    aim.set_target_position(Some([0.0, 5.0, 0.0]));
    aim.disable();
    assert_eq!(aim.mode, Mode::Returning);
    assert!(aim.is_dirty());
    assert_eq!(
        aim.recompute_target_rotation(),
        Quat::IDENTITY,
        "a returning aim is neutral"
    );
    let mut off = Aim::default();
    off.disable();
    assert_eq!(off.mode, Mode::Off);
}

/// Fixture: a turn the parts do not make in a short frame.
const BIG_TURN_DEGREES: f32 = 80.0;
/// Fixture: a short frame, in seconds.
const SHORT_FRAME: f32 = 0.01;
/// Fixture: the clips' length in seconds.
const CLIP_SECONDS: f32 = 6.0;
/// Fixture: a frame long enough for every part to reach its target, in seconds.
const LONG_FRAME: f32 = 10.0;

/// LookAt::Apply 0x006CA990, tail 0x006CAA59: a returning look-at whose aim is neutral is off, and stays off.
#[test]
fn look_at_apply_0x006ca990_ends_returning_in_off() {
    let mut aim = Aim::default();
    aim.mode = Mode::Automatic;
    aim.disable();
    aim.recompute_target_rotation();
    aim.finish_apply(Quat::IDENTITY);
    assert_eq!(aim.mode, Mode::Off);
    let mut automatic = Aim::default();
    automatic.mode = Mode::Automatic;
    automatic.finish_apply(Quat::IDENTITY);
    assert_eq!(automatic.mode, Mode::Automatic);
    // The tail tests what the parts left (x under 0.0001, w within 0.9999 and 1.0001, 0x006CAA75 and 0x006CAA8D), not the aim:
    // a returning look-at whose parts are still turned goes on.
    let mut returning = Aim::default();
    returning.mode = Mode::Returning;
    // A turn of 80 degrees, which the parts do not make in 0.01 s, so a rest is left.
    let turned = Quat::from_yaw_pitch_roll(BIG_TURN_DEGREES, 0.0, 0.0);
    let mut parts = Parts::new(PartConfig::shipped(), [Some(CLIP_SECONDS); 3]);
    let rest = parts.apply(turned, SHORT_FRAME);
    returning.finish_apply(rest);
    assert_eq!(returning.mode, Mode::Returning, "the parts have not reached the aim");
    returning.finish_apply(Quat {
        x: f32::NAN,
        ..Quat::IDENTITY
    });
    assert_eq!(returning.mode, Mode::Returning, "a NaN fails the compares");
}

/// PartLookAtController::Update 0x007F53E0, the clips' write (0x007F58AC to 0x007F593C): StartClips' forced write puts the clips at
/// the centre; a later update writes them again only when a weight or the time moved by 0.0001 (0x00B10B98).
#[test]
fn part_look_at_controller_update_writes_the_clips_only_on_a_change() {
    let mut parts = Parts::new(PartConfig::shipped(), [Some(6.0); 3]);
    let held = parts.head.pose();
    assert_eq!(held.weights, [1.0, 0.0, 0.0]);
    // 0.001 degree of yaw: the time moves 6 s x 0.001 / 90 = 0.00007 s, under the threshold.
    parts.apply(Quat::from_yaw_pitch_roll(0.001, 0.0, 0.0), 10.0);
    assert_eq!(parts.head.pose(), held);
    parts.apply(Quat::from_yaw_pitch_roll(10.0, 0.0, 0.0), 10.0);
    assert!(parts.head.pose().time > held.time + 0.0001);
}

/// PartLookAtController::Update 0x007F53E0, the clamp (0x007F5528): a target inside the limit is kept, so the part reaches it,
/// and one past it is cut to the limit (the head's 45 degrees of yaw).
#[test]
fn part_look_at_controller_update_keeps_a_target_inside_the_limit_and_cuts_one_past_it() {
    let mut parts = Parts::new(PartConfig::shipped(), [Some(6.0); 3]);
    parts.apply(Quat::from_yaw_pitch_roll(20.0, 0.0, 0.0), 10.0);
    let (inside, _) = parts.head.angles();
    assert!((inside.to_degrees().abs() - 20.0).abs() < 0.5, "{inside}");
    parts.apply(Quat::from_yaw_pitch_roll(80.0, 0.0, 0.0), 10.0);
    let (past, _) = parts.head.angles();
    assert!((past.to_degrees().abs() - 45.0).abs() < 0.5, "{past}");
}

/// PartLookAtController::Update 0x007F53E0, the snap (0x007F5642): a step over a right angle reaches the target at once; a short
/// one turns part of the way.
#[test]
fn part_look_at_controller_update_snaps_when_the_step_passes_a_right_angle() {
    let target = Quat::from_yaw_pitch_roll(30.0, 0.0, 0.0);
    let mut slow = Parts::new(PartConfig::shipped(), [Some(6.0); 3]);
    slow.apply(target, 0.1);
    assert!(
        slow.head.angles().0.to_degrees().abs() < 29.0,
        "20 deg/s x 0.1 s is a step, not a snap"
    );
    let mut snapped = Parts::new(PartConfig::shipped(), [Some(6.0); 3]);
    snapped.apply(target, 10.0);
    assert!((snapped.head.angles().0.to_degrees().abs() - 30.0).abs() < 0.5);
}

/// `CCCreature::OnAnimEventProjectileLoad` 0x006B6F60, 0x006B72DD: the look-at's +0x0B..+0x0D become 0, 0, 1 and +0x0E 1.
#[test]
fn on_anim_event_projectile_load_sets_the_loaded_look_at_parts() {
    let mut shots = paragon_core::LoadedShots::default();
    assert_eq!(shots.look_parts, [true, true, false]);
    shots.on_anim_event_projectile_load(1);
    assert_eq!(shots.look_parts, paragon_core::LOADED_LOOK_PARTS);
    assert!(shots.look_loaded);
}

/// LookAt::Enable 0x006CAB00: a look-at not in mode 1 goes to mode 1 (an Apply of dt 0 and the three turns forgotten); in mode 1 it
/// does nothing. LookAt::ResetToNeutral 0x006CAB90 ends in Enable (0x006CABE5) for a look-at that was in mode 1, and in off otherwise.
#[test]
fn look_at_enable_0x006cab00_turns_a_look_at_on_and_reset_to_neutral_ends_in_it() {
    /// Fixture: clip seconds.
    const CLIP_SECONDS: f32 = 6.0;
    let mut parts = Parts::new(PartConfig::shipped(), [Some(CLIP_SECONDS); 3]);
    let mut aim = Aim::default();
    aim.enable(&mut parts);
    assert_eq!(aim.mode, Mode::Automatic);
    aim.reset_to_neutral(&mut parts);
    assert_eq!(aim.mode, Mode::Automatic);
    assert_eq!(parts.head.angles(), (0.0, 0.0));
    let mut returning = Aim::default();
    returning.mode = Mode::Returning;
    returning.reset_to_neutral(&mut parts);
    assert_eq!(returning.mode, Mode::Off);
}

/// LookAt::ResetToNeutral 0x006CAB90: its Apply (0x006CABBB) does nothing in mode 0 (0x006CA990's first test), so a look-at that is off
/// leaves the parts as they are and only forgets their turns; from any other mode the Apply snaps them to neutral.
#[test]
fn reset_to_neutral_0x006cab90_snaps_the_parts_only_when_the_look_at_was_on() {
    let turned = Quat::from_yaw_pitch_roll(BIG_TURN_DEGREES, 0.0, 0.0);
    let turn = |mode| {
        let mut parts = Parts::new(PartConfig::shipped(), [Some(CLIP_SECONDS); 3]);
        parts.apply(turned, LONG_FRAME);
        let held = parts.head.angles();
        assert_ne!(held, (0.0, 0.0), "the head has turned");
        let mut aim = Aim::default();
        aim.mode = mode;
        aim.reset_to_neutral(&mut parts);
        (held, parts.head.angles())
    };
    let (held, after) = turn(Mode::Off);
    assert_eq!(after, held, "mode 0: Apply returns at once");
    let (_, after) = turn(Mode::Returning);
    assert_eq!(after, (0.0, 0.0), "any other mode: snapped to neutral");
}

/// GameModeExplore::UpdateCursorShape 0x0070F600, the hover countdown (0x0070FE4F to 0x0070FE9E): the frame the countdown reaches 0
/// does not give the look; the next does, once.
#[test]
fn update_cursor_shape_0x0070f600_gives_the_look_the_frame_after_the_countdown_reaches_zero() {
    use paragon_core::animation::look_at::{CursorHover, Slot2};
    use paragon_core::random::Randoms;
    /// Fixture: hovered.
    const HOVERED: u32 = 7;
    /// Fixture: first frame.
    const FIRST_FRAME: f32 = 0.016;
    /// Fixture: frame.
    const FRAME: f32 = 0.1;
    /// Fixture: most frames.
    const MOST_FRAMES: i32 = 100;
    let globals = Globals::shipped();
    let mut rng = Randoms::default();
    let mut hover = CursorHover::default();
    assert_eq!(
        hover.update(FIRST_FRAME, Some((HOVERED, false)), &globals, &mut rng),
        None
    );
    let mut frames = 0;
    let given = loop {
        frames += 1;
        let r = hover.update(FRAME, Some((HOVERED, false)), &globals, &mut rng);
        if r.is_some() || frames > MOST_FRAMES {
            break r;
        }
    };
    assert_eq!(given, Some(Slot2::Set(HOVERED)));
    // 250 to 499 ms at 100 ms a frame: three to five frames to 0, the look on the frame after.
    /// Fixture: the fewest frames the look can take (three to count down, one more to give it).
    const FEWEST_FRAMES: i32 = 4;
    /// Fixture: the most frames it can take (five to count down, one more).
    const MOST_FRAMES_TAKEN: i32 = 6;
    assert!((FEWEST_FRAMES..=MOST_FRAMES_TAKEN).contains(&frames), "{frames}");
}
