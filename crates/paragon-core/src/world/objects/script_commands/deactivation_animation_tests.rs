use crate::math::Vec3;
use crate::scripting::commands::world::tests_support::tests::DEACTIVATE_ANIMATION;
use crate::scripting::value::Value;
use crate::test_support::{creature, world};

/// SetObjectActive(c, FALSE, animation) (0x006618B0) on an active creature holding `effects`: it reads
/// `GetTopEffectAnimationPriority` (0x0079F270, at 0x00661977) and plays the animation only with that at or below 0
/// (0x00661AA0). Whether it played it: a PlayAnimation queued and the creature still active, deactivating.
fn deactivation_animated(effects: Vec<crate::game::effects::EffectData>) -> bool {
    use crate::game::commands::PLAY_ANIMATION;
    use crate::scripting::commands::names::SET_OBJECT_ACTIVE;
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    *w.effects_mut(c).unwrap() = effects.into();
    crate::test_support::call(
        &mut w,
        c,
        SET_OBJECT_ACTIVE,
        &[
            Value::Object(c),
            Value::Int(0),
            Value::Int(DEACTIVATE_ANIMATION),
            Value::Int(0),
        ],
    );
    let queued = w
        .orders(c)
        .unwrap()
        .current
        .iter()
        .chain(w.orders(c).unwrap().commands.iter())
        .any(|q| q.kind == PLAY_ANIMATION);
    let a = w.activity(c).unwrap();
    assert_eq!(queued, a.deactivating);
    assert_eq!(
        queued, a.active,
        "animated: still active until the clip ends; else inactive at once"
    );
    queued
}

/// An effect of a type above the native ones, with an animation and the stored priority given.
fn shown_effect(priority: i32) -> crate::game::effects::EffectData {
    /// Fixture: effects.gda's stun.
    const KIND: i32 = 1027;
    crate::game::effects::EffectData {
        kind: KIND,
        animation: DEACTIVATE_ANIMATION,
        priority,
        ..Default::default()
    }
}

/// `EffectsHolder::GetTopEffectAnimationPriority` (0x0079F270) answers the top effect's animation priority
/// (`GetAnimationPriority` 0x00A65380, its stored +0x38): above 0, SetObjectActive (0x006618B0) skips the clip and
/// the object goes inactive at once.
#[test]
fn get_top_effect_animation_priority_0x0079f270_answers_the_tops_priority() {
    assert!(!deactivation_animated(vec![shown_effect(1)]));
    assert!(!deactivation_animated(vec![shown_effect(0), shown_effect(5)]));
}

/// A death-duration top answers 999 (0x00A65380, `CMP [ECX+0x28], 6`) whatever priority it stores, even 0, so
/// SetObjectActive (0x006618B0) plays no clip under it.
#[test]
fn get_top_effect_animation_priority_0x0079f270_a_death_top_is_999() {
    let death = crate::game::effects::EffectData {
        duration_type: crate::game::effects::DURATION_DEATH,
        ..shown_effect(0)
    };
    assert_eq!(crate::game::effects::animation::animation_priority(&death), 999);
    assert!(!deactivation_animated(vec![death]));
}

/// With no top effect (`SafePointer::Get` null, `JZ` at 0x0079F287) `GetTopEffectAnimationPriority` (0x0079F270)
/// answers 0: an effect of priority 0 is no top, and one of a type above the native ones with no animation has
/// priority 0 whatever it stores (0x00A65380), so SetObjectActive (0x006618B0) plays the animation.
#[test]
fn get_top_effect_animation_priority_0x0079f270_answers_0_without_a_top() {
    assert!(deactivation_animated(vec![shown_effect(0)]));
    let unanimated = crate::game::effects::EffectData {
        animation: 0,
        ..shown_effect(5)
    };
    assert!(deactivation_animated(vec![unanimated]));
}

/// A holder with no effects at all (its list empty, as slot +0x4 giving none, `JZ` at 0x0079F27C) answers 0:
/// SetObjectActive (0x006618B0) plays the animation.
#[test]
fn get_top_effect_animation_priority_0x0079f270_answers_0_with_no_effects() {
    assert!(deactivation_animated(Vec::new()));
}
