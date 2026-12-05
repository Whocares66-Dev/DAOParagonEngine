//! The script commands' handlers that measure and search by distance (GetDistanceBetween, the GetNearestObject family), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::commands::script_commands;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    GET_NEAREST_OBJECT, GET_NEAREST_OBJECT_BY_GROUP, GET_NEAREST_OBJECT_BY_HOSTILITY, GET_NEAREST_OBJECT_BY_TAG,
    GET_NEAREST_OBJECT_TO_LOCATION,
};
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::area_index;
use crate::world::creature::nearest::Nearest;

impl Functions<'_> {
    pub(crate) fn get_distance_between(&mut self, m: &mut Machine) -> Result<(), String> {
        let a = m.pop_object()?;
        let b = m.pop_object()?;
        // GetDistanceBetween (0x00655A50): each id found (`GetGameObjectById` 0x005D5840) and taken as an object (its
        // slot +0x18, 0x00655AC9/0x00655ADA, as `GetObjectById` 0x005D5BE0 takes it): the module, an area or the
        // party is no object, and the answer stays -1 (0x00655A59). No area test: two objects in different areas
        // give the plain difference of their positions (+0x120, `SUBPS` at 0x00655B2A, `Magnitude` 0x00451990).
        let w = &self.game.world;
        let d = match (w.object(a).and(w.place(a)), w.object(b).and(w.place(b))) {
            (Some(a), Some(b)) => a.position.distance(b.position),
            _ => -1.0,
        };
        m.push(Value::Float(d));
        Ok(())
    }

    /// GetNearestObject (433), GetNearestObjectByTag (435), GetNearestObjectByGroup (436), GetNearestObjectByHostility
    /// (127) and GetNearestObjectToLocation (434): one handler in the exe (`ScriptCommand::GetNearestObjects`
    /// 0x00671510), which pops by the number and then searches one of two ways.
    ///
    /// The pops: the source object (the location for 434); the tag, the group or the hostile flag for the three that
    /// ask one; the type mask; the count, 0 or less taken as 1 (0x006716AB); then, but for 434, the living and
    /// perceived flags, and the include-self flag for 6 or more arguments of GetNearestObject and 7 or more of the
    /// others (else 0).
    ///
    /// By object ([`get_nearest_objects`](crate::world::creature::get_nearest_objects), `ScriptBackend::GetNearestObjects` 0x006849C0 at 0x00671800): the
    /// source found by `GetObjectById` (CALL 0x005D5BE0 at 0x006717B7: an area, the module or the party is none) and
    /// its area by `CCObject::Area` (CALL 0x00695180 at 0x006717C4: none where its area id names no area); either
    /// missing pushes the empty array (`JZ` at 0x006717C0 and 0x006717CB to 0x00671828).
    ///
    /// By location (`CCArea::GetNearestObjectsToLocation` 0x00684DD0, DAOLib dev/script_commands/get_nearest.md): the
    /// area's X-sorted list walked outward from the location, only the id and type-bit tests (inactive objects
    /// count), by 3-D squared distance. The location's area is found by `GetGameObjectById` (CALL 0x005D5840 at
    /// 0x0067170E): an id that names no game object (an empty location's OBJECT_INVALID) searches nothing, and the
    /// empty array is pushed (`JZ` at 0x00671715 to 0x00671828), though objects may carry that id as their area.
    ///
    /// Either way the ids are cut to the count (0x00671845) and pushed as an object array (0x006718C4).
    pub(crate) fn get_nearest_objects_command(
        &mut self,
        m: &mut Machine,
        command: u16,
        args: u8,
    ) -> Result<(), String> {
        let mut from = crate::scripting::value::OBJECT_INVALID;
        let mut location = None;
        if command == GET_NEAREST_OBJECT_TO_LOCATION {
            location = Some(script_commands::pop_location(m)?);
        } else {
            from = m.pop_object()?;
        }
        let mut what = Nearest::any();
        match command {
            GET_NEAREST_OBJECT_BY_TAG => what.tag = m.pop_string()?.to_string(),
            GET_NEAREST_OBJECT_BY_GROUP => what.group = m.pop_int()?,
            GET_NEAREST_OBJECT_BY_HOSTILITY => what.hostile = m.pop_int()? != 0,
            _ => {}
        }
        let kind = m.pop_int()?;
        let count = m.pop_int()?.max(1); // StackPopInteger called at 0x0067169A
        let Some(l) = location else {
            let living = m.pop_int()? != 0;
            let perceived = m.pop_int()? != 0;
            let include_self_from = if command == GET_NEAREST_OBJECT { 6 } else { 7 };
            let include_self = (if args >= include_self_from { m.pop_int()? } else { 0 }) != 0;
            let source = self
                .game
                .world
                .object(from)
                .and(self.game.world.place(from))
                .and_then(|o| self.game.world.area(from).map(|area| (area, o.position)));
            let found = source.map_or_else(Vec::new, |(area, at)| {
                crate::world::creature::get_nearest_objects(
                    self.game.world,
                    area,
                    at,
                    from,
                    kind,
                    count,
                    living,
                    perceived,
                    include_self,
                    &what,
                ) // 0x00671800
            });
            m.push(Value::array(crate::game::combat::OBJECTS, found));
            return Ok(());
        };
        let count = count as usize;
        let sorted = if self.game.world.get(l.area).is_some() {
            self.game.world.objects_by_x(l.area)
        } else {
            Vec::new()
        };
        let world = &*self.game.world;
        let found = area_index::nearest_objects(
            &sorted,
            l.position,
            kind as u32,
            count,
            |id| {
                world
                    .get(id)
                    .zip(world.place(id))
                    .map(|(o, place)| crate::world::area_index::Spatial {
                        kind: o.kind.bit().trailing_zeros() as u8 + 1,
                        pos: place.position,
                    })
            },
            |id| world.place(id).map(|o| o.position.x),
        );
        let found: Vec<Value> = found.into_iter().take(count).map(Value::Object).collect();
        m.push(Value::array(crate::game::combat::OBJECTS, found)); // StackPushArray called at 0x006718C4
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::game::combat::tests::call;
    use crate::math::Vec3;
    use crate::scripting::commands::names::{
        GET_NEAREST_OBJECT, GET_NEAREST_OBJECT_BY_GROUP, GET_NEAREST_OBJECT_BY_HOSTILITY, GET_NEAREST_OBJECT_BY_TAG,
    };
    use crate::scripting::commands::world::creature_tests_support::tests::place;
    use crate::scripting::value::Value;
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// GetDistanceBetween (command 37, handler 0x00655A50) of `a` and `b`, as the one float it pushes.
    fn distance_between(w: &mut World, a: u32, b: u32) -> f32 {
        match call(
            w,
            a,
            crate::scripting::commands::names::GET_DISTANCE_BETWEEN,
            &[O(a), O(b)],
        )[..]
        {
            [Value::Float(d)] => d,
            ref other => panic!("pushed {other:?}"),
        }
    }

    /// A world with an area holding two creatures at `at_a` and `at_b`.
    fn pair(at_a: Vec3, at_b: Vec3) -> (World, u32, u32, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let a = w.add(ObjectType::Creature, "c1", "c1", area, at_a);
        let b = w.add(ObjectType::Creature, "c2", "c2", area, at_b);
        (w, area, a, b)
    }

    /// 0x00655B18..0x00655B38: two objects found give the magnitude of the difference of their positions (+0x120), in
    /// three dimensions, z counted.
    #[test]
    fn get_distance_between_0x00655a50_is_the_3d_distance_of_two_objects() {
        let (mut w, _, a, b) = pair(Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 6.0, 15.0));
        assert_eq!(distance_between(&mut w, a, b), 13.0);
        let (mut w, _, a, b) = pair(Vec3::new(1.0, 1.0, 0.0), Vec3::new(1.0, 1.0, 0.0));
        assert_eq!(distance_between(&mut w, a, b), 0.0, "one place: 0, not -1");
        assert_eq!(distance_between(&mut w, a, a), 0.0, "an object and itself");
    }

    /// The handler has no area test: an object in another area gives the plain distance between the coordinates.
    #[test]
    fn get_distance_between_0x00655a50_ignores_the_areas() {
        let (mut w, _, a, _) = pair(Vec3::ZERO, Vec3::ZERO);
        let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let far = w.add(ObjectType::Placeable, "p", "p", other, Vec3::new(3.0, 4.0, 0.0));
        assert_eq!(distance_between(&mut w, a, far), 5.0);
    }

    /// Only the squares of the difference count (`Magnitude` 0x00451990): either order gives the same distance.
    #[test]
    fn get_distance_between_0x00655a50_is_the_same_either_way_round() {
        let (mut w, _, a, b) = pair(Vec3::new(-2.5, 7.0, 1.0), Vec3::new(3.0, -1.0, 4.5));
        let ab = distance_between(&mut w, a, b);
        assert_eq!(ab, distance_between(&mut w, b, a));
        assert!(ab > 0.0);
    }

    /// 0x00655AC0/0x00655AD1: an id `GetGameObjectById` finds nothing for, first or second (the invalid id or one never
    /// made), leaves the -1 the handler started with (0x00655A59).
    #[test]
    fn get_distance_between_0x00655a50_is_minus_1_for_an_id_naming_nothing() {
        let (mut w, _, a, b) = pair(Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0));
        let gone = b + 100;
        for (x, y) in [
            (a, gone),
            (gone, a),
            (a, crate::scripting::value::OBJECT_INVALID),
            (crate::scripting::value::OBJECT_INVALID, a),
        ] {
            assert_eq!(distance_between(&mut w, x, y), -1.0, "{x} {y}");
        }
    }

    /// Slot +0x18 (0x00655AC9, 0x00655ADA, the step `GetObjectById` 0x005D5BE0 takes) answers no object for the module, an
    /// area or the party: either one, first or second, gives -1 though it exists.
    #[test]
    fn get_distance_between_0x00655a50_is_minus_1_for_the_module_an_area_or_the_party() {
        let (mut w, area, a, _) = pair(Vec3::ZERO, Vec3::ZERO);
        let party = w.add(ObjectType::Party, "party", "party", w.module(), Vec3::ZERO);
        for none in [w.module(), area, party] {
            assert_eq!(distance_between(&mut w, a, none), -1.0, "second {none}");
            assert_eq!(distance_between(&mut w, none, a), -1.0, "first {none}");
        }
    }

    /// A source creature in an area with three creatures at x 1, 2 and 3 in groups 0, 4 and 4; the area, the source and
    /// the three, nearest first.
    fn nearest_scene() -> (World, u32, u32, [u32; 3]) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let me = w.add(ObjectType::Creature, "me", "", area, Vec3::ZERO);
        let near = w.add(ObjectType::Creature, "near", "", area, Vec3::new(1.0, 0.0, 0.0));
        let mid = w.add(ObjectType::Creature, "mid", "", area, Vec3::new(2.0, 0.0, 0.0));
        let far = w.add(ObjectType::Creature, "far", "", area, Vec3::new(3.0, 0.0, 0.0));
        for (o, g) in [(me, 0), (near, 0), (mid, 4), (far, 4)] {
            w.standing_mut(o).unwrap().allegiance.group = g;
        }
        (w, area, me, [near, mid, far])
    }

    fn nearest_ids(v: Vec<Value>) -> Vec<Value> {
        match v.as_slice() {
            [Value::Array(0x43, items)] => items.to_vec(),
            other => panic!("{other:?}"),
        }
    }

    /// The handler (0x00671510) pops the source, then the command's own argument (436's group), then the type mask and the
    /// count, then living, perceived and include-self.
    #[test]
    fn get_nearest_objects_pops_source_argument_type_then_count() {
        let (mut w, _, me, [near, mid, far]) = nearest_scene();
        let creature = ObjectType::Creature.bit();
        let args = [O(me), I(4), I(creature), I(5), I(0), I(0), I(0)];
        assert_eq!(
            nearest_ids(call(&mut w, me, GET_NEAREST_OBJECT_BY_GROUP, &args)),
            [O(mid), O(far)]
        );
        // 435's own argument is a tag string (0x0067163C), in the same place.
        let args = [O(me), Value::String("mid".into()), I(creature), I(5), I(0), I(0), I(0)];
        assert_eq!(
            nearest_ids(call(&mut w, me, GET_NEAREST_OBJECT_BY_TAG, &args)),
            [O(mid)]
        );
        // Include-self, the last popped: the source comes first, at distance 0.
        let args = [O(me), I(creature), I(2), I(0), I(0), I(1)];
        assert_eq!(
            nearest_ids(call(&mut w, me, GET_NEAREST_OBJECT, &args)),
            [O(me), O(near)]
        );
    }

    /// A count of 0 or less is 1 (0x006716A7 to 0x006716AD).
    #[test]
    fn get_nearest_objects_count_below_one_is_one() {
        let (mut w, _, me, [near, ..]) = nearest_scene();
        for count in [0, -3] {
            let got = call(
                &mut w,
                me,
                GET_NEAREST_OBJECT,
                &[O(me), I(-1), I(count), I(0), I(0), I(0)],
            );
            assert_eq!(nearest_ids(got), [O(near)], "count {count}");
        }
    }

    /// The ids are cut to the count (0x00671843 to 0x00671856): two of three, the nearest.
    #[test]
    fn get_nearest_objects_cuts_to_the_count() {
        let (mut w, _, me, [near, mid, _]) = nearest_scene();
        let got = call(&mut w, me, GET_NEAREST_OBJECT, &[O(me), I(-1), I(2), I(0), I(0), I(0)]);
        assert_eq!(nearest_ids(got), [O(near), O(mid)]);
    }

    /// The source is found by `GetObjectById` (0x006717B7): an area is none, and the empty array is pushed (`JZ` at
    /// 0x006717C0), though objects stand in the area that holds it.
    #[test]
    fn get_nearest_objects_from_an_area_is_empty() {
        let (mut w, area, me, _) = nearest_scene();
        w.add(ObjectType::Area, "b", "b", w.module(), Vec3::new(1.0, 0.0, 0.0));
        let got = call(
            &mut w,
            me,
            GET_NEAREST_OBJECT,
            &[O(area), I(-1), I(5), I(0), I(0), I(0)],
        );
        assert_eq!(got, [Value::array(0x43, vec![])]);
    }

    /// A source whose area id names no area (`CCObject::Area` 0x00695180 at 0x006717C4, `JZ` at 0x006717CB) finds nothing,
    /// though another object shares its area id.
    #[test]
    fn get_nearest_objects_from_an_object_in_no_area_is_empty() {
        let mut w = World::default();
        let me = w.add(ObjectType::Creature, "me", "", w.module(), Vec3::ZERO);
        w.add(ObjectType::Creature, "other", "", w.module(), Vec3::new(1.0, 0.0, 0.0));
        let got = call(&mut w, me, GET_NEAREST_OBJECT, &[O(me), I(-1), I(5), I(0), I(0), I(0)]);
        assert_eq!(got, [Value::array(0x43, vec![])]);
    }

    /// 434 pops a location (0x006715DC), then the type mask and the count, and searches the location's area from the
    /// location's position (`CCArea::GetNearestObjectsToLocation` 0x00684DD0 at 0x00671731): the creatures of that area by
    /// their distance from x 1.6, not the placeable there nor a creature of another area; the count floors at 1 and cuts.
    #[test]
    fn get_nearest_objects_to_location_searches_the_locations_area_from_its_position() {
        let (mut w, area, me, [near, mid, far]) = nearest_scene();
        let at = Vec3::new(1.6, 0.0, 0.0);
        w.add(ObjectType::Placeable, "p", "", area, at);
        let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        w.add(ObjectType::Creature, "other", "", elsewhere, at);
        let creature = ObjectType::Creature.bit();
        let mut to_location = |count: i32| {
            let l = place(area, at);
            nearest_ids(call(
                &mut w,
                me,
                crate::scripting::commands::names::GET_NEAREST_OBJECT_TO_LOCATION,
                &[l, I(creature), I(count)],
            ))
        };
        assert_eq!(to_location(5), [O(mid), O(near), O(far), O(me)]);
        assert_eq!(to_location(2), [O(mid), O(near)]);
        assert_eq!(to_location(0), [O(mid)]);
    }

    /// 434 finds the location's area by `GetGameObjectById` (0x0067170E): an id that names no game object searches nothing
    /// (`JZ` at 0x00671715), and the empty array is pushed, though objects carry that id as their area.
    #[test]
    fn get_nearest_objects_to_location_in_no_area_is_empty() {
        let mut w = World::default();
        let nowhere = crate::scripting::value::OBJECT_INVALID;
        let me = w.add(ObjectType::Creature, "me", "", nowhere, Vec3::ZERO);
        w.add(ObjectType::Creature, "other", "", nowhere, Vec3::new(1.0, 0.0, 0.0));
        let l = place(nowhere, Vec3::new(0.5, 0.0, 0.0));
        let command = crate::scripting::commands::names::GET_NEAREST_OBJECT_TO_LOCATION;
        let got = call(&mut w, me, command, &[l, I(-1), I(5)]);
        assert_eq!(got, [Value::array(0x43, vec![])]);
    }

    /// `ObjectPassesSearchFilter` (0x0067FEC0, 0x0067FEEC to 0x0067FEFE): the candidate's type bit must be in the mask; -1 holds
    /// every type.
    #[test]
    fn object_passes_search_filter_0x0067fec0_tests_the_type_bit() {
        let (mut w, area, me, [near, ..]) = nearest_scene();
        let p = w.add(ObjectType::Placeable, "p", "", area, Vec3::new(0.5, 0.0, 0.0));
        let placeable = ObjectType::Placeable.bit();
        let creature = ObjectType::Creature.bit();
        let nearest = |w: &mut World, mask: i32| {
            nearest_ids(call(
                w,
                me,
                GET_NEAREST_OBJECT,
                &[O(me), I(mask), I(1), I(0), I(0), I(0)],
            ))
        };
        assert_eq!(nearest(&mut w, placeable), [O(p)]);
        assert_eq!(nearest(&mut w, creature), [O(near)]);
        assert_eq!(nearest(&mut w, -1), [O(p)]);
    }

    /// `ObjectPassesSearchFilter` (0x0067FEC0, 0x0067FF31): a group other than -1 must be the candidate's (+0x3C0), an object
    /// that is no creature included.
    #[test]
    fn object_passes_search_filter_0x0067fec0_tests_the_group() {
        let (mut w, area, me, [near, mid, far]) = nearest_scene();
        let p = w.add(ObjectType::Placeable, "p", "", area, Vec3::new(0.5, 0.0, 0.0));
        w.standing_mut(p).unwrap().allegiance.group = 4;
        let by_group = |w: &mut World, group: i32| {
            let args = [O(me), I(group), I(-1), I(5), I(0), I(0), I(0)];
            nearest_ids(call(w, me, GET_NEAREST_OBJECT_BY_GROUP, &args))
        };
        assert_eq!(by_group(&mut w, 4), [O(p), O(mid), O(far)]);
        assert_eq!(by_group(&mut w, 0), [O(near)]);
    }

    /// `ObjectPassesSearchFilter` (0x0067FEC0, 0x0067FF4E to 0x0067FF8C): hostility asks both candidate and source to be creatures
    /// (slot +0x10) and the candidate hostile to the source; a placeable of a hostile group is not found.
    #[test]
    fn object_passes_search_filter_0x0067fec0_hostility_needs_two_creatures() {
        let (mut w, area, me, [_, mid, far]) = nearest_scene();
        let p = w.add(ObjectType::Placeable, "p", "", area, Vec3::new(0.5, 0.0, 0.0));
        w.standing_mut(p).unwrap().allegiance.group = 4;
        w.set_hostile(0, 4, true);
        let args = [O(me), I(1), I(-1), I(5), I(0), I(0), I(0)];
        assert_eq!(
            nearest_ids(call(&mut w, me, GET_NEAREST_OBJECT_BY_HOSTILITY, &args)),
            [O(mid), O(far)]
        );
    }

    /// `ObjectPassesSearchFilter` (0x0067FEC0, 0x0067FFA0): living is `ForScript_IsDead` (0x00695300) false, health above 0; a
    /// creature at 0 health is passed over.
    #[test]
    fn object_passes_search_filter_0x0067fec0_living_skips_the_dead() {
        let (mut w, _, me, [near, mid, _]) = nearest_scene();
        crate::test_support::set_health(&mut w, near, 0.0);
        crate::test_support::set_health(&mut w, mid, 5.0);
        let args = [O(me), I(-1), I(1), I(1), I(0), I(0)];
        assert_eq!(nearest_ids(call(&mut w, me, GET_NEAREST_OBJECT, &args)), [O(mid)]);
    }

    /// `ObjectPassesSearchFilter` (0x0067FEC0, 0x0067FFD9): perceived is membership of the source creature's set (+0xC18) alone:
    /// the far creature perceived is found, the nearer ones not.
    #[test]
    fn object_passes_search_filter_0x0067fec0_perceived_is_the_set_alone() {
        let (mut w, _, me, [_, _, far]) = nearest_scene();
        crate::test_support::creature_data_mut(w.get_mut(me).unwrap())
            .perception
            .replace([far]);
        let args = [O(me), I(-1), I(5), I(0), I(1), I(0)];
        assert_eq!(nearest_ids(call(&mut w, me, GET_NEAREST_OBJECT, &args)), [O(far)]);
    }

    /// The group starts at -1 and the hostility at 0 (0x0067156E, 0x00671572): GetNearestObject finds every group, hostile or
    /// not; ByHostility's int is on for any value but 0 (the filter's test, 0x0067FEC0).
    #[test]
    fn get_nearest_objects_defaults_any_group_and_hostility_off() {
        let (mut w, _, me, [near, mid, far]) = nearest_scene();
        w.set_hostile(0, 4, true);
        let creature = ObjectType::Creature.bit();
        let got = call(
            &mut w,
            me,
            GET_NEAREST_OBJECT,
            &[O(me), I(creature), I(5), I(0), I(0), I(0)],
        );
        assert_eq!(nearest_ids(got), [O(near), O(mid), O(far)]);
        let args = [O(me), I(2), I(creature), I(5), I(0), I(0), I(0)];
        assert_eq!(
            nearest_ids(call(&mut w, me, GET_NEAREST_OBJECT_BY_HOSTILITY, &args)),
            [O(mid), O(far)]
        );
    }
}
