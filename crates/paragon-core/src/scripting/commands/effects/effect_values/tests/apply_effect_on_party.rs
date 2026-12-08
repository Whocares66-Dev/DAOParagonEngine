use crate::game::effects::script_commands::{effect_value, null_effect};
use crate::game::effects::{DURATION_TEMPORARY, EffectData};
use crate::game::party::membership::ACTIVE;
use crate::game::party::membership::AVAILABLE;
use crate::math::Vec3;
use crate::scripting::commands::effects::tests_support::{KIND, aoe, of_kind};
use crate::scripting::commands::names::{ENGINE_APPLY_EFFECT_ON_PARTY, SET_FOLLOWER_STATE};
use crate::scripting::value::Value;
use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
use crate::test_support::call;
use crate::world::World;
use crate::world::state::object::ObjectType;

fn handle() -> Value {
    effect_value(EffectData {
        id: 77,
        ..of_kind(KIND)
    })
}

/// A world with the hero, one more active member and one in the pool alone.
fn party() -> (World, u32, u32, u32) {
    let mut w = World::default();
    let hero = w.hero();
    let a = w.add(ObjectType::Creature, "a", "a", w.module(), Vec3::ZERO);
    let pooled = w.add(ObjectType::Creature, "p", "p", w.module(), Vec3::ZERO);
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(pooled), I(AVAILABLE)]);
    (w, hero, a, pooled)
}

fn held(w: &World, o: u32) -> Vec<EffectData> {
    w.effects(o)
        .unwrap()
        .iter()
        .filter(|e| e.kind == KIND)
        .cloned()
        .collect()
}

fn apply(w: &mut World, caller: u32, effect: Value, creator: u32, exclude: i32) {
    call(
        w,
        caller,
        ENGINE_APPLY_EFFECT_ON_PARTY,
        &[I(DURATION_TEMPORARY), effect, F(9.0), O(creator), I(7), I(exclude)],
    );
}

/// 0x0067238C compares the creator as popped: an area of effect given as creator, whose own creator is the
/// hero, does not leave the hero out, though the hero's copy names the hero as its creator (Prepare).
#[test]
fn applyeffectonparty_0x00672200_the_left_out_creator_is_compared_as_given() {
    let (mut w, hero, a, _) = party();
    let module = w.module();
    let owned = aoe(&mut w, module, hero);
    apply(&mut w, hero, handle(), owned, 1);
    let on = held(&w, hero);
    assert_eq!((on.len(), on[0].creator, held(&w, a).len()), (1, hero, 1));
}

/// `JZ` at 0x006722D4: a null effect is neither prepared nor applied; no member holds anything new.
#[test]
fn applyeffectonparty_0x00672200_a_null_effect_applies_nothing() {
    let (mut w, hero, a, _) = party();
    let before = (w.effects(hero).unwrap().len(), w.effects(a).unwrap().len());
    apply(&mut w, hero, null_effect(), hero, 0);
    assert_eq!((w.effects(hero).unwrap().len(), w.effects(a).unwrap().len()), before);
}

/// GetObjectById (0x0067236E) is the only test on a member: one in another area than the caller's and the
/// creator's gets its copy.
#[test]
fn applyeffectonparty_0x00672200_a_member_elsewhere_still_gets_it() {
    let (mut w, hero, a, _) = party();
    let here = w.add(ObjectType::Area, "h", "h", w.module(), Vec3::ZERO);
    let elsewhere = w.add(ObjectType::Area, "x", "x", w.module(), Vec3::ZERO);
    w.put_in_area(hero, here);
    w.put_in_area(a, elsewhere);
    apply(&mut w, hero, handle(), hero, 1);
    assert_eq!((held(&w, hero).len(), held(&w, a).len()), (0, 1));
}
