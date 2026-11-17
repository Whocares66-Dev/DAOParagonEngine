//! The world map's script commands' handlers (a pin's status and name, the player's pin, the primary and secondary maps, opening, closing and travelling), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::OBJECT_INVALID;
use std::sync::Arc;

impl Functions<'_> {
    // SetWorldMapLocationStatus 0x0066DC90 (over 0x0066DA00): the status, and the flash only the first time a pin becomes active.
    pub(crate) fn set_world_map_location_status(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let pin = m.pop_object()?;
        let status = m.pop_int()?;
        // SETWORLDMAPLOCATIONSTATUS 0x0066DC90: the suppress-flash flag is popped for more than 2 arguments alone,
        // else FALSE (`CMP argc,2 / JLE` at 0x0066DCD2).
        let suppress = (if args > 2 { m.pop_int()? } else { 0 }) != 0;
        self.world.set_world_map_location_status(pin, status, suppress);
        Ok(())
    }

    // SetWorldMapPlayerLocation 0x00664EF0: only a pin in that map's own pin list becomes its player pin.
    pub(crate) fn set_world_map_player_location(&mut self, m: &mut Machine) -> Result<(), String> {
        let map = m.pop_object()?;
        let pin = m.pop_object()?;
        let wm = &mut self.world.interface.world_map;
        if wm.maps.get(&map).is_some_and(|m| m.pins.contains(&pin)) {
            wm.maps.get_mut(&map).expect("checked").player = pin;
        }
        Ok(())
    }

    // SetWorldMapGuiStatus 0x00664EB0 (ForScript_SetWorldMapGuiStatus 0x006FFB00, the attribute's setter): WorldMap +0x98 stored as given, no range check.
    // A failed pop fails the script (-639). With no module there is no world map (`GetWorldMap` 0x005D57E0 null, `JZ` at
    // 0x00664EDA): the int is popped and nothing is set.
    pub(crate) fn set_world_map_gui_status(&mut self, m: &mut Machine) -> Result<(), String> {
        let status = m.pop_int()?;
        if self.world.get(self.world.module()).is_some() {
            self.world.interface.world_map.gui_status = status;
        }
        Ok(())
    }

    // OpenPrimaryWorldMap 0x00664FD0 (over 0x006FFF40): the full-screen GUI message for the WorldMap scene; no check of a primary map.
    // With no module there is no world map (`GetWorldMap` 0x005D57E0 null, `JZ` at 0x00664FDD): nothing is sent and the
    // command succeeds.
    pub(crate) fn open_primary_world_map(&mut self) -> Result<(), String> {
        if self.world.get(self.world.module()).is_some() {
            self.world.interface.world_map.open = true;
        }
        Ok(())
    }

    // ClosePrimaryWorldMap 0x00664FF0 (ForScript_ClosePrimaryWorldMap 0x006FFFF0): HideGUIScreenMessage("WorldMap").
    // With no module there is no world map (`GetWorldMap` 0x005D57E0 null, `JZ` at 0x00664FFD): nothing is sent and the
    // command succeeds.
    pub(crate) fn close_primary_world_map(&mut self) -> Result<(), String> {
        if self.world.get(self.world.module()).is_some() {
            self.world.interface.world_map.open = false;
        }
        Ok(())
    }

    // SetWorldMapLocationLocName 0x006651C0: the pin's name attribute set to the string id, unchecked against the talk table.
    // The object is popped first, the int second; a failed pop fails the script (-639). The pin is taken by id as a map
    // location (`GetMapLocationById` 0x005D5A50: a type 17 object, else none and nothing is set, `JZ` at 0x00665232); no
    // module check. The id goes into a `LocString` as its bits (`LocString::LocString` 0x004D1C70 takes a uint): a
    // negative int is that id, not a refusal.
    pub(crate) fn set_world_map_location_loc_name(&mut self, m: &mut Machine) -> Result<(), String> {
        let pin = m.pop_object()?;
        let id = m.pop_int()?;
        if let Some(p) = self.world.interface.world_map.pins.get_mut(&pin) {
            p.name = id as u32;
        }
        Ok(())
    }

    // WorldMapStartTravelling 0x00665060: the area and waypoint strings, then the source pin (-1 when the call has two
    // arguments, its default put in `Functions::call`); a failed pop fails the script (-639). The pin is taken by id as a
    // map location (`GetMapLocationById` 0x005D5A50: a type 17 object, else none, `build_route`'s pin test), and
    // `WorldMap::StartTravelling` 0x00700990 runs with them on the module's world map. With no module there is no
    // world map (`GetWorldMap` 0x005D57E0 null, `JZ` at 0x00665141): the arguments are popped and nothing else is done.
    pub(crate) fn world_map_start_travelling(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let area: Arc<str> = m.pop_string()?;
        let waypoint: Arc<str> = m.pop_string()?;
        // WORLDMAPSTARTTRAVELLING 0x00665060: the source pin is popped for more than 2 arguments alone (`006650ff CMP
        // argc,2 / JLE`), else it stays -1 (set at 0x00665104), no pin.
        let source_override = if args > 2 { m.pop_object()? } else { OBJECT_INVALID };
        if self.world.get(self.world.module()).is_none() {
            return Ok(());
        }
        let travel = &mut self.world.interface.world_map.travel;
        // A random encounter only when both are given.
        let encounter = !area.is_empty() && !waypoint.is_empty();
        travel.area = area.to_string();
        travel.waypoint = waypoint.to_string();
        travel.state = if encounter { 1 } else { 2 };
        travel.started = false;
        self.world.interface.world_map.open = true;
        self.world.build_route(encounter, source_override);
        Ok(())
    }

    // WorldMapCompleteRandomEncounter 0x006651A0 (over 0x00700A60): the travel state 2 and OpenPrimaryWorldMap. With no
    // module there is no world map (`GetWorldMap` 0x005D57E0 null, `JZ` at 0x006651AD): nothing is done and the command
    // succeeds.
    pub(crate) fn world_map_complete_random_encounter(&mut self) -> Result<(), String> {
        if self.world.get(self.world.module()).is_some() {
            self.world.world_map_complete_random_encounter();
        }
        Ok(())
    }

    /// SetWorldMapPrimary (`ScriptCommand::SETWORLDMAPPRIMARY` 0x00664F50 over
    /// `ScriptBackend::ForScript_SetWorldMapPrimary` 0x00700D80): the object popped; the map by id (none when it is
    /// not a map) made the primary map, then the pins' refresh (0x00700A90). A failed pop fails the script (-639).
    /// With no module there is no world map (`GetWorldMap` 0x005D57E0 null, `JZ` at 0x00664F7A): the object is popped
    /// and nothing is set or refreshed.
    pub(crate) fn set_world_map_primary(&mut self, m: &mut Machine) -> Result<(), String> {
        let map = m.pop_object()?;
        if self.world.get(self.world.module()).is_none() {
            return Ok(());
        }
        let wm = &mut self.world.interface.world_map;
        wm.primary = if wm.maps.contains_key(&map) {
            map
        } else {
            OBJECT_INVALID
        };
        self.world.refresh_player_pins();
        Ok(())
    }

    /// SetWorldMapSecondary (`ScriptCommand::SETWORLDMAPSECONDARY` 0x00664F90 over
    /// `ScriptBackend::ForScript_SetWorldMapSecondary` 0x00700DB0, which takes -1 as none): the object popped; the
    /// map by id (none when it is not a map) made the secondary map, then the pins' refresh (0x00700A90). With no
    /// module there is no world map (`GetWorldMap` 0x005D57E0 null, `JZ` at 0x00664FBA): the object is popped and
    /// nothing is set or refreshed.
    pub(crate) fn set_world_map_secondary(&mut self, m: &mut Machine) -> Result<(), String> {
        let map = m.pop_object()?;
        if self.world.get(self.world.module()).is_none() {
            return Ok(());
        }
        let wm = &mut self.world.interface.world_map;
        wm.secondary = if wm.maps.contains_key(&map) {
            map
        } else {
            OBJECT_INVALID
        };
        self.world.refresh_player_pins();
        Ok(())
    }
}

#[cfg(test)]
mod tests {

    use crate::gui::worldmap::{
        LOCATION_ACTIVE, LOCATION_NOT_ACTIVE, PRE_TRANSITION, PinDef, TRAVEL_STATE_ENCOUNTER, TRAVEL_STATE_EVENT,
    };
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::scripting::commands::gui::worldmap_tests_support::tests::{
        CAMP_TO_REDCLIFFE, WM_GUI_STATUS_USE, add_area, def, points, ready_to_travel, run, set_gui_status,
        start_travelling, two_maps_in, world,
    };
    use crate::scripting::commands::names::{CLOSE_PRIMARY_WORLD_MAP, SET_WORLD_MAP_LOCATION_LOC_NAME};
    use crate::scripting::commands::names::{
        OPEN_PRIMARY_WORLD_MAP, SET_WORLD_MAP_LOCATION_STATUS, SET_WORLD_MAP_PLAYER_LOCATION, SET_WORLD_MAP_PRIMARY,
        SET_WORLD_MAP_SECONDARY, WORLD_MAP_COMPLETE_RANDOM_ENCOUNTER, WORLD_MAP_START_TRAVELLING,
    };
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    #[test]
    fn the_commands_set_the_pins_and_the_primary_map() {
        let (mut w, map, camp, lothering) = world();
        run(
            &mut w,
            vec![
                Op::Const(Value::Object(map)),
                Op::Action {
                    command: SET_WORLD_MAP_PRIMARY,
                    args: 1,
                },
                Op::Const(Value::Int(0)),
                Op::Const(Value::Int(2)),
                Op::Const(Value::Object(lothering)),
                Op::Action {
                    command: SET_WORLD_MAP_LOCATION_STATUS,
                    args: 3,
                },
                Op::Const(Value::Object(camp)),
                Op::Const(Value::Object(map)),
                Op::Action {
                    command: SET_WORLD_MAP_PLAYER_LOCATION,
                    args: 2,
                },
                Op::Const(Value::Object(lothering)),
                Op::Const(Value::Object(OBJECT_INVALID)),
                Op::Action {
                    command: SET_WORLD_MAP_PLAYER_LOCATION,
                    args: 2,
                },
                Op::Action {
                    command: OPEN_PRIMARY_WORLD_MAP,
                    args: 0,
                },
                Op::Retn,
            ],
        );
        let wm = &w.interface.world_map;
        assert_eq!(wm.primary, map);
        assert_eq!(wm.pins[&lothering].status, LOCATION_ACTIVE);
        assert_eq!(wm.maps[&map].player, camp);
        assert!(wm.open);
    }

    #[test]
    fn leaving_an_encounter_opens_the_map_to_travel_on() {
        let (mut w, ..) = world();
        // To the encounter: 696 with both strings, the pre-transition asks for the area; the load closes the screen.
        let script = vec![
            Op::Const(Value::Object(OBJECT_INVALID)),
            Op::Const(Value::String("start".into())),
            Op::Const(Value::String("ran270ar".into())),
            Op::Action {
                command: WORLD_MAP_START_TRAVELLING,
                args: 3,
            },
            Op::Retn,
        ];
        run(&mut w, script);
        add_area(&mut w, "ran270ar");
        assert!(w.world_map_pre_transition());
        w.world_map_closed(1);
        w.take_due_events_for_test();
        assert!(!w.interface.world_map.open && w.interface.world_map.travel.state == 0);
        // The exit (sp_module_travel's answer to "rand"): state 2 and the map opened, the pre-transition then raises 92.
        run(
            &mut w,
            vec![
                Op::Action {
                    command: WORLD_MAP_COMPLETE_RANDOM_ENCOUNTER,
                    args: 0,
                },
                Op::Retn,
            ],
        );
        assert_eq!(w.interface.world_map.travel.state, 2);
        assert!(w.interface.world_map.open);
        assert!(w.world_map_pre_transition());
        assert!(w.interface.world_map.travelling);
        assert!(w.take_due_events_for_test().iter().any(|e| e.kind == PRE_TRANSITION));
    }

    #[test]
    fn travelling_ends_in_the_pre_transition() {
        let (mut w, ..) = world();
        // A straight travel: the module is told, once, with no wait for a route.
        let script = vec![
            Op::Const(Value::Object(OBJECT_INVALID)),
            Op::Const(Value::String("".into())),
            Op::Const(Value::String("".into())),
            Op::Action {
                command: WORLD_MAP_START_TRAVELLING,
                args: 3,
            },
            Op::Retn,
        ];
        run(&mut w, script);
        assert_eq!(w.interface.world_map.travel.state, 2);
        assert!(w.interface.world_map.open);
        assert!(!w.interface.world_map.travelling);
        assert!(w.world_map_pre_transition(), "no delay before the pre-transition");
        assert!(w.interface.world_map.travelling, "+0x100 set");
        // 0x00700BD9: no guard, a second message acts as the first did.
        assert!(w.world_map_pre_transition(), "every message acts");
        let raised = w
            .take_due_events_for_test()
            .iter()
            .filter(|e| e.kind == PRE_TRANSITION)
            .count();
        assert_eq!(raised, 2);
        // An encounter: the area transition is asked for, and completing it travels on.
        let script = vec![
            Op::Const(Value::Object(OBJECT_INVALID)),
            Op::Const(Value::String("start".into())),
            Op::Const(Value::String("ran100ar".into())),
            Op::Action {
                command: WORLD_MAP_START_TRAVELLING,
                args: 3,
            },
            Op::Retn,
        ];
        run(&mut w, script);
        assert_eq!(w.interface.world_map.travel.state, 1);
        add_area(&mut w, "ran100ar");
        assert!(w.world_map_pre_transition());
        assert_eq!(w.area_transition, Some(("ran100ar".into(), "start".into())));
        run(
            &mut w,
            vec![
                Op::Action {
                    command: WORLD_MAP_COMPLETE_RANDOM_ENCOUNTER,
                    args: 0,
                },
                Op::Retn,
            ],
        );
        assert_eq!(w.interface.world_map.travel.state, 2);
        assert!(w.world_map_pre_transition());
        w.world_map_closed(1);
        assert_eq!(w.interface.world_map.travel.state, 0);
        assert!(!w.interface.world_map.travelling, "only WorldMapClosed clears +0x100");
    }

    /// WorldMapPreTransitionMessage 0x00700B90: state 1 asks the module for the area (0x00700C2B); one it has not goes to
    /// WorldMapCompleteRandomEncounter (0x00700C46, 0x00700C48): the state 2, the map open, no area transition. A state
    /// other than 1 or 2 (0x00700C6F) does nothing but set +0x100 (0x00700BD9).
    #[test]
    fn world_map_pre_transition_0x00700b90_falls_back_where_the_area_is_unknown() {
        let (mut w, ..) = world();
        let script = vec![
            Op::Const(Value::Object(OBJECT_INVALID)),
            Op::Const(Value::String("start".into())),
            Op::Const(Value::String("nowhere".into())),
            Op::Action {
                command: WORLD_MAP_START_TRAVELLING,
                args: 3,
            },
            Op::Retn,
        ];
        run(&mut w, script);
        w.interface.world_map.open = false;
        assert!(w.world_map_pre_transition());
        assert!(w.area_transition.is_none());
        assert_eq!(w.interface.world_map.travel.state, 2);
        assert!(w.interface.world_map.open);
        assert!(
            w.take_due_events_for_test().is_empty(),
            "the event is the next message's"
        );
        // No travel: +0x100 and nothing else.
        let (mut w, ..) = world();
        assert!(w.world_map_pre_transition());
        assert!(w.interface.world_map.travelling);
        assert!(w.take_due_events_for_test().is_empty() && w.area_transition.is_none());
    }

    /// 0x00665060: the first string popped (0x006650B8) is the area, the second (0x006650F0) the waypoint, given to
    /// StartTravelling in that order (0x00665149, 0x0066514D), which stores them as the travel's.
    #[test]
    fn world_map_start_travelling_0x00665060_pops_the_area_then_the_waypoint() {
        let (mut w, ..) = ready_to_travel();
        let cells = vec![
            Value::Object(OBJECT_INVALID),
            Value::String("wp_start".into()),
            Value::String("ran100ar".into()),
        ];
        assert!(start_travelling(&mut w, cells, 3).is_ok());
        let travel = &w.interface.world_map.travel;
        assert_eq!(travel.area, "ran100ar");
        assert_eq!(travel.waypoint, "wp_start");
    }

    /// 0x00665060: with two arguments (`CMP argc,2 / JLE` at 0x006650FF) no third cell is popped (a pin lying under the
    /// strings stays on the stack) and the pin is -1 (0x00665104): the route starts from the map's player pin.
    #[test]
    fn world_map_start_travelling_0x00665060_with_two_arguments_starts_from_the_players_pin() {
        let (mut w, map, _, lothering, _) = ready_to_travel();
        let under = Value::Object(lothering);
        let cells = vec![under.clone(), Value::String("".into()), Value::String("".into())];
        let stack = start_travelling(&mut w, cells, 2).expect("two arguments are a whole call");
        assert_eq!(stack, [under], "the cell under the strings is not popped");
        let wm = &w.interface.world_map;
        assert_eq!(wm.travel.state, 2);
        assert!(wm.open);
        assert_eq!(wm.maps[&map].after, points(&CAMP_TO_REDCLIFFE));
        assert!(wm.maps[&map].before.is_empty());
    }

    /// 0x00665060: a third argument is popped (0x00665119) and resolved by GetMapLocationById (0x005D5A50): a pin (type
    /// 0x11, 0x005D5A7F) is the route's start; a map's id, an id of no object or -1 gives no location, and the route starts
    /// from the player's pin as with none.
    #[test]
    fn world_map_start_travelling_0x00665060_starts_from_the_third_argument_only_when_it_is_a_pin() {
        let (_, map, _, lothering, _) = ready_to_travel();
        let from_lothering = points(&[(8, 8), (9, 9)]);
        let from_player = points(&CAMP_TO_REDCLIFFE);
        for (id, after) in [
            (lothering, &from_lothering),
            (map, &from_player),
            (12345, &from_player),
            (OBJECT_INVALID, &from_player),
        ] {
            let (mut w, ..) = ready_to_travel();
            let cells = vec![Value::Object(id), Value::String("".into()), Value::String("".into())];
            let stack = start_travelling(&mut w, cells, 3).unwrap();
            assert!(stack.is_empty(), "the third argument is popped");
            assert_eq!(&w.interface.world_map.maps[&map].after, after, "{id}");
        }
    }

    /// 0x00665060: a failed pop, of either string or of the object of a three-argument call, fails the script (-0x27F at
    /// 0x006650DF) before StartTravelling: the travel's strings and state stay and the map is not opened.
    #[test]
    fn world_map_start_travelling_0x00665060_a_failed_pop_travels_nowhere() {
        let calls = [
            // The area is an int.
            vec![Value::Object(OBJECT_INVALID), Value::String("wp".into()), Value::Int(1)],
            // The waypoint is an int.
            vec![
                Value::Object(OBJECT_INVALID),
                Value::Int(1),
                Value::String("ran100ar".into()),
            ],
            // The pin is an int.
            vec![
                Value::Int(1),
                Value::String("wp".into()),
                Value::String("ran100ar".into()),
            ],
        ];
        for cells in calls {
            let (mut w, map, ..) = ready_to_travel();
            assert!(start_travelling(&mut w, cells.clone(), 3).is_err(), "{cells:?}");
            let wm = &w.interface.world_map;
            assert_eq!(wm.travel.state, 0, "{cells:?}");
            assert!(wm.travel.area.is_empty() && wm.travel.waypoint.is_empty(), "{cells:?}");
            assert!(!wm.open, "{cells:?}");
            assert!(
                wm.maps[&map].before.is_empty() && wm.maps[&map].after.is_empty(),
                "{cells:?}"
            );
        }
    }

    /// 0x00665060 → StartTravelling 0x00700990: both strings non-empty make an encounter (state 1, +0xDC and +0xF8 at
    /// 0x007009B5..0x007009C5); either empty, state 2 to the destination; the map is opened either way.
    #[test]
    fn world_map_start_travelling_0x00665060_an_encounter_needs_both_strings() {
        for (area, waypoint, state) in [("ran100ar", "wp", 1), ("ran100ar", "", 2), ("", "wp", 2), ("", "", 2)] {
            let (mut w, map, ..) = ready_to_travel();
            let cells = vec![
                Value::Object(OBJECT_INVALID),
                Value::String(waypoint.into()),
                Value::String(area.into()),
            ];
            assert!(start_travelling(&mut w, cells, 3).is_ok());
            let wm = &w.interface.world_map;
            assert_eq!(wm.travel.state, state, "{area:?} {waypoint:?}");
            assert!(wm.open);
            // An encounter splits the route at it; a straight travel leaves it whole.
            let m = &wm.maps[&map];
            assert_eq!(m.before.len() + m.after.len(), CAMP_TO_REDCLIFFE.len());
            assert_eq!(m.before.is_empty(), state == 2, "{area:?} {waypoint:?}");
            // A map already up stays up (0x00700A45).
            let cells = vec![Value::String(waypoint.into()), Value::String(area.into())];
            assert!(start_travelling(&mut w, cells, 2).is_ok());
            assert!(w.interface.world_map.open);
        }
    }

    /// 0x00665060: with no module GetWorldMap (0x005D57E0) gives null and StartTravelling is skipped (`JZ` at 0x00665141):
    /// the arguments are popped, the command succeeds (0x00665173) and nothing of the travel or the map changes.
    #[test]
    fn world_map_start_travelling_0x00665060_does_nothing_without_a_module() {
        let (mut w, map, ..) = ready_to_travel();
        let module = w.module();
        w.destroy(module);
        let cells = vec![
            Value::Object(OBJECT_INVALID),
            Value::String("wp".into()),
            Value::String("ran100ar".into()),
        ];
        let stack = start_travelling(&mut w, cells, 3).expect("no module is no error");
        assert!(stack.is_empty(), "the arguments are popped");
        let wm = &w.interface.world_map;
        assert_eq!(wm.travel.state, 0);
        assert!(wm.travel.area.is_empty() && wm.travel.waypoint.is_empty());
        assert!(!wm.open);
        assert!(wm.maps[&map].before.is_empty() && wm.maps[&map].after.is_empty());
    }

    /// 0x00665060: success returns 0 (0x00665173) with nothing pushed: what lay under the three arguments is all that is left.
    #[test]
    fn world_map_start_travelling_0x00665060_pushes_nothing() {
        let (mut w, ..) = ready_to_travel();
        let cells = vec![
            Value::Int(7),
            Value::Object(OBJECT_INVALID),
            Value::String("wp".into()),
            Value::String("ran100ar".into()),
        ];
        assert_eq!(start_travelling(&mut w, cells, 3).unwrap(), [Value::Int(7)]);
    }

    /// Runs `SetWorldMapPlayerLocation` over `cells`, given bottom first (the last is the first popped: the map, then the
    /// pin), and gives the stack the script leaves, or its error.
    fn set_player_location(w: &mut World, cells: Vec<Value>) -> Result<Vec<Value>, String> {
        let mut ops: Vec<Op> = cells.into_iter().map(Op::Const).collect();
        ops.push(Op::Action {
            command: SET_WORLD_MAP_PLAYER_LOCATION,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = Functions::new(w);
        let mut m = Machine::default();
        m.run(&script, &mut f).map_err(|e| format!("{e:?}"))?;
        Ok(m.stack().to_vec())
    }

    /// `def`'s map and a second map with one pin of its own: (world, map, camp, lothering, other map, its pin).
    fn two_maps() -> (World, u32, u32, u32, u32, u32) {
        let mut maps = def();
        let mut other = maps[0].clone();
        other.name = "other.map".into();
        other.tag = "wm_other".into();
        other.pins = vec![PinDef {
            tag: "wml_other_a".into(),
            ..maps[0].pins[0].clone()
        }];
        other.trails = Vec::new();
        maps.push(other);
        let mut w = World::default();
        w.add_world_maps(maps);
        let ids = (
            w.by_tag("wm_wow", 0).unwrap(),
            w.by_tag("wml_wow_camp", 0).unwrap(),
            w.by_tag("wml_wow_lothering", 0).unwrap(),
            w.by_tag("wm_other", 0).unwrap(),
            w.by_tag("wml_other_a", 0).unwrap(),
        );
        (w, ids.0, ids.1, ids.2, ids.3, ids.4)
    }

    /// 0x00664EF0: the map is popped first (0x00664EFD), the pin second (0x00664F1C); a cell that is no object at either
    /// pop fails the script (-639 at 0x00664F06) and no player pin is set.
    #[test]
    fn set_world_map_player_location_0x00664ef0_fails_on_a_cell_that_is_no_object() {
        let (mut w, map, _, lothering) = world();
        let before = w.interface.world_map.maps[&map].player;
        // The map's cell an int.
        assert!(set_player_location(&mut w, vec![Value::Object(lothering), Value::Int(map as i32)]).is_err());
        assert_eq!(w.interface.world_map.maps[&map].player, before);
        // The pin's cell an int.
        assert!(set_player_location(&mut w, vec![Value::Int(lothering as i32), Value::Object(map)]).is_err());
        assert_eq!(w.interface.world_map.maps[&map].player, before);
    }

    /// 0x00664EF0 → SetPlayerLocationByPinId 0x007C68E0: a pin in the map's own pin list becomes its player pin; the order
    /// is the map first popped, so the pin lies under it.
    #[test]
    fn set_world_map_player_location_0x00664ef0_sets_a_pin_of_the_maps_own() {
        let (mut w, map, camp, lothering) = world();
        assert!(set_player_location(&mut w, vec![Value::Object(lothering), Value::Object(map)]).is_ok());
        assert_eq!(w.interface.world_map.maps[&map].player, lothering);
        assert!(set_player_location(&mut w, vec![Value::Object(camp), Value::Object(map)]).is_ok());
        assert_eq!(w.interface.world_map.maps[&map].player, camp);
    }

    /// 0x00664EF0: a first object that is no map (GetMapObjectById 0x005D5A00: type 0x13 or null; JZ 0x00664F36) sets
    /// nothing, and the command succeeds; the pin given first and the map second is that case.
    #[test]
    fn set_world_map_player_location_0x00664ef0_does_nothing_when_the_first_is_no_map() {
        let (mut w, map, camp, lothering) = world();
        w.interface.world_map.maps.get_mut(&map).unwrap().player = camp;
        for first in [lothering, OBJECT_INVALID, w.module()] {
            assert!(set_player_location(&mut w, vec![Value::Object(lothering), Value::Object(first)]).is_ok());
            assert_eq!(w.interface.world_map.maps[&map].player, camp, "{first}");
        }
        // Swapped: the map taken as the pin, the pin as the map.
        assert!(set_player_location(&mut w, vec![Value::Object(map), Value::Object(lothering)]).is_ok());
        assert_eq!(w.interface.world_map.maps[&map].player, camp);
    }

    /// 0x007C68E0: a pin that is no map location (JZ 0x007C68FF), or another map's pin (VectorContains false, JZ
    /// 0x007C691A), leaves the map's player pin as it was; the command still succeeds.
    #[test]
    fn set_world_map_player_location_0x00664ef0_keeps_the_pin_for_one_not_in_the_map() {
        let (mut w, map, camp, _, other, other_pin) = two_maps();
        w.interface.world_map.maps.get_mut(&map).unwrap().player = camp;
        for pin in [other_pin, other, OBJECT_INVALID, w.module()] {
            assert!(set_player_location(&mut w, vec![Value::Object(pin), Value::Object(map)]).is_ok());
            assert_eq!(w.interface.world_map.maps[&map].player, camp, "{pin}");
        }
        // The other map takes its own pin.
        assert!(set_player_location(&mut w, vec![Value::Object(other_pin), Value::Object(other)]).is_ok());
        assert_eq!(w.interface.world_map.maps[&other].player, other_pin);
        assert_eq!(w.interface.world_map.maps[&map].player, camp);
    }

    /// 0x00664EF0: no module test and no refresh: a map that is neither primary nor secondary takes the pin, and with no
    /// module the pin is set all the same.
    #[test]
    fn set_world_map_player_location_0x00664ef0_sets_any_map_with_no_module_test() {
        let (mut w, map, camp, lothering, other, _) = two_maps();
        w.interface.world_map.primary = other;
        w.interface.world_map.secondary = OBJECT_INVALID;
        w.interface.world_map.maps.get_mut(&map).unwrap().player = camp;
        let module = w.module();
        w.destroy(module);
        assert!(set_player_location(&mut w, vec![Value::Object(lothering), Value::Object(map)]).is_ok());
        assert_eq!(w.interface.world_map.maps[&map].player, lothering);
    }

    /// 0x00664EF0: success returns 0 (0x00664F44) with both objects popped and nothing pushed.
    #[test]
    fn set_world_map_player_location_0x00664ef0_pushes_nothing() {
        let (mut w, map, _, lothering) = world();
        let stack = set_player_location(
            &mut w,
            vec![Value::Int(9), Value::Object(lothering), Value::Object(map)],
        )
        .unwrap();
        assert_eq!(stack, [Value::Int(9)]);
        // A pair that sets nothing leaves the stack the same.
        let stack = set_player_location(
            &mut w,
            vec![Value::Int(9), Value::Object(lothering), Value::Object(lothering)],
        )
        .unwrap();
        assert_eq!(stack, [Value::Int(9)]);
    }

    /// Runs `SetWorldMapPrimary` over `cells`, given bottom first (the last is the one popped), and gives the stack the
    /// script leaves, or its error.
    fn set_primary(w: &mut World, cells: Vec<Value>) -> Result<Vec<Value>, String> {
        let mut ops: Vec<Op> = cells.into_iter().map(Op::Const).collect();
        ops.push(Op::Action {
            command: SET_WORLD_MAP_PRIMARY,
            args: 1,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = Functions::new(w);
        let mut m = Machine::default();
        m.run(&script, &mut f).map_err(|e| format!("{e:?}"))?;
        Ok(m.stack().to_vec())
    }

    /// 0x00664F50: a cell that is no object fails the script (-639 at 0x00664F64) and the primary map is not touched.
    #[test]
    fn set_world_map_primary_0x00664f50_fails_on_a_cell_that_is_no_object() {
        let (mut w, map, ..) = world();
        w.interface.world_map.primary = map;
        for cell in [Value::Int(map as i32), Value::String("wm_wow".into())] {
            assert!(set_primary(&mut w, vec![cell.clone()]).is_err(), "{cell:?}");
            assert_eq!(w.interface.world_map.primary, map, "{cell:?}");
        }
    }

    /// 0x00664F50 → 0x00700D80: with a module a map becomes the primary (+0x68); the secondary is not touched.
    #[test]
    fn set_world_map_primary_0x00664f50_sets_a_map_as_the_primary() {
        let (mut w, map, _, _, other, _) = two_maps();
        w.interface.world_map.secondary = other;
        assert!(set_primary(&mut w, vec![Value::Object(map)]).is_ok());
        assert_eq!(w.interface.world_map.primary, map);
        assert_eq!(w.interface.world_map.secondary, other);
        assert!(set_primary(&mut w, vec![Value::Object(other)]).is_ok());
        assert_eq!(w.interface.world_map.primary, other);
    }

    /// 0x00700D80: an id that is no map (a pin, the module, none) makes GetMapObjectById 0x005D5A00 give null, and the setter
    /// takes it untested: the primary is cleared.
    #[test]
    fn set_world_map_primary_0x00664f50_clears_the_primary_for_an_id_that_is_no_map() {
        let (mut w, map, camp, ..) = world();
        for id in [camp, w.module(), OBJECT_INVALID] {
            w.interface.world_map.primary = map;
            assert!(set_primary(&mut w, vec![Value::Object(id)]).is_ok(), "{id}");
            assert_eq!(w.interface.world_map.primary, OBJECT_INVALID, "{id}");
        }
    }

    /// 0x00700D80 → RefreshPlayerPins 0x00700A90 (0x00700DA5): on the new primary, the pin whose area is the current area's
    /// tag becomes the player's pin.
    #[test]
    fn set_world_map_primary_0x00664f50_refreshes_the_player_pins() {
        let (mut w, map, camp, lothering) = world();
        let area = w.add(
            ObjectType::Area,
            "lot100ar_lothering",
            "lot100ar_lothering",
            w.module(),
            Vec3::ZERO,
        );
        let hero = w.hero();
        w.get_mut(hero).unwrap().area = area;
        w.interface.world_map.maps.get_mut(&map).unwrap().player = camp;
        assert!(set_primary(&mut w, vec![Value::Object(map)]).is_ok());
        assert_eq!(w.interface.world_map.maps[&map].player, lothering);
    }

    /// 0x00664F50: with no module GetWorldMap 0x005D57E0 gives null (JZ 0x00664F7A): the object is popped, the command
    /// succeeds, and neither the primary nor the player pins change.
    #[test]
    fn set_world_map_primary_0x00664f50_does_nothing_without_a_module() {
        let (mut w, map, camp, _, other, _) = two_maps();
        w.interface.world_map.primary = other;
        w.interface.world_map.maps.get_mut(&map).unwrap().player = camp;
        let module = w.module();
        w.destroy(module);
        let stack = set_primary(&mut w, vec![Value::Object(map)]).expect("no module is no error");
        assert!(stack.is_empty(), "the object is popped");
        assert_eq!(w.interface.world_map.primary, other);
        assert_eq!(w.interface.world_map.maps[&map].player, camp);
        // An id that is no map does not clear it either.
        assert!(set_primary(&mut w, vec![Value::Object(OBJECT_INVALID)]).is_ok());
        assert_eq!(w.interface.world_map.primary, other);
    }

    /// 0x00664F50: success returns 0 (0x00664F87) with nothing pushed: what lay under the object is all that is left.
    #[test]
    fn set_world_map_primary_0x00664f50_pushes_nothing() {
        let (mut w, map, ..) = world();
        let stack = set_primary(&mut w, vec![Value::Int(9), Value::Object(map)]).unwrap();
        assert_eq!(stack, [Value::Int(9)]);
    }

    /// Runs `SetWorldMapSecondary` over `cells`, given bottom first (the last is the one popped), and gives the stack the
    /// script leaves, or its error.
    fn set_secondary(w: &mut World, cells: Vec<Value>) -> Result<Vec<Value>, String> {
        let mut ops: Vec<Op> = cells.into_iter().map(Op::Const).collect();
        ops.push(Op::Action {
            command: SET_WORLD_MAP_SECONDARY,
            args: 1,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = Functions::new(w);
        let mut m = Machine::default();
        m.run(&script, &mut f).map_err(|e| format!("{e:?}"))?;
        Ok(m.stack().to_vec())
    }

    /// 0x00664F90: a cell that is no object fails the script (-639 at 0x00664FA4) and the secondary map is not touched.
    #[test]
    fn set_world_map_secondary_0x00664f90_fails_on_a_cell_that_is_no_object() {
        let (mut w, map, ..) = world();
        w.interface.world_map.secondary = map;
        for cell in [Value::Int(map as i32), Value::String("wm_wow".into())] {
            assert!(set_secondary(&mut w, vec![cell.clone()]).is_err(), "{cell:?}");
            assert_eq!(w.interface.world_map.secondary, map, "{cell:?}");
        }
    }

    /// 0x00664F90: with no module GetWorldMap 0x005D57E0 gives null (JZ 0x00664FBA): the object is popped, the command
    /// succeeds, and neither the secondary nor the player pins change.
    #[test]
    fn set_world_map_secondary_0x00664f90_does_nothing_without_a_module() {
        let (mut w, map, camp, _, other, _) = two_maps();
        w.interface.world_map.secondary = other;
        w.interface.world_map.maps.get_mut(&map).unwrap().player = camp;
        let module = w.module();
        w.destroy(module);
        let stack = set_secondary(&mut w, vec![Value::Object(map)]).expect("no module is no error");
        assert!(stack.is_empty(), "the object is popped");
        assert_eq!(w.interface.world_map.secondary, other);
        assert_eq!(w.interface.world_map.maps[&map].player, camp);
        assert!(set_secondary(&mut w, vec![Value::Object(OBJECT_INVALID)]).is_ok());
        assert_eq!(w.interface.world_map.secondary, other);
    }

    /// 0x00664F90 → 0x00700DB0: with a module a map becomes the secondary (the setter at +0x54 of WorldMap +0x78); the
    /// primary is not touched; success returns 0 with nothing pushed.
    #[test]
    fn set_world_map_secondary_0x00664f90_sets_a_map_as_the_secondary() {
        let (mut w, map, _, _, other, _) = two_maps();
        w.interface.world_map.primary = other;
        let stack = set_secondary(&mut w, vec![Value::Int(9), Value::Object(map)]).unwrap();
        assert_eq!(stack, [Value::Int(9)]);
        assert_eq!(w.interface.world_map.secondary, map);
        assert_eq!(w.interface.world_map.primary, other);
        assert!(set_secondary(&mut w, vec![Value::Object(other)]).is_ok());
        assert_eq!(w.interface.world_map.secondary, other);
    }

    /// 0x00700DB0: -1 sets null (0x00700DEE), and an id that is no map (a pin, the module) makes GetMapObjectById
    /// 0x005D5A00 give null: the secondary is cleared, not kept.
    #[test]
    fn set_world_map_secondary_0x00664f90_clears_the_secondary_for_an_id_that_is_no_map() {
        let (mut w, map, camp, ..) = world();
        for id in [camp, w.module(), OBJECT_INVALID] {
            w.interface.world_map.secondary = map;
            assert!(set_secondary(&mut w, vec![Value::Object(id)]).is_ok(), "{id}");
            assert_eq!(w.interface.world_map.secondary, OBJECT_INVALID, "{id}");
        }
    }

    /// 0x00700DB0 → RefreshPlayerPins 0x00700A90 (0x00700DDC): on the new secondary, the pin whose area is the current
    /// area's tag becomes the player's pin.
    #[test]
    fn set_world_map_secondary_0x00664f90_refreshes_the_player_pins() {
        let (mut w, map, camp, lothering, other, _) = two_maps();
        let area = w.add(
            ObjectType::Area,
            "lot100ar_lothering",
            "lot100ar_lothering",
            w.module(),
            Vec3::ZERO,
        );
        let hero = w.hero();
        w.get_mut(hero).unwrap().area = area;
        w.interface.world_map.primary = other;
        w.interface.world_map.maps.get_mut(&map).unwrap().player = camp;
        assert!(set_secondary(&mut w, vec![Value::Object(map)]).is_ok());
        assert_eq!(w.interface.world_map.maps[&map].player, lothering);
    }

    /// Runs `OpenPrimaryWorldMap` over `cells` (left under it, bottom first) and gives the stack the script leaves, or its error.
    fn open_primary(w: &mut World, cells: Vec<Value>) -> Result<Vec<Value>, String> {
        let mut ops: Vec<Op> = cells.into_iter().map(Op::Const).collect();
        ops.push(Op::Action {
            command: OPEN_PRIMARY_WORLD_MAP,
            args: 0,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = Functions::new(w);
        let mut m = Machine::default();
        m.run(&script, &mut f).map_err(|e| format!("{e:?}"))?;
        Ok(m.stack().to_vec())
    }

    /// 0x00664FD0 → 0x006FFF40: with a module the WorldMap screen is asked for, with no primary map set.
    #[test]
    fn open_primary_world_map_0x00664fd0_opens_with_no_primary_map() {
        let (mut w, ..) = world();
        w.interface.world_map.primary = OBJECT_INVALID;
        assert!(!w.interface.world_map.open);
        assert!(open_primary(&mut w, Vec::new()).is_ok());
        assert!(w.interface.world_map.open);
    }

    /// 0x006FFF40 sends SetFullScreenGUIMessage("WorldMap") with no check of the GUI status: the request is filed even at
    /// status 0, and only the message's handler (0x0060B260, `world_map_refused`) drops it.
    #[test]
    fn open_primary_world_map_0x006fff40_files_the_request_whatever_the_gui_status() {
        for status in [0, 1] {
            let (mut w, ..) = world();
            w.interface.world_map.gui_status = status;
            assert!(open_primary(&mut w, Vec::new()).is_ok(), "{status}");
            assert!(w.interface.world_map.open, "{status}");
            assert_eq!(w.interface.world_map.gui_status, status);
        }
    }

    /// 0x00664FD0: with no module GetWorldMap 0x005D57E0 gives null (JZ 0x00664FDD): nothing is asked for, and the command
    /// succeeds.
    #[test]
    fn open_primary_world_map_0x00664fd0_does_nothing_without_a_module() {
        let (mut w, map, ..) = world();
        w.interface.world_map.primary = map;
        let module = w.module();
        w.destroy(module);
        assert!(open_primary(&mut w, Vec::new()).is_ok(), "no module is no error");
        assert!(!w.interface.world_map.open);
    }

    /// 0x00664FD0: the command returns 0 (0x00664FE6) both with and without a module, so the script runs on to its end.
    #[test]
    fn open_primary_world_map_0x00664fd0_never_fails_the_script() {
        let (mut w, ..) = world();
        assert!(open_primary(&mut w, Vec::new()).is_ok());
        // Asked again while already open, it still succeeds.
        assert!(open_primary(&mut w, Vec::new()).is_ok());
        let module = w.module();
        w.destroy(module);
        assert!(open_primary(&mut w, Vec::new()).is_ok());
    }

    /// 0x00664FD0: no argument is popped and nothing is pushed: what lay under the call is all that is left.
    #[test]
    fn open_primary_world_map_0x00664fd0_pops_and_pushes_nothing() {
        let (mut w, map, ..) = world();
        let cells = vec![Value::Int(9), Value::Object(map)];
        assert_eq!(open_primary(&mut w, cells.clone()).unwrap(), cells);
    }

    /// Runs `ClosePrimaryWorldMap` over `cells` (left under it, bottom first) and gives the stack the script leaves, or its error.
    fn close_primary(w: &mut World, cells: Vec<Value>) -> Result<Vec<Value>, String> {
        let mut ops: Vec<Op> = cells.into_iter().map(Op::Const).collect();
        ops.push(Op::Action {
            command: CLOSE_PRIMARY_WORLD_MAP,
            args: 0,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = Functions::new(w);
        let mut m = Machine::default();
        m.run(&script, &mut f).map_err(|e| format!("{e:?}"))?;
        Ok(m.stack().to_vec())
    }

    /// 0x00664FF0 → 0x006FFFF0: with a module the WorldMap screen is hidden, with no primary map set; an open by
    /// OpenPrimaryWorldMap is undone.
    #[test]
    fn close_primary_world_map_0x00664ff0_hides_the_world_map() {
        let (mut w, ..) = world();
        w.interface.world_map.primary = OBJECT_INVALID;
        assert!(open_primary(&mut w, Vec::new()).is_ok());
        assert!(w.interface.world_map.open);
        assert!(close_primary(&mut w, Vec::new()).is_ok());
        assert!(!w.interface.world_map.open);
    }

    /// 0x006FFFF0 only sends HideGUIScreenMessage("WorldMap"): the primary map, the GUI status and the travel are left as
    /// they were, the GUI status 0 included.
    #[test]
    fn close_primary_world_map_0x006ffff0_hides_and_touches_nothing_else() {
        let (mut w, map, ..) = world();
        let wm = &mut w.interface.world_map;
        wm.primary = map;
        wm.gui_status = 0;
        wm.open = true;
        wm.travel.state = TRAVEL_STATE_EVENT;
        wm.travel.area = "area".into();
        wm.travel.waypoint = "wp".into();
        assert!(close_primary(&mut w, Vec::new()).is_ok());
        let wm = &w.interface.world_map;
        assert!(!wm.open);
        assert_eq!(wm.primary, map);
        assert_eq!(wm.gui_status, 0);
        assert_eq!(wm.travel.state, TRAVEL_STATE_EVENT);
        assert_eq!(wm.travel.area, "area");
        assert_eq!(wm.travel.waypoint, "wp");
    }

    /// 0x00664FF0: with no module GetWorldMap 0x005D57E0 gives null (JZ 0x00664FFD): nothing is hidden, and the command
    /// succeeds.
    #[test]
    fn close_primary_world_map_0x00664ff0_does_nothing_without_a_module() {
        let (mut w, ..) = world();
        w.interface.world_map.open = true;
        let module = w.module();
        w.destroy(module);
        assert!(close_primary(&mut w, Vec::new()).is_ok(), "no module is no error");
        assert!(w.interface.world_map.open);
    }

    /// 0x00664FF0: the command returns 0 (0x00665006) with and without a module, and when the map is not open.
    #[test]
    fn close_primary_world_map_0x00664ff0_never_fails_the_script() {
        let (mut w, ..) = world();
        assert!(!w.interface.world_map.open);
        assert!(close_primary(&mut w, Vec::new()).is_ok());
        assert!(close_primary(&mut w, Vec::new()).is_ok());
        let module = w.module();
        w.destroy(module);
        assert!(close_primary(&mut w, Vec::new()).is_ok());
    }

    /// 0x00664FF0: no argument is popped and nothing is pushed: what lay under the call is all that is left.
    #[test]
    fn close_primary_world_map_0x00664ff0_pops_and_pushes_nothing() {
        let (mut w, map, ..) = world();
        let cells = vec![Value::Int(9), Value::Object(map)];
        assert_eq!(close_primary(&mut w, cells.clone()).unwrap(), cells);
    }

    /// Runs `WorldMapCompleteRandomEncounter` over `cells` (left under it, bottom first) and gives the stack the script leaves,
    /// or its error.
    fn complete_encounter(w: &mut World, cells: Vec<Value>) -> Result<Vec<Value>, String> {
        let mut ops: Vec<Op> = cells.into_iter().map(Op::Const).collect();
        ops.push(Op::Action {
            command: WORLD_MAP_COMPLETE_RANDOM_ENCOUNTER,
            args: 0,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = Functions::new(w);
        let mut m = Machine::default();
        m.run(&script, &mut f).map_err(|e| format!("{e:?}"))?;
        Ok(m.stack().to_vec())
    }

    /// 0x006651A0 → 0x00700A60: with a module the travel state becomes 2 (0x00700A71) from any state, and the notify
    /// (0x00700A7E) makes it a fresh state for the screen's driver: `started` cleared.
    #[test]
    fn world_map_complete_random_encounter_0x006651a0_sets_the_travel_state_2() {
        for state in [0, TRAVEL_STATE_ENCOUNTER, TRAVEL_STATE_EVENT] {
            let (mut w, ..) = world();
            w.interface.world_map.travel.state = state;
            w.interface.world_map.travel.started = true;
            assert!(complete_encounter(&mut w, Vec::new()).is_ok(), "{state}");
            assert_eq!(w.interface.world_map.travel.state, TRAVEL_STATE_EVENT, "{state}");
            assert!(!w.interface.world_map.travel.started, "{state}");
        }
    }

    /// 0x00700A60 → OpenPrimaryWorldMap 0x006FFF40 (0x00700A84): the primary map is asked open, also when it already is; the
    /// stored encounter area and waypoint are not touched.
    #[test]
    fn world_map_complete_random_encounter_0x006651a0_opens_the_primary_map() {
        for already in [false, true] {
            let (mut w, ..) = world();
            w.interface.world_map.open = already;
            w.interface.world_map.travel.area = "enc_area".into();
            w.interface.world_map.travel.waypoint = "enc_wp".into();
            assert!(complete_encounter(&mut w, Vec::new()).is_ok());
            assert!(w.interface.world_map.open, "{already}");
            assert_eq!(w.interface.world_map.travel.area, "enc_area");
            assert_eq!(w.interface.world_map.travel.waypoint, "enc_wp");
        }
    }

    /// 0x006651A0: with no module GetWorldMap 0x005D57E0 gives null (JZ 0x006651AD): the state, `started` and `open` stay,
    /// and the command succeeds.
    #[test]
    fn world_map_complete_random_encounter_0x006651a0_does_nothing_without_a_module() {
        let (mut w, ..) = world();
        w.interface.world_map.travel.state = TRAVEL_STATE_ENCOUNTER;
        w.interface.world_map.travel.started = true;
        w.interface.world_map.open = false;
        let module = w.module();
        w.destroy(module);
        assert!(complete_encounter(&mut w, Vec::new()).is_ok(), "no module is no error");
        let wm = &w.interface.world_map;
        assert_eq!(wm.travel.state, TRAVEL_STATE_ENCOUNTER);
        assert!(wm.travel.started);
        assert!(!wm.open);
    }

    /// 0x006651A0: the command returns 0 (0x006651B6) with and without a module, and twice over.
    #[test]
    fn world_map_complete_random_encounter_0x006651a0_never_fails_the_script() {
        let (mut w, ..) = world();
        assert!(complete_encounter(&mut w, Vec::new()).is_ok());
        assert!(complete_encounter(&mut w, Vec::new()).is_ok());
        let module = w.module();
        w.destroy(module);
        assert!(complete_encounter(&mut w, Vec::new()).is_ok());
    }

    /// 0x006651A0: no argument is popped and nothing is pushed: what lay under the call is all that is left.
    #[test]
    fn world_map_complete_random_encounter_0x006651a0_pops_and_pushes_nothing() {
        let (mut w, map, ..) = world();
        let cells = vec![Value::Int(9), Value::Object(map)];
        assert_eq!(complete_encounter(&mut w, cells.clone()).unwrap(), cells);
    }

    /// 0x00700A60 has no module check of its own: the pre-transition's fallback (0x00700C48) with no module completes the
    /// encounter all the same, where the script command (0x006651AD) would not.
    #[test]
    fn world_map_complete_random_encounter_0x00700a60_from_the_pre_transition_needs_no_module() {
        let (mut w, ..) = world();
        w.interface.world_map.travel.state = TRAVEL_STATE_ENCOUNTER;
        w.interface.world_map.travel.area = "enc_area".into();
        let module = w.module();
        w.destroy(module);
        assert!(w.world_map_pre_transition());
        assert!(w.area_transition.is_none());
        assert_eq!(w.interface.world_map.travel.state, TRAVEL_STATE_EVENT);
        assert!(!w.interface.world_map.travel.started);
        assert!(w.interface.world_map.open);
    }

    /// 0x00700A60 writes the state (+0xA8) alone: the destination (+0xB8), the stored area and waypoint (+0xC8, +0xE4), the
    /// primary map's route and the travelling flag (+0x100) stay as they were, and no event is raised.
    #[test]
    fn world_map_complete_random_encounter_0x00700a60_touches_nothing_else_of_the_travel() {
        let (mut w, map, ..) = ready_to_travel();
        let cells = vec![
            Value::Object(OBJECT_INVALID),
            Value::String("wp".into()),
            Value::String("ran100ar".into()),
        ];
        assert!(start_travelling(&mut w, cells, 3).is_ok());
        w.interface.world_map.travelling = true;
        w.take_due_events_for_test();
        let destination = w.interface.world_map.travel.destination;
        let (before, after) = {
            let m = &w.interface.world_map.maps[&map];
            (m.before.clone(), m.after.clone())
        };
        w.world_map_complete_random_encounter();
        let wm = &w.interface.world_map;
        assert_eq!(wm.travel.state, TRAVEL_STATE_EVENT);
        assert_eq!(wm.travel.destination, destination);
        assert_eq!(
            (wm.travel.area.as_str(), wm.travel.waypoint.as_str()),
            ("ran100ar", "wp")
        );
        assert_eq!(wm.maps[&map].before, before);
        assert_eq!(wm.maps[&map].after, after);
        assert!(wm.travelling);
        assert!(w.take_due_events_for_test().is_empty());
    }

    /// Runs `SetWorldMapLocationLocName` over `cells`, given bottom first (the last is the one popped first), and gives the
    /// stack the script leaves, or its error.
    fn set_loc_name(w: &mut World, cells: Vec<Value>) -> Result<Vec<Value>, String> {
        let mut ops: Vec<Op> = cells.into_iter().map(Op::Const).collect();
        ops.push(Op::Action {
            command: SET_WORLD_MAP_LOCATION_LOC_NAME,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = Functions::new(w);
        let mut m = Machine::default();
        m.run(&script, &mut f).map_err(|e| format!("{e:?}"))?;
        Ok(m.stack().to_vec())
    }

    /// 0x006651C0: the object is popped first (0x006651FA), the int second (0x00665215); a cell of the wrong kind at either
    /// fails the script (-639 at 0x00665203) and no name is set.
    #[test]
    fn set_world_map_location_loc_name_0x006651c0_fails_on_a_wrong_cell() {
        let (mut w, _, _, lothering) = world();
        let before = w.interface.world_map.pins[&lothering].name;
        for cells in [
            // The first popped is no object.
            vec![Value::Object(lothering), Value::Int(500)],
            vec![Value::Int(500), Value::Int(lothering as i32)],
            // The object is right, the int is not.
            vec![Value::Float(500.0), Value::Object(lothering)],
            vec![Value::String("500".into()), Value::Object(lothering)],
        ] {
            assert!(set_loc_name(&mut w, cells.clone()).is_err(), "{cells:?}");
            assert_eq!(w.interface.world_map.pins[&lothering].name, before, "{cells:?}");
        }
    }

    /// 0x006651C0 → SetLocName 0x00652600: a map location takes the id as its name, unchecked against the talk table; the
    /// other pins keep theirs.
    #[test]
    fn set_world_map_location_loc_name_0x006651c0_names_the_pin() {
        let (mut w, _, camp, lothering) = world();
        let camp_name = w.interface.world_map.pins[&camp].name;
        assert!(set_loc_name(&mut w, vec![Value::Int(377_123), Value::Object(lothering)]).is_ok());
        assert_eq!(w.interface.world_map.pins[&lothering].name, 377_123);
        assert_eq!(w.interface.world_map.pins[&camp].name, camp_name);
        // Set again, the last id is kept; 0 too.
        assert!(set_loc_name(&mut w, vec![Value::Int(0), Value::Object(lothering)]).is_ok());
        assert_eq!(w.interface.world_map.pins[&lothering].name, 0);
    }

    /// 0x004D1C70: the LocString takes the id as a uint, so a negative int is kept as its bits.
    #[test]
    fn set_world_map_location_loc_name_0x006651c0_keeps_a_negative_ids_bits() {
        let (mut w, _, _, lothering) = world();
        for (id, bits) in [(-5, 0xFFFF_FFFB_u32), (-1, 0xFFFF_FFFF), (i32::MIN, 0x8000_0000)] {
            assert!(set_loc_name(&mut w, vec![Value::Int(id), Value::Object(lothering)]).is_ok());
            assert_eq!(w.interface.world_map.pins[&lothering].name, bits, "{id}");
        }
    }

    /// 0x005D5A50: an id that is no map location (a map, the module, no object, none) gives null (JZ 0x00665232): no pin's
    /// name changes and the command succeeds.
    #[test]
    fn set_world_map_location_loc_name_0x006651c0_does_nothing_for_an_id_that_is_no_pin() {
        let (mut w, map, ..) = world();
        let names = |w: &World| w.interface.world_map.pins.values().map(|p| p.name).collect::<Vec<_>>();
        let before = names(&w);
        for id in [map, w.module(), 12345, OBJECT_INVALID] {
            assert!(
                set_loc_name(&mut w, vec![Value::Int(500), Value::Object(id)]).is_ok(),
                "{id}"
            );
            assert_eq!(names(&w), before, "{id}");
        }
    }

    /// 0x006651C0: no module or world map is asked for: with the module gone the pin is named all the same.
    #[test]
    fn set_world_map_location_loc_name_0x006651c0_has_no_module_check() {
        let (mut w, _, _, lothering) = world();
        let module = w.module();
        w.destroy(module);
        assert!(set_loc_name(&mut w, vec![Value::Int(500), Value::Object(lothering)]).is_ok());
        assert_eq!(w.interface.world_map.pins[&lothering].name, 500);
    }

    /// 0x006651C0: success returns 0 (0x00665267) with both popped and nothing pushed; so does a call that names nothing.
    #[test]
    fn set_world_map_location_loc_name_0x006651c0_pushes_nothing() {
        let (mut w, map, _, lothering) = world();
        for id in [lothering, map] {
            let stack = set_loc_name(&mut w, vec![Value::Int(9), Value::Int(500), Value::Object(id)]).unwrap();
            assert_eq!(stack, [Value::Int(9)], "{id}");
        }
    }

    /// Runs `SetWorldMapLocationStatus` with `args` arguments over `cells`, given bottom first (the last is the one popped
    /// first), and gives the stack the script leaves, or its error.
    fn set_status(w: &mut World, cells: Vec<Value>, args: u8) -> Result<Vec<Value>, String> {
        let mut ops: Vec<Op> = cells.into_iter().map(Op::Const).collect();
        ops.push(Op::Action {
            command: SET_WORLD_MAP_LOCATION_STATUS,
            args,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = Functions::new(w);
        let mut m = Machine::default();
        m.run(&script, &mut f).map_err(|e| format!("{e:?}"))?;
        Ok(m.stack().to_vec())
    }

    /// 0x0066DC90: the pin popped first (0x0066DC9E), the status second (0x0066DCBD), the flag third (0x0066DCDE), and
    /// SetStatus (0x0066DD12) run on that pin with them: the pin takes the status, the flag suppresses its flash.
    #[test]
    fn set_world_map_location_status_0x0066dc90_pops_pin_status_then_flag() {
        let (mut w, _, camp, lothering) = world();
        let cells = vec![Value::Int(1), Value::Int(LOCATION_ACTIVE), Value::Object(lothering)];
        assert!(set_status(&mut w, cells, 3).is_ok());
        let p = &w.interface.world_map.pins[&lothering];
        assert_eq!(
            (p.status, p.previous, p.activated, p.flash),
            (LOCATION_ACTIVE, LOCATION_NOT_ACTIVE, true, false)
        );
        assert_eq!(
            w.interface.world_map.pins[&camp].status, LOCATION_ACTIVE,
            "the other pin is untouched"
        );
    }

    /// 0x0066DCD2: with 2 arguments no flag is popped and it is 0 (zeroed at 0x0066DCCB), so the first activation flashes;
    /// the cell under the two arguments stays on the stack.
    #[test]
    fn set_world_map_location_status_0x0066dc90_two_arguments_flash() {
        let (mut w, _, _, lothering) = world();
        let cells = vec![Value::Int(1), Value::Int(LOCATION_ACTIVE), Value::Object(lothering)];
        let stack = set_status(&mut w, cells, 2).unwrap();
        assert_eq!(stack, [Value::Int(1)], "the flag's cell is not popped");
        let p = &w.interface.world_map.pins[&lothering];
        assert!(p.activated && p.flash);
    }

    /// 0x0066DCEF `SETNZ`: any non-zero flag suppresses the flash, a negative one too; 0 does not.
    #[test]
    fn set_world_map_location_status_0x0066dc90_any_non_zero_flag_suppresses() {
        for (flag, flash) in [(0, true), (1, false), (7, false), (-1, false)] {
            let (mut w, _, _, lothering) = world();
            let cells = vec![Value::Int(flag), Value::Int(LOCATION_ACTIVE), Value::Object(lothering)];
            assert!(set_status(&mut w, cells, 3).is_ok());
            assert_eq!(w.interface.world_map.pins[&lothering].flash, flash, "{flag}");
        }
    }

    /// 0x0066DCA7: a cell of the wrong kind for the object, the status or the flag fails the script (-639), and the
    /// status is not set.
    #[test]
    fn set_world_map_location_status_0x0066dc90_fails_on_a_wrong_cell() {
        let (mut w, _, _, lothering) = world();
        for cells in [
            vec![Value::Int(0), Value::Int(LOCATION_ACTIVE), Value::Int(5)],
            vec![Value::Int(0), Value::Float(2.0), Value::Object(lothering)],
            vec![Value::Float(0.0), Value::Int(LOCATION_ACTIVE), Value::Object(lothering)],
        ] {
            assert!(set_status(&mut w, cells.clone(), 3).is_err(), "{cells:?}");
            assert_eq!(
                w.interface.world_map.pins[&lothering].status, LOCATION_NOT_ACTIVE,
                "{cells:?}"
            );
        }
    }

    /// 0x005D5A50 null (`JZ` at 0x0066DD04): an id that is no map location (a map, the module, no object) sets nothing, and
    /// the command succeeds (0x0066DD17).
    #[test]
    fn set_world_map_location_status_0x0066dc90_does_nothing_for_an_id_that_is_no_pin() {
        let (mut w, map, ..) = world();
        let states = |w: &World| {
            w.interface
                .world_map
                .pins
                .values()
                .map(|p| (p.status, p.previous, p.flash, p.activated))
                .collect::<Vec<_>>()
        };
        let before = states(&w);
        for id in [map, w.module(), 12345, OBJECT_INVALID] {
            let cells = vec![Value::Int(0), Value::Int(3), Value::Object(id)];
            assert!(set_status(&mut w, cells, 3).is_ok(), "{id}");
            assert_eq!(states(&w), before, "{id}");
        }
    }

    /// 0x0066DC90 asks for no module or world map: with the module gone the pin's status is set all the same.
    #[test]
    fn set_world_map_location_status_0x0066dc90_has_no_module_check() {
        let (mut w, _, _, lothering) = world();
        let module = w.module();
        w.destroy(module);
        let cells = vec![Value::Int(0), Value::Int(LOCATION_ACTIVE), Value::Object(lothering)];
        assert!(set_status(&mut w, cells, 3).is_ok());
        assert_eq!(w.interface.world_map.pins[&lothering].status, LOCATION_ACTIVE);
    }

    /// 0x0066DD1C: the command pushes nothing, for a pin or for an id that is none; the cell under its arguments stays.
    #[test]
    fn set_world_map_location_status_0x0066dc90_pushes_nothing() {
        let (mut w, map, _, lothering) = world();
        for id in [lothering, map] {
            let cells = vec![Value::Int(9), Value::Int(0), Value::Int(3), Value::Object(id)];
            assert_eq!(set_status(&mut w, cells, 3).unwrap(), [Value::Int(9)], "{id}");
        }
    }

    /// 0x00700DB0: the -1 path refreshes too (0x00700DF4): with the secondary cleared, the primary's player pin is still
    /// refreshed.
    #[test]
    fn set_world_map_secondary_0x00664f90_refreshes_the_pins_when_cleared() {
        let (mut w, map, camp, lothering) = world();
        let area = w.add(
            ObjectType::Area,
            "lot100ar_lothering",
            "lot100ar_lothering",
            w.module(),
            Vec3::ZERO,
        );
        let hero = w.hero();
        w.get_mut(hero).unwrap().area = area;
        w.interface.world_map.primary = map;
        w.interface.world_map.secondary = map;
        w.interface.world_map.maps.get_mut(&map).unwrap().player = camp;
        assert!(set_secondary(&mut w, vec![Value::Object(OBJECT_INVALID)]).is_ok());
        assert_eq!(w.interface.world_map.secondary, OBJECT_INVALID);
        assert_eq!(w.interface.world_map.maps[&map].player, lothering);
    }

    /// 0x00664EB0: a cell that is no int fails the script (-639 at 0x00664EC4), and the status is not touched.
    #[test]
    fn set_world_map_gui_status_0x00664eb0_fails_on_a_cell_that_is_no_int() {
        for cell in [
            Value::Float(1.0),
            Value::String("1".into()),
            Value::Object(OBJECT_INVALID),
        ] {
            let (mut w, ..) = world();
            assert!(set_gui_status(&mut w, vec![cell.clone()]).is_err(), "{cell:?}");
            assert_eq!(w.interface.world_map.gui_status, 0, "{cell:?}");
        }
    }

    /// 0x00664EB0 → 0x006FFB00: with a module the int is WorldMap +0x98, as given: no range check, a negative or one past
    /// `WM_GUI_STATUS_USE` kept.
    #[test]
    fn set_world_map_gui_status_0x00664eb0_stores_the_int_as_given() {
        let (mut w, ..) = world();
        for status in [1, 0, -5, WM_GUI_STATUS_USE + 1, 1000] {
            assert!(set_gui_status(&mut w, vec![Value::Int(status)]).is_ok());
            assert_eq!(w.interface.world_map.gui_status, status);
        }
    }

    /// 0x006FFB00: only the +0x98 attribute's setter is reached (ECX moved to it, `JMP` at 0x006FFB0F): each call replaces
    /// the last status, and nothing else of the world map changes.
    #[test]
    fn set_world_map_gui_status_0x006ffb00_replaces_the_status_and_nothing_else() {
        let (mut w, map, camp, _) = world();
        w.interface.world_map.primary = map;
        w.interface.world_map.open = true;
        w.interface.world_map.travelling = true;
        let pins = |w: &World| {
            w.interface
                .world_map
                .pins
                .values()
                .map(|p| (p.status, p.previous, p.flash, p.activated, p.name))
                .collect::<Vec<_>>()
        };
        let before = pins(&w);
        let player = w.interface.world_map.maps[&map].player;
        let secondary = w.interface.world_map.secondary;
        assert!(set_gui_status(&mut w, vec![Value::Int(WM_GUI_STATUS_USE)]).is_ok());
        assert_eq!(w.interface.world_map.gui_status, WM_GUI_STATUS_USE);
        assert!(set_gui_status(&mut w, vec![Value::Int(1)]).is_ok());
        assert_eq!(
            w.interface.world_map.gui_status, 1,
            "the second call replaces the first"
        );
        let wm = &w.interface.world_map;
        assert_eq!(
            (wm.primary, wm.secondary, wm.open, wm.travelling),
            (map, secondary, true, true)
        );
        assert_eq!(wm.maps[&map].player, player);
        assert!(wm.pins.contains_key(&camp));
        assert_eq!(pins(&w), before);
    }

    /// 0x00664EB0: with no module GetWorldMap 0x005D57E0 gives null and the setter is skipped (`JZ` at 0x00664EDA): the int
    /// is popped, the command succeeds and the status stays as it was.
    #[test]
    fn set_world_map_gui_status_0x00664eb0_does_nothing_without_a_module() {
        let (mut w, ..) = world();
        w.interface.world_map.gui_status = 2;
        let module = w.module();
        w.destroy(module);
        let stack = set_gui_status(&mut w, vec![Value::Int(7)]).expect("no module is no error");
        assert!(stack.is_empty(), "the int is popped");
        assert_eq!(w.interface.world_map.gui_status, 2);
    }

    /// 0x00664EB0: success returns 0 (0x00664EE7) with nothing pushed: what lay under the int is all that is left.
    #[test]
    fn set_world_map_gui_status_0x00664eb0_pushes_nothing() {
        let (mut w, ..) = world();
        let stack = set_gui_status(&mut w, vec![Value::Int(9), Value::Int(1)]).unwrap();
        assert_eq!(stack, [Value::Int(9)]);
    }

    /// `SetWorldMapLocationStatus` (0x0066DC90, command 753) with 2 arguments pops no suppress flag (`0066dcd2 CMP argc,2 / JLE`).
    #[test]
    fn set_world_map_location_status_0x0066dc90_pops_the_flag_only_for_three_arguments() {
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::call;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        assert_eq!(
            call(
                &mut w,
                hero,
                SET_WORLD_MAP_LOCATION_STATUS,
                &[O(crate::scripting::value::OBJECT_INVALID), I(1)]
            ),
            []
        );
    }

    /// 0x00700D80 → RefreshPlayerPins 0x00700A90 (0x00700DA5): the refresh after the set moves the secondary's player pin too,
    /// not only the new primary's.
    #[test]
    fn set_world_map_primary_0x00700d80_refreshes_the_secondary_too() {
        let (mut w, _, (a, b), pa, pb) = two_maps_in("lot");
        assert!(set_primary(&mut w, vec![Value::Object(a)]).is_ok());
        let wm = &w.interface.world_map;
        assert_eq!((wm.primary, wm.secondary), (a, b));
        assert_eq!((wm.maps[&a].player, wm.maps[&b].player), (pa.1, pb.1));
    }

    /// 0x00700D80: the refresh (0x00700DA5) is called whatever the setter took; with the primary cleared by an id that is
    /// no map, the secondary's player pin still moves.
    #[test]
    fn set_world_map_primary_0x00700d80_refreshes_after_clearing_the_primary() {
        let (mut w, _, (a, b), pa, pb) = two_maps_in("lot");
        assert!(set_primary(&mut w, vec![Value::Object(pa.1)]).is_ok());
        let wm = &w.interface.world_map;
        assert_eq!((wm.primary, wm.secondary), (OBJECT_INVALID, b));
        assert_eq!(wm.maps[&b].player, pb.1);
        assert_eq!(
            wm.maps[&a].player, pa.0,
            "a map no longer primary nor secondary is not refreshed"
        );
    }

    /// 0x00700D80 → 0x00700A90: a map with no pin of the current area keeps the player pin it had.
    #[test]
    fn set_world_map_primary_0x00700d80_keeps_the_pin_where_no_pin_is_the_area() {
        let (mut w, _, (a, b), pa, pb) = two_maps_in("elsewhere");
        assert!(set_primary(&mut w, vec![Value::Object(a)]).is_ok());
        let wm = &w.interface.world_map;
        assert_eq!(wm.primary, a);
        assert_eq!((wm.maps[&a].player, wm.maps[&b].player), (pa.0, pb.0));
    }

    /// 0x00700DB0: the id -1 (CMP at 0x00700DB4, OBJECT_INVALID) takes the branch that hands the setter 0 (0x00700DEE): the
    /// secondary is cleared, the primary untouched, and the refresh (0x00700DF4) still moves the primary's player pin.
    #[test]
    fn set_world_map_secondary_0x00700db0_clears_on_minus_one_and_refreshes() {
        let (mut w, _, (a, b), pa, pb) = two_maps_in("lot");
        assert_eq!(OBJECT_INVALID as i32, -1);
        assert!(set_secondary(&mut w, vec![Value::Object(OBJECT_INVALID)]).is_ok());
        let wm = &w.interface.world_map;
        assert_eq!((wm.primary, wm.secondary), (a, OBJECT_INVALID));
        assert_eq!(wm.maps[&a].player, pa.1);
        assert_eq!(wm.maps[&b].player, pb.0, "a map no longer secondary is not refreshed");
    }

    /// 0x00700DB0: an id that is no map gives null (0x005D5A00) and the refresh (0x00700DDC) still runs: the primary's
    /// player pin moves.
    #[test]
    fn set_world_map_secondary_0x00700db0_refreshes_after_clearing_for_no_map() {
        let (mut w, _, (a, b), pa, pb) = two_maps_in("lot");
        assert!(set_secondary(&mut w, vec![Value::Object(pb.1)]).is_ok());
        let wm = &w.interface.world_map;
        assert_eq!((wm.primary, wm.secondary), (a, OBJECT_INVALID));
        assert_eq!((wm.maps[&a].player, wm.maps[&b].player), (pa.1, pb.0));
    }

    /// 0x00700DB0 → 0x00700A90 (0x00700DDC): the refresh after the set moves both maps' player pins, the primary's too.
    #[test]
    fn set_world_map_secondary_0x00700db0_refreshes_the_primary_too() {
        let (mut w, _, (a, b), pa, pb) = two_maps_in("lot");
        w.interface.world_map.secondary = OBJECT_INVALID;
        assert!(set_secondary(&mut w, vec![Value::Object(b)]).is_ok());
        let wm = &w.interface.world_map;
        assert_eq!((wm.primary, wm.secondary), (a, b));
        assert_eq!((wm.maps[&a].player, wm.maps[&b].player), (pa.1, pb.1));
    }

    /// 0x00700DB0 → 0x00700A90: a map with no pin of the current area keeps the player pin it had.
    #[test]
    fn set_world_map_secondary_0x00700db0_keeps_the_pin_where_no_pin_is_the_area() {
        let (mut w, _, (a, b), pa, pb) = two_maps_in("elsewhere");
        assert!(set_secondary(&mut w, vec![Value::Object(b)]).is_ok());
        let wm = &w.interface.world_map;
        assert_eq!(wm.secondary, b);
        assert_eq!((wm.maps[&a].player, wm.maps[&b].player), (pa.0, pb.0));
    }
}
