//! Object event switches and animation-triggered visual effects.

use super::area_with;
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// `EnablevEvent` (`CCObject::SetEventEnabled` 0x00698C00) switches one event type off and on for one object; the
/// others pass.
#[test]
fn an_event_type_switched_off_stays_off_for_that_object_alone() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let a = world.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
    let b = world.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
    world.set_event_enabled(a, 7, false);
    assert!(world.script_state(a).unwrap().disabled_events.contains(&7));
    assert!(world.script_state(b).unwrap().disabled_events.is_empty());
    assert!(world.script_state(a).unwrap().disabled_events.len() == 1);
    world.set_event_enabled(a, 7, true);
    assert!(world.script_state(a).unwrap().disabled_events.is_empty());
    world.set_event_enabled(OBJECT_INVALID, 7, false);
}

/// The animation event "VFXInstant" (`CCObject::OnAnimEventVFXInstant` 0x00696DE0) plays a visual effect once, the row
/// in the event's string, and keeps none on the object; a row of 0 and a model drawn above level 2 play nothing.
#[test]
fn a_vfx_instant_event_plays_its_row_once_and_keeps_nothing() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    world.insert_model_level(c, 3);
    {
        let mut f = crate::scripting::delivery::functions(&mut world);
        crate::world::objects::script_commands::anim_event_vfx_instant(&mut f.game, c, "0");
        crate::world::objects::script_commands::anim_event_vfx_instant(&mut f.game, c, "1514");
        assert!(f.game.world.visuals().played_once().is_empty());
        f.game.world.insert_model_level(c, 0);
        crate::world::objects::script_commands::anim_event_vfx_instant(&mut f.game, c, "1514");
    }
    assert_eq!(world.visuals().played_once().len(), 1);
    let (target, e) = &world.visuals().played_once()[0];
    assert_eq!((*target, e.script.ints(), e.creator), (c, &[1514][..], c));
    // Listed as every effect is (0x007A1920), it is gone at the holder's next age (0x007A0B10).
    crate::game::effects::age::expire_effects(&mut crate::scripting::delivery::functions(&mut world).game);
    assert!(world.effects(c).unwrap().is_empty());
}
