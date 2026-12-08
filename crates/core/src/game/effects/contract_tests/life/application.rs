//! How the holder accepts, refuses, and lists effects.

use super::*;

/// How a holder is when an effect is handed to it.
#[derive(Clone, Copy, PartialEq)]
enum Holder {
    Active,
    Inactive,
    /// Already holding a valid death-duration effect.
    Dead,
}

/// A case of an effect handed to its holder: the holder's script and state, the effect; then whether it is listed
/// valid, whether the script was told of the apply, and how many shakes the camera was handed.
struct Handed {
    name: &'static str,
    script: &'static str,
    state: Holder,
    handed: EffectData,
    stands: bool,
    told: bool,
    shakes: usize,
}

/// When an effect is handed to its holder, the effects manager shall immediately append it to the holder's list, valid
/// exactly when its apply holds it. [`EffectsManager::AddEffect` 0x007A1920: 0x007A1978, 0x007A19A3, 0x007A19F0,
/// 0x007A19FA; `ApplyEffect` 0x007A0E30: type 0 or invalid refused at 0x007A0E58, slot 27 the holder's active]
#[test]
fn every_effect_handed_is_listed_valid_only_if_its_apply_holds_it() {
    use Holder::{Active, Dead, Inactive};
    let ended = EffectData {
        invalid: true,
        ..fx(1, BARE, DURATION_DEATH)
    };
    let (shake, alpha) = (TYPE_CAMERA_SHAKE, TYPE_ALPHA);
    #[rustfmt::skip]
    let mut cases = vec![
        Handed { name: "a type 0 is refused, unheard", script: "keeper", state: Active, handed: fx(1, 0, DURATION_DEATH), stands: false, told: false, shakes: 0 },
        Handed { name: "one that comes invalid is applied in no part", script: "keeper", state: Active, handed: ended, stands: false, told: false, shakes: 0 },
        Handed { name: "a scripted type is told and stands", script: "keeper", state: Active, handed: fx(1, BARE, 3), stands: true, told: true, shakes: 0 },
        Handed { name: "type 3 is the scripts' too", script: "keeper", state: Active, handed: fx(1, 3, DURATION_PERMANENT), stands: true, told: true, shakes: 0 },
        Handed { name: "one its script refuses is told", script: "rejecter", state: Active, handed: fx(1, BARE, 3), stands: false, told: true, shakes: 0 },
        Handed { name: "a second death is refused, unheard", script: "keeper", state: Dead, handed: fx(1, BARE, DURATION_DEATH), stands: false, told: false, shakes: 0 },
        Handed { name: "another duration beside a death stands", script: "keeper", state: Dead, handed: fx(1, BARE, 3), stands: true, told: true, shakes: 0 },
        Handed { name: "a shake not temporary is refused", script: "keeper", state: Active, handed: fx(1, shake, 3), stands: false, told: false, shakes: 0 },
        Handed { name: "a temporary shake stands and shakes", script: "keeper", state: Active, handed: fx(1, shake, 2), stands: true, told: false, shakes: 1 },
        Handed { name: "an engine type on an inactive holder waits", script: "keeper", state: Inactive, handed: fx(1, shake, 2), stands: true, told: false, shakes: 0 },
        Handed { name: "an engine type's own step alone judges it", script: "keeper", state: Active, handed: fx(1, alpha, 6), stands: true, told: false, shakes: 0 },
    ];
    for engine_type in [1, 2, 4, 8, 9, 10, 11] {
        cases.push(Handed {
            name: "an engine type tells no script",
            script: "keeper",
            state: Active,
            handed: fx(1, engine_type, 2),
            stands: true,
            told: false,
            shakes: 0,
        });
    }
    for Handed {
        name,
        script,
        state,
        handed,
        stands,
        told,
        shakes,
    } in cases
    {
        let (mut w, c) = holder(script);
        match state {
            Active => {}
            Inactive => w.activity_mut(c).unwrap().active = false,
            Dead => *w.effects_mut(c).unwrap() = vec![fx(9, BARE, DURATION_DEATH)].into(),
        }
        let kind = handed.kind;
        let queued_before = animation_queued(&w, c);
        let log = hand(&mut w, None, c, handed);
        assert_eq!(
            ids_valid(&w, c).last(),
            Some(&(1, stands)),
            "{name} (type {kind}): listed, valid or not"
        );
        let expected: &[&str] = if told { &[APPLY_EFFECT] } else { &[] };
        assert_eq!(events(&log), expected, "{name} (type {kind}): the script");
        assert_eq!(
            w.told::<crate::game::effects::CameraShakeApplied>().len(),
            shakes,
            "{name}: shakes"
        );
        if !stands {
            assert_eq!(animation_queued(&w, c), queued_before, "{name}: no animation queued");
        }
    }
}

/// When an effect is handed to its holder, the effects holder shall immediately tell the holder its effects changed,
/// for an effect it refuses too. [`AddEffect` 0x007A1920: the holder's slot 0x34 after the list's add]
#[test]
fn an_effect_handed_marks_the_holders_effects_changed_refused_or_not() {
    struct Case {
        case: &'static str,
        script: &'static str,
        dead: bool,
        duration_type: i32,
        stands: bool,
    }
    #[rustfmt::skip]
    let cases: [Case; 3] = [
        Case { case: "a scripted effect that stands", script: "keeper", dead: false, duration_type: DURATION_PERMANENT, stands: true },
        Case { case: "one its script refuses", script: "rejecter", dead: false, duration_type: DURATION_PERMANENT, stands: false },
        Case { case: "a second death", script: "keeper", dead: true, duration_type: DURATION_DEATH, stands: false },
    ];
    for Case {
        case,
        script,
        dead,
        duration_type,
        stands,
    } in cases
    {
        let (mut w, c) = holder(script);
        if dead {
            *w.effects_mut(c).unwrap() = vec![fx(9, BARE, DURATION_DEATH)].into();
        }
        w.creature_data_mut(c).timers.effects_dirty = false;
        hand(&mut w, None, c, fx(1, BARE, duration_type));
        assert_eq!(ids_valid(&w, c).last(), Some(&(1, stands)), "{case}");
        assert!(w.creature_data(c).timers.effects_dirty, "{case}");
    }
}

/// When a temporary camera shake is applied to an active holder, the effects holder shall immediately hand the camera
/// the effect itself with its holder, and a shake of another duration type never. [`ApplyCameraShake` 0x0079F300
/// answering 1 for a shake not temporary; the holder's slot 0x48]
#[test]
fn a_temporary_shake_is_handed_to_the_camera_with_its_holder() {
    let (mut w, c) = holder("");
    let mut shake = fx(2, TYPE_CAMERA_SHAKE, DURATION_TEMPORARY);
    shake.duration_ms = 1500;
    shake.script.set_floats(vec![1.0, 2.0, 0.5, 0.25]);
    hand(&mut w, None, c, shake);
    let shakes = w.told::<crate::game::effects::CameraShakeApplied>();
    let crate::game::effects::CameraShakeApplied {
        holder: shaken,
        effect: handed,
    } = &shakes[0];
    assert_eq!(
        (*shaken, handed.id, handed.duration_ms),
        (c, 2, 1500),
        "the holder and the effect"
    );
    assert_eq!(
        handed.script.floats(),
        [1.0, 2.0, 0.5, 0.25],
        "the shake's time and strengths"
    );
    let (mut w, c) = holder("keeper");
    apply_kind(&mut w, None, c, TYPE_CAMERA_SHAKE, DURATION_PERMANENT, 0.0);
    assert!(
        w.told::<crate::game::effects::CameraShakeApplied>().is_empty(),
        "a permanent shake shakes nothing"
    );
}

/// If an effect's apply or its APPLY_EFFECT script refuses it, then the effects holder shall never make its visual nor
/// queue its animation. [`GetEffectVisualRow` 0x0079FC10 for a valid effect alone: engine int 2 written 0 at
/// 0x0079FC55, 0x0079FCD5; `AddEffect` 0x007A1920]
#[test]
fn a_refused_effect_has_no_visual_and_no_animation() {
    let shown = |script: &str| {
        let (mut w, c) = holder(script);
        let e = made(&mut w, Some(&SHOWN), c, SCRIPTED);
        let e = set(&mut w, c, SET_EFFECT_ENGINE_INTEGER, e, 2, Value::Int(VISUAL));
        let log = apply(&mut w, Some(&SHOWN), c, c, e, DURATION_PERMANENT, 0.0);
        assert_eq!(log[0], APPLY_EFFECT);
        (w, c)
    };
    let (w, c) = shown("keeper");
    assert_eq!(w.visuals().shown().len(), 1, "a standing effect's visual is made");
    assert!(
        animation_queued(&w, c) && top(&w, c).is_some(),
        "a standing effect's animation"
    );
    let (w, c) = shown("rejecter");
    assert!(
        w.visuals().shown().is_empty() && held_pictures(&w, c).is_empty(),
        "refused: no visual"
    );
    assert!(
        !animation_queued(&w, c) && top(&w, c).is_none(),
        "refused: no animation"
    );
    assert_eq!(
        list_of(&w, c)[0].engine.ints().get(2),
        Some(&0),
        "refused: its visual row cleared"
    );
}

/// A way an effect comes to be listed invalid: it puts one on the holder given.
type Refusal = (&'static str, fn(&mut World, u32));

/// The ways an effect comes to be listed invalid.
fn refusals() -> [Refusal; 5] {
    [
        ("a script removed it", |w, c| {
            apply_kind(w, None, c, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
            remove_kind(w, c, TYPE_DAMAGE);
        }),
        ("its script refuses it", |w, c| {
            w.script_state_mut(c).unwrap().script = "rejecter".into();
            apply_kind(w, Some(&SHOWN), c, SCRIPTED, DURATION_PERMANENT, 0.0);
        }),
        ("its apply refuses it, a shake not temporary", |w, c| {
            let e = made(w, None, c, TYPE_CAMERA_SHAKE);
            let e = cmd(w, None, c, SET_EFFECT_FLAGS, &[e, Value::Int(SHOWN_FLAGS)])
                .0
                .remove(0);
            apply(w, None, c, c, e, DURATION_PERMANENT, 0.0);
        }),
        ("it is of type 0", |w, c| {
            apply_kind(w, None, c, 0, DURATION_PERMANENT, 0.0);
        }),
        ("it is marked invalid on its handle", |w, c| {
            let e = EffectData {
                invalid: true,
                flags: 4,
                ability: 3,
                ..fx(1, BARE, DURATION_PERMANENT)
            };
            w.effects_mut(c).unwrap().push(e);
        }),
    ]
}

/// If an effect is listed invalid, then the effects holder shall never give it to GetEffects, GetHasEffects or
/// GetEffectsFlags. [`CollectMatchingEffects` 0x00A64950 with includeInvalid 0; the flags 0x00A646E0]
#[test]
fn an_invalid_effect_is_passed_over_by_the_queries() {
    for (case, refuse) in refusals() {
        let (mut w, c) = holder("keeper");
        refuse(&mut w, c);
        assert!(list_of(&w, c).iter().all(|e| e.invalid), "{case}: listed invalid");
        assert!(get_effects(&mut w, c).is_empty(), "{case}: GetEffects");
        assert!(!has_effects(&mut w, c), "{case}: GetHasEffects");
        assert_eq!(flags(&mut w, Some(&SHOWN), c), 0, "{case}: GetEffectsFlags");
    }
    // The same effect valid is given: GetHasEffects asked of any ability (-1), and not of another.
    let (mut w, c) = holder("keeper");
    w.effects_mut(c).unwrap().push(EffectData {
        flags: 4,
        ability: 3,
        ..fx(1, BARE, DURATION_PERMANENT)
    });
    assert_eq!(get_effects(&mut w, c).len(), 1, "valid: GetEffects");
    assert_eq!(
        cmd(&mut w, None, c, GET_HAS_EFFECTS, &[O(c), I(0), I(-1)]).0,
        [I(1)],
        "valid: any ability"
    );
    assert_eq!(
        cmd(&mut w, None, c, GET_HAS_EFFECTS, &[O(c), I(0), I(4)]).0,
        [I(0)],
        "valid: another ability"
    );
    assert_eq!(flags(&mut w, None, c), 4, "valid: its flags");
}

/// If an effect is listed invalid, then the effects holder shall drop it at the holder's next update, no script hearing
/// of it. [`AgeEffect` 0x007A0B10 answering 1 at its head for an invalid effect; `EndEffect` 0x007A0A90]
#[test]
fn an_invalid_effect_leaves_at_the_holders_next_update_unheard() {
    for (case, refuse) in refusals() {
        let (mut w, c) = holder("keeper");
        refuse(&mut w, c);
        assert!(!list_of(&w, c).is_empty(), "{case}: listed until the update");
        assert!(update(&mut w, Some(&SHOWN), c).is_empty(), "{case}: no REMOVE_EFFECT");
        assert!(list_of(&w, c).is_empty(), "{case}: dropped");
    }
    // A holder whose update is held (a conversation's freeze) keeps it until it updates.
    let mut w = World::default();
    let keeper = drawn(&mut w, "keeper");
    let rejecter = drawn(&mut w, "rejecter");
    apply_by(&mut w, None, keeper, rejecter, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
    w.insert_frozen(rejecter);
    assert!(frame(&mut w, None).is_empty());
    assert_eq!(list_of(&w, rejecter).len(), 1, "a frozen holder keeps it");
    w.remove_frozen(rejecter);
    assert!(frame(&mut w, None).is_empty(), "no REMOVE_EFFECT");
    assert!(list_of(&w, rejecter).is_empty(), "dropped at its first update after");
}
