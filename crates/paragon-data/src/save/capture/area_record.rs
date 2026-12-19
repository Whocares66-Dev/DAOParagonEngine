//! An area's record for a save.

use crate::save::capture::object_records::{
    creature_of_with_commands, effects_of, is_active, object_pose, placeable_of_with_commands, saved_event_script,
    script_variable_table_write_to_save, store_of,
};
use crate::save::savecommand::Live;
use paragon_core::world::World;
use paragon_core::world::objects::trigger::TriggerClass;
use paragon_core::world::state::object::ObjectType;
use paragon_formats::save::{SavedArea, SavedTrigger, SavedWaypoint};

/// The area object's saved struct: what the script world holds in it, and from `fixtures` what its load made that the
/// script world does not hold (the triggers' classes and points). The struct holds every list of the area (`whole`), as
/// the engine's writer 0x00683C80 writes it, when `fixtures` are this area's, the audio host's fields laid over by
/// [`AudioNow`]; else the triggers go without their shapes and the earlier struct's audio is carried ([`keep_audio`]).
pub fn area_of(world: &World, area: u32, fixtures: &crate::save::area::Fixtures, live: Live<'_>) -> Option<SavedArea> {
    area_of_with_commands(world, area, fixtures, live, true)
}

/// Like [`area_of`], controlling whether object commands and current action queues are saved
/// (`CCObject::SaveToStruct` 0x00697EE0 writes them only when `SaveMarks::writing()` is set, writing empty lists and
/// blank queues during area-list swaps).
pub fn area_of_with_commands(
    world: &World,
    area: u32,
    fixtures: &crate::save::area::Fixtures,
    live: Live<'_>,
    save_commands: bool,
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
    // The area's object-id array in its own order (`CCArea` +0x694, the list kept sorted by x: `WriteToSave` 0x00683C80
    // walks it from the first, 0x00683EAD), so each saved list is in the order the area's load puts its objects back
    // in.
    for id in world.objects_by_x(area) {
        let (Some(o), Some(place)) = (world.get(id), world.place(id)) else {
            continue;
        };
        if place.area != area || travelling.contains(&id) {
            continue;
        }
        match o.kind {
            ObjectType::Creature => {
                out.creatures
                    .extend(creature_of_with_commands(world, id, false, live, save_commands));
            }
            ObjectType::Placeable => {
                out.placeables
                    .push(placeable_of_with_commands(world, id, o, place, live, save_commands));
            }
            ObjectType::Trigger => {
                let Some(state) = world.script_state(id) else {
                    continue;
                };
                let (position, orientation) = object_pose(world, id, o, place);
                let (commands, current_command, current_subactions) = if save_commands {
                    crate::save::savecommand::commands_of(world, id, live)
                } else {
                    (Vec::new(), None, None)
                };
                let shape = fixtures.triggers.get(&id).filter(|_| whole);
                let (detect_check, disarm_check, music) = match world.trigger(id).map(|t| &t.class) {
                    Some(TriggerClass::Trap(trap)) => (Some(trap.checks.detection), Some(trap.checks.disarm), None),
                    // A music region's states and delays (its writer 0x00799FA0), not whether one is inside.
                    Some(TriggerClass::MusicVolume(m)) => (
                        None,
                        None,
                        Some(paragon_formats::save::SavedMusic {
                            enter_state: Some(m.enter_state),
                            exit_state: Some(m.exit_state),
                            enter_delay_s: Some(m.enter_delay_s),
                            exit_delay_s: Some(m.exit_delay_s),
                        }),
                    ),
                    _ => (None, None, None),
                };
                let trigger_type = shape
                    .map(|s| s.trigger_type)
                    .or_else(|| world.trigger(id).map(|t| t.class.kind()).filter(|&k| k != 0));
                out.triggers.push(SavedTrigger {
                    commands,
                    current_command,
                    current_subactions,
                    id: Some(id),
                    kind: paragon_core::world::area::trigger_save_label(trigger_type).to_string(),
                    template: Some(o.resref.clone()),
                    tag: Some(o.tag.clone()),
                    position: Some(position),
                    orientation: Some(orientation),
                    active: Some(is_active(world, id)),
                    event_script: Some(saved_event_script(Some(state))),
                    // Each point less the trigger's place, x, y and z, as the engine's writer keeps it (0x00799E10).
                    geometry: shape.map_or_default(|s| s.geometry.clone()),
                    vars: script_variable_table_write_to_save(&state.locals),
                    trigger_type,
                    detect_check,
                    disarm_check,
                    // The reverb and sounds regions' fields are the audio host's (`AudioNow`).
                    reverb: None,
                    sounds: Vec::new(),
                    music,
                });
            }
            ObjectType::Store => out.stores.push(store_of(world, id, o, place)),
            ObjectType::AreaOfEffect => out.aoe_objects.extend(
                world
                    .script_state(id)
                    .and_then(|state| crate::save::savegame::area_overlay::aoe_of(o, world.aoe(id), place, state)),
            ),
            ObjectType::Waypoint => {
                let (position, orientation) = object_pose(world, id, o, place);
                out.waypoints.push(SavedWaypoint {
                    id: Some(id),
                    tag: Some(o.tag.clone()),
                    position: Some(position),
                    orientation: Some(orientation),
                    active: Some(is_active(world, id)),
                    map_note: crate::save::map_notes::saved_map_note_of(world.waypoint(id)),
                });
            }
            _ => {}
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save::test_support::bare_area;
    use paragon_core::math::Vec3;

    /// `CCArea::WriteToSave` (0x00683C80) writes the area's +0x23C as AreaMinImportance (0x00684092), and its lists in
    /// the order of the area's object-id array (0x00683EAD), which is kept sorted by x.
    #[test]
    fn ccarea_write_to_save_writes_the_minimum_importance_and_the_lists_in_the_areas_order() {
        /// Fixture: a minimum importance.
        const FIXTURE_MIN: i32 = 1;
        /// Fixture: x positions that put the later-made creature first.
        const FIXTURE_XS: [f32; 2] = [5.0, 1.0];
        let (mut world, area) = bare_area();
        let [first, second] =
            FIXTURE_XS.map(|x| world.add(ObjectType::Creature, "c", "tst_c", area, Vec3::new(x, 0.0, 0.0)));
        let fixtures = crate::save::area::Fixtures::default();
        let saved = area_of(&world, area, &fixtures, &|_, _| None).unwrap();
        assert_eq!(
            saved.min_creature_importance, None,
            "an area whose creatures were not chosen has none"
        );
        assert_eq!(
            saved.creatures.iter().map(|c| c.id).collect::<Vec<_>>(),
            [Some(second), Some(first)]
        );
        world.set_min_importance(area, FIXTURE_MIN);
        let saved = area_of(&world, area, &fixtures, &|_, _| None).unwrap();
        assert_eq!(saved.min_creature_importance, Some(FIXTURE_MIN));
    }

    /// 0x00683D5A, 0x00683D6A: the area's struct carries its id (field 0x17) and its changed variables only.
    #[test]
    fn ccarea_write_to_save_0x00683d6a_writes_the_areas_id_and_changed_variables() {
        let (mut world, area) = bare_area();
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

    /// 0x00683F0D, 0x00683F14: a creature of the party pool is not written with the area, even one standing in it out
    /// of the active party; a non-party follower is.
    #[test]
    fn ccarea_write_to_save_0x00683f14_leaves_the_party_pool_out_and_keeps_a_non_party_follower() {
        let (mut world, area) = bare_area();
        let here = |w: &mut World, x: f32| w.add(ObjectType::Creature, "c", "tst_c", area, Vec3::new(x, 0.0, 0.0));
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
            [Some(follower), Some(stranger)]
        );
    }

    /// 0x00683F4B-0x006845BE: each object goes in its class's list, a placeable, a trigger and a waypoint each in their
    /// own, and an object of another area in none.
    #[test]
    fn ccarea_write_to_save_0x00683f4b_sorts_each_object_into_its_classs_list() {
        let (mut world, area) = bare_area();
        let other = world.add(
            ObjectType::Area,
            "tst_other",
            "tst_other",
            0,
            paragon_core::math::Vec3::ZERO,
        );
        let at = |x: f32| Vec3::new(x, 0.0, 0.0);
        let placeable = world.add(ObjectType::Placeable, "p", "tst_p", area, at(1.0));
        let trigger = world.add(ObjectType::Trigger, "t", "tst_t", area, at(2.0));
        let waypoint = world.add(ObjectType::Waypoint, "w", "tst_w", area, at(3.0));
        world.add(ObjectType::Placeable, "elsewhere", "tst_p", other, at(4.0));
        let saved = area_of(&world, area, &Default::default(), &|_, _| None).unwrap();
        assert_eq!(
            saved.placeables.iter().map(|p| p.id).collect::<Vec<_>>(),
            [Some(placeable)]
        );
        assert_eq!(saved.triggers.iter().map(|t| t.id).collect::<Vec<_>>(), [Some(trigger)]);
        assert_eq!(
            saved.waypoints.iter().map(|w| w.id).collect::<Vec<_>>(),
            [Some(waypoint)]
        );
        assert!(saved.creatures.is_empty());
    }

    /// The trigger's class: an audio region's (3, the reverb region).
    const REVERB_REGION: i32 = 3;

    /// 0x00684201, 0x0068420B: a trigger's struct is of its class, so with the area's own load at hand it keeps its
    /// class and its points.
    #[test]
    fn ccarea_write_to_save_0x00684201_a_trigger_keeps_its_class() {
        let (mut world, area) = bare_area();
        let trigger = world.add(ObjectType::Trigger, "t", "tst_t", area, Vec3::ZERO);
        let mut fixtures = crate::save::area::Fixtures::default();
        fixtures.areas.insert(area);
        let geometry = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]];
        fixtures.triggers.insert(
            trigger,
            crate::save::area::TriggerShape {
                trigger_type: REVERB_REGION,
                geometry: geometry.clone(),
            },
        );
        let saved = area_of(&world, area, &fixtures, &|_, _| None).unwrap();
        let t = &saved.triggers[0];
        assert_eq!(t.trigger_type, Some(REVERB_REGION));
        // CCTriggerAudioReverb::RegisterSaveStruct (0x0079BBF0) registers 0x52415254, TRAR.
        assert_eq!(t.kind, "TRAR");
        assert_eq!(t.geometry, geometry);
    }

    /// 0x00684603, 0x00684620: the explored map is the area's explored grid's bytes, one an element, as they are.
    #[test]
    fn ccarea_write_to_save_0x00684620_writes_the_explored_grids_bytes() {
        let (mut world, area) = bare_area();
        let bits = vec![0x01, 0xFF, 0x00, 0x80];
        world.interface_mut().explored.insert("tst_area".into(), bits.clone());
        let saved = area_of(&world, area, &Default::default(), &|_, _| None).unwrap();
        assert_eq!(saved.explored, bits);
    }

    /// `CCTriggerTrap::SaveToStruct` (0x00799EE0, fields 16105/16106): a trap trigger's detection and disarm checks are
    /// written and survive `.das`; `CCTriggerTrap::LoadFromStruct` (0x0079A9B0) reads only the base trigger's struct
    /// (0x0079A7E0), so a load leaves the checks the trap has.
    #[test]
    fn trap_trigger_checks_are_written_and_not_read_back() {
        use crate::save::savegame::{SavedObject, saved_objects::apply_saved};
        use crate::save::test_support::{hero_save, through_das};
        use paragon_core::scripting::delivery::functions;
        use paragon_core::world::objects::trigger::TriggerClass;

        let (mut world, area) = bare_area();
        let trigger = world.add(ObjectType::Trigger, "trp_1", "trg_trap", area, Vec3::ZERO);
        world.trigger_mut(trigger).unwrap().class = TriggerClass::made(2);
        let checks = |w: &World, id: u32| match &w.trigger(id).unwrap().class {
            TriggerClass::Trap(t) => (t.checks.detection, t.checks.disarm),
            other => panic!("expected Trap, got {other:?}"),
        };
        let made = checks(&world, trigger);
        if let TriggerClass::Trap(trap) = &mut world.trigger_mut(trigger).unwrap().class {
            trap.checks.detection = 37;
            trap.checks.disarm = 51;
        }
        let captured_area = area_of(&world, area, &Default::default(), &|_, _| None).unwrap();
        let mut save = hero_save();
        save.areas.push(captured_area);
        let reloaded = through_das(&save);
        let trig_saved = &reloaded.area("tst_area").expect("das").triggers[0];
        assert_eq!(
            (
                trig_saved.kind.as_str(),
                trig_saved.detect_check,
                trig_saved.disarm_check
            ),
            ("TRTP", Some(37), Some(51))
        );
        let (mut fresh, fresh_area) = bare_area();
        let fresh_id = fresh.add(ObjectType::Trigger, "trp_1", "trg_trap", fresh_area, Vec3::ZERO);
        fresh.trigger_mut(fresh_id).unwrap().class = TriggerClass::made(2);
        apply_saved(
            &mut functions(&mut fresh),
            fresh_id,
            &SavedObject::Trigger(Box::new(trig_saved.clone())),
            None,
        );
        assert_eq!(checks(&fresh, fresh_id), made);
    }

    /// `area_of_with_commands(..., false)` omits command queues and current action queues on creatures, placeables,
    /// and triggers, matching `CCObject::SaveToStruct` (0x00697EE0) when `saveStep == 0` during area-list swaps.
    #[test]
    fn area_of_with_commands_false_omits_commands_on_all_object_kinds() {
        use paragon_core::game::commands::{CommandData, WAIT};

        let (mut world, area) = bare_area();
        let creature = world.add(ObjectType::Creature, "npc", "npc", area, Vec3::ZERO);
        let placeable = world.add(ObjectType::Placeable, "door", "door", area, Vec3::ZERO);
        let trigger = world.add(ObjectType::Trigger, "trig", "trig", area, Vec3::ZERO);
        for id in [creature, placeable, trigger] {
            for ms in [1000, 2000] {
                world.add_command(
                    id,
                    CommandData {
                        kind: WAIT,
                        ints: vec![ms],
                        ..CommandData::default()
                    },
                );
            }
            world.start_next(id, &paragon_core::game::NoTables);
        }

        let fixtures = crate::save::area::Fixtures::default();
        let with_cmds = area_of_with_commands(&world, area, &fixtures, &|_, _| None, true).unwrap();
        assert!(!with_cmds.creatures[0].commands.is_empty());
        assert!(with_cmds.creatures[0].current_command.is_some());
        assert!(!with_cmds.placeables[0].commands.is_empty());
        assert!(with_cmds.placeables[0].current_command.is_some());
        assert!(!with_cmds.triggers[0].commands.is_empty());
        assert!(with_cmds.triggers[0].current_command.is_some());

        let without_cmds = area_of_with_commands(&world, area, &fixtures, &|_, _| None, false).unwrap();
        assert!(without_cmds.creatures[0].commands.is_empty());
        assert!(without_cmds.creatures[0].current_command.is_none());
        assert!(without_cmds.creatures[0].current_subactions.is_none());
        assert!(without_cmds.placeables[0].commands.is_empty());
        assert!(without_cmds.placeables[0].current_command.is_none());
        assert!(without_cmds.placeables[0].current_subactions.is_none());
        assert!(without_cmds.triggers[0].commands.is_empty());
        assert!(without_cmds.triggers[0].current_command.is_none());
        assert!(without_cmds.triggers[0].current_subactions.is_none());
    }
}
