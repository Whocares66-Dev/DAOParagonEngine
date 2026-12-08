use crate::game::commands::Location;
use crate::game::effects::TYPE_VISUAL_EFFECT;
use crate::math::Vec3;
use crate::scripting::commands::names::GET_VISUAL_EFFECT_LOCATION;
use crate::scripting::commands::world::locations::tests::{BENEATH, held, over};
use crate::scripting::value::Value::Int as I;
use crate::scripting::value::{Engine, OBJECT_INVALID, Value};
use crate::test_support::{creature, world};
use crate::world::World;
use crate::world::state::engine_structures::EngineData;
use crate::world::state::object::ObjectType;

/// A visual effect (type 4) held by `objects` with `vectors`, as its handle.
fn visual_effect(kind: i32, objects: Vec<u32>, vectors: Vec<Vec3>) -> Value {
    let id = EngineData::Effect(crate::game::effects::EffectData {
        kind,
        script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
            objects,
            vectors,
            ..crate::game::data_arrays::Lists::default()
        }),
        ..crate::game::effects::EffectData::default()
    });
    Value::Engine(Engine::new(crate::game::effects::EFFECT, id))
}

/// The location GetVisualEffectLocation answers for `effect`, one location pushed (0x006647D8) above the stack
/// kept.
fn visual_effect_location(w: &mut World, effect: &Value) -> Location {
    match over(w, GET_VISUAL_EFFECT_LOCATION, 1, std::slice::from_ref(effect)).as_deref() {
        Some([I(BENEATH), cell]) => held(cell),
        other => panic!("{other:?}"),
    }
}

/// 0x006647AD to 0x006647CC: an object's +0x120, +0x130 as it is (a tilt kept) and its area +0x254.
#[test]
fn get_visual_effect_location_0x006646b0_an_objects_place_area_and_raw_orientation() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::new(1.0, 2.0, 3.0));
    w.place_mut(c).unwrap().orientation = Vec3::new(0.0, 0.6, 0.8);
    let l = visual_effect_location(&mut w, &visual_effect(TYPE_VISUAL_EFFECT, vec![c], vec![]));
    assert_eq!(
        (l.area, l.position, l.orientation),
        (area, Vec3::new(1.0, 2.0, 3.0), Some(Vec3::new(0.0, 0.6, 0.8)))
    );
}

/// 0x00664766 to 0x00664786: an area holder gives the area, vector 0 as the position and vector 1 as the
/// orientation; a vector the effect lacks is (0, 0, 0) (`GetVector` 0x00A59F10), the area still given.
#[test]
fn get_visual_effect_location_0x006646b0_an_area_gives_the_effects_vectors() {
    let (mut w, area) = world();
    let (at, facing) = (Vec3::new(3.0, 4.0, 5.0), Vec3::new(0.0, 0.6, 0.8));
    for (vectors, want) in [(vec![at, facing], facing), (vec![at], Vec3::ZERO)] {
        let l = visual_effect_location(&mut w, &visual_effect(TYPE_VISUAL_EFFECT, vec![area], vectors));
        assert_eq!((l.area, l.position, l.orientation), (area, at, Some(want)));
    }
}

/// The default location (0x007ABD00) where no place is found.
#[test]
fn get_visual_effect_location_0x006646b0_is_the_default_where_no_place_is_found() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::new(1.0, 2.0, 3.0));
    let two = [Vec3::new(1.0, 1.0, 1.0); 2];
    let mut effects = vec![
        // 0x0066479E: a holder no longer there.
        visual_effect(TYPE_VISUAL_EFFECT, vec![987_654], vec![Vec3::new(1.0, 1.0, 1.0)]),
        // 0x006647AB: AsCCObject (slot 0x18) is null for the module and the party.
        visual_effect(TYPE_VISUAL_EFFECT, vec![w.module()], two.to_vec()),
        visual_effect(TYPE_VISUAL_EFFECT, vec![w.party()], two.to_vec()),
        // 0x00664751 then 0x0066479E: an effect with no object 0 finds no holder.
        visual_effect(TYPE_VISUAL_EFFECT, vec![], vec![]),
    ];
    // 0x00664749: an effect of any type but 4.
    effects.extend([0, 1, 3, 5, 1013].map(|kind| visual_effect(kind, vec![c], vec![])));
    for e in &effects {
        assert_eq!(visual_effect_location(&mut w, e), Location::empty(), "{e:?}");
    }
}

/// 0x006647C1 `TEST ESI, ESI`: only an area id of 0 is refused, so an object in no area (+0x254 = -1, 0x00697079)
/// still gives its position and orientation, the area OBJECT_INVALID.
#[test]
fn get_visual_effect_location_0x006646b0_an_object_in_no_area_keeps_its_place() {
    let (mut w, _) = world();
    let o = w.add(
        ObjectType::Placeable,
        "p",
        "p",
        OBJECT_INVALID,
        Vec3::new(4.0, 5.0, 6.0),
    );
    w.place_mut(o).unwrap().orientation = Vec3::new(0.0, 1.0, 0.0);
    let l = visual_effect_location(&mut w, &visual_effect(TYPE_VISUAL_EFFECT, vec![o], vec![]));
    assert_eq!(
        (l.area, l.position, l.orientation),
        (OBJECT_INVALID, Vec3::new(4.0, 5.0, 6.0), Some(Vec3::new(0.0, 1.0, 0.0)))
    );
}

/// 0x00664717 and 0x006647D8: the effect is popped and one location pushed, the stack below kept (every test
/// above); anything else on top fails the pop and the call (0x0066471E).
#[test]
fn get_visual_effect_location_0x006646b0_fails_without_an_effect() {
    let (mut w, _) = world();
    assert!(over(&mut w, GET_VISUAL_EFFECT_LOCATION, 1, &[I(1)]).is_none());
}
