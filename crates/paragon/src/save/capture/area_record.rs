//! An area's record for a save.

use crate::save::capture::object_records::{
    creature_of, effects_of, placeable_of, script_variable_table_write_to_save, store_of,
};
use crate::save::savecommand::Live;
use bevy::prelude::*;
use daolib_sys::save::{SavedArea, SavedTrigger, SavedWaypoint};
use paragon_core::world::World;
use paragon_core::world::state::object::ObjectType;

/// The area object's saved struct: what the script world holds in it, and from `fixtures` what its load made that the script
/// world does not hold (the triggers' classes and points). The struct holds every list of the area (`whole`), as the engine's
/// writer 0x00683C80 writes it, when `fixtures` are this area's, the audio host's fields laid over by [`AudioNow`]; else the
/// triggers go without their shapes and the earlier struct's audio is carried ([`keep_audio`]).
pub(crate) fn area_of(
    world: &World,
    area: u32,
    fixtures: &crate::world::area::Fixtures,
    live: Live<'_>,
) -> Option<SavedArea> {
    let a = world.get(area)?;
    let travelling = paragon_core::game::party::membership::travelling(world);
    let whole = fixtures.areas.contains(&area);
    let mut out = SavedArea {
        whole,
        tag: a.tag.clone(),
        id: area,
        vars: script_variable_table_write_to_save(&world.script_state(area)?.locals),
        effects: effects_of(world.effects(area)?),
        // What the party has explored (SavegameAreaMap), as the fog keeps it.
        explored: world
            .interface()
            .explored
            .get(&a.tag.to_ascii_lowercase())
            .cloned()
            .unwrap_or_default(),
        // AreaMinImportance (0x3E94) from the area's +0x23C (0x00684092).
        min_creature_importance: world.creature_filter(area).min_importance,
        // The rooms the party has seen in it (+0x460, field 0x3E92), which the area keeps.
        rooms_viewed: world
            .rooms_ever_seen(area)
            .iter()
            .filter_map(|&r| u32::try_from(r).ok())
            .collect(),
        ..SavedArea::default()
    };
    // The area's object-id array in its own order (`CCArea` +0x694, the list kept sorted by x: `WriteToSave` 0x00683C80 walks it
    // from the first, 0x00683EAD), so each saved list is in the order the area's load puts its objects back in.
    for id in world.objects_by_x(area) {
        let (Some(o), Some(place)) = (world.get(id), world.place(id)) else {
            continue;
        };
        if place.area != area || travelling.contains(&id) {
            continue;
        }
        match o.kind {
            ObjectType::Creature => out.creatures.extend(creature_of(world, id, false, live)),
            ObjectType::Placeable => out.placeables.push(placeable_of(world, id, o, place, live)),
            ObjectType::Trigger => {
                let Some(state) = world.script_state(id) else {
                    continue;
                };
                let (commands, current_command, current_subactions) =
                    crate::save::savecommand::commands_of(world, id, live);
                let shape = fixtures.triggers.get(&id).filter(|_| whole);
                out.triggers.push(SavedTrigger {
                    commands,
                    current_command,
                    current_subactions,
                    id,
                    kind: paragon_core::world::area::trigger_save_label(shape.map(|s| s.trigger_type)).to_string(),
                    template: o.resref.clone(),
                    tag: o.tag.clone(),
                    position: place.position.to_array(),
                    orientation: place.saved_rotation(o, world.placeable(id)).to_array(),
                    active: world.activity(id).is_some_and(|a| a.active),
                    event_script: state.script.clone(),
                    // Each point less the trigger's place, x, y and z, as the engine's writer keeps it (0x00799E10).
                    geometry: shape.map(|s| s.geometry.clone()).unwrap_or_default(),
                    vars: script_variable_table_write_to_save(&state.locals),
                    trigger_type: shape.map(|s| s.trigger_type),
                    // The audio regions' fields are the audio host's (`AudioNow`).
                    reverb: None,
                    sounds: Vec::new(),
                    music: None,
                });
            }
            ObjectType::Store => out.stores.push(store_of(world, id, o, place)),
            ObjectType::AreaOfEffect => out.aoe_objects.extend(
                world
                    .script_state(id)
                    .and_then(|state| crate::save::savegame::area_overlay::aoe_of(o, world.aoe(id), place, state)),
            ),
            ObjectType::Waypoint => out.waypoints.push(SavedWaypoint {
                id,
                tag: o.tag.clone(),
                position: place.position.to_array(),
                orientation: place.saved_rotation(o, world.placeable(id)).to_array(),
                active: world.activity(id).is_some_and(|a| a.active),
                map_note: crate::ui::fog::map_note_of(world.waypoint(id)),
            }),
            _ => {}
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vector::ToCore;

    /// `CCArea::WriteToSave` (0x00683C80) writes the area's +0x23C as AreaMinImportance (0x00684092), and its lists in the order of
    /// the area's object-id array (0x00683EAD), which is kept sorted by x.
    #[test]
    fn ccarea_write_to_save_writes_the_minimum_importance_and_the_lists_in_the_areas_order() {
        /// Fixture: a minimum importance.
        const FIXTURE_MIN: i32 = 1;
        /// Fixture: x positions that put the later-made creature first.
        const FIXTURE_XS: [f32; 2] = [5.0, 1.0];
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst_area",
            "tst_area",
            0,
            paragon_core::math::Vec3::ZERO,
        );
        let [first, second] =
            FIXTURE_XS.map(|x| world.add(ObjectType::Creature, "c", "tst_c", area, Vec3::new(x, 0.0, 0.0).core()));
        let fixtures = crate::world::area::Fixtures::default();
        let saved = area_of(&world, area, &fixtures, &|_, _| None).unwrap();
        assert_eq!(
            saved.min_creature_importance, None,
            "an area whose creatures were not chosen has none"
        );
        assert_eq!(
            saved.creatures.iter().map(|c| c.id).collect::<Vec<_>>(),
            [second, first]
        );
        world.set_min_importance(area, FIXTURE_MIN);
        let saved = area_of(&world, area, &fixtures, &|_, _| None).unwrap();
        assert_eq!(saved.min_creature_importance, Some(FIXTURE_MIN));
    }

    /// A world with one area, "tst_area"; its id.
    fn one_area(world: &mut World) -> u32 {
        world.add(
            ObjectType::Area,
            "tst_area",
            "tst_area",
            0,
            paragon_core::math::Vec3::ZERO,
        )
    }

    /// 0x00683D5A, 0x00683D6A: the area's struct carries its id (field 0x17) and its changed variables only.
    #[test]
    fn ccarea_write_to_save_0x00683d6a_writes_the_areas_id_and_changed_variables() {
        let mut world = World::default();
        let area = one_area(&mut world);
        let locals = &mut world.script_state_mut(area).unwrap().locals;
        locals.ints.declare("DECLARED".into(), 5);
        locals.ints.insert("SET".into(), 3);
        let saved = area_of(&world, area, &Default::default(), &|_, _| None).unwrap();
        assert_eq!(saved.id, area);
        assert_eq!(
            saved.vars.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(),
            ["SET"],
            "a variable never set is not written"
        );
    }

    /// The script's FOLLOWER_STATE_AVAILABLE: a follower in the pool, not in the active party.
    const FOLLOWER_AVAILABLE: i32 = 2;

    /// 0x00683F0D, 0x00683F14: a creature of the party pool is not written with the area, even one standing in it out of the
    /// active party; a non-party follower is.
    #[test]
    fn ccarea_write_to_save_0x00683f14_leaves_the_party_pool_out_and_keeps_a_non_party_follower() {
        let mut world = World::default();
        let area = one_area(&mut world);
        let here =
            |w: &mut World, x: f32| w.add(ObjectType::Creature, "c", "tst_c", area, Vec3::new(x, 0.0, 0.0).core());
        let pooled = here(&mut world, 1.0);
        let follower = here(&mut world, 2.0);
        let stranger = here(&mut world, 3.0);
        paragon_core::game::party::membership::set_follower_state(&mut world, pooled, FOLLOWER_AVAILABLE);
        assert!(paragon_core::game::party::membership::add_non_party_follower(
            &mut paragon_core::scripting::delivery::functions(&mut world).game,
            follower
        ));
        let saved = area_of(&world, area, &Default::default(), &|_, _| None).unwrap();
        assert_eq!(
            saved.creatures.iter().map(|c| c.id).collect::<Vec<_>>(),
            [follower, stranger]
        );
    }

    /// 0x00683F4B-0x006845BE: each object goes in its class's list, a placeable, a trigger and a waypoint each in their own,
    /// and an object of another area in none.
    #[test]
    fn ccarea_write_to_save_0x00683f4b_sorts_each_object_into_its_classs_list() {
        let mut world = World::default();
        let area = one_area(&mut world);
        let other = world.add(
            ObjectType::Area,
            "tst_other",
            "tst_other",
            0,
            paragon_core::math::Vec3::ZERO,
        );
        let at = |x: f32| Vec3::new(x, 0.0, 0.0).core();
        let placeable = world.add(ObjectType::Placeable, "p", "tst_p", area, at(1.0));
        let trigger = world.add(ObjectType::Trigger, "t", "tst_t", area, at(2.0));
        let waypoint = world.add(ObjectType::Waypoint, "w", "tst_w", area, at(3.0));
        world.add(ObjectType::Placeable, "elsewhere", "tst_p", other, at(4.0));
        let saved = area_of(&world, area, &Default::default(), &|_, _| None).unwrap();
        assert_eq!(saved.placeables.iter().map(|p| p.id).collect::<Vec<_>>(), [placeable]);
        assert_eq!(saved.triggers.iter().map(|t| t.id).collect::<Vec<_>>(), [trigger]);
        assert_eq!(saved.waypoints.iter().map(|w| w.id).collect::<Vec<_>>(), [waypoint]);
        assert!(saved.creatures.is_empty());
    }

    /// The trigger's class: an audio region's (3, the reverb region).
    const REVERB_REGION: i32 = 3;

    /// 0x00684201, 0x0068420B: a trigger's struct is of its class, so with the area's own load at hand it keeps its class and
    /// its points.
    #[test]
    fn ccarea_write_to_save_0x00684201_a_trigger_keeps_its_class() {
        let mut world = World::default();
        let area = one_area(&mut world);
        let trigger = world.add(ObjectType::Trigger, "t", "tst_t", area, Vec3::ZERO.core());
        let mut fixtures = crate::world::area::Fixtures::default();
        fixtures.areas.insert(area);
        let geometry = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]];
        fixtures.triggers.insert(
            trigger,
            crate::world::area::TriggerShape {
                trigger_type: REVERB_REGION,
                geometry: geometry.clone(),
            },
        );
        let saved = area_of(&world, area, &fixtures, &|_, _| None).unwrap();
        let t = &saved.triggers[0];
        assert_eq!(t.trigger_type, Some(REVERB_REGION));
        assert_eq!(
            t.kind,
            paragon_core::world::area::trigger_save_label(Some(REVERB_REGION))
        );
        assert_eq!(t.geometry, geometry);
    }

    /// 0x00684603, 0x00684620: the explored map is the area's explored grid's bytes, one an element, as they are.
    #[test]
    fn ccarea_write_to_save_0x00684620_writes_the_explored_grids_bytes() {
        let mut world = World::default();
        let area = one_area(&mut world);
        let bits = vec![0x01, 0xFF, 0x00, 0x80];
        world.interface_mut().explored.insert("tst_area".into(), bits.clone());
        let saved = area_of(&world, area, &Default::default(), &|_, _| None).unwrap();
        assert_eq!(saved.explored, bits);
    }
}
