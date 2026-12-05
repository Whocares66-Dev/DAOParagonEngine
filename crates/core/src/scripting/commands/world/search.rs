//! The script commands' handlers that find objects (by tag, in an area, in a shape, in sight, in a trigger), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::commands::script_commands;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::FILTER_OBJECTS_IN_SHAPE;
use crate::scripting::machine::Machine;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::creature;
use crate::world::objects::script_commands::OBJECTS;
use crate::world::objects::shapes;
use crate::world::state::object::ObjectType;
use std::sync::Arc;

impl Functions<'_> {
    // Objects.
    // UT_GetNearestObjectByTag 0x0066DB20: handler (DAOLib dev/script_commands)
    pub(crate) fn ut_get_nearest_object_by_tag(&mut self, m: &mut Machine) -> Result<(), String> {
        // UT_GetNearestObjectByTag: of any type, in the object's area, inactive ones too:
        // the exe's search filter (0x0067FEC0) leaves out an inactive object only when no
        // tag is given (lib-agent-2, DAOLib dev/PARTY.md). bhm000pt_tranquility's
        // MOVED_BOOKCASE finds the inactive bookcase_2 this way to show it.
        let from = m.pop_object()?;
        let tag = m.pop_string()?;
        let include_self = m.pop_int()? != 0;
        // GetNearestObjects (0x006849C0) over the reference's area with the reference, type -1, count 1, the tag, group
        // -1 and no hostile, living or perceived filter (0x0066DC0A): equidistant matches come in the area's x-sorted
        // list's walk order, and a reference not in the list gives none.
        let what = crate::world::creature::nearest::Nearest {
            tag: tag.to_string(),
            group: -1,
            hostile: false,
        };
        // The reference by `GetObjectById` (0x005D5BE0 at 0x0066DBD8: an area, the module or the party is none) and its
        // area by `CCObject::Area` (0x00695180 at 0x0066DBE5: an area id naming no area is none); either missing
        // pushes OBJECT_INVALID, the handler's -1 (0x0066DB51), unsearched.
        let source = self
            .game
            .world
            .object(from)
            .and(self.game.world.place(from))
            .map(|f| f.position)
            .zip(self.game.world.area(from));
        let found = source.and_then(|(at, area)| {
            let nearest = creature::get_nearest_objects(
                self.game.world,
                area,
                at,
                from,
                -1,
                1,
                false,
                false,
                include_self,
                &what,
            ); // CALL GetNearestObjects 0x0066DC0A
            match nearest[..] {
                [Value::Object(id), ..] => Some(id),
                _ => None,
            }
        });
        m.push(Value::Object(found.unwrap_or(OBJECT_INVALID)));
        Ok(())
    }

    // GetObjectsInArea (command 0x2C3 of 0x00672CC0; its branch at 0x00672D1E): the area's objects, the tag optional (scripting/commands.rs).
    pub(crate) fn get_objects_in_area(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let area = m.pop_object()?;
        // GetObjectsInArea 707 (0x00672CC0, command 0x2C3): the tag is popped for more than 1 argument alone (`00672D3A`), else empty.
        let tag = if args > 1 { m.pop_string()? } else { Arc::from("") }; // 0x00672D3A, only for more than 1 argument (scripting/commands.rs gives the empty default)
        // `GetAreaById` (0x005D5960, called at 0x00672D7B): an id that is no area (the module, any other object,
        // none at all) answers null and the empty vector is pushed (`JZ` at 0x00672D82, then 0x00672DC0).
        let is_area = self.game.world.get(area).is_some_and(|o| o.kind == ObjectType::Area);
        let ids: Vec<u32> = if !is_area {
            Vec::new()
        } else if tag.is_empty() {
            // No tag: the area's own list, +0x690 (0x00672D8A: `objectVector = area + 0x690`), in its x order.
            self.game.world.objects_by_x(area) // the list `FindObjectIndexByX` keeps, CALL 0x006824AB
        } else if tag.encode_utf16().count() > crate::world::module::TAG_INDEX_UNITS {
            // `GetObjectsInAreaByTag` (0x00601860, called at 0x00672DAA) compares each index entry, which the index
            // holds cut to its first 64 units, with the whole tag (`std::operator==`, the call at 0x00601954, the
            // test at 0x0060195B): a longer tag is equal to none and the walk ends at the first entry.
            Vec::new()
        } else {
            // A tag: the module's tag index from the tag's first entry, in the index's order (`FindTagIndex` 0x005FF370 at
            // 0x006018CE, the walk 0x006018E0..0x00601A38), the objects whose area is the one asked (the slot 0xA0 answer
            // against the area at 0x006019E0).
            self.game
                .world
                .tagged(&tag) // `FindTagIndex`, CALL 0x006018CE
                .into_iter()
                .filter(|&id| self.game.world.place(id).is_some_and(|o| o.area == area))
                .collect()
        };
        m.push(Value::array(OBJECTS, ids.into_iter().map(Value::Object).collect()));
        Ok(())
    }

    pub(crate) fn get_cluster_center(&mut self, m: &mut Machine) -> Result<(), String> {
        let creator = m.pop_object()?;
        let ability = m.pop_int()?;
        let size = m.pop_int()?;
        let ally_fail = m.pop_int()?;
        m.pop_int()?; // bReturnFirstMatch: popped and never read by the exe
        let l = shapes::cluster_center(self.game.world, self.game.tables(), creator, ability, size, ally_fail);
        let v = script_commands::location_value(l);
        m.push(v);
        Ok(())
    }

    // Space.
    /// The handler of `GET_OBJECTS_IN_SHAPE | FILTER_OBJECTS_IN_SHAPE`.
    pub(crate) fn get_objects_in_shape(&mut self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        let among = if command == FILTER_OBJECTS_IN_SHAPE {
            Some(crate::world::objects::script_commands::pop_objects(m)?)
        } else {
            None
        };
        let kind = m.pop_int()?;
        let shape = m.pop_int()?;
        let l = script_commands::pop_location(m)?;
        let a = m.pop_float()?;
        let b = m.pop_float()?;
        m.pop_float()?; // fC: no shape here uses it
        let exclude_dead = (if usize::from(args) > among.as_ref().map_or(6, |_| 7) {
            m.pop_int()?
        } else {
            0
        }) != 0;
        let found = shapes::filter_or_get_objects_in_shape(
            self.game.world,
            self.game.tables(),
            among,
            kind,
            shape,
            &l,
            a,
            b,
            exclude_dead,
        );
        m.push(Value::array(OBJECTS, found));
        Ok(())
    }

    pub(crate) fn check_line_of_sight_object(&mut self, m: &mut Machine) -> Result<(), String> {
        // CheckLineOfSightObject (0x00668DB0, math.md): FALSE for an object missing or in another area;
        // else the ray from the source's position to the target's, each 1.8 m up (`EYE_HEIGHT`), over
        // the level (`Data::line_of_sight`, 0x0067C3F0). Where the host has no collision, seen.
        let a = m.pop_object()?;
        let b = m.pop_object()?;
        // Both found by `GetGameObjectById` (0x00668E1F, 0x00668E31) and their slot 0x18 (AsCCObject, 0x00668E47 and
        // 0x00668E60) non-null: an area, the module or the party is FALSE (`World::object`). The source's area is
        // `CCObject::Area` (0x00668E75, `World::area`): none, as for an area id naming nothing or no area, skips the
        // ray (the `JZ` at 0x00668ECB) and is FALSE; else its id must be the target's own area id (+0x254, the `CMP`
        // at 0x00668EA8).
        let source_area = self.game.world.area(a);
        let w = &self.game.world;
        let seen = match (w.object(a).and(w.place(a)), w.object(b).and(w.place(b)), source_area) {
            (Some(a), Some(b), Some(area)) if b.area == area => {
                let eye = |p: Vec3| Vec3::new(p.x, p.y, p.z + crate::game::combat::perception::EYE_HEIGHT);
                self.game
                    .tables()
                    .line_of_sight(eye(a.position), eye(b.position))
                    .unwrap_or(true)
            }
            _ => false,
        };
        m.push(Value::Int(seen.into()));
        Ok(())
    }

    pub(crate) fn check_line_of_sight_vector(&mut self, m: &mut Machine) -> Result<(), String> {
        // CheckLineOfSightVector (0x00655CA0, math.md): the same ray between two ground points, 1.8 m
        // added to each z (the float at 0x00B0F264, 0x00655D34), in OBJECT_SELF's area, the first vector popped
        // the ray's start (`CCArea::LineOfSight` 0x0067C3F0, called at 0x00655D5E). FALSE for a caller that
        // `GetGameObjectById` (0x00655D08) does not find, or whose slot 0x18 (AsCCObject, 0x00655D1A) answers
        // null, an area, the module or the party (`World::object`); FALSE too for one in no area
        // (`CCObject::Area` 0x00695180, the `JZ` at 0x00655D32: `World::area`).
        let from = m.pop_vector()?;
        let to = m.pop_vector()?;
        let eye = |p: Vec3| Vec3::new(p.x, p.y, p.z + crate::game::combat::perception::EYE_HEIGHT);
        let in_area = self.game.world.object(m.caller).is_some() && self.game.world.area(m.caller).is_some();
        let seen = in_area && self.game.tables().line_of_sight(eye(from), eye(to)).unwrap_or(true);
        m.push(Value::Int(seen.into()));
        Ok(())
    }

    pub(crate) fn is_in_trigger(&mut self, m: &mut Machine) -> Result<(), String> {
        // IsInTrigger (`ScriptCommand::INTRIGGER` 0x0066DA90): the object, then the trigger; for a creature, whether the
        // trigger's id is in its +0xBA8 vector, the one list `UpdateTriggerSet` 0x006AE100 keeps (the triggers and areas of
        // effect its position is in, set by `RefreshTriggerMembership` 0x006B2F70): `creature.regions`, which
        // `IsInAOE` reads too. Any other object is in none.
        let o = m.pop_object()?;
        let trigger = m.pop_object()?;
        let inside = self
            .game
            .world
            .creature(o)
            .is_some_and(|c| c.regions.contains(&trigger));
        m.push(Value::Int(inside.into()));
        Ok(())
    }
}

#[cfg(test)]
mod tests {

    use crate::math::Vec3;
    use crate::scripting::commands::names::CHECK_LINE_OF_SIGHT_OBJECT;

    use crate::scripting::commands::world::tests_support::tests::Sight;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::test_support::{creature, world};
    use crate::world::World;
    use crate::world::game::Data;

    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    // `ScriptCommand::GetObjectsInAreaOrAOE` (0x00672CC0): GetObjectsInArea (707, 0x2C3) and GetCreaturesInAOE (337).
    mod get_objects_in_area_or_aoe {
        use crate::game::combat::aoe::AoeData;
        use crate::math::Vec3;
        use crate::scripting::commands::names::{GET_CREATURES_IN_AOE, GET_OBJECTS_IN_AREA};
        use crate::scripting::value::OBJECT_INVALID;
        use crate::scripting::value::Value;
        use crate::test_support::call;
        use crate::world::World;
        use crate::world::objects::script_commands::OBJECTS;
        use crate::world::state::object::ObjectType;
        use std::sync::Arc;

        /// The objects of the one array the command pushed.
        fn ids(got: &[Value]) -> Vec<u32> {
            let [Value::Array(kind, items)] = got else {
                panic!("{got:?}")
            };
            assert_eq!(*kind, OBJECTS);
            items.to_vec().iter().filter_map(Value::object).collect()
        }

        /// GetObjectsInArea(area, tag) as the hero runs it.
        fn in_area(w: &mut World, area: u32, tag: &str) -> Vec<u32> {
            let hero = w.hero();
            ids(&call(
                w,
                hero,
                GET_OBJECTS_IN_AREA,
                &[Value::Object(area), Value::String(Arc::from(tag))],
            ))
        }

        /// GetCreaturesInAOE(aoe) as the hero runs it.
        fn in_aoe(w: &mut World, aoe: u32) -> Vec<u32> {
            let hero = w.hero();
            ids(&call(w, hero, GET_CREATURES_IN_AOE, &[Value::Object(aoe)]))
        }

        /// 0x00672D8A: with no tag the area's own list (+0x690), in its x order.
        #[test]
        fn get_objects_in_area_or_aoe_0x00672cc0_no_tag_lists_the_area_by_x() {
            let mut w = World::default();
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
            let far = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(5.0, 0.0, 0.0));
            let near = w.add(ObjectType::Placeable, "q", "q", area, Vec3::new(2.0, 0.0, 0.0));
            w.add(ObjectType::Placeable, "p", "p", other, Vec3::ZERO);
            assert_eq!(in_area(&mut w, area, ""), [near, far]);
        }

        /// `JLE` at 0x00672D3A: a call of one argument pops no tag, the cell under the area is left on the stack, and
        /// the area's whole list is the answer.
        #[test]
        fn get_objects_in_area_or_aoe_0x00672cc0_one_argument_pops_no_tag() {
            let mut w = World::default();
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            let far = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(5.0, 0.0, 0.0));
            let near = w.add(ObjectType::Placeable, "q", "q", area, Vec3::new(2.0, 0.0, 0.0));
            let hero = w.hero();
            // The string under the area is not the call's: were it popped as the tag, only `far` would be listed.
            let cells = [Value::Object(area), Value::String(Arc::from("p"))];
            let got = crate::test_support::call_counted(&mut w, hero, GET_OBJECTS_IN_AREA, &cells, 1);
            let [under, array] = &got[..] else { panic!("{got:?}") };
            assert_eq!(*under, Value::String(Arc::from("p")));
            assert_eq!(ids(std::slice::from_ref(array)), [near, far]);
        }

        /// 0x00672DAA (`GetObjectsInAreaByTag` 0x00601860): with a tag, the tagged objects of that area alone.
        #[test]
        fn get_objects_in_area_or_aoe_0x00672cc0_tag_lists_the_areas_tagged_objects() {
            let mut w = World::default();
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
            let tagged = w.add(ObjectType::Placeable, "t", "p", area, Vec3::new(1.0, 0.0, 0.0));
            w.add(ObjectType::Placeable, "u", "p", area, Vec3::ZERO);
            w.add(ObjectType::Placeable, "t", "p", other, Vec3::ZERO);
            assert_eq!(in_area(&mut w, area, "t"), [tagged]);
            assert!(in_area(&mut w, area, "none").is_empty());
        }

        /// `GetAreaById` (0x005D5960) answers null for an id that is no area (`JZ` at 0x00672D82): an empty array, even
        /// where objects carry that id as their area.
        #[test]
        fn get_objects_in_area_or_aoe_0x00672cc0_lists_nothing_for_an_id_that_is_no_area() {
            let mut w = World::default();
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            let holder = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            w.add(ObjectType::Item, "t", "i", holder, Vec3::ZERO);
            w.add(ObjectType::Placeable, "t", "p", OBJECT_INVALID, Vec3::ZERO);
            let module = w.module();
            for id in [holder, module, OBJECT_INVALID, 0x7FFF_0000] {
                assert!(in_area(&mut w, id, "").is_empty(), "{id:x}");
                assert!(in_area(&mut w, id, "t").is_empty(), "{id:x}");
            }
        }

        /// 0x00672E02 (`GetCreaturesInside` 0x007E5E60): the area's creatures listed in the area of effect, no other.
        #[test]
        fn get_objects_in_area_or_aoe_0x00672cc0_aoe_lists_the_creatures_inside() {
            let mut w = World::default();
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            let aoe = w.add(ObjectType::AreaOfEffect, "e", "e", area, Vec3::ZERO);
            w.get_mut(aoe).unwrap().aoe = Some(AoeData::default());
            let inside = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            crate::test_support::creature_data_mut(w.get_mut(inside).unwrap())
                .regions
                .push(aoe);
            w.add(ObjectType::Creature, "d", "d", area, Vec3::ZERO);
            assert_eq!(in_aoe(&mut w, aoe), [inside]);
        }

        /// `GetAreaOfEffectObjectById` (0x005D5B90) null (`JZ` at 0x00672DF9): an empty array for an id that is no area of
        /// effect, even one a creature's list holds.
        #[test]
        fn get_objects_in_area_or_aoe_0x00672cc0_aoe_lists_nothing_for_an_id_that_is_no_aoe() {
            let mut w = World::default();
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            let trigger = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
                .regions
                .push(trigger);
            assert!(in_aoe(&mut w, trigger).is_empty());
            assert!(in_aoe(&mut w, area).is_empty());
            assert!(in_aoe(&mut w, 0x7FFF_0000).is_empty());
        }
    }

    /// `CHECKLINEOFSIGHTOBJECT` (0x00668DB0): a source that is in no area (`CCObject::Area` null) is not tried for sight, the
    /// answer staying false (0x00668F0B pushes it).
    #[test]
    fn check_line_of_sight_object_0x00668db0_is_false_for_a_source_in_no_area() {
        let (mut w, area) = crate::test_support::world();
        let a = w.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "b", area, Vec3::new(1.0, 0.0, 0.0));
        w.put_in_area(a, OBJECT_INVALID);
        w.put_in_area(b, OBJECT_INVALID);
        let out = crate::test_support::call(
            &mut w,
            a,
            CHECK_LINE_OF_SIGHT_OBJECT,
            &[Value::Object(a), Value::Object(b)],
        );
        assert_eq!(out, vec![Value::Int(0)]);
    }

    /// CheckLineOfSightObject with `pushed` on the stack (the last on top, popped first: the source) run by the hero over
    /// `host`: the stack it leaves, or None where the call fails.
    fn check_line_of_sight_object(w: &mut World, pushed: &[Value], host: Option<&dyn Data>) -> Option<Vec<Value>> {
        let mut ops: Vec<Op> = pushed.iter().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: CHECK_LINE_OF_SIGHT_OBJECT,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = host;
        machine.run(&script, &mut f).ok()?;
        Some(machine.stack().to_vec())
    }

    /// 0x00668EF7: two objects in one area answer the level's line of sight, 1 clear and 0 blocked.
    #[test]
    fn check_line_of_sight_object_0x00668db0_answers_the_levels_sight() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::new(4.0, 0.0, 0.0));
        for (clear, want) in [(true, 1), (false, 0)] {
            let host = Sight::new(clear);
            let out = check_line_of_sight_object(&mut w, &[Value::Object(b), Value::Object(a)], Some(&host));
            assert_eq!(out, Some(vec![Value::Int(want)]), "{clear}");
            assert_eq!(host.rays.borrow().len(), 1);
        }
    }

    /// 0x00668E87..0x00668EF7: the ray runs from the source (popped first) to the target, each position's z raised by
    /// `EYE_HEIGHT` (the float at 0x00B0F264), x and y as they are.
    #[test]
    fn check_line_of_sight_object_0x00668db0_casts_from_the_source_raised_to_the_eyes() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::new(1.0, 2.0, 0.5));
        let b = creature(&mut w, area, 0, Vec3::new(3.0, 4.0, -1.0));
        let host = Sight::new(true);
        check_line_of_sight_object(&mut w, &[Value::Object(b), Value::Object(a)], Some(&host));
        let eye = crate::game::combat::perception::EYE_HEIGHT;
        assert_eq!(
            *host.rays.borrow(),
            [(Vec3::new(1.0, 2.0, 0.5 + eye), Vec3::new(3.0, 4.0, -1.0 + eye))]
        );
    }

    /// 0x00668EA8..0x00668EB0: a target whose area id is not the source's area is FALSE, no ray cast.
    #[test]
    fn check_line_of_sight_object_0x00668db0_is_false_across_areas() {
        let (mut w, area) = world();
        let other = w.add(ObjectType::Area, "o", "o", w.module(), Vec3::ZERO);
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, other, 0, Vec3::new(1.0, 0.0, 0.0));
        let host = Sight::new(true);
        let out = check_line_of_sight_object(&mut w, &[Value::Object(b), Value::Object(a)], Some(&host));
        assert_eq!(out, Some(vec![Value::Int(0)]));
        let out = check_line_of_sight_object(&mut w, &[Value::Object(a), Value::Object(b)], Some(&host));
        assert_eq!(out, Some(vec![Value::Int(0)]));
        assert!(host.rays.borrow().is_empty());
    }

    /// 0x00668E3A and 0x00668E53: an id naming no object, as source or target, is FALSE, no ray cast.
    #[test]
    fn check_line_of_sight_object_0x00668db0_is_false_for_an_object_not_there() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let host = Sight::new(true);
        for gone in [a + 1000, OBJECT_INVALID] {
            for pair in [[gone, a], [a, gone]] {
                let out =
                    check_line_of_sight_object(&mut w, &[Value::Object(pair[1]), Value::Object(pair[0])], Some(&host));
                assert_eq!(out, Some(vec![Value::Int(0)]), "{pair:?}");
            }
        }
        assert!(host.rays.borrow().is_empty());
    }

    /// 0x00668E4B and 0x00668E64: an area, the module or the party is found but its slot 0x18 (AsCCObject) is null:
    /// FALSE as source or target, no ray cast, though an area in the module's area would otherwise share it.
    #[test]
    fn check_line_of_sight_object_0x00668db0_is_false_for_an_area_the_module_or_the_party() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let host = Sight::new(true);
        for x in [area, w.module(), w.party()] {
            for pair in [[x, a], [a, x]] {
                let out =
                    check_line_of_sight_object(&mut w, &[Value::Object(pair[1]), Value::Object(pair[0])], Some(&host));
                assert_eq!(out, Some(vec![Value::Int(0)]), "{pair:?}");
            }
        }
        assert!(host.rays.borrow().is_empty());
    }

    /// 0x00668E75 and 0x00668ECB: a source whose area id names nothing or an object that is no area has no area
    /// (`CCObject::Area` null): FALSE, no ray cast, even with the target's area id the same.
    #[test]
    fn check_line_of_sight_object_0x00668db0_is_false_for_a_source_whose_area_is_no_area() {
        let (mut w, area) = world();
        let other = creature(&mut w, area, 0, Vec3::ZERO);
        let host = Sight::new(true);
        for id in [other + 1000, other] {
            let a = creature(&mut w, area, 0, Vec3::ZERO);
            let b = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
            w.put_in_area(a, id);
            w.put_in_area(b, id);
            let out = check_line_of_sight_object(&mut w, &[Value::Object(b), Value::Object(a)], Some(&host));
            assert_eq!(out, Some(vec![Value::Int(0)]), "area id {id}");
        }
        assert!(host.rays.borrow().is_empty());
    }

    /// 0x00668F11: one int pushed, the stack below kept.
    #[test]
    fn check_line_of_sight_object_0x00668db0_pushes_one_int() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        let host = Sight::new(true);
        let out = check_line_of_sight_object(
            &mut w,
            &[Value::Int(7), Value::Object(b), Value::Object(a)],
            Some(&host),
        );
        assert_eq!(out, Some(vec![Value::Int(7), Value::Int(1)]));
    }

    /// 0x00668DF2 and 0x00668E12: a non-object, first or second, fails the call, no ray cast.
    #[test]
    fn check_line_of_sight_object_0x00668db0_a_non_object_fails() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let host = Sight::new(true);
        assert_eq!(
            check_line_of_sight_object(&mut w, &[Value::Object(a), Value::Int(1)], Some(&host)),
            None
        );
        assert_eq!(
            check_line_of_sight_object(&mut w, &[Value::Int(1), Value::Object(a)], Some(&host)),
            None
        );
        assert!(host.rays.borrow().is_empty());
    }
}
