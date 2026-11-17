//! The local variable script commands' handlers of resources, locations, players and item properties, each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::commands::Location;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{GET_LOCAL_PLAYER, SET_LOCAL_ITEM_PROPERTY, SET_LOCAL_PLAYER};
use crate::scripting::machine::Machine;
use crate::scripting::value::{Engine, Value};
use crate::world::objects::script_commands::{ITEM_PROPERTY, NO_TABLE_PLAYER, PLAYER};
use std::sync::Arc;

impl Functions<'_> {
    // Locals of type resource (`ScriptBackend::ForScript_GetLocalResource` 0x00703370, `ForScript_SetLocalResource`
    // 0x00704200).
    // GetLocalResource 0x00657980: handler (DAOLib dev/script_commands)
    pub(super) fn get_local_resource(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let name = m.pop_string()?;
        // The table is the module's (+0x260, type byte 4), an area's (+0x394, type 3) or a CCObject's (+0x2E0, its slot
        // 0x18 non-null); the party, a world map and a pin have none (the `JZ` at 0x00657A69), nor has an id
        // `GetGameObjectById` (0x00657A28) does not find: the empty resource is pushed (0x00657AC8). A name not in the
        // table answers "" too (`ForScript_GetLocalResource` 0x00703370).
        let r = self
            .world
            .get(o)
            .filter(|o| o.kind.has_script_state())
            .and_then(|o| o.locals.resources.get(&*name))
            .cloned();
        m.push(Value::Resource(Arc::from(r.unwrap_or_default())));
        Ok(())
    }

    // SetLocalResource 0x00657B40: handler (DAOLib dev/script_commands)
    pub(super) fn set_local_resource(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let name = m.pop_string()?.to_string();
        let r = m.stack_pop_resource()?.to_string(); // StackPopResource, 0x00657BE8
        // ForScript_SetLocalResource (0x00704200, called at 0x00657C77 with create 0 and the changed flag 1): a declared
        // name only. The table is GetLocalResource's: the module's, an area's or a CCObject's; the party, a world map and
        // a pin have none (slot 0x18 null, the `JZ` at 0x00657C37) and are left alone, as is an id `GetGameObjectById`
        // (0x00657BFC) does not find.
        let declared_first = self.data.is_some_and(|d| d.locals_declared_first());
        if let Some(o) = self.world.get_mut(o).filter(|o| o.kind.has_script_state()) {
            crate::scripting::commands::store(&mut o.locals.resources, name, r, declared_first);
        }
        Ok(())
    }

    // Locals of type location, player and item property (a location's: `ScriptBackend::ForScript_GetLocalLocation`
    // 0x00702FE0, `ForScript_SetLocalLocation` 0x00703EB0).
    // GetLocalLocation 0x00656BC0: handler (DAOLib dev/script_commands)
    pub(super) fn get_local_location(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let name = m.pop_string()?;
        // The table is the module's (+0x260, type byte 4), an area's (+0x394, type 3) or a CCObject's (+0x2E0, its slot
        // 0x18 non-null); the party, a world map and a pin have none (slot 0x18 null, the `JZ` at 0x00656CA5), nor
        // has an id `GetGameObjectById` (0x00656C68) does not find: the null location is pushed then
        // (StackPushEngineStructure(1, 0) at 0x00656CED, `CopyGameDefinedStructure` 0x00674AF0 copying none).
        let v = match self.world.get(o).filter(|o| o.kind.has_script_state()) {
            None => Value::Engine(Engine {
                kind: crate::game::commands::LOCATION,
                id: 0,
            }),
            // A local never set reads back the default CScriptLocation (ForScript_GetLocalLocation 0x00702FE0 calls
            // 0x007ABD00 when FindVariable finds nothing): zero vectors, facing -90.
            Some(x) => {
                let l = x.locals.locations.get(&*name).copied();
                self.keep_location(l.unwrap_or_else(Location::empty)) // 0x0070301B
            }
        };
        m.push(v);
        Ok(())
    }

    // SetLocalLocation 0x00656D60: handler (DAOLib dev/script_commands)
    pub(super) fn set_local_location(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let name = m.pop_string()?.to_string();
        let l = self.pop_location(m)?;
        // ForScript_SetLocalLocation (0x00703EB0, called at 0x00656E97 with create 0): a declared name only, as the other
        // setters. The table is GetLocalLocation's: the module's, an area's or a CCObject's; the party, a world map and a
        // pin have none (slot 0x18 null, the `JZ` at 0x00656E56) and are left alone, as is an id `GetGameObjectById`
        // (0x00656E1B) does not find.
        let declared_first = self.data.is_some_and(|d| d.locals_declared_first());
        if let Some(o) = self.world.get_mut(o).filter(|o| o.kind.has_script_state()) {
            crate::scripting::commands::store(&mut o.locals.locations, name, l, declared_first);
        }
        Ok(())
    }

    // A player and an item property are kept as the handles given (no player or item
    // property structure is made here yet), the null handle where none was set. The exe
    // registers no implementation of 93 and 94 (DAOLib dev/script_commands.csv).
    // GetLocalPlayer 0x00656EF0 (ForScript_GetLocalPlayer 0x007030A0: the variable table's type-6 entry by name, its value at +0xC; 0 for none)
    /// The handler of `GET_LOCAL_PLAYER | GET_LOCAL_ITEM_PROPERTY`.
    pub(super) fn get_local_player(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let o = m.pop_object()?;
        let name = m.pop_string()?;
        if command == GET_LOCAL_PLAYER {
            // The table is the module's (+0x260, type byte 4), an area's (+0x394, type 3) or a CCObject's (+0x2E0,
            // its slot 0x18 non-null); with none (the party, a world map, a pin: the `JZ` at 0x00656FD5) or no
            // object found (0x00656FA1), the handle -1 is pushed as it is (0x00656FE6; type 5 is copied as given
            // by `CopyGameDefinedStructure` 0x00674AF0). A name not in the table answers 0 (0x007030BA).
            let v = match self.world.get(o).filter(|o| o.kind.has_script_state()) {
                None => Value::Engine(Engine {
                    kind: PLAYER,
                    id: NO_TABLE_PLAYER,
                }),
                Some(x) => x
                    .locals
                    .players
                    .get(&*name)
                    .cloned()
                    .unwrap_or(Value::Engine(Engine { kind: PLAYER, id: 0 })),
            };
            m.push(v);
            return Ok(());
        }
        let kept = self.world.get(o).and_then(|o| o.locals.item_properties.get(&*name));
        m.push(kept.cloned().unwrap_or(Value::Engine(Engine {
            kind: ITEM_PROPERTY,
            id: 0,
        })));
        Ok(())
    }

    // SetLocalPlayer 0x00657070: handler (DAOLib dev/script_commands)
    /// The handler of `SET_LOCAL_PLAYER | SET_LOCAL_ITEM_PROPERTY`.
    pub(super) fn set_local_player(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let o = m.pop_object()?;
        let name = m.pop_string()?.to_string();
        let kind = if command == SET_LOCAL_PLAYER {
            PLAYER
        } else {
            ITEM_PROPERTY
        };
        let declared_first = self.data.is_some_and(|d| d.locals_declared_first());
        let v = m.pop()?;
        if !matches!(v, Value::Engine(e) if e.kind == kind) {
            return Err(format!("SetLocal ({command}) given {v:?}"));
        }
        // 0x00657166: an object whose class has no variable table (the party, a world map, a pin) is left alone.
        // SetLocalItemProperty (94) is another function (no implementation registered, DAOLib dev/script_commands.csv) and
        // keeps the write it had.
        let has_table =
            |o: &crate::world::state::object::Object| command == SET_LOCAL_ITEM_PROPERTY || o.kind.has_script_state();
        if let Some(o) = self.world.get_mut(o).filter(|o| has_table(o)) {
            let locals = &mut o.locals;
            let map = if command == SET_LOCAL_PLAYER {
                &mut locals.players
            } else {
                &mut locals.item_properties
            };
            // ForScript_SetLocalPlayer (0x00703F50, called at 0x006571A9 with create 0): a declared name only, which
            // `Data::locals_declared_first` makes of every host's objects, as for the other setters. (The entry's flag byte, +0x10, which
            // the call's last argument sets at 0x00703F71, is not kept: a player-typed variable is neither saved nor
            // read back, `GetSaveLabelForType` 0x007024A0 and `WriteValueField` 0x00702BC0 handling the five saved
            // types alone; a `left` row in dev/ledger_notes.csv says so.)
            if command == SET_LOCAL_ITEM_PROPERTY || !declared_first || map.contains_key(&name) {
                map.insert(name, v);
            }
        }
        Ok(())
    }
}

/// `ScriptCommand::GETLOCALLOCATION` (0x00656BC0): the object's own variable table (the module's +0x260, an area's +0x394, a
/// CCObject's +0x2E0) asked for a location by name (`ForScript_GetLocalLocation` 0x00702FE0); no table, the null location.
#[cfg(test)]
mod get_local_location_tests {
    use crate::game::commands::{LOCATION as LOCATION_KIND, Location};
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::scripting::commands::names::{
        GET_FACING_FROM_LOCATION, GET_LOCAL_LOCATION, SET_LOCAL_LOCATION, SET_LOCATION_POSITION,
    };
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::Engine;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::test_support::{call, call_counted, creature, world};
    use crate::world::World;
    use crate::world::state::engine_structures::EngineData;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    /// What GetLocalLocation(o, name) pushes.
    fn get_local_location(w: &mut World, o: u32, name: &str) -> Value {
        let hero = w.hero();
        let out = call(
            w,
            hero,
            GET_LOCAL_LOCATION,
            &[Value::Object(o), Value::String(Arc::from(name))],
        );
        match &out[..] {
            [v] => v.clone(),
            other => panic!("{other:?}"),
        }
    }

    /// The location a pushed handle holds; None for the null location (id 0).
    fn held(w: &World, v: &Value) -> Option<Location> {
        match *v {
            Value::Engine(Engine {
                kind: LOCATION_KIND,
                id: 0,
            }) => None,
            Value::Engine(Engine {
                kind: LOCATION_KIND,
                id,
            }) => match w.engine(id) {
                Some(EngineData::Location(l)) => Some(*l),
                _ => panic!("handle {id} holds no location"),
            },
            ref other => panic!("not a location: {other:?}"),
        }
    }

    fn stored(area: u32) -> Location {
        Location {
            area,
            position: Vec3::new(1.0, 2.0, 3.0),
            facing: 30.0,
            orientation: Some(Vec3::new(0.0, 1.0, 0.0)),
        }
    }

    fn put(w: &mut World, o: u32, name: &str, l: Location) {
        w.get_mut(o).unwrap().locals.locations.insert(name.to_owned(), l);
    }

    /// 0x00656C9E..0x00656CB0, then 0x00702FE0's copy: a creature's location local comes back with its position,
    /// orientation and area.
    #[test]
    fn get_local_location_reads_back_a_creatures_location() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        put(&mut w, c, "SPOT", stored(area));
        let v = get_local_location(&mut w, c, "SPOT");
        assert_eq!(held(&w, &v), Some(stored(area)));
    }

    /// 0x00656C76..0x00656C96: the module (type byte 4) and an area (type byte 3) have tables of their own, read as a
    /// CCObject's is.
    #[test]
    fn get_local_location_reads_the_module_and_an_areas_own_tables() {
        let (mut w, area) = world();
        let module = w.module();
        put(&mut w, module, "SPOT", stored(area));
        put(&mut w, area, "SPOT", stored(module));
        let v = get_local_location(&mut w, module, "SPOT");
        assert_eq!(held(&w, &v), Some(stored(area)));
        let v = get_local_location(&mut w, area, "SPOT");
        assert_eq!(held(&w, &v), Some(stored(module)));
    }

    /// `ForScript_GetLocalLocation` 0x00702FE0: FindVariable finding nothing gives the default `CScriptLocation` (0x007ABD00):
    /// no area, both vectors zero, facing -90.
    #[test]
    fn get_local_location_gives_the_default_location_for_a_name_not_set() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        put(&mut w, c, "SPOT", stored(area));
        let v = get_local_location(&mut w, c, "OTHER");
        let l = held(&w, &v).expect("a location, not the null one");
        assert_eq!(l, Location::empty());
        assert_eq!(l.area, OBJECT_INVALID);
    }

    /// `FindVariable(key, 5)` (0x00703005): only location variables count; an int of the same name is not one.
    #[test]
    fn get_local_location_looks_up_location_variables_only() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().locals.ints.insert("SPOT".to_owned(), 7);
        let v = get_local_location(&mut w, c, "SPOT");
        assert_eq!(held(&w, &v), Some(Location::empty()));
    }

    /// `ForScript_GetLocalLocation` (0x00702FE0) answers a new location (operator_new at 0x00703011) that the stored one is
    /// copied into (0x00703021..0x00703049): a script moving the location it read (SetLocationPosition) leaves the local as
    /// it was, and the next read gives the stored location again.
    #[test]
    fn get_local_location_0x00702fe0_answers_a_copy() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        put(&mut w, c, "SPOT", stored(area));
        let read = get_local_location(&mut w, c, "SPOT");
        let hero = w.hero();
        let moved = call_counted(
            &mut w,
            hero,
            SET_LOCATION_POSITION,
            &[read.clone(), Value::Float(50.0), Value::Float(60.0), Value::Float(70.0)],
            2,
        );
        let [moved] = &moved[..] else { panic!("{moved:?}") };
        assert_eq!(held(&w, moved).map(|l| l.position), Some(Vec3::new(70.0, 60.0, 50.0)));
        assert_eq!(held(&w, &read), Some(stored(area)), "the location read is unchanged");
        assert_eq!(w.get(c).unwrap().locals.locations["SPOT"], stored(area));
        let again = get_local_location(&mut w, c, "SPOT");
        assert_eq!(held(&w, &again), Some(stored(area)));
    }

    /// 0x00656CA5: the party, a world map and a pin answer slot 0x18 with null and have no table: the null location
    /// (StackPushEngineStructure(1, 0) at 0x00656CED), whatever Paragon holds under the name.
    #[test]
    fn get_local_location_is_the_null_location_for_the_party_a_map_or_a_pin() {
        let (mut w, area) = world();
        for kind in [ObjectType::Party, ObjectType::Map, ObjectType::MapPatch] {
            let o = w.add(kind, "x", "x", OBJECT_INVALID, Vec3::ZERO);
            put(&mut w, o, "SPOT", stored(area));
            let v = get_local_location(&mut w, o, "SPOT");
            assert_eq!(held(&w, &v), None, "{kind:?}");
        }
    }

    /// 0x00656C71: an id `GetGameObjectById` (0x005D5840) does not find pushes the null location, which a reader takes as
    /// the empty location: GetFacingFromLocation reads -90.
    #[test]
    fn get_local_location_is_the_null_location_for_an_id_not_there() {
        let (mut w, area) = world();
        let gone = creature(&mut w, area, 0, Vec3::ZERO) + 1000;
        let v = get_local_location(&mut w, gone, "SPOT");
        assert_eq!(held(&w, &v), None);
        let ops = vec![
            Op::Const(Value::String(Arc::from("SPOT"))),
            Op::Const(Value::Object(gone)),
            Op::Action {
                command: GET_LOCAL_LOCATION,
                args: 2,
            },
            Op::Action {
                command: GET_FACING_FROM_LOCATION,
                args: 1,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        machine.run(&script, &mut Functions::new(&mut w)).unwrap();
        match machine.stack() {
            [Value::Float(f)] => assert!((f + 90.0).abs() < 1e-3, "{f}"),
            s => panic!("{s:?}"),
        }
    }

    /// 0x00656C0E, 0x00656C39, 0x00656CED: the object is popped first, then the name, and one location is pushed, the
    /// stack below left alone; with the name on top the object's pop fails and the call with it (0x00656C28).
    #[test]
    fn get_local_location_pops_the_object_then_the_name_and_pushes_one_location() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        put(&mut w, c, "SPOT", stored(area));
        let run = |w: &mut World, top: Value, under: Value| {
            let ops = vec![
                Op::Const(Value::Int(5)),
                Op::Const(under),
                Op::Const(top),
                Op::Action {
                    command: GET_LOCAL_LOCATION,
                    args: 2,
                },
                Op::Retn,
            ];
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = w.hero();
            let ran = machine.run(&script, &mut Functions::new(w));
            ran.map(|_| machine.stack().to_vec())
        };
        let name = || Value::String(Arc::from("SPOT"));
        let stack = run(&mut w, Value::Object(c), name()).unwrap();
        match &stack[..] {
            [Value::Int(5), v] => assert_eq!(held(&w, v), Some(stored(area))),
            s => panic!("{s:?}"),
        }
        assert!(run(&mut w, name(), Value::Object(c)).is_err());
    }

    // `ScriptCommand::SETLOCALLOCATION` (0x00656D60): the object, the name, then the location popped; the same table as
    // GetLocalLocation's, written by `ForScript_SetLocalLocation` (0x00703EB0) with create 0.

    /// A host whose objects' locals are declared by their templates (`Data::locals_declared_first`).
    struct Declared;

    impl crate::world::game::Data for Declared {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn locals_declared_first(&self) -> bool {
            true
        }
    }

    /// SetLocalLocation(o, name, the location handle `l`) run by the hero over `host`; the stack it leaves.
    fn set_local_location(
        w: &mut World,
        o: u32,
        name: &str,
        l: Value,
        host: Option<&dyn crate::world::game::Data>,
    ) -> Vec<Value> {
        let ops = vec![
            Op::Const(l),
            Op::Const(Value::String(Arc::from(name))),
            Op::Const(Value::Object(o)),
            Op::Action {
                command: SET_LOCAL_LOCATION,
                args: 3,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let mut f = Functions::new(w);
        f.data = host;
        machine.run(&script, &mut f).unwrap();
        machine.stack().to_vec()
    }

    /// A script's location: kept as a handle.
    fn handle(w: &mut World, l: Location) -> Value {
        Value::Engine(Engine {
            kind: LOCATION_KIND,
            id: w.keep(EngineData::Location(l)),
        })
    }

    /// 0x00656E4F..0x00656E61 and 0x00703EB0's copy: a creature's local takes the location, which GetLocalLocation gives back
    /// with its position, orientation and area.
    #[test]
    fn set_local_location_stores_a_creatures_location() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let l = handle(&mut w, stored(area));
        assert_eq!(set_local_location(&mut w, c, "SPOT", l, None), []);
        let v = get_local_location(&mut w, c, "SPOT");
        assert_eq!(held(&w, &v), Some(stored(area)));
    }

    /// SetLocalLocation over the three values given, `top` popped first, above an int 5; the stack left, none where the call fails.
    fn set_local_location_over(w: &mut World, top: Value, middle: Value, bottom: Value) -> Option<Vec<Value>> {
        let ops = vec![
            Op::Const(Value::Int(5)),
            Op::Const(bottom),
            Op::Const(middle),
            Op::Const(top),
            Op::Action {
                command: SET_LOCAL_LOCATION,
                args: 3,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut Functions::new(w));
        ran.ok().map(|()| machine.stack().to_vec())
    }

    /// 0x00656DAB, 0x00656DD6, 0x00656E07, 0x00656EC5: the object is popped first, then the name, then the location; nothing
    /// is pushed and the stack below is left alone.
    #[test]
    fn set_local_location_pops_the_object_the_name_then_the_location_and_pushes_nothing() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let l = handle(&mut w, stored(area));
        let name = Value::String(Arc::from("SPOT"));
        let stack = set_local_location_over(&mut w, Value::Object(c), name, l).unwrap();
        assert_eq!(stack, [Value::Int(5)]);
        assert_eq!(w.get(c).unwrap().locals.locations.get("SPOT"), Some(&stored(area)));
    }

    /// 0x00656DC5, 0x00656DF0: a pop that fails (the name where the object is wanted, the location where the name is, an
    /// int where the location is) fails the call, and nothing is written.
    #[test]
    fn set_local_location_fails_on_a_pop_of_the_wrong_type_and_writes_nothing() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let l = handle(&mut w, stored(area));
        let name = || Value::String(Arc::from("SPOT"));
        let o = Value::Object(c);
        assert!(set_local_location_over(&mut w, name(), o.clone(), l.clone()).is_none());
        assert!(set_local_location_over(&mut w, o.clone(), l, name()).is_none());
        assert!(set_local_location_over(&mut w, o, name(), Value::Int(1)).is_none());
        assert!(w.get(c).unwrap().locals.locations.is_empty());
    }

    /// 0x00656E29..0x00656E47: the module (type byte 4) and an area (type byte 3) take the location into tables of their own.
    #[test]
    fn set_local_location_writes_the_module_and_an_areas_own_tables() {
        let (mut w, area) = world();
        let module = w.module();
        let l = handle(&mut w, stored(area));
        set_local_location(&mut w, module, "SPOT", l, None);
        let l = handle(&mut w, stored(module));
        set_local_location(&mut w, area, "SPOT", l, None);
        let v = get_local_location(&mut w, module, "SPOT");
        assert_eq!(held(&w, &v), Some(stored(area)));
        let v = get_local_location(&mut w, area, "SPOT");
        assert_eq!(held(&w, &v), Some(stored(module)));
    }

    /// 0x00703EB0: a variable already holding a location has it overwritten by the next set.
    #[test]
    fn set_local_location_overwrites_the_name() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let first = handle(&mut w, stored(area));
        set_local_location(&mut w, c, "SPOT", first, None);
        let later = Location {
            position: Vec3::new(9.0, 8.0, 7.0),
            ..stored(OBJECT_INVALID)
        };
        let second = handle(&mut w, later);
        set_local_location(&mut w, c, "SPOT", second, None);
        let v = get_local_location(&mut w, c, "SPOT");
        assert_eq!(held(&w, &v), Some(later));
    }

    /// 0x00703EB0 copies the script's location into the record: moving the script's location afterwards (SetLocationPosition)
    /// leaves the local where it was set.
    #[test]
    fn set_local_location_keeps_a_copy() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let l = handle(&mut w, stored(area));
        set_local_location(&mut w, c, "SPOT", l.clone(), None);
        let hero = w.hero();
        let moved = call_counted(
            &mut w,
            hero,
            SET_LOCATION_POSITION,
            &[l, Value::Float(50.0), Value::Float(60.0), Value::Float(70.0)],
            2,
        );
        assert_eq!(moved.len(), 1);
        let v = get_local_location(&mut w, c, "SPOT");
        assert_eq!(held(&w, &v), Some(stored(area)));
    }

    /// PUSH 0x0 at 0x00656E8D (FindOrCreateVariable 0x00703BF0 with create 0): where the templates declare the names, an
    /// undeclared one is not made and reads back as the default location; a declared one takes the value.
    #[test]
    fn set_local_location_makes_no_undeclared_name() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c)
            .unwrap()
            .locals
            .locations
            .insert("DECLARED".to_owned(), Location::empty());
        let l = handle(&mut w, stored(area));
        set_local_location(&mut w, c, "UNDECLARED", l.clone(), Some(&Declared));
        set_local_location(&mut w, c, "DECLARED", l, Some(&Declared));
        let locals = &w.get(c).unwrap().locals.locations;
        assert!(!locals.contains_key("UNDECLARED"));
        assert_eq!(locals.get("DECLARED"), Some(&stored(area)));
        let v = get_local_location(&mut w, c, "UNDECLARED");
        assert_eq!(held(&w, &v), Some(Location::empty()));
    }

    /// `FindOrCreateVariable(key, 5, create)` (PUSH 0x5 at 0x00703EC1): only the location variable of the name is found
    /// or written. An int, a string and a resource of the same name are other variables and keep their values; where the
    /// templates declare the names, an int of the name does not make it a declared location.
    #[test]
    fn set_local_location_0x00703eb0_writes_the_location_variable_only() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let x = w.get_mut(c).unwrap();
        x.locals.ints.insert("SPOT".to_owned(), 7);
        x.locals.strings.insert("SPOT".to_owned(), "text".to_owned());
        x.locals.resources.insert("SPOT".to_owned(), "r".to_owned());
        let l = handle(&mut w, stored(area));
        set_local_location(&mut w, c, "SPOT", l.clone(), Some(&Declared));
        assert!(
            !w.get(c).unwrap().locals.locations.contains_key("SPOT"),
            "no location declared"
        );
        set_local_location(&mut w, c, "SPOT", l, None);
        let x = w.get(c).unwrap();
        assert_eq!(x.locals.locations.get("SPOT"), Some(&stored(area)));
        assert_eq!(x.locals.ints.get("SPOT"), Some(&7));
        assert_eq!(x.locals.strings.get("SPOT").map(String::as_str), Some("text"));
        assert_eq!(x.locals.resources.get("SPOT").map(String::as_str), Some("r"));
    }

    /// 0x00656E56: the party, a world map and a pin have no table (slot 0x18 null): nothing is written, and GetLocalLocation
    /// on them stays the null location.
    #[test]
    fn set_local_location_writes_nothing_on_the_party_a_map_or_a_pin() {
        let (mut w, area) = world();
        for kind in [ObjectType::Party, ObjectType::Map, ObjectType::MapPatch] {
            let o = w.add(kind, "x", "x", OBJECT_INVALID, Vec3::ZERO);
            let l = handle(&mut w, stored(area));
            set_local_location(&mut w, o, "SPOT", l, None);
            assert!(w.get(o).unwrap().locals.locations.is_empty(), "{kind:?}");
            let v = get_local_location(&mut w, o, "SPOT");
            assert_eq!(held(&w, &v), None, "{kind:?}");
        }
    }

    /// 0x00656E24: an id `GetGameObjectById` (0x005D5840) does not find writes nothing, and the call succeeds (0 at
    /// 0x00656EC5) leaving nothing on the stack.
    #[test]
    fn set_local_location_does_nothing_for_an_id_not_there() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let gone = c + 1000;
        let l = handle(&mut w, stored(area));
        assert_eq!(set_local_location(&mut w, gone, "SPOT", l, None), []);
        assert!(w.get(c).unwrap().locals.locations.is_empty());
        assert!(w.get(gone).is_none());
    }
}

/// `ScriptCommand::GETLOCALPLAYER` (0x00656EF0): the object's own variable table (the module's +0x260, an area's +0x394, a
/// CCObject's +0x2E0) asked for a player by name (`ForScript_GetLocalPlayer` 0x007030A0); no table, or no object, the
/// handle -1.
#[cfg(test)]
mod get_local_player_tests {
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::scripting::commands::names::GET_LOCAL_PLAYER;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::Engine;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::test_support::{call, creature, world};
    use crate::world::World;
    use crate::world::objects::script_commands::{NO_TABLE_PLAYER, PLAYER};
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    fn player(id: u64) -> Value {
        Value::Engine(Engine { kind: PLAYER, id })
    }

    /// What GetLocalPlayer(o, name) pushes.
    fn get_local_player(w: &mut World, o: u32, name: &str) -> Value {
        let hero = w.hero();
        let out = call(
            w,
            hero,
            GET_LOCAL_PLAYER,
            &[Value::Object(o), Value::String(Arc::from(name))],
        );
        match &out[..] {
            [v] => v.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn put(w: &mut World, o: u32, name: &str, v: Value) {
        w.get_mut(o).unwrap().locals.players.insert(name.to_owned(), v);
    }

    /// 0x00656FCE..0x00656FE0 then 0x007030B3: a CCObject's (a creature's, a placeable's) stored handle, its +0xC, comes
    /// back as it was kept.
    #[test]
    fn get_local_player_reads_back_a_stored_handle() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        put(&mut w, c, "P", player(9));
        put(&mut w, p, "P", player(12));
        assert_eq!(get_local_player(&mut w, c, "P"), player(9));
        assert_eq!(get_local_player(&mut w, p, "P"), player(12));
    }

    /// 0x00656FA6..0x00656FC6: the module (type byte 4) and an area (type byte 3) have tables of their own.
    #[test]
    fn get_local_player_reads_the_module_and_an_areas_own_tables() {
        let (mut w, area) = world();
        let module = w.module();
        put(&mut w, module, "P", player(3));
        put(&mut w, area, "P", player(4));
        assert_eq!(get_local_player(&mut w, module, "P"), player(3));
        assert_eq!(get_local_player(&mut w, area, "P"), player(4));
    }

    /// 0x007030BA: FindVariable(key, 6) finding nothing answers 0, the handle 0 pushed; an int of the same name is no
    /// player variable.
    #[test]
    fn get_local_player_is_handle_0_for_a_name_not_set() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        put(&mut w, c, "P", player(9));
        w.get_mut(c).unwrap().locals.ints.insert("N".to_owned(), 7);
        assert_eq!(get_local_player(&mut w, c, "OTHER"), player(0));
        assert_eq!(get_local_player(&mut w, c, "N"), player(0));
    }

    /// `FindVariable(key, 6)` (PUSH 0x6 at 0x007030A5): only a player entry counts. A location or a resource of the
    /// name asked is another type and answers 0, while a player of the same name beside them comes back.
    #[test]
    fn get_local_player_0x007030a0_looks_up_player_variables_only() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let x = w.get_mut(c).unwrap();
        x.locals
            .locations
            .insert("L".to_owned(), crate::game::commands::Location::empty());
        x.locals.resources.insert("L".to_owned(), "r".to_owned());
        assert_eq!(get_local_player(&mut w, c, "L"), player(0));
        put(&mut w, c, "L", player(5));
        assert_eq!(get_local_player(&mut w, c, "L"), player(5));
    }

    /// 0x00656FD5, 0x00656FE6: the party, a world map and a pin answer slot 0x18 with null and have no table: the handle
    /// -1 (the 32-bit 0xFFFFFFFF), whatever Paragon holds under the name.
    #[test]
    fn get_local_player_is_minus_1_for_the_party_a_map_or_a_pin() {
        let (mut w, _) = world();
        assert_eq!(NO_TABLE_PLAYER, 0xFFFF_FFFF);
        for kind in [ObjectType::Party, ObjectType::Map, ObjectType::MapPatch] {
            let o = w.add(kind, "x", "x", OBJECT_INVALID, Vec3::ZERO);
            put(&mut w, o, "P", player(9));
            assert_eq!(get_local_player(&mut w, o, "P"), player(NO_TABLE_PLAYER), "{kind:?}");
        }
    }

    /// CopyGameDefinedStructure (0x00674AF0): a player handle (type 5) is answered as it is (`SETNZ DL / SUB EDX,1 /
    /// AND EDX,[ESP+0x20]` at 0x00674BF8), -1 included, so the handle GetLocalPlayer pushes reaches the script unchanged.
    #[test]
    fn copy_game_defined_structure_0x00674af0_passes_a_player_handle_through() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        put(&mut w, c, "P", player(5));
        assert_eq!(get_local_player(&mut w, c, "P"), player(5));
        let o = w.add(ObjectType::Party, "x", "x", OBJECT_INVALID, Vec3::ZERO);
        assert_eq!(get_local_player(&mut w, o, "P"), player(NO_TABLE_PLAYER));
    }

    /// 0x00656FA1: an id `GetGameObjectById` (0x005D5840) does not find gives the handle -1, not 0.
    #[test]
    fn get_local_player_is_minus_1_for_an_id_not_there() {
        let (mut w, area) = world();
        let gone = creature(&mut w, area, 0, Vec3::ZERO) + 1000;
        assert_eq!(get_local_player(&mut w, gone, "P"), player(NO_TABLE_PLAYER));
    }

    /// 0x00656F3C, 0x00656F67, 0x00657020: the object is popped first, then the name, and one player is pushed, the
    /// stack below left alone; with the name on top the object's pop fails and the call with it (0x00656F56).
    #[test]
    fn get_local_player_pops_the_object_then_the_name_and_pushes_one_player() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        put(&mut w, c, "P", player(9));
        let run = |w: &mut World, top: Value, under: Value| {
            let ops = vec![
                Op::Const(Value::Int(5)),
                Op::Const(under),
                Op::Const(top),
                Op::Action {
                    command: GET_LOCAL_PLAYER,
                    args: 2,
                },
                Op::Retn,
            ];
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = w.hero();
            let ran = machine.run(&script, &mut Functions::new(w));
            ran.map(|_| machine.stack().to_vec())
        };
        let name = || Value::String(Arc::from("P"));
        let stack = run(&mut w, Value::Object(c), name()).unwrap();
        assert_eq!(stack, [Value::Int(5), player(9)]);
        assert!(run(&mut w, name(), Value::Object(c)).is_err());
    }

    /// The lookup runs in the found object's own table: a handle kept on one object is not another's.
    #[test]
    fn get_local_player_reads_only_the_objects_own_table() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::ZERO);
        put(&mut w, a, "P", player(9));
        assert_eq!(get_local_player(&mut w, b, "P"), player(0));
        assert_eq!(get_local_player(&mut w, area, "P"), player(0));
    }
}

/// `ScriptCommand::SETLOCALPLAYER` (0x00657070): the object, the name and a player (an engine structure of type 5) popped,
/// then the player written in the object's own variable table (the module's +0x260, an area's +0x394, a CCObject's +0x2E0)
/// by `ForScript_SetLocalPlayer` (0x00703F50) with create 0: a declared name alone.
#[cfg(test)]
mod set_local_player_tests {
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::scripting::commands::names::{GET_LOCAL_PLAYER, SET_LOCAL_PLAYER};
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::Engine;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::test_support::{call, creature, world};
    use crate::world::World;
    use crate::world::objects::script_commands::PLAYER;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    /// A host whose objects' locals are declared by their templates (`Data::locals_declared_first`).
    struct Declared;

    impl crate::world::game::Data for Declared {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn locals_declared_first(&self) -> bool {
            true
        }
    }

    fn player(id: u64) -> Value {
        Value::Engine(Engine { kind: PLAYER, id })
    }

    fn name(n: &str) -> Value {
        Value::String(Arc::from(n))
    }

    /// SetLocalPlayer run by the hero with the value, the name and the object pushed (the object on top) above an int 5,
    /// over the `Declared` host where `declared`; the run's result and the stack it leaves.
    fn set_local_player(
        w: &mut World,
        declared: bool,
        object: Value,
        name: Value,
        value: Value,
    ) -> (Result<(), crate::scripting::machine::Error>, Vec<Value>) {
        let ops = vec![
            Op::Const(Value::Int(5)),
            Op::Const(value),
            Op::Const(name),
            Op::Const(object),
            Op::Action {
                command: SET_LOCAL_PLAYER,
                args: 3,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let mut f = Functions::new(w);
        if declared {
            f.data = Some(&Declared);
        }
        let result = machine.run(&script, &mut f);
        (result, machine.stack().to_vec())
    }

    fn declare(w: &mut World, o: u32, n: &str) {
        w.get_mut(o).unwrap().locals.players.insert(n.to_owned(), player(0));
    }

    /// 0x006571A9: a creature's and a placeable's declared name (their slot 0x18's +0x2E0, 0x00657171) takes the player,
    /// which GetLocalPlayer (0x00656EF0) reads back; a second set overwrites it.
    #[test]
    fn set_local_player_0x00657070_stores_the_player_under_a_declared_name() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let hero = w.hero();
        for o in [c, p] {
            declare(&mut w, o, "P");
            set_local_player(&mut w, true, Value::Object(o), name("P"), player(9))
                .0
                .unwrap();
            assert_eq!(
                call(&mut w, hero, GET_LOCAL_PLAYER, &[Value::Object(o), name("P")]),
                [player(9)]
            );
            set_local_player(&mut w, true, Value::Object(o), name("P"), player(12))
                .0
                .unwrap();
            assert_eq!(w.get(o).unwrap().locals.players.get("P"), Some(&player(12)), "{o:x}");
        }
    }

    /// 0x00657146 and 0x00657157: an area (type byte 4, slot 8's +0x260) and the module (3, slot 0x1C's +0x394) are
    /// written in their own tables.
    #[test]
    fn set_local_player_0x00657070_writes_an_areas_and_the_modules_own_table() {
        let (mut w, area) = world();
        let module = w.module();
        declare(&mut w, area, "P");
        declare(&mut w, module, "P");
        set_local_player(&mut w, true, Value::Object(area), name("P"), player(3))
            .0
            .unwrap();
        set_local_player(&mut w, true, Value::Object(module), name("P"), player(4))
            .0
            .unwrap();
        assert_eq!(w.get(area).unwrap().locals.players.get("P"), Some(&player(3)));
        assert_eq!(w.get(module).unwrap().locals.players.get("P"), Some(&player(4)));
    }

    /// Create 0 (`PUSH 0x0` at 0x0065719F): with the locals declared first, a name the player table does not hold is not
    /// made, one declared as an int alone neither, and a declared one is overwritten.
    #[test]
    fn set_local_player_0x00657070_creates_no_variable() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        declare(&mut w, c, "KNOWN");
        w.get_mut(c).unwrap().locals.ints.insert("INT".to_owned(), 1);
        for n in ["NEW", "INT"] {
            set_local_player(&mut w, true, Value::Object(c), name(n), player(9))
                .0
                .unwrap();
            assert!(!w.get(c).unwrap().locals.players.contains_key(n), "{n}");
        }
        set_local_player(&mut w, true, Value::Object(c), name("KNOWN"), player(9))
            .0
            .unwrap();
        assert_eq!(w.get(c).unwrap().locals.players.get("KNOWN"), Some(&player(9)));
    }

    /// `JZ` at 0x00657134 and 0x00657166: an id `GetGameObjectById` does not find, or the party, a world map or a pin,
    /// whose slot 0x18 answers null, write nothing, a declared name too, and the script goes on.
    #[test]
    fn set_local_player_0x00657070_writes_nothing_with_no_table() {
        let (mut w, _) = world();
        for kind in [ObjectType::Party, ObjectType::Map, ObjectType::MapPatch] {
            let o = w.add(kind, "x", "x", OBJECT_INVALID, Vec3::ZERO);
            declare(&mut w, o, "P");
            let (r, _) = set_local_player(&mut w, true, Value::Object(o), name("P"), player(9));
            assert!(r.is_ok(), "{kind:?}");
            assert_eq!(w.get(o).unwrap().locals.players.get("P"), Some(&player(0)), "{kind:?}");
        }
        for o in [0xDEAD, OBJECT_INVALID] {
            let (r, _) = set_local_player(&mut w, false, Value::Object(o), name("P"), player(9));
            assert!(r.is_ok(), "{o:x}");
        }
        assert!(w.get(0xDEAD).is_none());
    }

    /// The player table alone: an int, a string and an object kept under the same name are left as they were.
    #[test]
    fn set_local_player_0x00657070_writes_the_player_table_alone() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        declare(&mut w, c, "V");
        let l = &mut w.get_mut(c).unwrap().locals;
        l.ints.insert("V".to_owned(), 3);
        l.strings.insert("V".to_owned(), "s".to_owned());
        l.objects.insert("V".to_owned(), area);
        set_local_player(&mut w, true, Value::Object(c), name("V"), player(9))
            .0
            .unwrap();
        let l = &w.get(c).unwrap().locals;
        assert_eq!(l.players.get("V"), Some(&player(9)));
        assert_eq!(l.ints.get("V"), Some(&3));
        assert_eq!(l.strings.get("V").map(String::as_str), Some("s"));
        assert_eq!(l.objects.get("V"), Some(&area));
    }

    /// A failed pop of the object (0x006570BB), the name (0x006570E6) or the player (StackPopEngineStructure(5) at
    /// 0x00657117, whose type test at 0x00A2F67F refuses another engine type or a plain value) fails the script (-639 at
    /// 0x006570D5 and 0x00657100) before the lookup: an object not found fails the same, and nothing is written.
    #[test]
    fn set_local_player_0x00657070_fails_on_a_failed_pop() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        declare(&mut w, c, "P");
        let other = Value::Engine(Engine {
            kind: crate::game::effects::EFFECT,
            id: 1,
        });
        let cases = [
            (Value::Int(1), name("P"), player(9), "object"),
            (Value::Object(c), Value::Int(1), player(9), "name"),
            (Value::Object(c), name("P"), Value::Int(9), "an int for the player"),
            (Value::Object(c), name("P"), other, "another engine type"),
            (Value::Object(0xDEAD), name("P"), Value::Int(9), "no object, an int"),
        ];
        for (object, n, value, what) in cases {
            assert!(set_local_player(&mut w, true, object, n, value).0.is_err(), "{what}");
        }
        assert_eq!(w.get(c).unwrap().locals.players.get("P"), Some(&player(0)));
    }

    /// 0x006571CC: the handler pushes nothing; the int under its three arguments is left as it was.
    #[test]
    fn set_local_player_0x00657070_pushes_nothing() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        declare(&mut w, c, "P");
        let (r, stack) = set_local_player(&mut w, true, Value::Object(c), name("P"), player(9));
        assert!(r.is_ok());
        assert_eq!(stack, [Value::Int(5)]);
    }

    /// `MOV ECX, ESI` at 0x006571A7: the write goes to the found object's table alone; the same declared name on another
    /// creature and on their area keeps its value.
    #[test]
    fn set_local_player_0x00657070_writes_only_the_objects_own_table() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::ZERO);
        for o in [a, b, area] {
            declare(&mut w, o, "P");
        }
        set_local_player(&mut w, true, Value::Object(a), name("P"), player(9))
            .0
            .unwrap();
        assert_eq!(w.get(a).unwrap().locals.players.get("P"), Some(&player(9)));
        assert_eq!(w.get(b).unwrap().locals.players.get("P"), Some(&player(0)));
        assert_eq!(w.get(area).unwrap().locals.players.get("P"), Some(&player(0)));
    }
}

/// `ScriptCommand::GETLOCALRESOURCE` (0x00657980): the object's own variable table (the module's +0x260, an area's +0x394,
/// a CCObject's +0x2E0) asked for a resource by name (`ForScript_GetLocalResource` 0x00703370); no table, or no object,
/// the empty resource.
#[cfg(test)]
mod get_local_resource_tests {
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::scripting::commands::names::GET_LOCAL_RESOURCE;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::test_support::{call, creature, world};
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    fn resource(r: &str) -> Value {
        Value::Resource(Arc::from(r))
    }

    /// What GetLocalResource(o, name) pushes.
    fn get_local_resource(w: &mut World, o: u32, name: &str) -> Value {
        let hero = w.hero();
        let out = call(
            w,
            hero,
            GET_LOCAL_RESOURCE,
            &[Value::Object(o), Value::String(Arc::from(name))],
        );
        match &out[..] {
            [v] => v.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn put(w: &mut World, o: u32, name: &str, r: &str) {
        w.get_mut(o)
            .unwrap()
            .locals
            .resources
            .insert(name.to_owned(), r.to_owned());
    }

    /// 0x00657A62..0x00657A74 then 0x007033D9: a creature's and a placeable's stored resource comes back as it was kept.
    #[test]
    fn get_local_resource_reads_back_a_stored_resource() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        put(&mut w, c, "R", "bark.ncs");
        put(&mut w, p, "R", "door.dlg");
        assert_eq!(get_local_resource(&mut w, c, "R"), resource("bark.ncs"));
        assert_eq!(get_local_resource(&mut w, p, "R"), resource("door.dlg"));
    }

    /// 0x00657A3A..0x00657A5A: the module (type byte 4) and an area (type byte 3) answer from their own tables.
    #[test]
    fn get_local_resource_reads_the_module_and_an_areas_own_tables() {
        let (mut w, area) = world();
        let module = w.module();
        put(&mut w, module, "R", "m.ncs");
        put(&mut w, area, "R", "a.ncs");
        assert_eq!(get_local_resource(&mut w, module, "R"), resource("m.ncs"));
        assert_eq!(get_local_resource(&mut w, area, "R"), resource("a.ncs"));
    }

    /// 0x007033D7: FindVariable(key, 0xC) finding nothing leaves the answer empty; a string local of the name is no
    /// resource.
    #[test]
    fn get_local_resource_is_empty_for_a_name_not_set() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        put(&mut w, c, "R", "bark.ncs");
        w.get_mut(c)
            .unwrap()
            .locals
            .strings
            .insert("S".to_owned(), "text".to_owned());
        assert_eq!(get_local_resource(&mut w, c, "OTHER"), resource(""));
        assert_eq!(get_local_resource(&mut w, c, "S"), resource(""));
    }

    /// 0x00657A69: the party, a world map and a pin answer slot 0x18 with null and have no table: the empty resource,
    /// whatever Paragon holds under the name.
    #[test]
    fn get_local_resource_is_empty_for_the_party_a_map_or_a_pin() {
        let (mut w, _) = world();
        for kind in [ObjectType::Party, ObjectType::Map, ObjectType::MapPatch] {
            let o = w.add(kind, "x", "x", OBJECT_INVALID, Vec3::ZERO);
            put(&mut w, o, "R", "bark.ncs");
            assert_eq!(get_local_resource(&mut w, o, "R"), resource(""), "{kind:?}");
        }
    }

    /// 0x00657A31: an id `GetGameObjectById` (0x005D5840) does not find answers the empty resource.
    #[test]
    fn get_local_resource_is_empty_for_an_id_not_there() {
        let (mut w, area) = world();
        let gone = creature(&mut w, area, 0, Vec3::ZERO) + 1000;
        assert_eq!(get_local_resource(&mut w, gone, "R"), resource(""));
    }

    /// 0x006579D8, 0x00657A14, 0x00657AD3: the object is popped first, then the name, and one resource is pushed, the
    /// stack below left alone; with the name on top the object's pop fails and the call with it (0x006579FF).
    #[test]
    fn get_local_resource_pops_the_object_then_the_name_and_pushes_one_resource() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        put(&mut w, c, "R", "bark.ncs");
        let run = |w: &mut World, top: Value, under: Value| {
            let ops = vec![
                Op::Const(Value::Int(5)),
                Op::Const(under),
                Op::Const(top),
                Op::Action {
                    command: GET_LOCAL_RESOURCE,
                    args: 2,
                },
                Op::Retn,
            ];
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = w.hero();
            let ran = machine.run(&script, &mut Functions::new(w));
            ran.map(|_| machine.stack().to_vec())
        };
        let name = || Value::String(Arc::from("R"));
        let stack = run(&mut w, Value::Object(c), name()).unwrap();
        assert_eq!(stack, [Value::Int(5), resource("bark.ncs")]);
        assert!(run(&mut w, name(), Value::Object(c)).is_err());
    }

    /// The lookup runs in the found object's own table: a resource kept on one object is not another's.
    #[test]
    fn get_local_resource_reads_only_the_objects_own_table() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::ZERO);
        put(&mut w, a, "R", "bark.ncs");
        assert_eq!(get_local_resource(&mut w, b, "R"), resource(""));
        assert_eq!(get_local_resource(&mut w, area, "R"), resource(""));
    }

    /// `FindVariable(key, 0xC)` (PUSH 0xC at 0x007033BB): only a resource entry counts. An int and a string of the name
    /// asked are other types and answer the empty resource, while a resource of the same name beside them comes back.
    #[test]
    fn get_local_resource_0x00703370_looks_up_resource_variables_only() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let x = w.get_mut(c).unwrap();
        x.locals.ints.insert("R".to_owned(), 7);
        x.locals.strings.insert("R".to_owned(), "text".to_owned());
        assert_eq!(get_local_resource(&mut w, c, "R"), resource(""));
        put(&mut w, c, "R", "bark.ncs");
        assert_eq!(get_local_resource(&mut w, c, "R"), resource("bark.ncs"));
    }

    /// `ForScript_GetLocalResource` (0x00703370) copies the stored string into the caller's own (`wstring::operator=` at
    /// 0x007033DF): a resource read keeps its value when the local is changed afterwards, and the local is not changed by
    /// the read.
    #[test]
    fn get_local_resource_0x00703370_answers_a_copy() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        put(&mut w, c, "R", "bark.ncs");
        let read = get_local_resource(&mut w, c, "R");
        assert_eq!(w.get(c).unwrap().locals.resources["R"], "bark.ncs");
        put(&mut w, c, "R", "door.dlg");
        assert_eq!(read, resource("bark.ncs"));
        assert_eq!(get_local_resource(&mut w, c, "R"), resource("door.dlg"));
    }
}

/// `ScriptCommand::SETLOCALRESOURCE` (0x00657B40): the object, the name and the resource popped; the object's own variable
/// table (the module's +0x260, an area's +0x394, a CCObject's +0x2E0) written by `ForScript_SetLocalResource` (0x00704200)
/// with create 0 and the changed flag 1.
#[cfg(test)]
mod set_local_resource_tests {
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::scripting::commands::names::{GET_LOCAL_RESOURCE, SET_LOCAL_RESOURCE};
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::test_support::{call, creature, world};
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    /// A host whose objects' locals are declared by their templates (`Data::locals_declared_first`).
    struct Declared;

    impl crate::world::game::Data for Declared {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn locals_declared_first(&self) -> bool {
            true
        }
    }

    fn resource(r: &str) -> Value {
        Value::Resource(Arc::from(r))
    }

    /// SetLocalResource(o, name, r) run by the hero over the `Declared` host, above an int 5; the stack it leaves.
    fn set_local_resource(w: &mut World, o: u32, name: &str, r: &str) -> Vec<Value> {
        let ops = vec![
            Op::Const(Value::Int(5)),
            Op::Const(resource(r)),
            Op::Const(Value::String(Arc::from(name))),
            Op::Const(Value::Object(o)),
            Op::Action {
                command: SET_LOCAL_RESOURCE,
                args: 3,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let mut f = Functions::new(w);
        f.data = Some(&Declared);
        machine.run(&script, &mut f).unwrap();
        machine.stack().to_vec()
    }

    /// What GetLocalResource(o, name) pushes.
    fn get_local_resource(w: &mut World, o: u32, name: &str) -> Value {
        let hero = w.hero();
        let out = call(
            w,
            hero,
            GET_LOCAL_RESOURCE,
            &[Value::Object(o), Value::String(Arc::from(name))],
        );
        match &out[..] {
            [v] => v.clone(),
            other => panic!("{other:?}"),
        }
    }

    /// The template's declaration of a resource variable.
    fn declare(w: &mut World, o: u32, name: &str, r: &str) {
        w.get_mut(o)
            .unwrap()
            .locals
            .resources
            .declare(name.to_owned(), r.to_owned());
    }

    fn held(w: &World, o: u32, name: &str) -> Option<String> {
        w.get(o).unwrap().locals.resources.get(name).cloned()
    }

    /// 0x00657C30..0x00657C42 then 0x00704220: a creature's and a placeable's declared resource takes the new value, which
    /// GetLocalResource reads back.
    #[test]
    fn set_local_resource_stores_a_ccobjects_declared_resource() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        declare(&mut w, c, "R", "old.ncs");
        declare(&mut w, p, "R", "old.dlg");
        set_local_resource(&mut w, c, "R", "bark.ncs");
        set_local_resource(&mut w, p, "R", "door.dlg");
        assert_eq!(get_local_resource(&mut w, c, "R"), resource("bark.ncs"));
        assert_eq!(get_local_resource(&mut w, p, "R"), resource("door.dlg"));
    }

    /// 0x00657C0A..0x00657C28: the module (type byte 4) and an area (type byte 3) are written in their own tables.
    #[test]
    fn set_local_resource_writes_the_module_and_an_areas_own_tables() {
        let (mut w, area) = world();
        let module = w.module();
        declare(&mut w, module, "R", "");
        declare(&mut w, area, "R", "");
        set_local_resource(&mut w, module, "R", "m.ncs");
        set_local_resource(&mut w, area, "R", "a.ncs");
        assert_eq!(held(&w, module, "R").as_deref(), Some("m.ncs"));
        assert_eq!(held(&w, area, "R").as_deref(), Some("a.ncs"));
    }

    /// 0x00657C6A: create 0 into FindOrCreateVariable (0x00703BF0): a name the table does not declare is not made.
    #[test]
    fn set_local_resource_does_not_create_an_undeclared_name() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        declare(&mut w, c, "R", "old.ncs");
        set_local_resource(&mut w, c, "OTHER", "bark.ncs");
        assert_eq!(held(&w, c, "OTHER"), None);
        assert_eq!(held(&w, c, "R").as_deref(), Some("old.ncs"));
    }

    /// 0x00657C37: the party, a world map and a pin answer slot 0x18 with null and have no table: nothing is written, a
    /// declared name keeping its value.
    #[test]
    fn set_local_resource_leaves_the_party_a_map_or_a_pin_alone() {
        let (mut w, _) = world();
        for kind in [ObjectType::Party, ObjectType::Map, ObjectType::MapPatch] {
            let o = w.add(kind, "x", "x", OBJECT_INVALID, Vec3::ZERO);
            declare(&mut w, o, "R", "old.ncs");
            set_local_resource(&mut w, o, "R", "bark.ncs");
            assert_eq!(held(&w, o, "R").as_deref(), Some("old.ncs"), "{kind:?}");
            assert!(!w.get(o).unwrap().locals.resources.is_changed("R"), "{kind:?}");
        }
    }

    /// 0x00657C05: an id `GetGameObjectById` (0x005D5840) does not find changes nothing, and the call succeeds.
    #[test]
    fn set_local_resource_does_nothing_for_an_id_not_there() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        declare(&mut w, c, "R", "old.ncs");
        assert_eq!(set_local_resource(&mut w, c + 1000, "R", "bark.ncs"), [Value::Int(5)]);
        assert_eq!(held(&w, c, "R").as_deref(), Some("old.ncs"));
    }

    /// 0x00657B98, 0x00657BD4, 0x00657BE8: the object, the name and the resource popped, nothing pushed, the stack below left
    /// alone; with the name on top the object's pop fails and the call with it (0x00657BBF).
    #[test]
    fn set_local_resource_pops_three_values_and_pushes_none() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        declare(&mut w, c, "R", "old.ncs");
        assert_eq!(set_local_resource(&mut w, c, "R", "bark.ncs"), [Value::Int(5)]);
        assert_eq!(held(&w, c, "R").as_deref(), Some("bark.ncs"));
        let ops = vec![
            Op::Const(resource("x.ncs")),
            Op::Const(Value::Object(c)),
            Op::Const(Value::String(Arc::from("R"))),
            Op::Action {
                command: SET_LOCAL_RESOURCE,
                args: 3,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        assert!(machine.run(&script, &mut Functions::new(&mut w)).is_err());
    }

    /// 0x00657C68 and 0x0070422C: the stored variable's changed byte (+0x10) is set, so the save writes it.
    #[test]
    fn set_local_resource_marks_the_variable_changed() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        declare(&mut w, c, "R", "old.ncs");
        assert!(!w.get(c).unwrap().locals.resources.is_changed("R"));
        set_local_resource(&mut w, c, "R", "bark.ncs");
        assert!(w.get(c).unwrap().locals.resources.is_changed("R"));
    }
}
