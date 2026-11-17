//! A creature's immortal flag.

use crate::world::state::object::ObjectType;

/// A creature's Health "don't regenerate" flag (the property's +0x74), which `SetPlot` sets: the
/// key in its state, read by properties.rs's regeneration.
pub(crate) const HEALTH_NO_REGEN: &str = "health_no_regen";

/// A creature's Health minimum (the property's +0x78), 1 while `Engine_SetImmortal` has made it
/// immortal: the key in its state, read by properties.rs's clamp of the current.
pub(crate) const HEALTH_MINIMUM: &str = "health_minimum";

/// `IsImmortal` (219, main-vtable slot +0x168, objects.md): the immortal int as stored (+0x2C0)
/// for an object not a creature, so 5 set gives 5; for a creature (0x006A3750) 1 when it is
/// non-zero or the command it is doing (`GetCurrentCommandType` 0x0073C600: the one under way, a queued one not
/// counted) is a deathblow (COMMAND_TYPE_DEATHBLOW, 38), else
/// 0. No object, an area, the module or the party: 0.
pub(crate) fn is_immortal(world: &crate::world::World, o: u32) -> i32 {
    let Some(x) = world.object(o) else { return 0 };
    let stored = x.state.get("immortal").copied().unwrap_or(0);
    if x.kind != ObjectType::Creature {
        return stored;
    }
    let deathblow = crate::game::commands::current_command_type(world, o) == crate::game::commands::DEATHBLOW;
    i32::from(stored != 0 || deathblow)
}

/// `Engine_SetImmortal` (220, slot +0x16C, objects.md): the int stored as given (+0x2C0). A
/// creature's (0x006AD130) also sets its Health's minimum to 1 for a non-zero int, 0 for zero
/// (Health's slot 12, 0x0079C490), so any later set of its current health stays at 1 or more
/// (properties.rs). Nothing for no object, an area, the module or the party. The death effect
/// calls it with 0 on an immortal creature before it is prepared (effects.rs).
pub fn set_immortal(world: &mut crate::world::World, o: u32, v: i32) {
    let Some(x) = world.object_mut(o) else { return };
    x.state.insert("immortal", v);
    if x.kind == ObjectType::Creature {
        x.state.insert(HEALTH_MINIMUM, i32::from(v != 0));
    }
}

/// A saved object's immortal flag (SavegameObjectImmortal 16220) as the save load puts it back: `CCObject::LoadFromStruct`
/// (0x00698ED0) stores the byte alone (+0x2BC), as the template's is (area.rs), not `set_immortal`'s property write. So a
/// follower the save has immortal keeps Health's minimum at 0, as seen in the original (`SetCreatureProperty` health 0
/// took it to 0, dead with no death effect), where after `Engine_SetImmortal(1)` the same write stopped at 1.
pub fn restore_immortal(world: &mut crate::world::World, o: u32, v: i32) {
    if let Some(x) = world.object_mut(o) {
        x.state.insert("immortal", v);
    }
}

#[cfg(test)]
mod tests {
    use crate::game::combat::tests::call;
    use crate::math::Vec3;
    use crate::scripting::commands::names::ENGINE_SET_IMMORTAL;
    use crate::scripting::commands::names::IS_IMMORTAL;
    use crate::scripting::commands::names::SET_CREATURE_PROPERTY;
    use crate::scripting::value::Value;
    use crate::scripting::value::Value::Int as I;
    use crate::scripting::value::Value::Object as O;
    use crate::world::World;
    use crate::world::creature::tests_support::command;
    use crate::world::creature::tests_support::health_thirty_of_fifty;
    use crate::world::creature::tests_support::set_health_current;
    use crate::world::state::object::ObjectType;

    /// IsImmortal (0x00659BE0, slot +0x168 at 0x00659C20) on an object not a creature answers the immortal int as stored:
    /// 0 never set, then whatever Engine_SetImmortal gave, not cut to 0 or 1, and a deathblow has no part in it.
    #[test]
    fn is_immortal_0x00659be0_an_object_answers_its_stored_int() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        for kind in [ObjectType::Placeable, ObjectType::Item, ObjectType::Trigger] {
            let o = w.add(kind, "o", "o", area, Vec3::ZERO);
            assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(o)]), [I(0)]);
            for v in [5, -3, 1, 0] {
                call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(o), I(v)]);
                assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(o)]), [I(v)], "{v}");
            }
        }
    }

    /// IsImmortal (0x00659BED, 0x00659C14): an id naming no object pushes 0: one never made, one destroyed after being set
    /// immortal, the invalid id.
    #[test]
    fn is_immortal_0x00659be0_is_0_for_an_id_naming_nothing() {
        let mut w = World::default();
        let c = creature_immortal(&mut w, 1);
        let gone = creature_immortal(&mut w, 1);
        w.destroy(gone);
        for o in [gone, gone + 100, crate::scripting::value::OBJECT_INVALID] {
            assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(o)]), [I(0)], "{o}");
        }
    }

    /// IsImmortal finds its object with `GetObjectById` (0x005D5BE0), null for the module, an area and the party: each pushes
    /// 0 even with an immortal int in its state.
    #[test]
    fn is_immortal_0x00659be0_is_0_for_the_module_an_area_or_the_party() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let party = w.add(ObjectType::Party, "party", "party", w.module(), Vec3::ZERO);
        for o in [w.module(), area, party] {
            w.get_mut(o).unwrap().state.insert("immortal", 5);
            assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(o)]), [I(0)], "{o}");
        }
    }

    /// IsImmortal reads what Engine_SetImmortal last stored (+0x2C0): a creature set immortal and then set to 0 again, with
    /// no deathblow, answers 0; set again, 1.
    #[test]
    fn is_immortal_0x00659be0_follows_the_last_set() {
        let mut w = World::default();
        let c = creature_immortal(&mut w, 7);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(1)]);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(0)]);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(-1)]);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(1)]);
    }

    /// A creature in an area, its immortal int set to `immortal` by Engine_SetImmortal.
    fn creature_immortal(w: &mut World, immortal: i32) -> u32 {
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        call(w, c, ENGINE_SET_IMMORTAL, &[O(c), I(immortal)]);
        c
    }

    /// `CCCreature::ForScript_Engine_SetImmortal` (0x006AD130): the int is stored as given (+0x2C0, 0x006AD136). A placeable's
    /// IsImmortal reads back exactly that value; a creature's answers 1 for any non-zero value and 0 for zero.
    #[test]
    fn engine_set_immortal_0x006ad130_stores_the_int_as_given() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        for v in [5, -3, 1, 0] {
            crate::world::creature::immortal::set_immortal(&mut w, p, v);
            assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(p)]), [I(v)], "{v}");
            crate::world::creature::immortal::set_immortal(&mut w, c, v);
            assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(i32::from(v != 0))], "{v}");
        }
    }

    /// `CCCreature::ForScript_Engine_SetImmortal` (0x006AD130): a non-zero int pushes 1.0 (FLD1 at 0x006AD13E) to Health's
    /// slot +0x30 (`SetMinimumCurrent` 0x0079C490, +0x78), so a later set of its current below 1, zero or negative, leaves it
    /// at 1 (`CreaturePropertyDepletable::SetCurrent` 0x0079C8D0 clamps to the minimum). Any non-zero int counts, not only 1.
    #[test]
    fn engine_set_immortal_0x006ad130_non_zero_keeps_health_at_one_or_more() {
        for v in [1, 7, -1] {
            let mut w = World::default();
            let c = health_thirty_of_fifty(&mut w);
            call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(v)]);
            assert_eq!(set_health_current(&mut w, c, 0.0), 1.0, "{v}");
            assert_eq!(set_health_current(&mut w, c, -20.0), 1.0, "{v}");
            assert_eq!(set_health_current(&mut w, c, 12.0), 12.0, "{v}");
            assert_eq!(w.health_of(c), 12, "{v}");
        }
    }

    /// `CCCreature::ForScript_Engine_SetImmortal` (0x006AD130): a zero int pushes 0.0 (FLDZ at 0x006AD142) as Health's minimum,
    /// so a creature made immortal and then not immortal again goes down to 0 on a later set.
    #[test]
    fn engine_set_immortal_0x006ad130_zero_puts_health_minimum_back_to_zero() {
        let mut w = World::default();
        let c = health_thirty_of_fifty(&mut w);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(1)]);
        assert_eq!(set_health_current(&mut w, c, -5.0), 1.0);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(0)]);
        assert_eq!(set_health_current(&mut w, c, -5.0), 0.0);
        assert_eq!(w.health_of(c), 0);
    }

    /// `CCCreature::ForScript_Engine_SetImmortal` (0x006AD130): `SetMinimumCurrent` (0x0079C490) only stores the minimum
    /// (FSTP [ECX+0x78]); nothing re-clamps the current, so it stays as it was until a later set brings it within the minimum.
    #[test]
    fn engine_set_immortal_0x006ad130_leaves_the_current_health_as_it_is() {
        let mut w = World::default();
        let c = health_thirty_of_fifty(&mut w);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(1)]);
        assert_eq!(
            crate::world::properties::property_current(&w, c, crate::game::combat::HEALTH),
            30.0
        );
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(0)]);
        assert_eq!(
            crate::world::properties::property_current(&w, c, crate::game::combat::HEALTH),
            30.0
        );
        assert_eq!(w.health_of(c), 30);
    }

    /// Health's minimum (+0x78) is 0 until `CCCreature::ForScript_Engine_SetImmortal` (0x006AD130) sets it: a creature never
    /// made immortal goes down to 0, not below, on a set of a negative current.
    #[test]
    fn engine_set_immortal_0x006ad130_never_called_leaves_the_minimum_zero() {
        let mut w = World::default();
        let c = health_thirty_of_fifty(&mut w);
        assert_eq!(set_health_current(&mut w, c, -8.0), 0.0);
        assert_eq!(w.health_of(c), 0);
    }

    /// `CCCreature::IsImmortal` (0x006A3750): a non-zero immortal int (+0x2C0, 0x006A375E) makes a creature immortal,
    /// answered 1 (0x006A376F), not the stored value, whatever its list holds: empty, another command under way or queued.
    #[test]
    fn is_immortal_a_creature_set_immortal_answers_one_whatever_its_commands() {
        let mut w = World::default();
        let c = creature_immortal(&mut w, 5);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(1)]);
        w.get_mut(c)
            .unwrap()
            .commands
            .push_back(command(crate::game::commands::WAIT));
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(1)]);
        w.get_mut(c).unwrap().current = Some(command(crate::game::commands::ATTACK));
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(1)]);
    }

    /// `CCCreature::IsImmortal` (0x006A3750): a creature with immortal 0 whose command under way is a deathblow
    /// (COMMAND_TYPE_DEATHBLOW, 0x006A3758) is immortal.
    #[test]
    fn is_immortal_a_creature_in_a_deathblow_is_immortal() {
        let mut w = World::default();
        let c = creature_immortal(&mut w, 0);
        w.get_mut(c).unwrap().current = Some(command(crate::game::commands::DEATHBLOW));
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(1)]);
    }

    /// `CCCreature::IsImmortal` (0x006A3750) reads `GetCurrentCommandType` (0x0073C600), the command under way alone (the
    /// `CurrentActionQueue`'s first word, +0x2DC): with no command begun, a deathblow queued next leaves an immortal-0
    /// creature mortal.
    #[test]
    fn is_immortal_a_deathblow_queued_next_does_not_count() {
        let mut w = World::default();
        let c = creature_immortal(&mut w, 0);
        w.get_mut(c)
            .unwrap()
            .commands
            .push_back(command(crate::game::commands::DEATHBLOW));
        w.get_mut(c)
            .unwrap()
            .commands
            .push_back(command(crate::game::commands::WAIT));
        assert!(w.get(c).unwrap().current.is_none());
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
    }

    /// `CCCreature::IsImmortal` (0x006A3750): immortal 0 and a head command that is no deathblow, or an empty list
    /// (`GetCurrentCommandType` 0 at 0x0073C611), answer 0 (0x006A376C).
    #[test]
    fn is_immortal_a_mortal_creature_without_a_deathblow_answers_zero() {
        let mut w = World::default();
        let c = creature_immortal(&mut w, 0);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
        w.get_mut(c)
            .unwrap()
            .commands
            .push_back(command(crate::game::commands::WAIT));
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
        w.get_mut(c).unwrap().current = Some(command(crate::game::commands::ATTACK));
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
    }

    /// `CCCreature::IsImmortal` (0x006A3750): only the head of the list counts, so a deathblow queued behind a command
    /// under way, or behind another queued one, leaves an immortal-0 creature mortal.
    #[test]
    fn is_immortal_a_deathblow_behind_the_head_does_not_count() {
        let mut w = World::default();
        let c = creature_immortal(&mut w, 0);
        w.get_mut(c)
            .unwrap()
            .commands
            .push_back(command(crate::game::commands::WAIT));
        w.get_mut(c)
            .unwrap()
            .commands
            .push_back(command(crate::game::commands::DEATHBLOW));
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
        w.get_mut(c).unwrap().commands.pop_front();
        w.get_mut(c).unwrap().current = Some(command(crate::game::commands::ATTACK));
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
    }

    /// A save's immortal flag is put back without Health's minimum (seen in the original): a health set to 0 stays 0,
    /// where after `Engine_SetImmortal(1)` it stops at 1.
    #[test]
    fn a_restored_immortal_keeps_no_health_minimum() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        super::restore_immortal(&mut w, c, 1);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(1)]);
        call(
            &mut w,
            c,
            SET_CREATURE_PROPERTY,
            &[O(c), I(crate::game::combat::HEALTH), Value::Float(0.0), I(3)],
        );
        assert_eq!(crate::world::properties::health_of(&w, c), 0);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(1)]);
        call(
            &mut w,
            c,
            SET_CREATURE_PROPERTY,
            &[O(c), I(crate::game::combat::HEALTH), Value::Float(0.0), I(3)],
        );
        assert_eq!(crate::world::properties::health_of(&w, c), 1);
    }
}
