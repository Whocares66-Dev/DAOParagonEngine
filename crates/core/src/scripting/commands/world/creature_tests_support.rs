//! Test helpers the object-state command tests of several files share.

pub(crate) mod tests {
    use crate::game::combat::tests::call;
    use crate::math::Vec3;
    use crate::scripting::commands::names::GET_TEAM;
    use crate::scripting::value::Value;
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::world::World;
    use crate::world::creature::tests_support::GROUP_PC;
    use crate::world::state::object::ObjectType;

    /// A world whose hero (the controlled creature) stands in a new area, so GetTeam reads that area's teams; the area.
    pub(crate) fn team_world() -> (World, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let hero = w.hero();
        w.put_in_area(hero, area);
        (w, area)
    }

    /// GetTeam's creature members, by `OBJECT_TYPE_CREATURE`, in join order.
    pub(crate) fn team(w: &mut World, team: i32) -> Vec<Value> {
        let hero = w.hero();
        match call(w, hero, GET_TEAM, &[I(team), I(ObjectType::Creature.bit())]).as_slice() {
            [Value::Array(_, members)] => members.to_vec(),
            other => panic!("GetTeam answers one array, not {other:?}"),
        }
    }

    /// Fixture: script.ldf's GROUP_FRIENDLY.
    pub(crate) const GROUP_FRIENDLY: i32 = 2;

    /// GetGroupHostility as a script calls it: the groups `a` and `b`; what it left on the stack.
    pub(crate) fn group_hostility(w: &mut World, a: i32, b: i32) -> Vec<Value> {
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        call(
            w,
            c,
            crate::scripting::commands::names::GET_GROUP_HOSTILITY,
            &[I(a), I(b)],
        )
    }

    /// An area the controlled hero stands in (inactive: it perceives no one), and two creatures in it, `me` of the player's
    /// group and `other` of `group`, each perceiving the other.
    pub(crate) fn hostility_fixture(group: i32) -> (World, u32, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let hero = w.hero();
        w.put_in_area(hero, area);
        w.activity_mut(hero).unwrap().active = false;
        let me = w.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
        w.standing_mut(me).unwrap().allegiance.group = GROUP_PC;
        let other = w.add(ObjectType::Creature, "o", "o", area, Vec3::new(5.0, 0.0, 0.0));
        w.standing_mut(other).unwrap().allegiance.group = group;
        crate::test_support::creature_data_mut(w.get_mut(me).unwrap())
            .perception
            .replace([other]);
        crate::test_support::creature_data_mut(w.get_mut(other).unwrap())
            .perception
            .replace([me]);
        (w, me, other)
    }

    pub(crate) fn pending_of(w: &World, id: u32) -> Vec<u32> {
        crate::test_support::creature_data(w.get(id).unwrap())
            .perception
            .pending()
            .to_vec()
    }

    /// Fixture: the attribute Health regenerates by out of combat (properties.gda's NonCombatEffect).
    pub(crate) const HEALTH_REGEN: i32 = 14;
    /// Fixture: the attribute mana or stamina regenerates by out of combat.
    pub(crate) const MANA_REGEN: i32 = 15;

    /// A world whose properties table has Health and mana or stamina as depletables (0 to 1000, no engine link) regenerating
    /// out of combat by HEALTH_REGEN and MANA_REGEN, and a creature in the hero's area with Health 10 of 50, mana 5 of 30,
    /// HEALTH_REGEN 4 and MANA_REGEN 2.
    pub(crate) fn regenerating_creature() -> (World, u32) {
        use crate::world::properties::definitions::Row;
        use crate::world::properties::definitions::Rows;
        use crate::world::properties::property::Kind;
        use crate::world::properties::{BASE, CURRENT};
        let row = |kind, regen| Row {
            kind,
            min: 0.0,
            max: 1000.0,
            link: 0,
            regen,
            regen_combat: 0,
        };
        let mut rows = Rows::new();
        rows.insert(crate::game::combat::HEALTH, row(Kind::Depletable, HEALTH_REGEN));
        rows.insert(crate::game::combat::MANA_STAMINA, row(Kind::Depletable, MANA_REGEN));
        rows.insert(HEALTH_REGEN, row(Kind::Attribute, 0));
        rows.insert(MANA_REGEN, row(Kind::Attribute, 0));
        let mut w = World::default();
        w.set_property_rows(rows);
        // The hero in the same area: a creature in no AI level list is not updated (creature_update.rs).
        let (hero, module) = (w.hero(), w.module());
        w.put_in_area(hero, module);
        let c = w.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
        let mut f = crate::scripting::delivery::functions(&mut w);
        crate::world::creature::life::set_property(&mut f.game, c, crate::game::combat::HEALTH, BASE, 50.0);
        crate::world::creature::life::set_property(&mut f.game, c, crate::game::combat::HEALTH, CURRENT, 10.0);
        crate::world::creature::life::set_property(&mut f.game, c, crate::game::combat::MANA_STAMINA, BASE, 30.0);
        crate::world::creature::life::set_property(&mut f.game, c, crate::game::combat::MANA_STAMINA, CURRENT, 5.0);
        crate::world::creature::life::set_property(&mut f.game, c, HEALTH_REGEN, BASE, 4.0);
        crate::world::creature::life::set_property(&mut f.game, c, MANA_REGEN, BASE, 2.0);
        (w, c)
    }

    /// The location a GetRoamLocation (0x006668D0) of `o` pushes, the stack holding that one value.
    pub(crate) fn get_roam_location(w: &mut World, o: u32) -> crate::game::commands::Location {
        let hero = w.hero();
        let got = call(w, hero, crate::scripting::commands::names::GET_ROAM_LOCATION, &[O(o)]);
        let [Value::Engine(crate::scripting::value::Engine { kind, data: id })] = &got[..] else {
            panic!("{got:?}")
        };
        assert_eq!(*kind, crate::game::commands::LOCATION);
        let Some(crate::world::state::engine_structures::EngineData::Location(l)) = id.as_deref() else {
            panic!("no location")
        };
        *l
    }

    /// A world with an area and a creature in it whose roam location names another area, at (3, 4, 5) facing up the y axis.
    pub(crate) fn roaming_world() -> (World, u32, u32, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::new(10.0, 0.0, 0.0));
        w.get_mut(c).unwrap().roam = Some(
            crate::game::commands::Location {
                area: elsewhere,
                position: Vec3::new(3.0, 4.0, 5.0),
                ..crate::game::commands::Location::default()
            }
            .with_vector(Vec3::new(0.0, 1.0, 0.0)),
        );
        (w, area, elsewhere, c)
    }

    /// A location value kept in `w`: in `area`, at `position`, its orientation along x.
    pub(crate) fn place(area: u32, position: Vec3) -> Value {
        let id = crate::world::state::engine_structures::EngineData::Location(
            crate::game::commands::Location {
                area,
                position,
                ..crate::game::commands::Location::default()
            }
            .with_vector(Vec3::new(1.0, 0.0, 0.0)),
        );
        Value::Engine(crate::scripting::value::Engine::new(
            crate::game::commands::LOCATION,
            id,
        ))
    }

    /// A creature in an area the controlled creature is not in: out of combat its AI level is chosen as -1, in combat 2
    /// (`CCCreature::UpdateAILevel` 0x006A53E0).
    pub(crate) fn creature_elsewhere(w: &mut World) -> u32 {
        let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", elsewhere, Vec3::ZERO);
        w.standing_mut(c).unwrap().allegiance.group = 0;
        c
    }
}
