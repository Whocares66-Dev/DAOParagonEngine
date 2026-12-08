//! The local variable script commands' handlers of resources, locations, players and item properties, each a slot of
//! the exe's `CVirtualMachineCommands` table.

use crate::game::commands::Location;
use crate::game::commands::script_commands;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::{Engine, Value};
use crate::world::objects::script_commands::{NO_TABLE_PLAYER, PLAYER};
use crate::world::state::script_variables::Locals;
use std::sync::{Arc, LazyLock};

fn resource_value(resource: &str) -> Value {
    static EMPTY_RESOURCE: LazyLock<Arc<str>> = LazyLock::new(|| Arc::from(""));
    Value::Resource(if resource.is_empty() {
        Arc::clone(&EMPTY_RESOURCE)
    } else {
        Arc::from(resource)
    })
}

impl Functions<'_> {
    /// Update a declared local by its borrowed name after validating every argument.
    fn set_declared_local<T>(
        &mut self,
        m: &mut Machine,
        pop: impl FnOnce(&mut Machine) -> Result<T, String>,
        write: impl FnOnce(&mut Locals, &str, T),
    ) -> Result<(), String> {
        let object = m.pop_object()?;
        let name = m.pop_string()?;
        let value = pop(m)?;
        if let Some(state) = self.game.world.kept_script_state_mut(object) {
            write(&mut state.locals, &name, value);
        }
        Ok(())
    }

    // Locals of type resource (`ScriptBackend::ForScript_GetLocalResource` 0x00703370, `ForScript_SetLocalResource`
    // 0x00704200).
    // GetLocalResource 0x00657980: handler (DAOLib dev/script_commands)
    pub(crate) fn get_local_resource(&self, m: &mut Machine) -> Result<(), String> {
        // The table is an area's (+0x260, type byte 4), the module's (+0x394, type 3) or a CCObject's (+0x2E0, its slot
        // 0x18 non-null); the party, a world map and a pin have none (the `JZ` at 0x00657A69), nor has an id
        // `GetGameObjectById` (0x00657A28) does not find: the empty resource is pushed (0x00657AC8). A name not in the
        // table answers "" too (`ForScript_GetLocalResource` 0x00703370).
        self.get_local_with(
            m,
            || resource_value(""),
            |l, name| resource_value(l.resources.get(name).map_or("", String::as_str)),
        )
    }

    // SetLocalResource 0x00657B40: handler (DAOLib dev/script_commands)
    pub(crate) fn set_local_resource(&mut self, m: &mut Machine) -> Result<(), String> {
        // ForScript_SetLocalResource (0x00704200, called at 0x00657C77 with create 0 and the changed flag 1): a
        // declared name only. The table is GetLocalResource's: the module's, an area's or a CCObject's; the party, a
        // world map and a pin have none (slot 0x18 null, the `JZ` at 0x00657C37) and are left alone, as is an id
        // `GetGameObjectById` (0x00657BFC) does not find.
        self.set_declared_local(
            m,
            Machine::stack_pop_resource, // StackPopResource, 0x00657BE8
            |l, name, r| {
                if let Some(resource) = l.resources.get_mut(name) {
                    r.as_ref().clone_into(resource);
                }
            },
        )
    }

    // Locals of type location, player and item property (a location's: `ScriptBackend::ForScript_GetLocalLocation`
    // 0x00702FE0, `ForScript_SetLocalLocation` 0x00703EB0).
    // GetLocalLocation 0x00656BC0: handler (DAOLib dev/script_commands)
    pub(crate) fn get_local_location(&self, m: &mut Machine) -> Result<(), String> {
        // The table is an area's (+0x260, type byte 4), the module's (+0x394, type 3) or a CCObject's (+0x2E0, its slot
        // 0x18 non-null); the party, a world map and a pin have none (slot 0x18 null, the `JZ` at 0x00656CA5), nor
        // has an id `GetGameObjectById` (0x00656C68) does not find: the null location is pushed then
        // (StackPushEngineStructure(1, 0) at 0x00656CED, `CopyGameDefinedStructure` 0x00674AF0 copying none).
        static EMPTY_LOCATION: LazyLock<Value> = LazyLock::new(|| script_commands::location_value(Location::empty()));
        self.get_local_with(
            m,
            || Value::Engine(Engine::null(crate::game::commands::LOCATION)),
            // A local never set reads back the default CScriptLocation (ForScript_GetLocalLocation 0x00702FE0 calls
            // 0x007ABD00 when FindVariable finds nothing): zero vectors, facing -90.
            |l, name| {
                l.locations
                    .get(name)
                    .copied()
                    .map_or_else(|| (*EMPTY_LOCATION).clone(), script_commands::location_value)
            }, // 0x0070301B
        )
    }

    // SetLocalLocation 0x00656D60: handler (DAOLib dev/script_commands)
    pub(crate) fn set_local_location(&mut self, m: &mut Machine) -> Result<(), String> {
        // ForScript_SetLocalLocation (0x00703EB0, called at 0x00656E97 with create 0): a declared name only, as the
        // other setters. The table is GetLocalLocation's: the module's, an area's or a CCObject's; the party, a world
        // map and a pin have none (slot 0x18 null, the `JZ` at 0x00656E56) and are left alone, as is an id
        // `GetGameObjectById` (0x00656E1B) does not find.
        self.set_declared_local(m, script_commands::pop_location, |l, name, loc| {
            if let Some(location) = l.locations.get_mut(name) {
                *location = loc;
            }
        })
    }

    // A player is kept as the handle given (no player structure is made here yet), the null handle where none was set.
    // GetLocalPlayer 0x00656EF0 (ForScript_GetLocalPlayer 0x007030A0: the variable table's type-6 entry by name, its
    // value at +0xC; 0 for none)
    /// The handler of `GET_LOCAL_PLAYER`.
    pub(crate) fn get_local_player(&self, m: &mut Machine) -> Result<(), String> {
        // The table is an area's (+0x260, type byte 4), the module's (+0x394, type 3) or a CCObject's (+0x2E0,
        // its slot 0x18 non-null); with none (the party, a world map, a pin: the `JZ` at 0x00656FD5) or no
        // object found (0x00656FA1), the handle -1 is pushed as it is (0x00656FE6; type 5 is copied as given
        // by `CopyGameDefinedStructure` 0x00674AF0). A name not in the table answers 0 (0x007030BA).
        static NO_TABLE_VALUE: LazyLock<Value> = LazyLock::new(|| Value::Engine(Engine::player(NO_TABLE_PLAYER)));
        self.get_local_with(
            m,
            || (*NO_TABLE_VALUE).clone(),
            |l, name| {
                l.players
                    .get(name)
                    .cloned()
                    .unwrap_or(Value::Engine(Engine::null(PLAYER)))
            },
        )
    }

    // SetLocalPlayer 0x00657070: handler (DAOLib dev/script_commands)
    /// The handler of `SET_LOCAL_PLAYER`.
    pub(crate) fn set_local_player(&mut self, m: &mut Machine) -> Result<(), String> {
        // ForScript_SetLocalPlayer (0x00703F50, called at 0x006571A9 with create 0): a declared name only, as for
        // the other setters. (The entry's flag byte, +0x10, which the call's last argument sets at 0x00703F71, is not
        // kept: a player-typed variable is neither saved nor read back, `GetSaveLabelForType` 0x007024A0 and
        // `WriteValueField` 0x00702BC0 handling the five saved types alone; a `left` row in dev/ledger_notes.csv says
        // so.) 0x00657166: an object whose class has no variable table (the party, a world map, a pin) is left alone.
        self.set_declared_local(
            m,
            |m| match m.pop()? {
                v @ Value::Engine(Engine { kind: PLAYER, .. }) => Ok(v),
                v => Err(format!("SetLocalPlayer given {v:?}")),
            },
            |l, name, v| {
                if let Some(player) = l.players.get_mut(name) {
                    *player = v;
                }
            },
        )
    }
}

/// The locals of type location, player and resource: `ScriptCommand::GETLOCALLOCATION` (0x00656BC0) and
/// `SETLOCALLOCATION` (0x00656D60, `ForScript_GetLocalLocation` 0x00702FE0, `ForScript_SetLocalLocation` 0x00703EB0),
/// `GETLOCALPLAYER` (0x00656EF0) and `SETLOCALPLAYER` (0x00657070, `ForScript_GetLocalPlayer` 0x007030A0,
/// `ForScript_SetLocalPlayer` 0x00703F50), `GETLOCALRESOURCE` (0x00657980) and `SETLOCALRESOURCE` (0x00657B40,
/// `ForScript_GetLocalResource` 0x00703370, `ForScript_SetLocalResource` 0x00704200 with the changed flag 1). Each
/// reads or writes the object's own variable table (an area's +0x260, the module's +0x394, a CCObject's +0x2E0), a
/// setter a declared name alone (create 0); the party, a world map and a pin have none.
#[cfg(test)]
mod tests {
    use super::super::locations::tests::{BENEATH, given, held, held_or_null, over};
    use crate::game::commands::script_commands::location_value;
    use crate::game::commands::{LOCATION, Location};
    use crate::math::Vec3;
    use crate::scripting::commands::names::{
        GET_FACING_FROM_LOCATION, GET_LOCAL_LOCATION, GET_LOCAL_PLAYER, GET_LOCAL_RESOURCE, SET_LOCAL_LOCATION,
        SET_LOCAL_PLAYER, SET_LOCAL_RESOURCE, SET_LOCATION_POSITION,
    };
    use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
    use crate::scripting::value::{Engine, OBJECT_INVALID, Value};
    use crate::test_support::{call, call_counted, creature, world};
    use crate::world::World;
    use crate::world::objects::script_commands::NO_TABLE_PLAYER;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    fn text(s: &str) -> Value {
        Value::String(Arc::from(s))
    }

    fn resource(r: &str) -> Value {
        Value::Resource(Arc::from(r))
    }

    fn player(id: u64) -> Value {
        Value::Engine(Engine::player(id))
    }

    /// A type of local the commands keep: its getter and setter; a value of it, told apart by `n`; what a name not set
    /// (or declared and never set) reads; what an object with no table, or none, reads; its table written as a load
    /// sets it (`put`) and as a template declares it; what the table holds under a name; and values a setter's pop of
    /// it refuses.
    struct Local {
        get: u16,
        set: u16,
        value: fn(u32) -> Value,
        unset: Value,
        no_table: Value,
        put: fn(&mut World, u32, &str, &Value),
        declare: fn(&mut World, u32, &str),
        held: fn(&World, u32, &str) -> Option<Value>,
        refused: Vec<Value>,
    }

    fn locals() -> [Local; 3] {
        [
            Local {
                get: GET_LOCAL_LOCATION,
                set: SET_LOCAL_LOCATION,
                value: |n| location_value(given(n)),
                unset: location_value(Location::empty()),
                no_table: Value::Engine(Engine::null(LOCATION)),
                put: |w, o, name, v| {
                    let l = &mut w.script_state_mut(o).unwrap().locals.locations;
                    l.insert(name.to_owned(), held(v));
                },
                declare: |w, o, name| {
                    let l = &mut w.script_state_mut(o).unwrap().locals.locations;
                    l.insert(name.to_owned(), Location::empty());
                },
                held: |w, o, name| {
                    let l = &w.script_state(o).unwrap().locals.locations;
                    l.get(name).copied().map(location_value)
                },
                refused: vec![I(1)],
            },
            Local {
                get: GET_LOCAL_PLAYER,
                set: SET_LOCAL_PLAYER,
                value: |n| player(n.into()),
                unset: player(0),
                no_table: player(NO_TABLE_PLAYER),
                put: |w, o, name, v| {
                    let l = &mut w.script_state_mut(o).unwrap().locals.players;
                    l.insert(name.to_owned(), v.clone());
                },
                declare: |w, o, name| {
                    let l = &mut w.script_state_mut(o).unwrap().locals.players;
                    l.insert(name.to_owned(), player(0));
                },
                held: |w, o, name| w.script_state(o).unwrap().locals.players.get(name).cloned(),
                // StackPopEngineStructure(5) at 0x00657117, whose type test at 0x00A2F67F refuses another engine type
                // or a plain value.
                refused: vec![I(9), crate::test_support::structure(crate::game::effects::EFFECT, 1)],
            },
            Local {
                get: GET_LOCAL_RESOURCE,
                set: SET_LOCAL_RESOURCE,
                value: |n| resource(&format!("r{n}.ncs")),
                unset: resource(""),
                no_table: resource(""),
                put: |w, o, name, v| {
                    let Value::Resource(r) = v else { panic!("{v:?}") };
                    let l = &mut w.script_state_mut(o).unwrap().locals.resources;
                    l.insert(name.to_owned(), r.to_string());
                },
                declare: |w, o, name| {
                    let l = &mut w.script_state_mut(o).unwrap().locals.resources;
                    l.declare(name.to_owned(), String::new());
                },
                held: |w, o, name| {
                    w.script_state(o)
                        .unwrap()
                        .locals
                        .resources
                        .get(name)
                        .map(|r| resource(r))
                },
                refused: vec![],
            },
        ]
    }

    /// What `local`'s getter of `o` and `name` pushes, run by the hero.
    fn get(w: &mut World, local: &Local, o: u32, name: &str) -> Value {
        let hero = w.hero();
        match &call(w, hero, local.get, &[O(o), text(name)])[..] {
            [v] => v.clone(),
            other => panic!("{other:?}"),
        }
    }

    /// `local`'s setter of `o`, `name` and `value` run by the hero above [`BENEATH`]: the stack left, none where the
    /// run failed.
    fn set(w: &mut World, local: &Local, o: u32, name: &str, value: Value) -> Option<Vec<Value>> {
        over(w, local.set, 3, &[O(o), text(name), value])
    }

    /// The party, a world map and a pin: objects whose slot 0x18 answers null, with no variable table.
    fn tableless(w: &mut World) -> [u32; 3] {
        [ObjectType::Party, ObjectType::Map, ObjectType::MapPatch]
            .map(|kind| w.add(kind, "x", "x", OBJECT_INVALID, Vec3::ZERO))
    }

    /// The getters read the found object's own table, its copy of the value kept: a creature's and a placeable's
    /// (GETLOCAL LOCATION 0x00656C9E..0x00656CB0 then 0x00702FE0's copy; PLAYER 0x00656FCE..0x00656FE0 then 0x007030B3,
    /// its +0xC; RESOURCE 0x00657A62..0x00657A74 then 0x007033D9), and the module's (type byte 4) and an area's (type
    /// byte 3), tables of their own (0x00656C76..0x00656C96, 0x00656FA6..0x00656FC6, 0x00657A3A..0x00657A5A). A value
    /// kept on one object is not another's, and a name not set (FindVariable finding nothing) reads the type's default:
    /// the default `CScriptLocation` (0x007ABD00: no area, both vectors zero, facing -90), the handle 0 (0x007030BA),
    /// the empty resource (0x007033D7).
    #[test]
    fn get_local_reads_the_objects_own_table_and_the_default_for_a_name_not_set() {
        assert_eq!(Location::empty().area, OBJECT_INVALID);
        for local in locals() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let other = creature(&mut w, area, 0, Vec3::ZERO);
            let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
            let module = w.module();
            for (n, o) in (1..).zip([c, p, module, area]) {
                (local.put)(&mut w, o, "V", &(local.value)(n));
            }
            for (n, o) in (1..).zip([c, p, module, area]) {
                assert_eq!(get(&mut w, &local, o, "V"), (local.value)(n), "{} {o}", local.get);
            }
            assert_eq!(get(&mut w, &local, other, "V"), local.unset, "{}", local.get);
            assert_eq!(get(&mut w, &local, c, "OTHER"), local.unset, "{}", local.get);
        }
    }

    /// `FindVariable(key, type)` asks the getter's own type alone (5, a location: 0x00703005; 6, a player: PUSH 0x6 at
    /// 0x007030A5; 0xC, a resource: PUSH 0xC at 0x007033BB): an int, a string or a local of another type of the name
    /// asked answers the default, while one of the type beside them comes back.
    #[test]
    fn get_local_looks_up_its_own_type_alone() {
        let all = locals();
        for local in &all {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let x = &mut w.script_state_mut(c).unwrap().locals;
            x.ints.insert("V".to_owned(), 7);
            x.strings.insert("V".to_owned(), "text".to_owned());
            for other in all.iter().filter(|o| o.get != local.get) {
                (other.put)(&mut w, c, "V", &(other.value)(5));
            }
            assert_eq!(get(&mut w, local, c, "V"), local.unset, "{}", local.get);
            (local.put)(&mut w, c, "V", &(local.value)(5));
            assert_eq!(get(&mut w, local, c, "V"), (local.value)(5), "{}", local.get);
        }
    }

    /// The party, a world map and a pin have no table (slot 0x18 null: the `JZ` at 0x00656CA5, 0x00656FD5, 0x00657A69),
    /// and an id `GetGameObjectById` (0x005D5840) does not find has none (0x00656C71, 0x00656FA1, 0x00657A31), whatever
    /// Paragon holds under the name: the null location (StackPushEngineStructure(1, 0) at 0x00656CED), the handle -1,
    /// the 32-bit 0xFFFFFFFF (0x00656FE6; `CopyGameDefinedStructure` 0x00674AF0 answers a player handle, type 5, as it
    /// is: the `SETNZ DL / SUB EDX,1 / AND EDX,[ESP+0x20]` at 0x00674BF8), and the empty resource (0x00657AC8).
    #[test]
    fn get_local_answers_the_no_table_value_for_the_party_a_map_a_pin_and_an_id_not_there() {
        assert_eq!(NO_TABLE_PLAYER, 0xFFFF_FFFF);
        for local in locals() {
            let (mut w, area) = world();
            let gone = creature(&mut w, area, 0, Vec3::ZERO) + 1000;
            for o in tableless(&mut w) {
                (local.put)(&mut w, o, "V", &(local.value)(9));
                assert_eq!(get(&mut w, &local, o, "V"), local.no_table, "{} {o}", local.get);
            }
            assert_eq!(get(&mut w, &local, gone, "V"), local.no_table, "{}", local.get);
        }
    }

    /// The null location GetLocalLocation pushes for an id not there is read as the empty location:
    /// GetFacingFromLocation reads -90.
    #[test]
    fn get_local_location_null_location_reads_as_the_empty_one() {
        let (mut w, area) = world();
        let gone = creature(&mut w, area, 0, Vec3::ZERO) + 1000;
        let null = get(&mut w, &locals()[0], gone, "SPOT");
        assert_eq!(held_or_null(&null), None);
        let hero = w.hero();
        match &call(&mut w, hero, GET_FACING_FROM_LOCATION, &[null])[..] {
            [F(f)] => assert!((f + 90.0).abs() < 1e-3, "{f}"),
            s => panic!("{s:?}"),
        }
    }

    /// The object is popped first, then the name, and one value is pushed, the stack below left alone (GETLOCALLOCATION
    /// 0x00656C0E, 0x00656C39, 0x00656CED; GETLOCALPLAYER 0x00656F3C, 0x00656F67, 0x00657020; GETLOCALRESOURCE
    /// 0x006579D8, 0x00657A14, 0x00657AD3); with the name on top the object's pop fails and the call with it
    /// (0x00656C28, 0x00656F56, 0x006579FF).
    #[test]
    fn get_local_pops_the_object_then_the_name_and_pushes_one_value() {
        for local in locals() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            (local.put)(&mut w, c, "V", &(local.value)(9));
            let stack = over(&mut w, local.get, 2, &[O(c), text("V")]);
            assert_eq!(stack, Some(vec![I(BENEATH), (local.value)(9)]), "{}", local.get);
            assert!(
                over(&mut w, local.get, 2, &[text("V"), O(c)]).is_none(),
                "{}",
                local.get
            );
        }
    }

    /// `ForScript_GetLocalLocation` (0x00702FE0) answers a new location (operator_new at 0x00703011) that the stored
    /// one is copied into (0x00703021..0x00703049): a script moving the location it read (SetLocationPosition) leaves
    /// the local as it was, and the next read gives the stored location again.
    #[test]
    fn get_local_location_0x00702fe0_answers_a_copy() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let location = &locals()[0];
        (location.put)(&mut w, c, "SPOT", &location_value(given(area)));
        let read = get(&mut w, location, c, "SPOT");
        let hero = w.hero();
        let cells = [read.clone(), F(50.0), F(60.0), F(70.0)];
        let moved = call_counted(&mut w, hero, SET_LOCATION_POSITION, &cells, 2);
        let [moved] = &moved[..] else { panic!("{moved:?}") };
        assert_eq!(held(moved).position, Vec3::new(70.0, 60.0, 50.0));
        assert_eq!(held(&read), given(area), "the location read is unchanged");
        assert_eq!(w.script_state(c).unwrap().locals.locations["SPOT"], given(area));
        assert_eq!(get(&mut w, location, c, "SPOT"), location_value(given(area)));
    }

    /// `ForScript_GetLocalResource` (0x00703370) copies the stored string into the caller's own (`wstring::operator=`
    /// at 0x007033DF): a resource read keeps its value when the local is changed afterwards, and the local is not
    /// changed by the read.
    #[test]
    fn get_local_resource_0x00703370_answers_a_copy() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let res = &locals()[2];
        (res.put)(&mut w, c, "R", &resource("bark.ncs"));
        let read = get(&mut w, res, c, "R");
        assert_eq!(w.script_state(c).unwrap().locals.resources["R"], "bark.ncs");
        (res.put)(&mut w, c, "R", &resource("door.dlg"));
        assert_eq!(read, resource("bark.ncs"));
        assert_eq!(get(&mut w, res, c, "R"), resource("door.dlg"));
    }

    /// A declared name of a creature's or a placeable's table (their slot 0x18's +0x2E0: SETLOCALLOCATION
    /// 0x00656E4F..0x00656E61, SETLOCALPLAYER 0x00657171 and 0x006571A9, SETLOCALRESOURCE 0x00657C30..0x00657C42 then
    /// 0x00704220), the module's (type byte 4) and an area's (type byte 3: 0x00656E29..0x00656E47, 0x00657146 and
    /// 0x00657157, 0x00657C0A..0x00657C28) takes the value, which the getter reads back; a later set overwrites it
    /// (0x00703EB0). The write goes to the found object's table alone (`MOV ECX, ESI` at 0x006571A7): the same declared
    /// name on another creature keeps its value. Nothing is pushed, the stack below left alone (0x00656EC5, 0x006571CC,
    /// 0x00657B98..0x00657BE8).
    #[test]
    fn set_local_stores_into_a_declared_name_of_the_objects_own_table() {
        for local in locals() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let other = creature(&mut w, area, 0, Vec3::ZERO);
            let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
            let module = w.module();
            for o in [c, other, p, module, area] {
                (local.declare)(&mut w, o, "V");
            }
            for (n, o) in (1..).zip([c, p, module, area]) {
                assert_eq!(set(&mut w, &local, o, "V", (local.value)(n)), Some(vec![I(BENEATH)]));
                assert_eq!(get(&mut w, &local, o, "V"), (local.value)(n), "{} {o}", local.set);
                set(&mut w, &local, o, "V", (local.value)(n + 10));
                assert_eq!(
                    (local.held)(&w, o, "V"),
                    Some((local.value)(n + 10)),
                    "{} {o}",
                    local.set
                );
            }
            assert_eq!((local.held)(&w, other, "V"), Some(local.unset.clone()), "{}", local.set);
        }
    }

    /// Create 0 into `FindOrCreateVariable(key, type, create)` (0x00703BF0: PUSH 0x0 at 0x00656E8D, 0x0065719F,
    /// 0x00657C6A; the type PUSH 0x5 at 0x00703EC1 for a location): where the templates declare the names, an
    /// undeclared one is not made, a declared name beside it keeping its value, and an int or a string of the name does
    /// not make it declared; a declared one takes the value, the int, the string, the object and the locals of the
    /// other types of the name keeping theirs (only the variable of the setter's own type is found or written: the
    /// location's resource of the same name, the player table alone, an object kept under the same name left as it
    /// was).
    #[test]
    fn set_local_makes_no_undeclared_name_and_writes_its_own_type_alone() {
        let all = locals();
        for local in &all {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let x = &mut w.script_state_mut(c).unwrap().locals;
            x.ints.insert("V".to_owned(), 7);
            x.strings.insert("V".to_owned(), "text".to_owned());
            x.objects.insert("V".to_owned(), area);
            let others: Vec<&Local> = all.iter().filter(|o| o.set != local.set).collect();
            for other in &others {
                (other.put)(&mut w, c, "V", &(other.value)(5));
            }
            (local.put)(&mut w, c, "D", &(local.value)(3));
            set(&mut w, local, c, "V", (local.value)(1));
            assert_eq!((local.held)(&w, c, "V"), None, "{}: none declared", local.set);
            assert_eq!(get(&mut w, local, c, "V"), local.unset, "{}", local.set);
            assert_eq!(
                (local.held)(&w, c, "D"),
                Some((local.value)(3)),
                "{}: the declared one kept",
                local.set
            );
            (local.declare)(&mut w, c, "V");
            set(&mut w, local, c, "V", (local.value)(1));
            assert_eq!((local.held)(&w, c, "V"), Some((local.value)(1)), "{}", local.set);
            let x = &w.script_state(c).unwrap().locals;
            assert_eq!(x.ints.get("V"), Some(&7));
            assert_eq!(x.strings.get("V").map(String::as_str), Some("text"));
            assert_eq!(x.objects.get("V"), Some(&area));
            for other in &others {
                assert_eq!(
                    (other.held)(&w, c, "V"),
                    Some((other.value)(5)),
                    "{} kept by {}",
                    other.set,
                    local.set
                );
            }
        }
    }

    /// The party, a world map and a pin have no table (slot 0x18 null, the `JZ` at 0x00656E56, 0x00657166, 0x00657C37),
    /// and an id `GetGameObjectById` (0x005D5840) does not find has none (0x00656E24, 0x00657134, 0x00657C05): nothing
    /// is written, a declared name keeping its value (a resource's not even marked changed), and the call succeeds.
    #[test]
    fn set_local_writes_nothing_for_the_party_a_map_a_pin_or_an_id_not_there() {
        for local in locals() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            (local.declare)(&mut w, c, "V");
            for o in tableless(&mut w) {
                (local.declare)(&mut w, o, "V");
                assert!(
                    set(&mut w, &local, o, "V", (local.value)(1)).is_some(),
                    "{} {o}",
                    local.set
                );
                assert_eq!((local.held)(&w, o, "V"), Some(local.unset.clone()), "{} {o}", local.set);
                if local.set == SET_LOCAL_RESOURCE {
                    assert!(!w.script_state(o).unwrap().locals.resources.is_changed("V"));
                }
            }
            for o in [c + 1000, OBJECT_INVALID] {
                assert_eq!(set(&mut w, &local, o, "V", (local.value)(1)), Some(vec![I(BENEATH)]));
            }
            assert_eq!((local.held)(&w, c, "V"), Some(local.unset.clone()), "{}", local.set);
            assert!(w.get(c + 1000).is_none());
        }
    }

    /// A failed pop of the object (SETLOCALLOCATION 0x00656DAB, SETLOCALPLAYER 0x006570BB, SETLOCALRESOURCE 0x00657B98,
    /// the failure at 0x00656DC5, 0x006570D5 and 0x00657BBF), of the name (0x00656DD6, 0x006570E6, 0x00657BD4; the
    /// failure at 0x00656DF0 and 0x00657100) or of the value (0x00656E07, 0x00657117) fails the script before the
    /// lookup, an object not found failing the same, and nothing is written.
    #[test]
    fn set_local_fails_on_a_failed_pop_and_writes_nothing() {
        for local in locals() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            (local.declare)(&mut w, c, "V");
            let value = (local.value)(1);
            let mut cases = vec![vec![text("V"), O(c), value.clone()], vec![O(c), I(1), value.clone()]];
            if local.set == SET_LOCAL_LOCATION {
                cases.push(vec![O(c), value, text("V")]);
            }
            for refused in &local.refused {
                cases.push(vec![O(c), text("V"), refused.clone()]);
                cases.push(vec![O(0xDEAD), text("V"), refused.clone()]);
            }
            for cells in cases {
                assert!(over(&mut w, local.set, 3, &cells).is_none(), "{} {cells:?}", local.set);
            }
            assert_eq!((local.held)(&w, c, "V"), Some(local.unset.clone()), "{}", local.set);
        }
    }

    /// 0x00703EB0 copies the script's location into the record: moving the script's location afterwards
    /// (SetLocationPosition) leaves the local where it was set.
    #[test]
    fn set_local_location_keeps_a_copy() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let location = &locals()[0];
        let l = location_value(given(area));
        (location.declare)(&mut w, c, "SPOT");
        set(&mut w, location, c, "SPOT", l.clone());
        let hero = w.hero();
        let moved = call_counted(&mut w, hero, SET_LOCATION_POSITION, &[l, F(50.0), F(60.0), F(70.0)], 2);
        assert_eq!(moved.len(), 1);
        assert_eq!(get(&mut w, location, c, "SPOT"), location_value(given(area)));
    }

    /// 0x00657C68 and 0x0070422C: the stored variable's changed byte (+0x10) is set, so the save writes it.
    #[test]
    fn set_local_resource_marks_the_variable_changed() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let res = &locals()[2];
        (res.declare)(&mut w, c, "R");
        assert!(!w.script_state(c).unwrap().locals.resources.is_changed("R"));
        set(&mut w, res, c, "R", resource("bark.ncs"));
        assert!(w.script_state(c).unwrap().locals.resources.is_changed("R"));
    }
}
