//! Test helpers the object-state command tests of several files share.

pub(crate) mod tests {
    use crate::math::Vec3;
    use crate::scripting::commands::names::GET_TEAM;
    use crate::scripting::value::Value;
    use crate::scripting::value::Value::Int as I;
    use crate::test_support::call;
    use crate::world::World;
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

    /// Fixture: the attribute Health regenerates by out of combat (properties.gda's NonCombatEffect).
    const HEALTH_REGEN: i32 = 14;
    /// Fixture: the attribute mana or stamina regenerates by out of combat.
    const MANA_REGEN: i32 = 15;

    /// A world whose properties table has Health and mana or stamina as depletables (0 to 1000, no engine link)
    /// regenerating out of combat by HEALTH_REGEN and MANA_REGEN, and a creature in the hero's area with Health 10 of
    /// 50, mana 5 of 30, HEALTH_REGEN 4 and MANA_REGEN 2.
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
