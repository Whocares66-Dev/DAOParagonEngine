use crate::gui::FloatyRequest;
use crate::math::Vec3;
use crate::scripting::commands::names::SIGNAL_DAMAGE;
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value::Object as O;
use crate::test_support::{call, world};
use crate::world::state::object::ObjectType;

/// 0x00662327 then 0x00662346: the damager, then the target; nothing pushed (0x006623CE), and the request names
/// each as popped.
#[test]
fn signaldamage_0x00662310_pops_damager_then_target_and_pushes_nothing() {
    let (mut w, area) = world();
    let foe = w.add(ObjectType::Creature, "foe", "", area, Vec3::ZERO);
    let hero = w.hero();
    assert!(call(&mut w, hero, SIGNAL_DAMAGE, &[O(foe), O(hero)]).is_empty());
    assert_eq!(
        w.interface().floaties,
        [FloatyRequest::Damage {
            damager: foe,
            target: hero
        }]
    );
}

/// GetCreatureById (0x005D58C0) at 0x0066235B and 0x0066236D, `JZ` at 0x00662376 and 0x0066237A: unless both
/// are creatures nothing is signalled, either way round.
#[test]
fn signaldamage_0x00662310_signals_nothing_unless_both_are_creatures() {
    let (mut w, area) = world();
    let hero = w.hero();
    let chest = w.add(ObjectType::Placeable, "chest", "", area, Vec3::ZERO);
    let module = w.module();
    for other in [chest, area, module, 9999, OBJECT_INVALID] {
        assert!(call(&mut w, hero, SIGNAL_DAMAGE, &[O(other), O(hero)]).is_empty());
        assert!(call(&mut w, hero, SIGNAL_DAMAGE, &[O(hero), O(other)]).is_empty());
    }
    assert!(w.interface().floaties.is_empty());
}
