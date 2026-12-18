//! When effects start, age, and expire.

use super::*;

/// A creature that has had its first update, holding a temporary effect of 4 s (ability 7) none of which has elapsed.
fn timed_holder(world: &mut World) -> u32 {
    let c = drawn(world, "");
    frame(world, None);
    let mut timed = held(1014, DURATION_TEMPORARY, 7, c, 1);
    timed.duration_ms = 4000;
    *world.effects_mut(c).unwrap() = vec![timed].into();
    c
}

/// When a holder's update brings a started temporary effect's elapsed time to its duration, the effects holder shall
/// immediately end it with REMOVE_EFFECT and drop it in that update. [`AgeEffect` 0x007A0B10, `CGameEffect::AddElapsed`
/// 0x0079F2A0, `EndEffect` 0x007A0A90, `RaiseRemoveEffect` 0x007A0840, the answer 1 at 0x007A0BF6]
#[test]
fn a_temporary_effect_ends_at_the_update_that_reaches_its_duration() {
    const S: i32 = 1000;
    const T: i32 = DURATION_TEMPORARY;
    struct Case {
        case: &'static str,
        duration_type: i32,
        duration_ms: i32,
        elapsed_ms: i32,
        step_ms: i32,
        after: Option<i32>,
    }

    let (mut w, c) = holder("keeper");
    w.clock_mut().now = 10.0;
    update(&mut w, None, c);
    apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_TEMPORARY, 5.0);
    let id = list_of(&w, c)[0].id.to_string();
    w.clock_mut().now = 14.9;
    assert!(update(&mut w, None, c).is_empty(), "short of its duration");
    assert_eq!(listed(&w, c), [(TYPE_DAMAGE, false)]);
    w.clock_mut().now = 15.0;
    // REMOVE_EFFECT with the effect as its effect; GetHasEffects passes over it: it is invalid already.
    assert_eq!(
        update(&mut w, None, c),
        [REMOVE_EFFECT_EVENT, "1013", "42", id.as_str(), "0"]
    );
    assert!(list_of(&w, c).is_empty(), "gone when that update returns");

    #[rustfmt::skip]
    let cases: [Case; 9] = [
        Case { case: "a permanent effect counts no time", duration_type: DURATION_PERMANENT, duration_ms: 0, elapsed_ms: 0, step_ms: 5 * S, after: Some(0) },
        Case { case: "an innate effect counts no time", duration_type: DURATION_INNATE, duration_ms: 0, elapsed_ms: 0, step_ms: 5 * S, after: Some(0) },
        Case { case: "a temporary effect is given the step", duration_type: T, duration_ms: 10 * S, elapsed_ms: 0, step_ms: 4 * S, after: Some(4 * S) },
        Case { case: "the step adds to the time before", duration_type: T, duration_ms: 10 * S, elapsed_ms: 5 * S, step_ms: 4 * S, after: Some(9 * S) },
        Case { case: "a millisecond short it stays", duration_type: T, duration_ms: 10 * S, elapsed_ms: 5 * S, step_ms: 5 * S - 1, after: Some(10 * S - 1) },
        Case { case: "the step that reaches it ends it", duration_type: T, duration_ms: 10 * S, elapsed_ms: 5 * S, step_ms: 5 * S, after: None },
        Case { case: "a step past it ends it", duration_type: T, duration_ms: 10 * S, elapsed_ms: 5 * S, step_ms: 60 * S, after: None },
        Case { case: "no duration ends at the first update", duration_type: T, duration_ms: 0, elapsed_ms: 0, step_ms: 0, after: None },
        Case { case: "a save's elapsed past it ends at once", duration_type: T, duration_ms: 10 * S, elapsed_ms: 25 * S, step_ms: 0, after: None },
    ];
    for Case {
        case,
        duration_type,
        duration_ms,
        elapsed_ms,
        step_ms,
        after,
    } in cases
    {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        update(&mut w, None, c);
        *w.effects_mut(c).unwrap() = vec![EffectData {
            duration_ms,
            elapsed_ms,
            creator: c,
            ..fx(1, TYPE_DAMAGE, duration_type)
        }]
        .into();
        w.clock_mut().now += f64::from(step_ms) / f64::from(crate::ai::ai_slice::MS_PER_SECOND);
        update(&mut w, None, c);
        let left: Vec<i32> = list_of(&w, c).with_invalid().iter().map(|e| e.elapsed_ms).collect();
        assert_eq!(left, after.into_iter().collect::<Vec<i32>>(), "{case}");
    }
}

/// When a holder's update adds its step to a temporary effect, the effects holder shall immediately give the effect bar
/// the effect's duration less its elapsed time as the time left. [`CGameEffect::AddElapsed` 0x0079F2A0, ADD at
/// 0x0079F2A7]
#[test]
fn the_time_left_the_effect_bar_shows_is_the_duration_less_the_elapsed_time() {
    let mut w = World::default();
    let c = timed_holder(&mut w);
    w.clock_mut().now = 1.0;
    frame(&mut w, None);
    let effects = list_of(&w, c);
    let mut icons = Vec::new();
    crate::gui::views::refresh_effect_icons(&mut icons, effects, |_| false);
    assert_eq!(icons[0].remaining_ms, 3000, "4 s less 1 s");
    assert!((icons[0].remaining_percent - 0.75).abs() < 1e-6);
}

/// When a holder updates, the effects holder shall add to each started temporary effect the holder's own timer step,
/// which counts no time before its first update, while inactive, or while frozen. [`AgeEffect`
/// 0x007A0B10; `ObjectTimer::Update` 0x006FA1D0, 0x006FA211; `CCObject::SetActive` 0x00698CD0, 0x00698E17]
#[test]
fn an_effect_counts_its_holders_own_time() {
    // A creature made inactive for ten seconds of the world's clock.
    let (mut w, c) = holder("keeper");
    update(&mut w, None, c);
    apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_TEMPORARY, 5.0);
    assert!(activate(&mut w, None, c, false).is_empty());
    w.clock_mut().now = 10.0;
    assert!(activate(&mut w, None, c, true).is_empty());
    assert!(
        update(&mut w, None, c).is_empty(),
        "inactive: the world's ten seconds are not the holder's"
    );
    w.clock_mut().now = 14.9;
    assert!(update(&mut w, None, c).is_empty());
    w.clock_mut().now = 15.0;
    assert_eq!(update(&mut w, None, c)[0], REMOVE_EFFECT_EVENT, "its own five seconds");

    // A placeable, whose own update takes its timer's step before its effects (`CCPlaceable::Update` 0x0074DA40).
    let (mut w, area) = world();
    let p = w.add(ObjectType::Placeable, "chest", "", area, Vec3::ZERO);
    w.activity_mut(p).unwrap().active = true;
    w.script_state_mut(p).unwrap().script = "keeper".into();
    update(&mut w, None, p);
    apply_kind(&mut w, None, p, TYPE_DAMAGE, DURATION_TEMPORARY, 5.0);
    assert!(activate(&mut w, None, p, false).is_empty());
    w.clock_mut().now = 10.0;
    assert!(
        update(&mut w, None, p).is_empty(),
        "an inactive placeable has no update"
    );
    assert!(activate(&mut w, None, p, true).is_empty());
    assert!(update(&mut w, None, p).is_empty(), "inactive: not the placeable's time");
    w.clock_mut().now = 14.9;
    assert!(update(&mut w, None, p).is_empty());
    w.clock_mut().now = 15.0;
    assert_eq!(
        update(&mut w, None, p)[0],
        REMOVE_EFFECT_EVENT,
        "the placeable's own five seconds"
    );

    // The holder's first update only sets its timer.
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    *w.effects_mut(c).unwrap() = vec![fx(1, TYPE_DAMAGE, DURATION_TEMPORARY)].into();
    w.clock_mut().now = 60.0;
    update(&mut w, None, c);
    assert_eq!(list_of(&w, c).with_invalid()[0].elapsed_ms, 0, "the first update");

    // A conversation's participant, whose update returns before its timer is read; then the creature inactive.
    let mut w = World::default();
    let c = drawn(&mut w, "");
    w.set_dead_for_test(c, false);
    frame(&mut w, None);
    w.effects_mut(c).unwrap().push(fx(1, BARE, DURATION_TEMPORARY));
    w.clock_mut().now = 2.0;
    w.insert_frozen(c);
    frame(&mut w, None);
    assert_eq!(list_of(&w, c).len(), 1, "frozen: a participant's effect waits");
    w.clear_frozen();
    frame(&mut w, None);
    assert!(list_of(&w, c).is_empty(), "and ends at its first update after");
    let long = EffectData {
        duration_ms: 3000,
        ..fx(2, BARE, DURATION_TEMPORARY)
    };
    w.effects_mut(c).unwrap().push(long);
    w.set_active(c, false);
    w.clock_mut().now = 7.0;
    w.set_active(c, true);
    frame(&mut w, None);
    let effects = &list_of(&w, c);
    assert_eq!(
        (effects.len(), effects[0].elapsed_ms),
        (1, 0),
        "the five inactive seconds are in no step"
    );
}

/// After an instant effect is applied, the effects holder shall keep it listed and valid until the holder's next
/// update and drop it there with no REMOVE_EFFECT. [`AgeEffect` 0x007A0B10: started, then the answer 1 for duration
/// type 1 at 0x007A0C0B]
#[test]
fn an_instant_effect_lives_until_its_holders_next_update() {
    let (mut w, c) = holder("keeper");
    let log = apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_INSTANT, 0.0);
    assert_eq!(log[0], APPLY_EFFECT);
    assert_eq!(listed(&w, c), [(TYPE_DAMAGE, false)]);
    assert_eq!(get_effects(&mut w, c).len(), 1, "valid: a script is given it");
    assert!(update(&mut w, None, c).is_empty(), "no REMOVE_EFFECT");
    assert!(list_of(&w, c).is_empty(), "dropped at that update");
}

/// A creature that has had its first update.
fn updated_creature() -> (World, u32) {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    update(&mut w, None, c);
    (w, c)
}

/// Whether the holder's effect `id` is started and the time it has elapsed; none once it is off the list.
fn started_and_elapsed(w: &World, holder: u32, id: i32) -> Option<(bool, i32)> {
    let listed = list_of(w, holder).with_invalid();
    listed.iter().find(|e| e.id == id).map(|e| (e.started, e.elapsed_ms))
}

/// The holder's update `seconds` after the last, with `data` at hand.
fn update_after(w: &mut World, c: u32, seconds: f64, data: Option<&dyn Data>) {
    w.clock_mut().now += seconds;
    update(w, data, c);
}

/// While an effect's visual is made and not begun, the effects holder shall neither start the effect nor count its
/// time, nor drop it if it is instant. [`AgeEffect` 0x007A0B10: the start put off at 0x007A0B55 while
/// `IsVisualUnstarted` 0x0079F330 answers true, the time added to a started effect at 0x007A0B7A, 0x007A0C0B]
#[test]
fn an_effect_whose_visual_has_not_begun_waits() {
    let (mut w, c) = updated_creature();
    let id = rule(&mut w, None, |f| {
        crate::game::effects::engine_adds::add_conjure_effect(&mut f.game, c, 12, 7, 2000)
    })
    .0;
    update_after(&mut w, c, 5.0, None);
    assert_eq!(
        started_and_elapsed(&w, c, id),
        Some((false, 0)),
        "a conjure held: not started"
    );
    crate::game::effects::start_held_visual_effect(&mut w, c, id);
    update_after(&mut w, c, 0.5, None);
    assert_eq!(
        started_and_elapsed(&w, c, id),
        Some((true, 500)),
        "started by the first update after its visual"
    );
    update_after(&mut w, c, 1.5, None);
    assert_eq!(
        started_and_elapsed(&w, c, id),
        None,
        "ended at its duration, counted from its start"
    );

    let (mut w, c) = updated_creature();
    let mut held_ints = vec![0; crate::game::effects::HELD.index() + 1];
    held_ints[crate::game::effects::HELD.index()] = 1;
    let instant = EffectData {
        engine: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
            ints: held_ints,
            ..Default::default()
        }),
        script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
            ints: vec![12],
            ..Default::default()
        }),
        creator: c,
        ..fx(1, TYPE_VISUAL_EFFECT, DURATION_INSTANT)
    };
    hand(&mut w, None, c, instant);
    update(&mut w, None, c);
    assert_eq!(
        started_and_elapsed(&w, c, 1),
        Some((false, 0)),
        "an instant one held is not dropped"
    );
    assert!(w.visuals().played_once().is_empty());
    crate::game::effects::start_held_visual_effect(&mut w, c, 1);
    assert_eq!(w.visuals().played_once().len(), 1, "played once from its start");
    update(&mut w, None, c);
    assert_eq!(started_and_elapsed(&w, c, 1), None, "started, so over at this update");
}
