//! Contracts of a creature's animation play, through core's public API (the exe's address in each name): `CCObject::Play`
//! 0x0069B3D0 and what it asks of `AnimationStepLength` 0x006957A0 and the look-at's resume 0x006A53D0, and `EyesLocal` 0x006A1BF0.

mod common;

use common::{creature, world};
use paragon_core::animation::play::{Animation, Played, RequestStep, Requests, play};
use paragon_core::animation::{StepRows, animation_step_length, event_time_ms};
use paragon_core::staging::eyes_local;
use paragon_core::{Data, EffectData, ObjectType, World};

/// anim_base's columns the play reads, by row: Type, Replacement, TransitionTo.
struct Rows(Vec<(i32, i32, i32, i32)>);

impl Data for Rows {
    fn m2da_int(&self, _: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        let r = self.0.iter().find(|r| r.0 == row)?;
        match column {
            "Type" => Some(r.1),
            "Replacement" => Some(r.2),
            "TransitionTo" => Some(r.3),
            _ => None,
        }
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// The clips' lengths in the step-length test, in ms.
fn length_of(r: i32) -> i32 {
    match r {
        10 => 1000,
        0x152 => 700,
        0x16D => 900,
        11 => 300,
        _ => 0,
    }
}

/// A creature with a death effect made by `killer`, and the weapon-set record each of the two holds.
fn victim_and_killer(w: &mut World, area: u32, victim_record: i32, killer_record: i32) -> (u32, u32) {
    let victim = creature(w, area, 0, [0.0; 3]);
    let killer = creature(w, area, 0, [1.0, 0.0, 0.0]);
    w.get_mut(victim).unwrap().state.insert("weapon_record", victim_record);
    w.get_mut(killer).unwrap().state.insert("weapon_record", killer_record);
    w.get_mut(victim).unwrap().effects = vec![EffectData {
        kind: 7,
        creator: killer,
        ..EffectData::default()
    }];
    (victim, killer)
}

/// 0x006957EC and 0x006957FA (`AnimationStepLength`): a row whose clip has event 0x1F is its own length and the length of the
/// deathblow attack row of its creature's weapon set (0x150 one weapon, 0x151 two-handed, 0x152 dual); event 0x20 its own and
/// the death row of its killer's (0x16C, 0x16D, 0x16E); neither, the sum along TransitionTo. 0x006957AC is the base missing (the
/// host's: no step), 0x006957C5 a looping row's own length, 0x006957DE no node: the sum, 0x00695826 and 0x0069582B the sum's end.
#[test]
fn animation_step_length_adds_the_deathblow_rows_of_the_event_branch() {
    let (mut w, area) = world();
    let (victim, _) = victim_and_killer(&mut w, area, 3, 2);
    let rows = paragon_core::killer_rows(&w, victim);
    // 0x0069584F, 0x00695888: the victim's own record 3 (dual) gives 0x152, its killer's 2 (two-handed) 0x16D.
    assert_eq!(rows, Some((0x152, 0x16D)));
    let event_1f = |r: i32, id: i32| (r == 10 && id == 0x1f).then_some(400);
    let event_20 = |r: i32, id: i32| (r == 10 && id == 0x20).then_some(400);
    let no_event = |_: i32, _: i32| None;
    let with_event = |event: &'static dyn Fn(i32, i32) -> Option<i32>| StepRows {
        length_ms: &length_of,
        has_node: &|r| r == 10,
        loops: &|r| r == 12,
        transition_to: &|r| if r == 10 { 11 } else { 12 },
        event_ms: event,
        killer: rows,
    };
    let (event_1f, event_20, no_event): (&'static _, &'static _, &'static _) = (
        Box::leak(Box::new(event_1f)),
        Box::leak(Box::new(event_20)),
        Box::leak(Box::new(no_event)),
    );
    assert_eq!(animation_step_length(&with_event(event_1f), 10), 1700);
    assert_eq!(animation_step_length(&with_event(event_20), 10), 1900);
    // No such event: the row's length and what TransitionTo runs on into up to the loop.
    assert_eq!(animation_step_length(&with_event(no_event), 10), 1300);
    // A looping row is its own length whatever its events say.
    let looping = StepRows {
        loops: &|r| r == 10,
        ..with_event(event_1f)
    };
    assert_eq!(animation_step_length(&looping, 10), 1000);
    // No node for the row: the sum, the events not asked.
    let no_node = StepRows {
        has_node: &|_| false,
        ..with_event(event_1f)
    };
    assert_eq!(animation_step_length(&no_node, 10), 1300);
    // No creature to ask (0x0069584F, 0x00695888 taken): the row's own length.
    let none = StepRows {
        killer: None,
        ..with_event(event_1f)
    };
    assert_eq!(animation_step_length(&none, 10), 1000);
}

/// 0x006957EC: an object that is no creature has no killer rows, and a creature killed by none adds the row 0.
#[test]
fn animation_step_length_killer_rows_follow_the_death_effect() {
    let (mut w, area) = world();
    let (victim, killer) = victim_and_killer(&mut w, area, 0, 1);
    assert_eq!(paragon_core::killer_rows(&w, victim), Some((0x150, 0x16C)));
    w.get_mut(killer).unwrap().state.insert("weapon_record", -1);
    assert_eq!(paragon_core::killer_rows(&w, victim), Some((0x150, 0)));
    // 0x006BF931: no invalid-word filter, so an invalid death effect's creator still gives the row.
    w.get_mut(killer).unwrap().state.insert("weapon_record", 1);
    for e in &mut w.get_mut(victim).unwrap().effects {
        e.invalid = true;
    }
    assert_eq!(paragon_core::killer_rows(&w, victim), Some((0x150, 0x16C)));
    w.get_mut(victim).unwrap().effects.clear();
    assert_eq!(paragon_core::killer_rows(&w, victim), Some((0x150, 0)));
    let door = w.add(ObjectType::Placeable, "d", "d", area, [0.0; 3]);
    assert_eq!(paragon_core::killer_rows(&w, door), None);
    // GetEventTimeMs 0x00A38780: the first event of the id, in whole milliseconds.
    assert_eq!(event_time_ms([(5, 0.1), (31, 1.2349), (31, 2.0)], 31), Some(1234));
    assert_eq!(event_time_ms([(5, 0.1)], 31), None);
}

/// A play call on `object`: the creature has every row below 100, plays on a base, and its step is a second.
fn play_row(w: &mut World, data: &Rows, object: u32, row: i32, blend: f32) -> Option<Played> {
    play(
        w,
        data,
        object,
        row,
        1.0,
        blend,
        &Animation {
            base: true,
            has: &|r| r < 100,
            step_ms: &|_| 1000,
        },
    )
}

/// 0x0069B453 and 0x0069B60D: a row whose Type has bit 2 is queued as an animation request and nothing is played: a looping one
/// held with mode -1, any other in the once-queue with mode 0; 0x0069B413: a blend over -2.0 is as given.
#[test]
fn ccobject_play_queues_the_rows_with_type_bit_2() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [0.0; 3]);
    let rows = Rows(vec![(20, 2, 0, 0), (21, 3, 0, 0), (22, 0, 0, 0)]);
    assert_eq!(play_row(&mut w, &rows, c, 20, -1.0), None);
    assert_eq!(play_row(&mut w, &rows, c, 21, -1.0), None);
    let queued = &w.animation_requests[&c];
    assert_eq!(queued.once.len(), 1);
    assert_eq!(queued.held.len(), 1);
    assert_eq!((queued.once[0].row, queued.once[0].mode), (20, 0));
    assert_eq!((queued.held[0].row, queued.held[0].mode), (21, -1));
    // A request queued does not resume the look-at (0x006A53D0 is not reached).
    assert!(w.look_resumes.is_empty());
    // An ordinary row is played with the blend given.
    let played = play_row(&mut w, &rows, c, 22, -1.0).unwrap();
    assert_eq!((played.row, played.speed, played.blend), (22, 1.0, -1.0));
}

/// 0x0069B416: the blend code -2.0 fades over a fifth of the row's step (`BlendLength` of `AnimationStepLength`), the rate being
/// 1000 over the fade's milliseconds; -3.0 over a twentieth.
#[test]
fn ccobject_play_fades_a_blend_code_over_the_step_length() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [0.0; 3]);
    let rows = Rows(vec![(30, 0, 0, 0)]);
    let fifth = play_row(&mut w, &rows, c, 30, -2.0).unwrap();
    assert_eq!(fifth.blend, 1000.0 / 200.0);
    let twentieth = play_row(&mut w, &rows, c, 30, -3.0).unwrap();
    assert_eq!(twentieth.blend, 1000.0 / 50.0);
}

/// 0x0069B476 and the draw at 0x0069B478: the pause (row 1) is played at its speed + (rand() % 90) / 100 - 0.45, the C runtime's `rand()` drawn once; any
/// other row does not draw. The C runtime's stream is the one the idle twitch draws from, so a draw here moves its next.
#[test]
fn ccobject_play_jitters_the_pauses_speed_from_the_c_runtime_stream() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [0.0; 3]);
    let (mut other, _) = world();
    let rows = Rows(vec![(1, 1, 0, 0), (5, 0, 0, 0)]);
    let draw = other.random.crt_rand();
    let played = play_row(&mut w, &rows, c, 1, -1.0).unwrap();
    assert!((played.speed - (1.0 + (draw % 90) as f32 / 100.0 - 0.45)).abs() < 1e-6);
    assert_eq!(w.random.crt_rand(), other.random.crt_rand());
    // Another row plays at the speed asked and takes no draw.
    let played = play_row(&mut w, &rows, c, 5, -1.0).unwrap();
    assert_eq!(played.speed, 1.0);
    assert_eq!(w.random.crt_rand(), other.random.crt_rand());
}

/// 0x0069B460, 0x0069B535 and 0x0069B553: a creature without the row plays its Replacement; an object that is no creature, or a
/// creature whose replacement is missing too, plays nothing and does not resume the look-at. 0x0069B46D: no base, nothing played,
/// the resume still run.
#[test]
fn ccobject_play_falls_back_to_a_creatures_replacement() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [0.0; 3]);
    let door = w.add(ObjectType::Placeable, "d", "d", area, [0.0; 3]);
    let rows = Rows(vec![(150, 0, 60, 0), (151, 0, 170, 0)]);
    let ask = |w: &mut World, object: u32, row: i32, base: bool| {
        play(
            w,
            &rows,
            object,
            row,
            1.0,
            -1.0,
            &Animation {
                base,
                has: &|r| r < 100,
                step_ms: &|_| 0,
            },
        )
    };
    assert_eq!(ask(&mut w, c, 150, true).map(|p| p.row), Some(60));
    assert_eq!(w.look_resumes, [c]);
    w.look_resumes.clear();
    assert_eq!(ask(&mut w, c, 151, true), None);
    assert_eq!(ask(&mut w, door, 150, true), None);
    assert!(w.look_resumes.is_empty());
    assert_eq!(ask(&mut w, c, 5, false), None);
    assert_eq!(w.look_resumes, [c]);
}

/// 0x006A53D0 and its jump at 0x006A53DB (`ClearByte_0x250`, slot 0x114 of `CCObject::Play` at 0x0069B5F3): a creature's look-at is resumed after every play
/// that is not queued; an object that is no creature takes only the byte cleared (`CCObject`'s own slot).
#[test]
fn ccreature_clear_byte_0x250_resumes_the_look_at_at_every_play() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [0.0; 3]);
    let door = w.add(ObjectType::Placeable, "d", "d", area, [0.0; 3]);
    let rows = Rows(vec![(7, 0, 0, 0)]);
    play_row(&mut w, &rows, c, 7, -1.0);
    play_row(&mut w, &rows, door, 7, -1.0);
    assert_eq!(w.look_resumes, [c]);
}

/// 0x00697C90 (`UpdateMovement`'s request queues, which a play of a bit-2 row feeds): a request is started at the base once, a
/// once-request leaves the frame after it began, its animation left playing; a held request is taken off the base when its
/// time is over (mode -1, which skips the countdown only, on the next turn).
#[test]
fn animation_requests_start_once_and_end_by_their_timers() {
    let mut r = Requests::default();
    r.queue_play_request(20, false, 1.0);
    r.queue_play_request(21, true, 0.5);
    let steps = r.update(true, 0.1);
    assert_eq!(
        steps,
        [
            RequestStep::Start { row: 20, speed: 1.0 },
            RequestStep::Start { row: 21, speed: 0.5 }
        ]
    );
    // The once-request leaves on its next turn. The held one's mode -1 skips its countdown but not the test below 0
    // (0x00697E89), so it is taken off the base on that turn too.
    assert_eq!(r.update(true, 0.1), [RequestStep::Stop { row: 21 }]);
    assert!(r.once.is_empty() && r.held.is_empty());
    // A held request of 150 ms: started, then counted down by the whole milliseconds of each turn, taken off below 0.
    r.queue_play_request(23, true, 1.0);
    r.held[0].mode = 150;
    assert_eq!(r.update(true, 0.1), [RequestStep::Start { row: 23, speed: 1.0 }]);
    assert!(r.update(true, 0.1).is_empty());
    assert_eq!(r.update(true, 0.1), [RequestStep::Stop { row: 23 }]);
    assert!(r.held.is_empty());
}

/// 0x006A1DAB, 0x006A1DDF, 0x006A1E90 (`EyesLocal`): the eyes are the midpoint of the bind places of `eye_Left` and `eye_Right`
/// (0x006A1CE5, 0x006A1CE9), where either is missing `LeftEye` and `RightEye` (0x006A1D86, 0x006A1D8E), where either is missing
/// `Head` (0x006A1E77), and (0, 0, 1.75) with none (0x006A1C2F, 0x006A1C3D, 0x006A1C4E: no animation host, model or nodes).
#[test]
fn ccreature_eyes_local_reads_the_bind_places() {
    fn nodes(names: &'static [(&'static str, [f32; 3])]) -> impl Fn(&str) -> Option<[f32; 3]> {
        move |n| names.iter().find(|x| x.0 == n).map(|x| x.1)
    }
    let all = nodes(&[
        ("eye_left", [-0.03, 0.1, 1.6]),
        ("eye_right", [0.03, 0.1, 1.7]),
        ("lefteye", [9.0, 9.0, 9.0]),
        ("righteye", [9.0, 9.0, 9.0]),
        ("head", [0.0, 0.0, 1.5]),
    ]);
    let eyes = eyes_local(all);
    assert!(eyes[0].abs() < 1e-6 && (eyes[1] - 0.1).abs() < 1e-6 && (eyes[2] - 1.65).abs() < 1e-6);
    let one_eye = nodes(&[
        ("eye_left", [1.0, 1.0, 1.0]),
        ("lefteye", [-1.0, 0.0, 2.0]),
        ("righteye", [1.0, 0.0, 2.0]),
    ]);
    assert_eq!(eyes_local(one_eye), [0.0, 0.0, 2.0]);
    let head = nodes(&[("lefteye", [1.0, 1.0, 1.0]), ("head", [0.0, 0.2, 1.5])]);
    assert_eq!(eyes_local(head), [0.0, 0.2, 1.5]);
    assert_eq!(eyes_local(nodes(&[])), [0.0, 0.0, 1.75]);
}

/// `CCCreature::SkipToStateLoop` (0x00696060): a row with no State is -1 (`GetAnimState`), so two such rows share a
/// non-zero state (0x00696080, 0x00696084) and a one-shot effect row goes on along TransitionTo to its loop.
#[test]
fn skip_to_state_loop_0x00696060_takes_a_missing_state_as_minus_one() {
    use paragon_core::animation::rows::get_anim_state;
    use paragon_core::animation::{StateRows, skip_to_state_loop};
    let data = Rows(vec![(10, 0, 0, 12), (12, 0, 0, 12), (20, 0, 0, 12)]);
    assert_eq!(get_anim_state(&data, 10), -1);
    let rows = StateRows {
        state: &|r| get_anim_state(&data, r),
        loops: &|r| r == 12,
        transition_to: &|r| data.m2da_int(0, "TransitionTo", r, "").unwrap_or(0),
    };
    assert_eq!(skip_to_state_loop(&rows, 20, 10), 12);
}

/// `CCCreature::OnAnimEventDeathblowDamage` 0x006A62F0 at 0x006A6390 and 0x006A63C9: an instant visual effect of row
/// 0x3F7, or the event string's row, on the creature.
#[test]
fn on_anim_event_deathblow_damage_0x006a62f0_paints_the_blood_effect() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [0.0; 3]);
    paragon_core::on_anim_event_deathblow_damage(&mut paragon_core::Functions::new(&mut w), c, "");
    paragon_core::on_anim_event_deathblow_damage(&mut paragon_core::Functions::new(&mut w), c, "12");
    let rows: Vec<_> = w.instant_visuals.iter().map(|(o, e)| (*o, e.ints[0])).collect();
    assert_eq!(rows, [(c, 0x3F7), (c, 12)]);
}

/// CAppearance::SetSlotFromItem 0x00748DA0 (0x00748E2C) and ClearInventorySlot 0x007489C0 (0x00748A1B): an item with a body tint
/// mask gives the appearance its tint and mask, the last such item worn winning; with it taken off the creature's own come back.
#[test]
fn clear_inventory_slot_body_tint_restore() {
    use paragon_core::animation::character::body_tint_with_items;
    let own = (3, 2);
    // No item, or items without a mask (an armour): the creature's own.
    assert_eq!(body_tint_with_items(own, []), own);
    assert_eq!(body_tint_with_items(own, [(9, 0), (8, 0)]), own);
    // War paint (gen_im_spc_dog_pnt_p01: BodyTint 52, BodyTintMask 7) over it, whatever else is worn.
    assert_eq!(body_tint_with_items(own, [(0, 0), (52, 7)]), (52, 7));
    // Two with masks: the later slot's.
    assert_eq!(body_tint_with_items(own, [(52, 7), (55, 11)]), (55, 11));
    // Taken off: the items worn are none of them painted, so the own tint again.
    assert_eq!(body_tint_with_items(own, [(0, 0)]), own);
}

/// A paired animation (`SyncAlign`): `Commands::DeathblowStart` 0x00745E10 binds the attacker to its victim and places its cast
/// (`ComputeClipPlacement` 0x007A5A30), the clips' attach-point events (`CCCreature::OnAttachPointEvent` 0x0069E5B0) set the sync-align's rate
/// (`SyncAlign::SetRate` 0x007C1690), `ApplyRootMotion` (0x006A3150) walks the root by it (`AdjustRootMotion` 0x007C1B70, `StepToGoal`
/// 0x007C1880), and the deathblow's end (`Commands::DeathblowEnd` 0x00747360) reverses it.
mod paired_animation {
    use super::common::{creature, world};
    use paragon_core::animation::quat::Quat;
    use paragon_core::animation::sync_align::{ATTACKER_ATTACH_EVENT, HOOK_ID, SyncRequest, VICTIM_ATTACH_EVENT};
    use paragon_core::movement::MANUAL_PLACEMENT;
    use paragon_core::{CommandData, DEATHBLOW, Data, Functions, World, ranged_spaces};

    /// Fixture: how close two floats of a test must be to be the same.
    const TOLERANCE: f32 = 1e-5;

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() <= TOLERANCE
    }

    /// No tables: every appearance has the default personal space, no sync row, no dwarf offset.
    struct NoTables;

    impl Data for NoTables {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// Fixture: where the victim stands, along +x.
    const VICTIM_AT: [f32; 3] = [4.0, 0.0, 0.0];
    /// Fixture: the victim's group.
    const VICTIM_GROUP: i32 = 2;
    /// Fixture: one second.
    const SECOND: f32 = 1.0;
    /// Fixture: the rate the clips' events give, as their text.
    const RATE: f32 = 2.0;

    /// An attacker at the origin and a victim along +x, each with the node the other's record asks for.
    fn deathblow_pair() -> (World, u32, u32) {
        let (mut w, area) = world();
        let attacker = creature(&mut w, area, 1, [0.0; 3]);
        let victim = creature(&mut w, area, VICTIM_GROUP, VICTIM_AT);
        w.get_mut(victim).unwrap().creature.crust_nodes = vec![(HOOK_ID, VICTIM_AT)];
        w.get_mut(attacker).unwrap().creature.root_node = Some(([0.0; 3], Quat::IDENTITY.to_array()));
        (w, attacker, victim)
    }

    /// A paired deathblow's placement: the start binds the attacker to its victim, sets its manual placement and places its cast the stand-off
    /// (both personal spaces and 1.2 m) from the victim, facing it, over 0.15 of the clip; its clips' events walk the root onto the victim's hook;
    /// its end gives the placement back (snapped to the ground) and turns the rate to a reverse.
    #[test]
    fn a_paired_deathblow_places_its_attacker_walks_its_root_and_ends_in_a_reverse() {
        let (mut w, attacker, victim) = deathblow_pair();
        let mut f = Functions::new(&mut w);
        f.data = Some(&NoTables);
        let stand_off = ranged_spaces(&f, attacker, victim) + paragon_core::sync::DEATHBLOW_STAND_OFF;
        let placed = paragon_core::deathblow_bind(&mut f, attacker, victim, 0, Some(1), Some(1)).unwrap();
        let at = placed.position.unwrap();
        assert!(
            near(at[0], VICTIM_AT[0] - stand_off) && near(at[1], 0.0),
            "{at:?} for a stand-off of {stand_off}"
        );
        assert!(
            near(placed.facing.unwrap(), -std::f32::consts::FRAC_PI_2.to_degrees()),
            "faces the victim"
        );
        assert_eq!(placed.percentage, paragon_core::sync::DEATHBLOW_SLIDE_SHARE);
        // Bound to the victim, its controller off (+0x420).
        assert_eq!(w.sync_align(attacker).unwrap().bound, Some(victim));
        assert_eq!(w.get(attacker).unwrap().state[MANUAL_PLACEMENT], 1);

        // The attacker's clip says where the pair's root goes, at 2 m a second; the root is walked toward the victim's hook.
        paragon_core::animation::sync_align::on_attach_point_event(
            &mut w,
            attacker,
            ATTACKER_ATTACH_EVENT,
            &RATE.to_string(),
        );
        paragon_core::animation::sync_align::on_attach_point_event(
            &mut w,
            victim,
            VICTIM_ATTACH_EVENT,
            &RATE.to_string(),
        );
        assert!(
            w.sync_rate_runs(attacker),
            "the victim is bound only once its death is shown"
        );
        let model = ([0.0; 3], Quat::IDENTITY);
        let step = w.sync_root_pose(attacker, SECOND, model, [0.0; 3], 0.0).unwrap();
        // `StepToGoal` (0x007C1880) moves by the step times the direction over the length of (x, y, z, 1) (CALL 0x007C1984).
        let hook = VICTIM_AT[0];
        assert!(
            near(step.goal[0], RATE * SECOND * hook / (hook * hook + 1.0).sqrt()),
            "{:?}",
            step.goal
        );

        // The command's end, however it ends: the placement given back and the rate turned to a reverse.
        w.get_mut(attacker).unwrap().current = Some(CommandData {
            kind: DEATHBLOW,
            ..CommandData::default()
        });
        w.sync_requests.clear();
        assert!(w.clear_current_command(attacker, true, true));
        assert!(!w.get(attacker).unwrap().state.contains_key(MANUAL_PLACEMENT));
        assert_eq!(w.placement_snaps, [attacker]);
        assert!(w.sync_align(attacker).unwrap().is_rate_negative());
        assert!(w.sync_requests.contains(&SyncRequest::RebaseRootMotion(attacker)));
    }

    /// A creature that begins any other command lets go of the pair, its partner too (`OnCommandStarted` 0x006A00B0, `StopPartnerRate` 0x007C1EA0).
    #[test]
    fn a_creature_that_begins_another_command_ends_its_pairs_rate() {
        let (mut w, attacker, victim) = deathblow_pair();
        w.sync_bind(attacker, victim);
        paragon_core::animation::sync_align::on_attach_point_event(
            &mut w,
            attacker,
            ATTACKER_ATTACH_EVENT,
            &RATE.to_string(),
        );
        assert!(w.sync_rate_runs(attacker));
        paragon_core::animation::sync_align::on_command_started(&mut w, attacker, paragon_core::PLAY_ANIMATION);
        assert!(!w.sync_rate_runs(attacker));
    }

    /// A deathblow's attacker is placed plainly by the root motion (`ApplyRootMotion` 0x006A3150 tests only +0x420, 0x006A3492), alive as it is.
    #[test]
    fn a_living_attacker_with_its_manual_placement_set_is_placed_plainly() {
        let (mut w, attacker, victim) = deathblow_pair();
        assert!(!paragon_core::movement::plain_placed(&mut w, Some(&NoTables), attacker));
        paragon_core::deathblow_bind(&mut Functions::new(&mut w), attacker, victim, 0, Some(1), Some(1));
        assert!(paragon_core::movement::plain_placed(&mut w, Some(&NoTables), attacker));
    }
}

/// `WeightTween::Update` 0x008151F0, mode 3: a frame of no more than 1/30 s (the float at 0x00C12420, tested at 0x008152C8 on the
/// frame's own step) does not search the curve and gives its weight at s = 0; a longer one searches it by false position; past
/// the last point the weight is that point's (one minus it for the incoming clip) and the tween is done.
#[test]
fn weight_tween_update_0x008151f0_curve_search_runs_only_for_a_long_step() {
    use paragon_core::animation::clip_set::WeightTween;
    // A blend curve that is the straight line y = x over 0.3 s, four (time, weight) points.
    /// Fixture: line.
    const LINE: [(f32, f32); 4] = [(0.0, 0.0), (0.1, 0.1), (0.2, 0.2), (0.3, 0.3)];
    /// Fixture: short step.
    const SHORT_STEP: f32 = 1.0 / 60.0;
    /// Fixture: long step.
    const LONG_STEP: f32 = 0.15;
    /// Fixture: past the end.
    const PAST_THE_END: f32 = 0.4;
    /// Fixture: last weight.
    const LAST_WEIGHT: f32 = 0.3;
    /// Fixture: tolerance.
    const TOLERANCE: f32 = 1e-5;
    let mut short = WeightTween::at(0.0);
    short.set_curve(LINE, false);
    assert_eq!(short.update(SHORT_STEP), 0.0, "a short step: the Bezier's y at s = 0");
    let mut long = WeightTween::at(0.0);
    long.set_curve(LINE, false);
    assert!(
        (long.update(LONG_STEP) - LONG_STEP).abs() < TOLERANCE,
        "a long step: x = 0.15 is s = 0.5, y = 0.15"
    );
    let mut incoming = WeightTween::at(0.0);
    incoming.set_curve(LINE, true);
    assert!(
        (incoming.update(PAST_THE_END) - (1.0 - LAST_WEIGHT)).abs() < TOLERANCE,
        "past the end: one minus the last weight"
    );
    assert!(!incoming.is_out());
}

/// `CCCreature::OnAttachPointEvent` 0x0069E5B0: the event's string is read by `ForScript_StringToFloat` 0x004C09D0 (the CRT's `wcstod`):
/// a number then junk is the number, a bad string is 0 and attaches nothing. `SyncAlign::SetDwarfOffsetFromTable` 0x007C1600: the
/// column's value is taken only when the getter finds it, for kind 3, above 1e-6.
#[test]
fn on_attach_point_event_0x0069e5b0_reads_its_rate_as_wcstod_does() {
    use paragon_core::animation::sync_align::{ATTACKER_ATTACH_EVENT, SyncAlign, on_attach_point_event};
    /// Fixture: table value.
    const TABLE_VALUE: f32 = 1.4;
    /// Fixture: the owner's group.
    const OWNER_GROUP: i32 = 1;
    /// Fixture: the partner's group.
    const PARTNER_GROUP: i32 = 2;
    /// Fixture: where the partner stands, along +x.
    const PARTNER_AT: [f32; 3] = [1.0, 0.0, 0.0];
    let (mut w, area) = world();
    let partner = creature(&mut w, area, PARTNER_GROUP, PARTNER_AT);
    let good = creature(&mut w, area, OWNER_GROUP, [0.0; 3]);
    let bad = creature(&mut w, area, OWNER_GROUP, [0.0; 3]);
    w.sync_bind(good, partner);
    w.sync_bind(bad, partner);
    on_attach_point_event(&mut w, good, ATTACKER_ATTACH_EVENT, "2.5e0 metres");
    assert!(
        w.sync_align(good).and_then(|s| s.record()).is_some_and(|r| r.attacker),
        "2.5 is above 0: the record is attached"
    );
    on_attach_point_event(&mut w, bad, ATTACKER_ATTACH_EVENT, "fast");
    assert!(
        w.sync_align(bad).and_then(|s| s.record()).is_none(),
        "no digits is 0: nothing attached"
    );
    let mut d = SyncAlign::new(good);
    d.set_dwarf_offset_from_table(true, None::<f32>);
    d.set_dwarf_offset_from_table(true, Some(TABLE_VALUE));
    assert_eq!(d.record().map(|r| r.dwarf_offset), Some(TABLE_VALUE));
}

/// A sync effect's start as the apply makes it (`EffectsManager::ApplyEffect` 0x007A0E30: `TryStartEffectAnimation` 0x0079F180, then
/// the holder's slot 0x70, `CCCreature::SEffectsHolder_OnSyncEffectApplied` 0x006B9170) and its give-back at the 32's end
/// (`Commands::ExecuteEffectEnd` 0x00747250).
mod sync_effect_start {
    use super::common::{creature, world};
    use paragon_core::movement::{INTERACTION_COUNT, MANUAL_PLACEMENT};
    use paragon_core::script_commands::ENGINE_APPLY_EFFECT_ON_OBJECT;
    use paragon_core::{
        CommandData, Data, EXECUTE_EFFECT, EffectData, Engine, EngineArguments, EngineData, Functions, Machine, Op,
        SYNC_FLAG_STARTED, SYNC_FLAG_TREE_ADDED, SYNC_FLAG_UNCOLLIDED, Script, Value, World,
    };
    use std::sync::Arc;

    /// Fixture: the sync ability (a row of syncabilityanimations, table 101, with a `Percentage`).
    const ABILITY: i32 = 90;
    /// Fixture: the attacker's appearance row, whose apr_base `OverrideTree` names a sync tree.
    const ATTACKER_APPEARANCE: i32 = 40;
    /// Fixture: a scripted effect type (any of 1000 and up has no native handler).
    const SCRIPTED_TYPE: i32 = 1100;
    /// Fixture: the effect's animation priority.
    const PRIORITY: i32 = 10;
    /// Fixture: the effect's animation row.
    const ANIMATION: i32 = 600;
    /// Fixture: how long the effect lasts.
    const SECONDS: f32 = 5.0;
    /// Fixture: the row's share (`Percentage`), above 0 so the effect is sync.
    const SHARE: f32 = 0.1;
    /// Fixture: the effect's engine int 0 at 1, which takes the holder out of the controllers' sweeps (0x006B92D4).
    const UNCOLLIDE: i32 = 1;

    struct Tables;

    impl Data for Tables {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            (table == paragon_core::sync::TABLE_SYNC_ABILITIES && column == "Percentage" && row == ABILITY)
                .then_some(SHARE)
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == paragon_core::TABLE_APPEARANCE && column == "OverrideTree" && row == ATTACKER_APPEARANCE)
                .then(|| "sync_tree".to_owned())
        }
    }

    /// `ApplyEffectOnObject` run by `attacker` on `victim` with the tables: the sync effect, its engine int 0 `int0`.
    fn apply(w: &mut World, attacker: u32, victim: u32, int0: i32) {
        use Value::{Engine as E, Float, Int, Object};
        let id = w.keep(EngineData::Effect(EffectData {
            kind: SCRIPTED_TYPE,
            priority: PRIORITY,
            animation: ANIMATION,
            engine: EngineArguments {
                ints: vec![int0],
                ..Default::default()
            },
            ..Default::default()
        }));
        let effect = E(Engine {
            kind: paragon_core::ENGINE_EFFECT,
            id,
        });
        let args = [
            Int(paragon_core::DURATION_TEMPORARY),
            effect,
            Object(victim),
            Float(SECONDS),
            Object(attacker),
            Int(ABILITY),
        ];
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: ENGINE_APPLY_EFFECT_ON_OBJECT,
            args: args.len() as u8,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = attacker;
        let mut f = Functions::new(w);
        f.data = Some(&Tables);
        machine.run(&script, &mut f).unwrap();
    }

    fn listed(w: &World, victim: u32) -> EffectData {
        w.get(victim)
            .unwrap()
            .effects
            .iter()
            .find(|e| e.kind == SCRIPTED_TYPE)
            .cloned()
            .expect("the effect is listed")
    }

    /// `OnSyncEffectApplied` (0x006B9170): flag 0 marks the clip started, flag 1 the creator's sync tree added, and an effect of
    /// int 0 at 1 takes its holder out of the other controllers' sweeps (count 0, 0x006B92E7) and places it plainly (+0x420,
    /// 0x006B92EC), flag 2 set.
    #[test]
    fn on_sync_effect_applied_0x006b9170_marks_the_start_and_uncollides_the_holder() {
        let (mut w, area) = world();
        let attacker = creature(&mut w, area, 0, [0.0; 3]);
        let victim = creature(&mut w, area, 1, [1.0, 0.0, 0.0]);
        w.get_mut(attacker).unwrap().appearance = ATTACKER_APPEARANCE;
        apply(&mut w, attacker, victim, UNCOLLIDE);
        let e = listed(&w, victim);
        for flag in [SYNC_FLAG_STARTED, SYNC_FLAG_TREE_ADDED, SYNC_FLAG_UNCOLLIDED] {
            assert_eq!(e.marks.get(flag), Some(&1), "flag {flag}");
        }
        let v = w.get(victim).unwrap();
        assert_eq!(v.state.get(INTERACTION_COUNT), Some(&0));
        assert_eq!(v.state.get(MANUAL_PLACEMENT), Some(&1));
    }

    /// Without int 0 at 1 the holder keeps its controller (0x006B92D7), and a creator with no sync tree adds none (0x006B91FE).
    #[test]
    fn on_sync_effect_applied_0x006b92d7_leaves_the_controller_without_int_0() {
        let (mut w, area) = world();
        let attacker = creature(&mut w, area, 0, [0.0; 3]);
        let victim = creature(&mut w, area, 1, [1.0, 0.0, 0.0]);
        apply(&mut w, attacker, victim, 0);
        let e = listed(&w, victim);
        assert_eq!(e.marks.get(SYNC_FLAG_STARTED), Some(&1));
        assert_ne!(e.marks.get(SYNC_FLAG_TREE_ADDED), Some(&1));
        assert_ne!(e.marks.get(SYNC_FLAG_UNCOLLIDED), Some(&1));
        let v = w.get(victim).unwrap();
        assert!(!v.state.contains_key(MANUAL_PLACEMENT));
        assert_ne!(v.state.get(INTERACTION_COUNT), Some(&0));
    }

    /// `ExecuteEffectEnd` (0x00747250): the 32's end, however it ends, counts the creature's controller in again (0x0074727F) and
    /// ends its manual placement (slot +0x178 at 0x0074728E, `EndManualPlacement` 0x006BA870), which asks for its snap.
    #[test]
    fn execute_effect_end_0x00747250_gives_the_controller_back() {
        let (mut w, area) = world();
        let attacker = creature(&mut w, area, 0, [0.0; 3]);
        let victim = creature(&mut w, area, 1, [1.0, 0.0, 0.0]);
        apply(&mut w, attacker, victim, UNCOLLIDE);
        w.get_mut(victim).unwrap().current = Some(CommandData {
            kind: EXECUTE_EFFECT,
            ..CommandData::default()
        });
        assert!(w.clear_current_command(victim, true, true));
        let v = w.get(victim).unwrap();
        assert_eq!(v.state.get(INTERACTION_COUNT), Some(&1));
        assert!(!v.state.contains_key(MANUAL_PLACEMENT));
        assert_eq!(w.placement_snaps, [victim]);
    }
}
