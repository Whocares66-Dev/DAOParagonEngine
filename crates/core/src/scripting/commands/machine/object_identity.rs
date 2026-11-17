//! The script commands' handlers that say what an object is (IsObjectValid, GetObjectType, GetTag, GetObjectByTag, GetArea, GetModule), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::scripting::commands::names::GET_RES_REF;
use crate::scripting::commands::{Functions, text};
use crate::scripting::machine::Machine;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    pub(in crate::scripting::commands) fn get_object_active(
        &mut self,
        m: &mut Machine,
        args: u8,
    ) -> Result<(), String> {
        let (object, _, _) = Self::pop_object_property(m, args)?;
        m.push(Value::Int(self.world.get(object).is_some_and(|o| o.is_active()).into()));
        Ok(())
    }

    pub(in crate::scripting::commands) fn is_object_valid(&mut self, m: &mut Machine) -> Result<(), String> {
        // IsObjectValid (0x006593C0, DAOLib dev/script_commands/objects.md): any object
        // there, an area and the module too, but not the party, which the exe's object
        // array does not answer as one. An object whose destroy is pending stays valid
        // until the destroy event comes.
        let object = m.pop_object()?;
        let valid = self.world.get(object).is_some_and(|o| o.kind != ObjectType::Party);
        m.push(Value::Int(valid.into()));
        Ok(())
    }

    // GetObjectType 0x00659470: handler (DAOLib dev/script_commands)
    pub(in crate::scripting::commands) fn get_object_type(&mut self, m: &mut Machine) -> Result<(), String> {
        let object = m.pop_object()?;
        // The party is not answered by the object array's lookup (0x00659470, as IsObjectValid): type 0 (the null answer's branch, 0x006594A9).
        let kind = self.world.get(object).filter(|o| o.kind != ObjectType::Party);
        m.push(Value::Int(kind.map_or(0, |o| o.kind.bit())));
        Ok(())
    }

    // GetTag 0x006596A0: handler (DAOLib dev/script_commands)
    /// The handler of `GET_RES_REF | GET_TAG`.
    pub(in crate::scripting::commands) fn get_res_ref(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let object = m.pop_object()?;
        let o = self.world.get(object);
        m.push(text(
            o.map(|o| {
                if command == GET_RES_REF && !o.kind.has_script_state() {
                    // GetResRef (0x006594E0): an object with no slot 0x18 (`JZ` at 0x0065958A) has its resref read by
                    // its type byte alone, an area's (4, slot 8's ResRef at +0x80) or the module's (3, slot 0x1C's); the
                    // party, a world map and a pin are none of these: the empty resref (`JNZ 0x00659641` at 0x006595EA).
                    String::new()
                } else if command == GET_RES_REF {
                    // GetResRef (0x006594E0): the wide string at +0x1CC, the resref the creature was loaded from
                    // (CCCreature::LoadTemplate 0x006A27B0: ResRef::ToCString). A pooled creature was made by
                    // CreatePoolCreatures from the pool's resource as given, extension and all.
                    o.creature
                        .pool
                        .as_ref()
                        .map_or_else(|| o.resref.clone(), |p| p.name.clone())
                } else if matches!(o.kind, ObjectType::Party | ObjectType::Map) {
                    // GetTag (0x006596A0): an object with no slot 0x18 (0x00659730) has its tag read by its type
                    // byte alone, an area's (4, +0x180), the module's (3, +0x24C) or a pin's (0x11, +0x130); any other,
                    // the party and a world map, leaves the empty string (`JNZ 0x0065978f` at 0x0065976F).
                    String::new()
                } else {
                    o.tag.clone()
                }
            })
            .unwrap_or_default(),
        ));
        Ok(())
    }

    // GetObjectByTag 0x006597E0: handler (DAOLib dev/script_commands)
    pub(in crate::scripting::commands) fn get_object_by_tag(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetObjectByTag: the module's tag index (World::by_tag); a negative nNth
        // finds nothing.
        let tag = m.pop_string()?;
        let nth = m.pop_int()?;
        let found = usize::try_from(nth).ok().and_then(|n| self.world.by_tag(&tag, n));
        m.push(Value::Object(found.unwrap_or(OBJECT_INVALID)));
        Ok(())
    }

    pub(in crate::scripting::commands) fn get_area(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetArea (0x00655000, objects.md): the object's area by `GetObjectById`, so an
        // area, the module or the party gives OBJECT_INVALID, not itself or the module; an item's is its own
        // stored dword like any other's (`World::area_of`, `MOV ESI, [EAX+0x254]` at 0x00655048).
        let object = m.pop_object()?;
        m.push(Value::Object(self.world.area_of(object)));
        Ok(())
    }

    // GetModule 0x00669850: handler (DAOLib dev/script_commands)
    pub(in crate::scripting::commands) fn get_module(&mut self, m: &mut Machine) -> Result<(), String> {
        m.push(Value::Object(self.world.module()));
        Ok(())
    }
}

#[cfg(test)]
mod tests {

    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::scripting::commands::machine::tests_support::tests::{s, string};
    use crate::scripting::commands::names::{
        GET_AREA, GET_ATTACK_TARGET, GET_LOCAL_INT, GET_OBJECT_BY_TAG, GET_TAG, INT_TO_STRING, PRINT_STRING,
        SET_LOCAL_INT,
    };
    use crate::scripting::commands::names::{GET_OBJECT_TYPE, GET_RES_REF, IS_OBJECT_VALID};
    use crate::scripting::machine::{Host, Machine};
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
    use crate::scripting::value::{OBJECT_INVALID, Value};
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    #[test]
    fn locals_and_tags() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "bhm100ar", "bhm100ar", world.module(), Vec3::ZERO);
        let templar = world.add(
            ObjectType::Creature,
            "bhm100cr_templar",
            "bhm100cr_templar",
            area,
            Vec3::new(1.0, 2.0, 0.0),
        );
        // SetLocalInt(GetObjectByTag("bhm100cr_templar"), "AMBIENT_SYSTEM_STATE", 3); then print
        // it back, and the templar's tag through OBJECT_SELF. Arguments are pushed last first.
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Int(3)),
                s("AMBIENT_SYSTEM_STATE"),
                Op::Const(Value::Int(0)),
                s("bhm100cr_templar"),
                Op::Action {
                    command: GET_OBJECT_BY_TAG,
                    args: 2,
                },
                Op::Action {
                    command: SET_LOCAL_INT,
                    args: 3,
                },
                Op::Const(Value::Int(0)),
                s("AMBIENT_SYSTEM_STATE"),
                Op::SelfObject,
                Op::Action {
                    command: GET_LOCAL_INT,
                    args: 2,
                },
                Op::Action {
                    command: INT_TO_STRING,
                    args: 1,
                },
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Const(Value::Int(0)),
                Op::SelfObject,
                Op::Action {
                    command: GET_TAG,
                    args: 1,
                },
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.caller = templar;
        let mut functions = Functions::new(&mut world);
        machine.run(&script, &mut functions).unwrap();
        assert_eq!(functions.log, ["3", "bhm100cr_templar"]);
        assert_eq!(world.get(templar).unwrap().locals.ints["AMBIENT_SYSTEM_STATE"], 3);
    }

    /// Runs `GetTag(object)` and answers the stack it leaves.
    fn get_tag(world: &mut World, object: Value) -> Result<Vec<Value>, crate::scripting::machine::Error> {
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(object),
                Op::Action {
                    command: GET_TAG,
                    args: 1,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut Functions::new(world))?;
        Ok(machine.stack().to_vec())
    }

    /// Runs the ops then `IsObjectValid(object)`, with OBJECT_SELF `caller`, and answers the stack it leaves.
    fn is_object_valid(
        world: &mut World,
        caller: u32,
        mut ops: Vec<Op>,
        object: Value,
    ) -> Result<Vec<Value>, crate::scripting::machine::Error> {
        ops.push(Op::Const(object));
        ops.push(Op::Action {
            command: IS_OBJECT_VALID,
            args: 1,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = caller;
        machine.run(&script, &mut Functions::new(world))?;
        Ok(machine.stack().to_vec())
    }

    /// IsObjectValid 0x006593C0: an object whose slot 0x18 cast answers (0x006593FD, called again at 0x00659439) is
    /// valid, its non-zero answer pushed as 1 (0x0065943D-0x00659441).
    #[test]
    fn is_object_valid_0x006593c0_an_object_through_slot_0x18_is_valid() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        for kind in [
            ObjectType::Creature,
            ObjectType::Placeable,
            ObjectType::Item,
            ObjectType::Trigger,
            ObjectType::Waypoint,
            ObjectType::Store,
            ObjectType::Sound,
        ] {
            let o = world.add(kind, "t", "r", area, Vec3::ZERO);
            assert_eq!(
                is_object_valid(&mut world, o, vec![], O(o)).unwrap(),
                [I(1)],
                "{kind:?}"
            );
        }
    }

    /// An area (type byte 4, slot 8) and the module (type byte 3, slot 0x1C) are valid (0x0065940D-0x00659421).
    #[test]
    fn is_object_valid_0x006593c0_an_area_and_the_module_are_valid() {
        let mut world = World::default();
        let module = world.module();
        let area = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        assert_eq!(is_object_valid(&mut world, area, vec![], O(area)).unwrap(), [I(1)]);
        assert_eq!(is_object_valid(&mut world, area, vec![], O(module)).unwrap(), [I(1)]);
    }

    /// A world map (type byte 0x13, slot 0x48) and a pin (type byte 0x11, slot 0x4C) are valid (0x00659423-0x00659434),
    /// though they hold no script variables.
    #[test]
    fn is_object_valid_0x006593c0_a_world_map_and_a_pin_are_valid() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let map = world.add(ObjectType::Map, "m", "m", area, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "p", area, Vec3::ZERO);
        assert_eq!(is_object_valid(&mut world, area, vec![], O(map)).unwrap(), [I(1)]);
        assert_eq!(is_object_valid(&mut world, area, vec![], O(pin)).unwrap(), [I(1)]);
    }

    /// The party has no slot 0x18 and none of the four type bytes: 0 (`JNZ 0x00659443` at 0x00659430, ESI still 0).
    #[test]
    fn is_object_valid_0x006593c0_the_party_is_not_valid() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let party = world.party();
        assert_eq!(is_object_valid(&mut world, area, vec![], O(party)).unwrap(), [I(0)]);
    }

    /// An id GetGameObjectById does not answer pushes 0 (`JZ 0x00659443` at 0x006593F4, ESI zeroed at 0x006593E9):
    /// OBJECT_INVALID, an id never made, and an object destroyed.
    #[test]
    fn is_object_valid_0x006593c0_an_id_not_there_is_not_valid() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        assert_eq!(
            is_object_valid(&mut world, area, vec![], O(OBJECT_INVALID)).unwrap(),
            [I(0)]
        );
        assert_eq!(is_object_valid(&mut world, area, vec![], O(c + 1000)).unwrap(), [I(0)]);
        world.destroy(c);
        assert_eq!(is_object_valid(&mut world, area, vec![], O(c)).unwrap(), [I(0)]);
    }

    /// An object whose destroy is pending is still in the object array: valid in the script that destroyed it, and
    /// not once the destroy has been carried out.
    #[test]
    fn is_object_valid_0x006593c0_a_pending_destroy_stays_valid_until_carried_out() {
        use crate::scripting::commands::names::DESTROY_OBJECT;
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let destroy = vec![
            Op::Const(I(0)),
            Op::Const(O(p)),
            Op::Action {
                command: DESTROY_OBJECT,
                args: 2,
            },
        ];
        assert_eq!(is_object_valid(&mut world, p, destroy, O(p)).unwrap(), [I(1)]);
        world.next_due();
        assert!(world.get(p).is_none());
        assert_eq!(is_object_valid(&mut world, area, vec![], O(p)).unwrap(), [I(0)]);
    }

    /// A value that is not an object fails StackPopObject and the script (-639, 0x006593D4): nothing is pushed.
    #[test]
    fn is_object_valid_0x006593c0_a_non_object_fails_the_script() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        assert!(is_object_valid(&mut world, area, vec![], I(area as i32)).is_err());
        assert!(is_object_valid(&mut world, area, vec![], F(1.0)).is_err());
    }

    /// Runs `GetObjectType(object)` and answers the stack it leaves.
    fn get_object_type(world: &mut World, object: Value) -> Result<Vec<Value>, crate::scripting::machine::Error> {
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(object),
                Op::Action {
                    command: GET_OBJECT_TYPE,
                    args: 1,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut Functions::new(world))?;
        Ok(machine.stack().to_vec())
    }

    /// GetObjectType 0x00659470: a found object pushes 1 << (its type byte at +0x14, minus 1) (0x006594AB-0x006594B7),
    /// its OBJECT_TYPE_* mask.
    #[test]
    fn get_object_type_0x00659470_an_object_pushes_its_type_mask() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        for (kind, mask) in [
            (ObjectType::Store, 16),
            (ObjectType::Creature, 32),
            (ObjectType::Item, 64),
            (ObjectType::Trigger, 128),
            (ObjectType::Placeable, 512),
            (ObjectType::Waypoint, 4096),
            (ObjectType::Sound, 16384),
        ] {
            let o = world.add(kind, "t", "r", area, Vec3::ZERO);
            assert_eq!(get_object_type(&mut world, O(o)).unwrap(), [I(mask)], "{kind:?}");
        }
    }

    /// The module (type byte 3) and an area (4) are found too: OBJECT_TYPE_MODULE 4 and OBJECT_TYPE_AREA 8.
    #[test]
    fn get_object_type_0x00659470_the_module_and_an_area_push_their_masks() {
        let mut world = World::default();
        let module = world.module();
        let area = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        assert_eq!(get_object_type(&mut world, O(module)).unwrap(), [I(4)]);
        assert_eq!(get_object_type(&mut world, O(area)).unwrap(), [I(8)]);
    }

    /// A pin (type byte 0x11) pushes 1 << 16 and a world map (0x13) 1 << 18.
    #[test]
    fn get_object_type_0x00659470_a_pin_and_a_world_map_push_their_masks() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let map = world.add(ObjectType::Map, "m", "m", area, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "p", area, Vec3::ZERO);
        assert_eq!(get_object_type(&mut world, O(pin)).unwrap(), [I(65536)]);
        assert_eq!(get_object_type(&mut world, O(map)).unwrap(), [I(262144)]);
    }

    /// An id GetGameObjectById does not answer pushes 0 (`JZ` at 0x006594A9, ESI zeroed at 0x006594A0): OBJECT_INVALID,
    /// an id never made, an object destroyed.
    #[test]
    fn get_object_type_0x00659470_an_id_not_there_pushes_0() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        assert_eq!(get_object_type(&mut world, O(OBJECT_INVALID)).unwrap(), [I(0)]);
        assert_eq!(get_object_type(&mut world, O(c + 1000)).unwrap(), [I(0)]);
        world.destroy(c);
        assert_eq!(get_object_type(&mut world, O(c)).unwrap(), [I(0)]);
    }

    /// A value that is not an object fails StackPopObject and the script (-639, 0x0065948C).
    #[test]
    fn get_object_type_0x00659470_a_non_object_fails_the_script() {
        let mut world = World::default();
        assert!(get_object_type(&mut world, I(1)).is_err());
        assert!(get_object_type(&mut world, F(1.0)).is_err());
    }

    /// Runs `GetResRef(object)` and answers the stack it leaves.
    fn get_res_ref(world: &mut World, object: Value) -> Result<Vec<Value>, crate::scripting::machine::Error> {
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(object),
                Op::Action {
                    command: GET_RES_REF,
                    args: 1,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut Functions::new(world))?;
        Ok(machine.stack().to_vec())
    }

    /// GetResRef 0x006594E0: an object through slot 0x18 pushes the wide string at +0x1CC (0x00659595), the resref it was
    /// loaded from, as stored.
    #[test]
    fn get_res_ref_0x006594e0_an_object_answers_its_resref() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        for kind in [
            ObjectType::Creature,
            ObjectType::Placeable,
            ObjectType::Item,
            ObjectType::Trigger,
            ObjectType::Waypoint,
            ObjectType::Store,
            ObjectType::Sound,
        ] {
            let o = world.add(kind, "tag", "Gen_Res01", area, Vec3::ZERO);
            assert_eq!(get_res_ref(&mut world, O(o)).unwrap(), string("Gen_Res01"), "{kind:?}");
        }
    }

    /// A pooled creature's string at +0x1CC is its pool's resource as CreatePoolCreatures gave it, extension and all: that
    /// is what GetResRef pushes (0x00659595).
    #[test]
    fn get_res_ref_0x006594e0_a_pooled_creature_answers_its_pools_resource() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "res", area, Vec3::ZERO);
        world.get_mut(c).unwrap().creature.pool = Some(crate::world::pool::PoolRef {
            name: "wolf.utc".into(),
            available: false,
        });
        assert_eq!(get_res_ref(&mut world, O(c)).unwrap(), string("wolf.utc"));
    }

    /// An area (type byte 4) pushes its own ResRef, through slot 8 (+0x80, 0x006595B9), not its tag.
    #[test]
    fn get_res_ref_0x006594e0_an_area_answers_its_resref() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "camp_tag", "camp_res", world.module(), Vec3::ZERO);
        assert_eq!(get_res_ref(&mut world, O(area)).unwrap(), string("camp_res"));
    }

    /// The module (type byte 3) pushes its own ResRef, through slot 0x1C (+0x80, 0x006595F5).
    #[test]
    fn get_res_ref_0x006594e0_the_module_answers_its_resref() {
        let mut world = World::default();
        let module = world.module();
        world.get_mut(module).unwrap().resref = "single player".into();
        assert_eq!(get_res_ref(&mut world, O(module)).unwrap(), string("single player"));
    }

    /// An object with no slot 0x18 and a type byte other than 4 or 3, a world map (0x13) or a pin (0x11), pushes the empty
    /// string (`JNZ 0x00659641` at 0x006595EA), whatever it was made from.
    #[test]
    fn get_res_ref_0x006594e0_a_world_map_and_a_pin_answer_empty() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let map = world.add(ObjectType::Map, "m", "world_map", area, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "map_pin", area, Vec3::ZERO);
        assert_eq!(get_res_ref(&mut world, O(map)).unwrap(), string(""));
        assert_eq!(get_res_ref(&mut world, O(pin)).unwrap(), string(""));
    }

    /// An id GetGameObjectById does not answer pushes the empty string (`JZ 0x00659641` at 0x00659579): OBJECT_INVALID,
    /// an id never made, an object destroyed.
    #[test]
    fn get_res_ref_0x006594e0_an_id_not_there_answers_empty() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "res", area, Vec3::ZERO);
        assert_eq!(get_res_ref(&mut world, O(OBJECT_INVALID)).unwrap(), string(""));
        assert_eq!(get_res_ref(&mut world, O(c + 1000)).unwrap(), string(""));
        world.destroy(c);
        assert_eq!(get_res_ref(&mut world, O(c)).unwrap(), string(""));
    }

    /// A value that is not an object fails StackPopObject and the script (-639, 0x0065955B).
    #[test]
    fn get_res_ref_0x006594e0_a_non_object_fails_the_script() {
        let mut world = World::default();
        assert!(get_res_ref(&mut world, I(1)).is_err());
        assert!(get_res_ref(&mut world, Value::String(Arc::from("res"))).is_err());
    }

    /// GetTag 0x006596A0: an object through slot 0x18 answers its tag (+0xB8, 0x0065973B), as stored.
    #[test]
    fn get_tag_0x006596a0_an_object_answers_its_tag() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        for kind in [
            ObjectType::Creature,
            ObjectType::Placeable,
            ObjectType::Item,
            ObjectType::Waypoint,
        ] {
            let o = world.add(kind, "Gate_Guard", "res", area, Vec3::ZERO);
            assert_eq!(
                get_tag(&mut world, Value::Object(o)).unwrap(),
                string("Gate_Guard"),
                "{kind:?}"
            );
        }
    }

    /// An area (type byte 4) answers its tag (+0x180, 0x00659752).
    #[test]
    fn get_tag_0x006596a0_an_area_answers_its_tag() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "camp_area", "camp", world.module(), Vec3::ZERO);
        assert_eq!(get_tag(&mut world, Value::Object(area)).unwrap(), string("camp_area"));
    }

    /// The module (type byte 3) answers its tag (+0x24C, 0x00659766).
    #[test]
    fn get_tag_0x006596a0_the_module_answers_its_tag() {
        let mut world = World::default();
        let module = world.module();
        world.get_mut(module).unwrap().tag = "my_module".into();
        assert_eq!(get_tag(&mut world, Value::Object(module)).unwrap(), string("my_module"));
    }

    /// A world map's pin (type byte 0x11) answers its tag (+0x130, 0x0065977A).
    #[test]
    fn get_tag_0x006596a0_a_map_pin_answers_its_tag() {
        let mut world = World::default();
        let pin = world.add(
            ObjectType::MapPatch,
            "pin_lothering",
            "pin_lothering",
            world.module(),
            Vec3::ZERO,
        );
        assert_eq!(
            get_tag(&mut world, Value::Object(pin)).unwrap(),
            string("pin_lothering")
        );
    }

    /// The party (no slot 0x18, none of the type bytes 4, 3, 0x11) answers the empty string (0x0065976F), whatever it holds.
    #[test]
    fn get_tag_0x006596a0_the_party_answers_empty() {
        let mut world = World::default();
        let party = world.add(ObjectType::Party, "party_tag", "party_tag", OBJECT_INVALID, Vec3::ZERO);
        assert_eq!(get_tag(&mut world, Value::Object(party)).unwrap(), string(""));
    }

    /// A world map (OBJECT_TYPE_MAP, no slot 0x18, type 19) answers the empty string (0x0065976F), not its tag.
    #[test]
    fn get_tag_0x006596a0_a_world_map_answers_empty() {
        let mut world = World::default();
        let map = world.add(ObjectType::Map, "wm_wow", "wm_wow", world.module(), Vec3::ZERO);
        assert_eq!(get_tag(&mut world, Value::Object(map)).unwrap(), string(""));
    }

    /// An id that names no object (0x00659723) answers the empty string, OBJECT_INVALID too.
    #[test]
    fn get_tag_0x006596a0_no_object_answers_empty() {
        let mut world = World::default();
        assert_eq!(get_tag(&mut world, Value::Object(OBJECT_INVALID)).unwrap(), string(""));
        assert_eq!(get_tag(&mut world, Value::Object(0x7777)).unwrap(), string(""));
    }

    /// One object popped, one string pushed (0x006596EB, 0x0065979A), nothing else left; a non-object argument fails the pop.
    #[test]
    fn get_tag_0x006596a0_pops_one_object_and_pushes_one_string() {
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "MixedCase", "r", world.module(), Vec3::ZERO);
        assert_eq!(get_tag(&mut world, Value::Object(c)).unwrap(), string("MixedCase"));
        assert!(get_tag(&mut world, Value::Int(1)).is_err());
    }

    /// GetArea (223, 0x00655000): the object's own area dword (+0x254, 0x00655048), whoever asks and whatever its kind;
    /// a creature's too, the creature cast (0x00655055) mattering to command 0x20A alone.
    #[test]
    fn get_area_0x00655000_answers_the_objects_own_area() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let b = world.add(ObjectType::Area, "b", "b", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let chest = world.add(ObjectType::Placeable, "p", "", b, Vec3::ZERO);
        let item = world.add(ObjectType::Item, "i", "", b, Vec3::ZERO);
        assert_eq!(call(&mut world, c, GET_AREA, &[O(c)]), [O(a)]);
        assert_eq!(call(&mut world, c, GET_AREA, &[O(chest)]), [O(b)]);
        assert_eq!(
            call(&mut world, c, GET_AREA, &[O(item)]),
            [O(b)],
            "not the caller's area"
        );
    }

    /// GetArea (223, 0x00655000): an id `GetObjectById` does not find answers the -1 ESI starts with (0x0065500C).
    #[test]
    fn get_area_0x00655000_answers_none_for_an_id_not_found() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let module = world.module();
        let party = world.party();
        for o in [a, module, party, 0xDEAD, OBJECT_INVALID] {
            assert_eq!(call(&mut world, a, GET_AREA, &[O(o)]), [O(OBJECT_INVALID)], "{o:x}");
        }
    }

    /// Both commands of 0x00655000 push exactly one object over what was on the stack before.
    #[test]
    fn get_area_or_attack_target_0x00655000_pushes_one_object() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        for command in [GET_AREA, GET_ATTACK_TARGET] {
            let ops = vec![
                Op::Const(I(7)),
                Op::Const(O(c)),
                Op::Action { command, args: 1 },
                Op::Retn,
            ];
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = c;
            machine.run(&script, &mut Functions::new(&mut world)).unwrap();
            assert_eq!(machine.stack().len(), 2, "{command}");
            assert_eq!(machine.stack()[0], I(7), "{command}");
            assert!(matches!(machine.stack()[1], O(_)), "{command}");
        }
    }

    /// A pop that finds no object fails the command (-0x27F, 0x0065501D): the script aborts.
    #[test]
    fn get_area_or_attack_target_0x00655000_fails_on_a_failed_pop() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        for command in [GET_AREA, GET_ATTACK_TARGET] {
            for ops in [
                vec![Op::Const(I(1)), Op::Action { command, args: 1 }, Op::Retn],
                vec![Op::Action { command, args: 1 }, Op::Retn],
            ] {
                let script = Arc::new(Script::assemble("test", ops));
                let mut machine = Machine::default();
                machine.caller = a;
                assert!(
                    machine.run(&script, &mut Functions::new(&mut world)).is_err(),
                    "{command}"
                );
            }
        }
    }

    /// sf-creatures (#18): a tag both areas use finds the one in the hero's area first, the
    /// other after it.
    /// GetObjectByTag (211) as lib-agent-2 read it: a case-sensitive tag, the newest registration
    /// first, SetTag registering again.
    #[test]
    fn get_object_by_tag_case_and_order() {
        use crate::game::combat::tests::call;
        use Value::{Int as I, Object as O};
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let first = world.add(ObjectType::Creature, "pre100cr_duncan", "", area, Vec3::ZERO);
        let second = world.add(ObjectType::Placeable, "pre100cr_duncan", "", area, Vec3::ZERO);
        let by_tag = |w: &mut World, tag: &str, nth: i32| call(w, area, 211, &[Value::String(tag.into()), I(nth)]);
        assert_eq!(by_tag(&mut world, "PRE100CR_DUNCAN", 0), [O(OBJECT_INVALID)]);
        assert_eq!(by_tag(&mut world, "pre100cr_duncan", 0), [O(second)]);
        assert_eq!(by_tag(&mut world, "pre100cr_duncan", 1), [O(first)]);
        assert_eq!(by_tag(&mut world, "pre100cr_duncan", 2), [O(OBJECT_INVALID)]);
        assert_eq!(by_tag(&mut world, "pre100cr_duncan", -1), [O(OBJECT_INVALID)]);
        // SetTag to the same tag puts it first again.
        call(
            &mut world,
            area,
            210,
            &[O(first), Value::String("pre100cr_duncan".into())],
        );
        assert_eq!(by_tag(&mut world, "pre100cr_duncan", 0), [O(first)]);
        assert_eq!(by_tag(&mut world, "pre100cr_duncan", 1), [O(second)]);
    }

    /// GetObjectByTag (211) called from the world's area "a" (`area_world`): the call's answer.
    fn get_object_by_tag(world: &mut World, tag: &str, nth: i32) -> Vec<Value> {
        let area = world.by_tag("a", 0).expect("the area");
        crate::game::combat::tests::call(
            world,
            area,
            GET_OBJECT_BY_TAG,
            &[Value::String(tag.into()), Value::Int(nth)],
        )
    }

    fn area_world() -> (World, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        (world, area)
    }

    /// `CCModule::ForScript_GetObjectByTag` 0x005FF450: nNth is added to the tag's first entry (0x005FF4BC), so it counts
    /// within the tag's run, newest registration first.
    #[test]
    fn for_script_get_object_by_tag_0x005ff450_nth_counts_within_the_tags_run_newest_first() {
        let (mut world, area) = area_world();
        let old = world.add(ObjectType::Placeable, "urn", "", area, Vec3::ZERO);
        world.add(ObjectType::Placeable, "aaa", "", area, Vec3::ZERO);
        let mid = world.add(ObjectType::Placeable, "urn", "", area, Vec3::ZERO);
        world.add(ObjectType::Placeable, "zzz", "", area, Vec3::ZERO);
        let new = world.add(ObjectType::Placeable, "urn", "", area, Vec3::ZERO);
        assert_eq!(get_object_by_tag(&mut world, "urn", 0), [Value::Object(new)]);
        assert_eq!(get_object_by_tag(&mut world, "urn", 1), [Value::Object(mid)]);
        assert_eq!(get_object_by_tag(&mut world, "urn", 2), [Value::Object(old)]);
    }

    /// `CCModule::ForScript_GetObjectByTag` 0x005FF450: an nNth past the tag's run lands on another tag's entry (the ==
    /// test, 0x005FF51D) or past the index's end (0x005FF4DC): OBJECT_INVALID either way.
    #[test]
    fn for_script_get_object_by_tag_0x005ff450_an_nth_past_the_run_finds_nothing() {
        let (mut world, area) = area_world();
        world.add(ObjectType::Placeable, "urn", "", area, Vec3::ZERO);
        world.add(ObjectType::Placeable, "urn_b", "", area, Vec3::ZERO);
        assert_eq!(get_object_by_tag(&mut world, "urn", 1), [Value::Object(OBJECT_INVALID)]);
        assert_eq!(
            get_object_by_tag(&mut world, "urn_b", 1),
            [Value::Object(OBJECT_INVALID)]
        );
        assert_eq!(
            get_object_by_tag(&mut world, "urn", 1000),
            [Value::Object(OBJECT_INVALID)]
        );
    }

    /// `CCModule::ForScript_GetObjectByTag` 0x005FF450: a negative nNth's unsigned sum lands before the run, on a tag that
    /// sorts lower, or wraps past the count: OBJECT_INVALID.
    #[test]
    fn for_script_get_object_by_tag_0x005ff450_a_negative_nth_finds_nothing() {
        let (mut world, area) = area_world();
        world.add(ObjectType::Placeable, "aaa", "", area, Vec3::ZERO);
        world.add(ObjectType::Placeable, "urn", "", area, Vec3::ZERO);
        world.add(ObjectType::Placeable, "urn", "", area, Vec3::ZERO);
        for nth in [-1, -2, i32::MIN] {
            assert_eq!(
                get_object_by_tag(&mut world, "urn", nth),
                [Value::Object(OBJECT_INVALID)],
                "{nth}"
            );
        }
    }

    /// `CCModule::ForScript_GetObjectByTag` 0x005FF450 cuts the asked tag to its first 0x40 units (`ECString::Left`,
    /// 0x005FF480), as the index holds tags: a longer tag finds the object sharing those units.
    #[test]
    fn for_script_get_object_by_tag_0x005ff450_the_tag_is_cut_to_64_units() {
        let (mut world, area) = area_world();
        let stem = "t".repeat(crate::world::module::TAG_INDEX_UNITS);
        let o = world.add(ObjectType::Placeable, &stem, "", area, Vec3::ZERO);
        assert_eq!(
            get_object_by_tag(&mut world, &format!("{stem}_longer"), 0),
            [Value::Object(o)]
        );
        assert_eq!(
            get_object_by_tag(&mut world, &stem[1..], 0),
            [Value::Object(OBJECT_INVALID)]
        );
    }

    /// `CCModule::ForScript_GetObjectByTag` 0x005FF450: a tag no object has answers -1 (`OR EAX, -1` at 0x005FF553),
    /// OBJECT_INVALID.
    #[test]
    fn for_script_get_object_by_tag_0x005ff450_a_tag_nothing_has_finds_nothing() {
        let (mut world, area) = area_world();
        assert_eq!(
            get_object_by_tag(&mut world, "nobody", 0),
            [Value::Object(OBJECT_INVALID)]
        );
        world.add(ObjectType::Placeable, "somebody", "", area, Vec3::ZERO);
        assert_eq!(
            get_object_by_tag(&mut world, "nobody", 0),
            [Value::Object(OBJECT_INVALID)]
        );
    }

    /// `CCModule::ForScript_GetObjectByTag` 0x005FF450 compares the entry with `std::operator==` (0x005FF516): exact, case
    /// and all.
    #[test]
    fn for_script_get_object_by_tag_0x005ff450_the_tag_is_matched_case_sensitively() {
        let (mut world, area) = area_world();
        let o = world.add(ObjectType::Placeable, "Lamp", "", area, Vec3::ZERO);
        assert_eq!(get_object_by_tag(&mut world, "Lamp", 0), [Value::Object(o)]);
        assert_eq!(
            get_object_by_tag(&mut world, "lamp", 0),
            [Value::Object(OBJECT_INVALID)]
        );
        assert_eq!(
            get_object_by_tag(&mut world, "LAMP", 0),
            [Value::Object(OBJECT_INVALID)]
        );
    }

    /// GetObjectByTag 0x006597E0 pops the tag first (StackPopString 0x00659831), then nNth (StackPopInteger 0x00659859); a
    /// value of the wrong type at either fails the script (-639, 0x00659847).
    #[test]
    fn get_object_by_tag_0x006597e0_pops_the_tag_then_nth_each_typed() {
        let (mut world, area) = area_world();
        let o = world.add(ObjectType::Placeable, "urn", "", area, Vec3::ZERO);
        let run = |world: &mut World, first: Value, second: Value| {
            let script = Arc::new(Script::assemble(
                "test",
                vec![
                    Op::Const(second),
                    Op::Const(first),
                    Op::Action {
                        command: GET_OBJECT_BY_TAG,
                        args: 2,
                    },
                    Op::Retn,
                ],
            ));
            let mut machine = Machine::default();
            machine.caller = area;
            machine
                .run(&script, &mut Functions::new(world))
                .map(|_| machine.stack().to_vec())
        };
        let tag = || Value::String("urn".into());
        assert_eq!(run(&mut world, tag(), Value::Int(0)).unwrap(), [Value::Object(o)]);
        assert!(run(&mut world, Value::Int(0), tag()).is_err());
        assert!(run(&mut world, tag(), Value::Float(0.0)).is_err());
        assert!(run(&mut world, Value::Object(o), Value::Int(0)).is_err());
    }

    /// GetObjectByTag's scope: the current area list's areas and their objects, the party pool
    /// wherever it is with what it holds, and the module; another list's objects not.
    #[test]
    fn get_object_by_tag_scope() {
        let mut world = World::default();
        world.set_area_lists([
            ("pre100ar_kings_camp".to_owned(), "pre01al_kings_camp".to_owned()),
            (
                "pre100ar_kings_camp_night".to_owned(),
                "pre04al_kings_camp_night".to_owned(),
            ),
            (
                "charge_betrayal_ostagar".to_owned(),
                "pre04al_kings_camp_night".to_owned(),
            ),
        ]);
        let module = world.module();
        let day = world.add(
            ObjectType::Area,
            "pre100ar_kings_camp",
            "pre100ar_kings_camp",
            module,
            Vec3::ZERO,
        );
        let night = world.add(
            ObjectType::Area,
            "pre100ar_kings_camp_night",
            "pre100ar_kings_camp_night",
            module,
            Vec3::ZERO,
        );
        let charge = world.add(
            ObjectType::Area,
            "charge_betrayal_ostagar",
            "charge_betrayal_ostagar",
            module,
            Vec3::ZERO,
        );
        let by_day = world.add(ObjectType::Creature, "pre100cr_duncan", "", day, Vec3::ZERO);
        let by_night = world.add(ObjectType::Creature, "pre100cr_duncan", "", night, Vec3::ZERO);
        let elsewhere = world.add(ObjectType::Placeable, "pre_charge", "", charge, Vec3::ZERO);
        // A follower of the pool, in the day camp, and what it holds.
        let alistair = world.add(ObjectType::Creature, "gen00fl_alistair", "", day, Vec3::ZERO);
        crate::game::party::membership::set_follower_state(&mut world, alistair, 2);
        let sword = world.add(ObjectType::Item, "gen_im_sword", "", OBJECT_INVALID, Vec3::ZERO);
        world.get_mut(sword).unwrap().item = Some(crate::game::items::ItemData {
            owner: alistair,
            ..crate::game::items::ItemData::of(&Default::default())
        });
        world.get_mut(module).unwrap().tag = "sp_module".into();
        // No list known yet: everything, the newest first.
        assert_eq!(world.tagged("pre100cr_duncan"), [by_night, by_day]);
        world.enter(day);
        assert_eq!(world.current_list.as_deref(), Some("pre01al_kings_camp"));
        assert_eq!(world.tagged("pre100cr_duncan"), [by_day]);
        assert_eq!(world.by_tag("pre100ar_kings_camp_night", 0), None);
        assert_eq!(world.by_tag("pre_charge", 0), None);
        world.enter(night);
        assert_eq!(world.tagged("pre100cr_duncan"), [by_night]);
        // Another area of the list, not the one entered; the area itself by its tag.
        assert_eq!(world.by_tag("pre_charge", 0), Some(elsewhere));
        assert_eq!(world.by_tag("charge_betrayal_ostagar", 0), Some(charge));
        assert_eq!(world.by_tag("pre100ar_kings_camp", 0), None);
        // The pool's member left in the day camp, and its item, are found from the night's list.
        assert_eq!(world.by_tag("gen00fl_alistair", 0), Some(alistair));
        assert_eq!(world.by_tag("gen_im_sword", 0), Some(sword));
        assert_eq!(world.by_tag("player", 0), Some(world.hero()));
        assert_eq!(world.by_tag("sp_module", 0), Some(module));
        // Out of the pool, it stays with its area.
        crate::game::party::membership::set_follower_state(&mut world, alistair, 0);
        assert_eq!(world.by_tag("gen00fl_alistair", 0), None);
        assert_eq!(world.by_tag("gen_im_sword", 0), None);
    }

    /// `ScriptCommand::GETMODULE` (0x00669850): nothing popped, one object pushed (StackPushObject at 0x00669874).
    #[test]
    fn get_module_0x00669850_pops_nothing_and_pushes_one_object() {
        let mut world = World::default();
        let mut machine = Machine::default();
        machine.push(I(7));
        Host::call(
            &mut Functions::new(&mut world),
            &mut machine,
            crate::scripting::commands::names::GET_MODULE,
            0,
        )
        .unwrap();
        assert_eq!(machine.stack(), [I(7), O(world.module())]);
    }

    /// 0x00669866: the id pushed is the module's own, a valid object (IsObjectValid answers 1), not OBJECT_INVALID.
    #[test]
    fn get_module_0x00669850_pushes_the_modules_own_id() {
        let mut world = World::default();
        let module = world.module();
        assert_ne!(module, crate::scripting::value::OBJECT_INVALID);
        let mut machine = Machine::default();
        Host::call(
            &mut Functions::new(&mut world),
            &mut machine,
            crate::scripting::commands::names::GET_MODULE,
            0,
        )
        .unwrap();
        Host::call(
            &mut Functions::new(&mut world),
            &mut machine,
            crate::scripting::commands::names::IS_OBJECT_VALID,
            1,
        )
        .unwrap();
        assert_eq!(machine.stack(), [I(1)]);
        assert_eq!(world.get(module).map(|o| o.kind), Some(ObjectType::Module));
    }

    /// The id comes from `CClientExoApp::GetModule` (0x0066985A) and the module's +4 attribute (0x00669866) alone; the
    /// handler takes nothing from its command object (ECX is loaded from 0x00C327EC at 0x00669850): every caller is
    /// answered the same id.
    #[test]
    fn get_module_0x00669850_is_the_same_whoever_calls() {
        let (mut w, area) = crate::test_support::world();
        let hero = w.hero();
        let module = w.module();
        for caller in [hero, area, module, crate::scripting::value::OBJECT_INVALID] {
            assert_eq!(
                crate::test_support::call(&mut w, caller, crate::scripting::commands::names::GET_MODULE, &[]),
                [O(module)],
                "{caller}"
            );
        }
    }
}
