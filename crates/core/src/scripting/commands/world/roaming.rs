//! The script commands' handlers of a creature's roaming (its radius and location) and RandomFloat, each a slot of the exe's `CVirtualMachineCommands` table.

use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    // RandomFloat 0x0064EB20 (random.rs unit: MSVC rand on its own state, 0 to 1 inclusive).
    pub(crate) fn random_float(&mut self, m: &mut Machine) -> Result<(), String> {
        let n = self.random_unit();
        m.push(Value::Float(n));
        Ok(())
    }

    // SetRoamRadius 0x00666AB0: handler (DAOLib dev/script_commands)
    pub(crate) fn set_roam_radius(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let r = m.pop_float()?;
        // The object is found by `GetCreatureById` (CALL 0x005D58C0 at 0x00666AEF): anything not a creature is none
        // and nothing is written (`JZ` at 0x00666AF6); a creature's +0xCE0 takes the float as given (0x00666AFC).
        if let Some(o) = self.game.world.get_mut(o).filter(|c| c.kind == ObjectType::Creature) {
            o.roam_radius = r;
        }
        Ok(())
    }

    // SetRoamLocation 0x00666A10: handler (DAOLib dev/script_commands)
    pub(crate) fn set_roam_location(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let l = crate::game::commands::script_commands::pop_location(self.game.world, m)?;
        // The object is found by `GetCreatureById` (CALL 0x005D58C0 at 0x00666A5B): anything not a creature is none
        // and nothing is written (`JZ` at 0x00666A62). Only the position is read back (+0xCD0, `MOVAPS` at 0x00666A81).
        if let Some(o) = self.game.world.get_mut(o).filter(|c| c.kind == ObjectType::Creature) {
            o.roam = Some(l);
        }
        Ok(())
    }

    // GetRoamLocation 0x006668D0: handler (DAOLib dev/script_commands)
    pub(crate) fn get_roam_location(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        // 0x0066696F: a creature found gives its roam position (+0xCD0, zero until set: the creature's
        // memory is zeroed when it is made), its own area (+0x254) and the zero orientation; none found keeps the
        // constructor's default (the CALL to 0x007ABD00 at 0x00666916, area -1), pushed as it is. The object is found
        // by `GetCreatureById` (CALL 0x005D58C0 at 0x00666960): anything not a creature is none (`JZ` at 0x00666967).
        let l = self
            .game
            .world
            .get(o)
            .filter(|c| c.kind == ObjectType::Creature)
            .map_or_else(crate::game::commands::Location::empty, |c| {
                crate::game::commands::Location {
                    area: c.area,
                    position: c.roam.map_or(Vec3::ZERO, |r| r.position),
                    ..crate::game::commands::Location::empty() // the constructor's CALL at 0x00666916
                }
            });
        let v = crate::game::commands::script_commands::keep_location(self.game.world, l);
        m.push(v);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::game::combat::tests::call;
    use crate::math::Vec3;
    use crate::scripting::commands::world::creature_tests_support::tests::{get_roam_location, place, roaming_world};
    use crate::scripting::value::Value;
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// GetRoamLocation (0x006668D0) pops one object (0x00666934) and pushes one location (`StackPushEngineStructure` type 1,
    /// 0x006669B8), leaving the stack under it.
    #[test]
    fn getroamlocation_0x006668d0_pops_one_object_and_pushes_one_location() {
        let (mut w, _, _, c) = roaming_world();
        let hero = w.hero();
        let stack = crate::test_support::call_counted(
            &mut w,
            hero,
            crate::scripting::commands::names::GET_ROAM_LOCATION,
            &[O(c), I(77)],
            1,
        );
        assert_eq!(stack.len(), 2);
        assert_eq!(stack[0], I(77));
        assert!(matches!(
            stack[1],
            Value::Engine(crate::scripting::value::Engine {
                kind: crate::game::commands::LOCATION,
                ..
            })
        ));
    }

    /// GetRoamLocation (0x006668D0) after SetRoamLocation (0x00666A10): the position a script set comes back, in the
    /// creature's own area and with no orientation.
    #[test]
    fn getroamlocation_0x006668d0_reads_what_setroamlocation_wrote() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let id = w.keep(crate::world::state::engine_structures::EngineData::Location(
            crate::game::commands::Location {
                area: elsewhere,
                position: Vec3::new(6.0, 2.0, 1.0),
                ..crate::game::commands::Location::default()
            }
            .with_vector(Vec3::new(1.0, 0.0, 0.0)),
        ));
        let place = Value::Engine(crate::scripting::value::Engine {
            kind: crate::game::commands::LOCATION,
            id,
        });
        let hero = w.hero();
        call(
            &mut w,
            hero,
            crate::scripting::commands::names::SET_ROAM_LOCATION,
            &[O(c), place],
        );
        let l = get_roam_location(&mut w, c);
        assert_eq!(
            (l.area, l.position, l.orientation),
            (area, Vec3::new(6.0, 2.0, 1.0), Some(Vec3::ZERO))
        );
    }

    /// SetRoamLocation (0x00666A10) pops the object (0x00666A25) and then the location (`StackPopEngineStructure` type 1,
    /// 0x00666A47), pushes nothing and leaves what is under them; the roam goes on the creature named, not the caller.
    #[test]
    fn setroamlocation_0x00666a10_pops_object_then_location_and_pushes_nothing() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let hero = w.hero();
        let d = w.add(ObjectType::Creature, "d", "d", area, Vec3::ZERO);
        let l = place(&mut w, area, Vec3::new(2.0, 2.0, 0.0));
        let stack = crate::test_support::call_counted(
            &mut w,
            hero,
            crate::scripting::commands::names::SET_ROAM_LOCATION,
            &[O(d), l, I(77)],
            2,
        );
        assert_eq!(stack, [I(77)]);
        assert_eq!(
            w.get(d).unwrap().roam.map(|r| r.position),
            Some(Vec3::new(2.0, 2.0, 0.0))
        );
        assert!(w.get(hero).unwrap().roam.is_none());
    }

    /// SetRoamRadius (0x00666AB0) pops the object (0x00666ABD) and then the float (`StackPopFloat` at 0x00666ADC), pushes
    /// nothing and leaves what is under them; the radius goes on the creature named, not the caller.
    #[test]
    fn setroamradius_0x00666ab0_pops_object_then_float_and_pushes_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        let d = w.add(ObjectType::Creature, "d", "d", w.module(), Vec3::ZERO);
        let before = w.get(hero).unwrap().roam_radius;
        let stack = crate::test_support::call_counted(
            &mut w,
            hero,
            crate::scripting::commands::names::SET_ROAM_RADIUS,
            &[O(d), Value::Float(6.0), I(77)],
            2,
        );
        assert_eq!(stack, [I(77)]);
        assert_eq!(w.get(d).unwrap().roam_radius, 6.0);
        assert_eq!(w.get(hero).unwrap().roam_radius, before);
    }
}
