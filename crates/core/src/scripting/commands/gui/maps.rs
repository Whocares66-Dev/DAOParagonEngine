//! The map script commands' handlers (the area map's pins and patches, RevealCurrentMap, OpenFadeMap, SetLocName), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    // RevealCurrentMap 0x00665030 (the interface records the area; the host fills the bitmap).
    pub(crate) fn reveal_current_map(&mut self) -> Result<(), String> {
        // RevealCurrentMap (0x00665030): the explored-map bitmap of the controlled creature's area filled with 0xFF; nothing
        // without a controlled creature (the host owns the bitmap and the minimap refresh 0x007C9D70).
        // `GetControlledCreatureArea` CALL 0x00665036, JZ at 0x0066503D: no area of the controlled creature, nothing.
        if let Some(area) = crate::game::party::selection::get_controlled_creature_area(self.game.world)
            && !self.game.world.interface.revealed_maps.contains(&area)
        {
            self.game.world.interface.revealed_maps.push(area);
        }
        Ok(())
    }

    pub(crate) fn open_fade_map(&mut self) -> Result<(), String> {
        // OpenFadeMap (0x00665010, DAOLib dev/script_commands/arrays.md): only with a module (0x005D57E0), then
        // `ForScript_OpenFadeMap` (0x007000A0): `SetFullScreenGUIMessage("FadeMap")` (scene 0x1F, GUI mode 3).
        if self.game.world.get(self.game.world.module()).is_some() {
            crate::gui::panels::openers::ask(
                self.game.world,
                crate::gui::panels::openers::ScreenAsk::FullScreen(crate::gui::full_screen::Screen::FadeMap),
            ); // ForScript_OpenFadeMap's Messages::Send at 0x00700112
        }
        self.game.print("gui: fade map".to_owned());
        Ok(())
    }

    pub(crate) fn set_loc_name(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetLocName (0x00664440, DAOLib dev/script_commands/bio_appearance.md): the object's
        // name attribute (+0xD4) given the string id with its text empty, so a name SetName
        // gave it is gone; the strref is not checked. Nothing for no object. GetNameStrref (838,
        // 0x00669370) reads the dword at +4 of the +0xD4 attribute, the strref of the same attribute (SetLocName's slot +0x130, 0x00699F80, writes
        // the name attribute at object+0xD4: DAOLib bio_appearance.md, checked).
        let o = m.pop_object()?;
        let id = m.pop_int()?;
        if let Some(x) = self.game.world.get_mut(o) {
            x.strings.remove("name");
            x.state.insert("name_strref", id);
            self.game.world.interface.names.insert(o, id);
        }
        Ok(())
    }

    pub(crate) fn set_map_pin_state(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetMapPinState (0x0065ED90, `CCWayPoint::ForScript_SetMapPinState` 0x007C4930, DAOLib dev/script_commands/waypatches.md): a
        // waypoint's MapNoteEnabled, any non-zero as 1; anything not a waypoint, nothing.
        // Whether the map shows it (the engine's shown-pins list: HasMapNote set, in the
        // player's area) is the map's to judge.
        let pin = m.pop_object()?;
        let on = m.pop_int()? != 0;
        // The waypoint's own MapNoteEnabled (+0x444), which the area's placing and a save set as it loads.
        if let Some(o) = self.game.world.get_mut(pin).filter(|o| o.kind == ObjectType::Waypoint) {
            o.state.insert("map_note_enabled", on.into());
        }
        Ok(())
    }

    pub(crate) fn get_map_pin_state(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetMapPinState (0x0065EE00, waypatches.md): a waypoint's MapNoteEnabled as set,
        // else its template's ("map_note_enabled" where the host gives it, else 0); -1 for
        // anything not a waypoint.
        let pin = m.pop_object()?;
        let v = match self.game.world.get(pin).filter(|o| o.kind == ObjectType::Waypoint) {
            None => -1,
            Some(o) => o.state.get("map_note_enabled").copied().unwrap_or(0),
        };
        m.push(Value::Int(v));
        Ok(())
    }

    // LinkAreaMiniMaps (`CCModule::ForScript_LinkAreaMiniMaps` 0x00602AF0): each call appends the pair as given
    // to the module's list (+0x340, 0x00602B24 copies the two strings, 0x00602B38 pushes without a search) and the
    // script gets TRUE (0x00602B4E); the host reads the pairs as an area loads, for the explored ground to be shared.
    // LinkAreaMiniMaps 0x0065F7C0: handler (DAOLib dev/script_commands)
    pub(crate) fn link_area_mini_maps(&mut self, m: &mut Machine) -> Result<(), String> {
        let a = m.pop_string()?;
        let b = m.pop_string()?;
        self.game
            .world
            .interface
            .minimap_links
            .push((a.to_string(), b.to_string()));
        m.push(Value::Int(1));
        Ok(())
    }

    // GetPlayerMapPatch, GetPlayerMapPin: the nth object of the tag, the one player's
    // areas being the world's.
    /// The handler of `GET_PLAYER_MAP_PATCH | GET_PLAYER_MAP_PIN`.
    pub(crate) fn get_player_map_patch(&mut self, m: &mut Machine) -> Result<(), String> {
        m.pop_object()?;
        let tag = m.pop_string()?;
        let nth = m.pop_int()?;
        let found = usize::try_from(nth).ok().and_then(|n| self.game.world.by_tag(&tag, n));
        m.push(Value::Object(found.unwrap_or(OBJECT_INVALID)));
        Ok(())
    }
}

#[cfg(test)]
mod tests {

    use crate::scripting::commands::names::LINK_AREA_MINI_MAPS;

    use crate::scripting::value::Value;
    use crate::scripting::value::Value::Int as I;

    fn link(w: &mut crate::world::World, a: &str, b: &str) -> Vec<Value> {
        let args = [Value::String(a.into()), Value::String(b.into())];
        crate::test_support::call(w, 0, LINK_AREA_MINI_MAPS, &args)
    }

    fn pair(a: &str, b: &str) -> (String, String) {
        (a.to_owned(), b.to_owned())
    }

    /// `CCModule::ForScript_LinkAreaMiniMaps` 0x00602AF0: the pair, built from the two strings as given (0x00602B24), goes
    /// on the end of the module's list (0x00602B38): the script's first string first, case kept.
    #[test]
    fn link_area_mini_maps_0x00602af0_appends_the_pair_in_order_as_given() {
        let (mut w, _) = crate::test_support::world();
        link(&mut w, "Lot100AR", "lot101ar");
        link(&mut w, "B", "A");
        assert_eq!(
            w.interface.minimap_links,
            [pair("Lot100AR", "lot101ar"), pair("B", "A")]
        );
    }

    /// `CCModule::ForScript_LinkAreaMiniMaps` 0x00602AF0: a plain push_back (0x00602B38), so the same pair given twice
    /// is kept twice.
    #[test]
    fn link_area_mini_maps_0x00602af0_keeps_repeats() {
        let (mut w, _) = crate::test_support::world();
        link(&mut w, "x", "y");
        link(&mut w, "x", "y");
        assert_eq!(w.interface.minimap_links, [pair("x", "y"), pair("x", "y")]);
    }

    /// `CCModule::ForScript_LinkAreaMiniMaps` 0x00602AF0 answers TRUE (`MOV AL, 1` at 0x00602B4E), which the command pushes
    /// for the script, a repeat included.
    #[test]
    fn link_area_mini_maps_0x00602af0_answers_true() {
        let (mut w, _) = crate::test_support::world();
        assert_eq!(link(&mut w, "x", "y"), [I(1)]);
        assert_eq!(link(&mut w, "x", "y"), [I(1)]);
    }

    /// `command` run with `args` arguments over the cells `cells` (the last on top) in the world `w`: the run's result and
    /// the stack it leaves.
    fn run_in(
        w: &mut crate::world::World,
        command: u16,
        args: u8,
        cells: &[Value],
    ) -> (Result<(), String>, Vec<Value>) {
        use crate::scripting::machine::{Machine, Op, Script};
        use std::sync::Arc;
        let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
        ops.push(Op::Action { command, args });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let result = machine
            .run(&script, &mut crate::scripting::delivery::functions(w))
            .map_err(|e| e.to_string());
        (result, machine.stack().to_vec())
    }

    /// A world whose hero (the controlled creature) stands in an area, and a waypoint there with a map note (+0x440) and
    /// MapNoteEnabled (+0x444) as given.
    fn pin_world(enabled: i32) -> (crate::world::World, u32) {
        use crate::math::Vec3;
        use crate::world::state::object::ObjectType;
        let mut w = crate::world::World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let hero = w.hero();
        w.put_in_area(hero, area);
        let pin = w.add(ObjectType::Waypoint, "wp", "wp", area, Vec3::ZERO);
        let o = w.get_mut(pin).unwrap();
        o.state.insert("has_map_note", 1);
        o.state.insert("map_note_enabled", enabled);
        (w, pin)
    }

    /// SetMapPinState (0x0065ED90): StackPopObject (0x0065EDA6), then StackPopInteger (0x0065EDC4); either failing returns
    /// -639 (0x0065EDAF) with the waypoint untouched.
    #[test]
    fn set_map_pin_state_0x0065ed90_fails_the_script_on_a_bad_pop() {
        use crate::scripting::commands::names::SET_MAP_PIN_STATE;
        let (mut w, pin) = pin_world(0);
        for cells in [
            vec![],
            vec![I(1)],
            vec![I(1), I(1)],
            vec![Value::Object(pin)],
            vec![Value::Float(1.0), Value::Object(pin)],
            vec![Value::String("1".into()), Value::Object(pin)],
        ] {
            assert!(run_in(&mut w, SET_MAP_PIN_STATE, 2, &cells).0.is_err());
            assert_eq!(w.get(pin).unwrap().state.get("map_note_enabled"), Some(&0));
        }
    }

    /// `SETNZ CL` at 0x0065EDE6 into +0x444 (0x007C4934): any non-zero as 1, 0 as 0, so the note turns off as well as on.
    #[test]
    fn set_map_pin_state_0x0065ed90_stores_the_flag_as_a_bool() {
        use crate::scripting::commands::names::{GET_MAP_PIN_STATE, SET_MAP_PIN_STATE};
        let (mut w, pin) = pin_world(0);
        for (flag, stored) in [(5, 1), (0, 0), (-1, 1), (1, 1), (0, 0)] {
            assert!(
                run_in(&mut w, SET_MAP_PIN_STATE, 2, &[I(flag), Value::Object(pin)])
                    .0
                    .is_ok()
            );
            assert_eq!(w.get(pin).unwrap().state.get("map_note_enabled"), Some(&stored));
            assert_eq!(
                run_in(&mut w, GET_MAP_PIN_STATE, 1, &[Value::Object(pin)]).1,
                [I(stored)]
            );
        }
    }

    /// `UpdateMapNoteList` (CALL 0x007C4370 at 0x007C493A): a noted waypoint in the controlled area joins the list as it is
    /// enabled and leaves it as it is disabled.
    #[test]
    fn set_map_pin_state_0x0065ed90_updates_the_map_note_list() {
        use crate::gui::panels::map::update_map_note_list;
        use crate::scripting::commands::names::SET_MAP_PIN_STATE;
        let (mut w, pin) = pin_world(0);
        assert!(!update_map_note_list(&w, pin));
        run_in(&mut w, SET_MAP_PIN_STATE, 2, &[I(1), Value::Object(pin)])
            .0
            .unwrap();
        assert!(update_map_note_list(&w, pin));
        run_in(&mut w, SET_MAP_PIN_STATE, 2, &[I(0), Value::Object(pin)])
            .0
            .unwrap();
        assert!(!update_map_note_list(&w, pin));
    }

    /// `ForScript_SetMapPinState` (0x007C4930) writes the flag alone; `UpdateMapNoteList` (0x007C4370) still asks for a map
    /// note (+0x440) and the controlled creature's area, so an enabled pin without a note or elsewhere is not listed.
    #[test]
    fn for_script_set_map_pin_state_0x007c4930_lists_only_what_update_map_note_list_admits() {
        use crate::gui::panels::map::update_map_note_list;
        use crate::math::Vec3;
        use crate::scripting::commands::names::SET_MAP_PIN_STATE;
        use crate::world::state::object::ObjectType;
        let (mut w, noteless) = pin_world(0);
        w.get_mut(noteless).unwrap().state.insert("has_map_note", 0);
        let elsewhere_area = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let elsewhere = w.add(ObjectType::Waypoint, "wp2", "wp2", elsewhere_area, Vec3::ZERO);
        w.get_mut(elsewhere).unwrap().state.insert("has_map_note", 1);
        for pin in [noteless, elsewhere] {
            run_in(&mut w, SET_MAP_PIN_STATE, 2, &[I(1), Value::Object(pin)])
                .0
                .unwrap();
            assert_eq!(w.get(pin).unwrap().state.get("map_note_enabled"), Some(&1));
            assert!(!update_map_note_list(&w, pin));
        }
    }

    /// GetWayPointById (0x005D5C60) null, `JZ` at 0x0065EDDF to the `XOR EAX,EAX` at 0x0065EDF1: anything not a waypoint,
    /// or no object, is untouched and the command answers 0.
    #[test]
    fn set_map_pin_state_0x0065ed90_leaves_anything_not_a_waypoint() {
        use crate::math::Vec3;
        use crate::scripting::commands::names::SET_MAP_PIN_STATE;
        use crate::world::state::object::ObjectType;
        let mut w = crate::world::World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        for o in [c, p, crate::scripting::value::OBJECT_INVALID] {
            assert!(
                run_in(&mut w, SET_MAP_PIN_STATE, 2, &[I(1), Value::Object(o)])
                    .0
                    .is_ok()
            );
        }
        for o in [c, p] {
            assert!(!w.get(o).unwrap().state.contains_key("map_note_enabled"));
        }
    }

    /// `XOR EAX,EAX` at 0x0065EDF1: 0, nothing pushed, the cell beneath the two arguments untouched.
    #[test]
    fn set_map_pin_state_0x0065ed90_pops_its_two_arguments_alone() {
        use crate::scripting::commands::names::SET_MAP_PIN_STATE;
        let (mut w, pin) = pin_world(0);
        let (result, stack) = run_in(&mut w, SET_MAP_PIN_STATE, 2, &[I(9), I(1), Value::Object(pin)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(9)]);
    }

    /// GetMapPinState (0x0065EE00): StackPopObject (0x0065EE10) failing returns -639 (0x0065EE19), nothing pushed.
    #[test]
    fn get_map_pin_state_0x0065ee00_fails_the_script_without_an_object() {
        use crate::scripting::commands::names::GET_MAP_PIN_STATE;
        let (mut w, _) = pin_world(1);
        for cells in [vec![], vec![I(1)], vec![Value::String("wp".into())]] {
            let (result, stack) = run_in(&mut w, GET_MAP_PIN_STATE, 1, &cells);
            assert!(result.is_err());
            assert!(stack.len() <= cells.len(), "nothing pushed");
        }
    }

    /// `MOV ESI, [EAX + 0x444]` at 0x0065EE37: the waypoint's MapNoteEnabled as it holds it, as loaded and as SetMapPinState
    /// (0x0065ED90) leaves it.
    #[test]
    fn get_map_pin_state_0x0065ee00_reads_the_waypoints_map_note_enabled() {
        use crate::scripting::commands::names::{GET_MAP_PIN_STATE, SET_MAP_PIN_STATE};
        let (mut w, pin) = pin_world(1);
        assert_eq!(run_in(&mut w, GET_MAP_PIN_STATE, 1, &[Value::Object(pin)]).1, [I(1)]);
        let (mut w, pin) = pin_world(0);
        assert_eq!(run_in(&mut w, GET_MAP_PIN_STATE, 1, &[Value::Object(pin)]).1, [I(0)]);
        run_in(&mut w, SET_MAP_PIN_STATE, 2, &[I(7), Value::Object(pin)])
            .0
            .unwrap();
        assert_eq!(run_in(&mut w, GET_MAP_PIN_STATE, 1, &[Value::Object(pin)]).1, [I(1)]);
        run_in(&mut w, SET_MAP_PIN_STATE, 2, &[I(0), Value::Object(pin)])
            .0
            .unwrap();
        assert_eq!(run_in(&mut w, GET_MAP_PIN_STATE, 1, &[Value::Object(pin)]).1, [I(0)]);
    }

    /// `OR ESI,-1` at 0x0065EE0D, kept by the `JZ` at 0x0065EE35: -1 for anything not a waypoint, or no object.
    #[test]
    fn get_map_pin_state_0x0065ee00_answers_minus_one_for_anything_not_a_waypoint() {
        use crate::math::Vec3;
        use crate::scripting::commands::names::GET_MAP_PIN_STATE;
        use crate::world::state::object::ObjectType;
        let mut w = crate::world::World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        w.get_mut(p).unwrap().state.insert("map_note_enabled", 1);
        for o in [c, p, crate::scripting::value::OBJECT_INVALID] {
            let (result, stack) = run_in(&mut w, GET_MAP_PIN_STATE, 1, &[Value::Object(o)]);
            assert!(result.is_ok());
            assert_eq!(stack, [I(-1)]);
        }
    }

    /// The object alone popped and the one int pushed (0x0065EE44); the waypoint's state untouched.
    #[test]
    fn get_map_pin_state_0x0065ee00_pops_the_object_alone_and_changes_nothing() {
        use crate::scripting::commands::names::GET_MAP_PIN_STATE;
        let (mut w, pin) = pin_world(1);
        let before = w.get(pin).unwrap().state.clone();
        let (result, stack) = run_in(&mut w, GET_MAP_PIN_STATE, 1, &[I(9), Value::Object(pin)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(9), I(1)]);
        assert_eq!(w.get(pin).unwrap().state, before);
    }

    /// LinkAreaMiniMaps (0x0065F7C0): StackPopString (0x0065F817, 0x0065F84F) failing returns -639 (0x0065F83E): no pair
    /// linked, nothing pushed.
    #[test]
    fn link_area_mini_maps_0x0065f7c0_fails_the_script_on_a_bad_pop() {
        use crate::scripting::commands::names::LINK_AREA_MINI_MAPS;
        let s = |t: &str| Value::String(t.into());
        for cells in [
            vec![],
            vec![s("a")],
            vec![I(1), s("a")],
            vec![s("b"), I(1)],
            vec![Value::Resource("b".into()), s("a")],
        ] {
            let mut w = crate::world::World::default();
            assert!(run_in(&mut w, LINK_AREA_MINI_MAPS, 2, &cells).0.is_err());
            assert!(w.interface.minimap_links.is_empty());
        }
    }

    /// The first string popped is the first area (the pushes at 0x0065F868 and 0x0065F86D), kept as given and appended
    /// again on a repeat (0x00602B24, 0x00602B38).
    #[test]
    fn link_area_mini_maps_0x0065f7c0_appends_the_pair_in_the_order_popped() {
        use crate::scripting::commands::names::LINK_AREA_MINI_MAPS;
        let mut w = crate::world::World::default();
        let cells = [Value::String("lot101AR".into()), Value::String("Lot100ar".into())];
        run_in(&mut w, LINK_AREA_MINI_MAPS, 2, &cells).0.unwrap();
        run_in(&mut w, LINK_AREA_MINI_MAPS, 2, &cells).0.unwrap();
        let pair = ("Lot100ar".to_owned(), "lot101AR".to_owned());
        assert_eq!(w.interface.minimap_links, [pair.clone(), pair]);
    }

    /// `MOV AL,1` at 0x00602B4E, pushed at 0x0065F884: TRUE on every success, a repeat included.
    #[test]
    fn link_area_mini_maps_0x0065f7c0_answers_true() {
        use crate::scripting::commands::names::LINK_AREA_MINI_MAPS;
        let mut w = crate::world::World::default();
        let cells = [Value::String("b".into()), Value::String("a".into())];
        assert_eq!(run_in(&mut w, LINK_AREA_MINI_MAPS, 2, &cells).1, [I(1)]);
        assert_eq!(run_in(&mut w, LINK_AREA_MINI_MAPS, 2, &cells).1, [I(1)]);
    }

    /// The two strings alone popped, the one int pushed above the cell beneath.
    #[test]
    fn link_area_mini_maps_0x0065f7c0_pops_its_two_strings_alone() {
        use crate::scripting::commands::names::LINK_AREA_MINI_MAPS;
        let mut w = crate::world::World::default();
        let cells = [I(9), Value::String("b".into()), Value::String("a".into())];
        let (result, stack) = run_in(&mut w, LINK_AREA_MINI_MAPS, 2, &cells);
        assert!(result.is_ok());
        assert_eq!(stack, [I(9), I(1)]);
    }

    /// SetLocName run as a script runs it: whether the command succeeded, and the stack it left.
    fn set_loc_name_run(w: &mut crate::world::World, args: &[Value]) -> (bool, Vec<Value>) {
        use crate::scripting::commands::names::SET_LOC_NAME;
        use crate::scripting::machine::{Machine, Op, Script};
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: SET_LOC_NAME,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut crate::scripting::delivery::functions(w));
        (ran.is_ok(), machine.stack().to_vec())
    }

    fn name_strref(w: &mut crate::world::World, o: u32) -> Vec<Value> {
        let hero = w.hero();
        crate::test_support::call(
            w,
            hero,
            crate::scripting::commands::names::GET_NAME_STRREF,
            &[Value::Object(o)],
        )
    }

    /// `ScriptCommand::SETLOCNAME` 0x00664440: the object's name attribute (+0xD4) is given the id through slot +0x130
    /// (0x00699F80), which GetNameStrref reads back; the command pushes nothing.
    #[test]
    fn set_loc_name_0x00664440_gives_the_object_the_strref() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, crate::math::Vec3::ZERO);
        let (ok, stack) = set_loc_name_run(&mut w, &[Value::Object(c), I(1234)]);
        assert!(ok);
        assert!(stack.is_empty(), "{stack:?}");
        assert_eq!(name_strref(&mut w, c), [I(1234)]);
        let (ok, _) = set_loc_name_run(&mut w, &[Value::Object(c), I(77)]);
        assert!(ok);
        assert_eq!(name_strref(&mut w, c), [I(77)], "a second call replaces the first");
    }

    /// 0x00664440: the LocString is built with empty text (`LocString::LocString` 0x004D1C70), so a name SetName gave is gone.
    #[test]
    fn set_loc_name_0x00664440_clears_the_name_set_name_gave() {
        use crate::scripting::commands::names::{GET_NAME, SET_NAME};
        let (mut w, area) = crate::test_support::world();
        let hero = w.hero();
        let c = crate::test_support::creature(&mut w, area, 0, crate::math::Vec3::ZERO);
        crate::test_support::call(&mut w, hero, SET_NAME, &[Value::Object(c), Value::String("Rex".into())]);
        assert_eq!(w.get(c).unwrap().strings.get("name").map(String::as_str), Some("Rex"));
        let (ok, _) = set_loc_name_run(&mut w, &[Value::Object(c), I(1234)]);
        assert!(ok);
        assert_eq!(w.get(c).unwrap().strings.get("name"), None);
        let name = crate::test_support::call(&mut w, hero, GET_NAME, &[Value::Object(c)]);
        assert_ne!(name, [Value::String("Rex".into())]);
    }

    /// 0x00664440 looks the id up with `GetObjectById` (0x005D5BE0), any object, and the slot is CCObject's: a placeable and a
    /// waypoint take the name as a creature does.
    #[test]
    fn set_loc_name_0x00664440_names_any_kind_of_object() {
        use crate::world::state::object::ObjectType;
        let (mut w, area) = crate::test_support::world();
        for kind in [ObjectType::Placeable, ObjectType::Waypoint, ObjectType::Item] {
            let o = w.add(kind, "o", "o", area, crate::math::Vec3::ZERO);
            let (ok, _) = set_loc_name_run(&mut w, &[Value::Object(o), I(500)]);
            assert!(ok);
            assert_eq!(name_strref(&mut w, o), [I(500)], "{kind:?}");
        }
    }

    /// 0x00664440 passes the int to the LocString as it is (0x006644BC..0x006644C5, no compare): 0, a negative id and one no
    /// talk table has are all stored.
    #[test]
    fn set_loc_name_0x00664440_does_not_check_the_strref() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, crate::math::Vec3::ZERO);
        for id in [0, -5, 0x7FFF_FFF0] {
            let (ok, _) = set_loc_name_run(&mut w, &[Value::Object(c), I(id)]);
            assert!(ok);
            assert_eq!(name_strref(&mut w, c), [I(id)]);
        }
    }

    /// 0x00664440: an id with no object (`JZ` at 0x006644BA) skips the name and answers 0 (0x006644F4): no failure, nothing set.
    #[test]
    fn set_loc_name_0x00664440_no_object_does_nothing_and_succeeds() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, crate::math::Vec3::ZERO);
        let (ok, stack) = set_loc_name_run(
            &mut w,
            &[Value::Object(crate::scripting::value::OBJECT_INVALID), I(1234)],
        );
        assert!(ok, "the command does not fail");
        assert!(stack.is_empty());
        assert_eq!(name_strref(&mut w, c), [I(-1)], "no other object named");
        assert!(w.interface.names.is_empty());
    }

    /// 0x00664440: a first cell that is no object (`StackPopObject`, `JNZ` at 0x00664489 not taken) or a second that is no int
    /// (`JZ` at 0x006644A4) fails the command with -639 (0x0066448B), and the name is not set.
    #[test]
    fn set_loc_name_0x00664440_a_bad_cell_fails_the_command() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, crate::math::Vec3::ZERO);
        let (ok, _) = set_loc_name_run(&mut w, &[I(5), I(1234)]);
        assert!(!ok, "no object first");
        let (ok, _) = set_loc_name_run(&mut w, &[Value::Object(c), Value::String("x".into())]);
        assert!(!ok, "no int second");
        assert_eq!(name_strref(&mut w, c), [I(-1)]);
    }
}
