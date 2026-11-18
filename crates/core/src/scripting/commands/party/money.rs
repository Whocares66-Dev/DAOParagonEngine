//! The money script commands' handlers (GetCreatureMoney, SetCreatureMoney, AddCreatureMoney), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::party::membership::in_party;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;

impl Functions<'_> {
    // Money, a creature's alone, in copper: a member of the party pool's is the party's purse,
    // shared (the exe replaces its inventory with the party's when it joins the pool, its
    // money moved in: DAOLib dev/script_commands/inventory.md), kept on the party object;
    // SetFollowerState moves a joining creature's own money in. The notice (bNotify) is
    // the interface's.
    pub(crate) fn get_creature_money(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetCreatureMoney (0x0066A980): 0 for anything not a creature.
        let o = m.pop_object()?;
        let v = if crate::game::items::purse::purse(self.game.world, o).is_some() {
            self.game.world.money(o)
        } else {
            0
        };
        m.push(Value::Int(v));
        Ok(())
    }

    pub(crate) fn set_creature_money(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetCreatureMoney (0x0066AA00 = SETGOLD): the total as given, no clamp (a negative one is
        // kept); nothing for anything not a creature. A member of the active party, bNotify set and the total
        // changed: `Notifications::AddMoney(new - old)` (0x0066AB16).
        let coppers = m.pop_int()?;
        let o = m.pop_object()?;
        let notify = m.pop_int()? != 0;
        if crate::game::items::purse::purse(self.game.world, o).is_some() {
            let old = self.game.world.money(o);
            self.game.world.set_money(o, coppers);
            if notify && coppers != old && in_party(self.game.world, o) {
                let change = coppers.wrapping_sub(old);
                self.game
                    .world
                    .interface
                    .alert_requests
                    .push(crate::gui::AlertRequest::Money(change));
            }
        }
        Ok(())
    }

    // AddCreatureMoney 0x0066AB30: handler (DAOLib dev/script_commands)
    pub(crate) fn add_creature_money(&mut self, m: &mut Machine) -> Result<(), String> {
        // AddCreatureMoney (0x0066AB30 = ADDGOLD): `Money::Add` (0x007C9FE0) adds the amount to the total with no
        // clamp (a debit may take the purse below 0). A member of the active party, bNotify set and the amount
        // not 0: `Notifications::AddMoney(amount)` (0x0066AC04).
        let coppers = m.pop_int()?;
        let o = m.pop_object()?;
        let notify = m.pop_int()? != 0;
        if crate::game::items::purse::purse(self.game.world, o).is_some() {
            self.game.world.purse_add(o, coppers);
            if notify && coppers != 0 && in_party(self.game.world, o) {
                self.game
                    .world
                    .interface
                    .alert_requests
                    .push(crate::gui::AlertRequest::Money(coppers));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {

    use crate::game::combat::tests::call;
    use crate::game::party::membership::ACTIVE;
    use crate::game::party::membership::AVAILABLE;
    use crate::game::party::membership::set_follower_state;
    use crate::gui::interface_queues::take_alert_requests;
    use crate::math::Vec3;
    use crate::scripting::commands::names::{
        ADD_CREATURE_MONEY, GET_CREATURE_MONEY, SET_CREATURE_MONEY, SET_FOLLOWER_STATE,
    };
    use crate::scripting::value::Value::Int as I;
    use crate::scripting::value::Value::Object as O;
    use crate::scripting::value::{OBJECT_INVALID, Value};
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    #[test]
    fn money() {
        let mut w = World::default();
        let hero = w.hero();
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(150), O(hero), I(1)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(-50), O(hero), I(1)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(100)]);
        // Money::Add (0x007C9FE0) does not clamp: a debit may take the purse below 0. No notice with bNotify 0.
        let _ = take_alert_requests(&mut w);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(-500), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(-400)]);
        assert!(take_alert_requests(&mut w).is_empty());
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(7), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(7)]);
        // SetCreatureMoney does not clamp (inventory.md, 0x0066AA00).
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(-5), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(-5)]);
        // The party pool's purse is one; a creature outside it has its own; a placeable none.
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(40), O(f), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(40)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(3), O(stranger), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(stranger)]), [I(3)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(f)]), [I(40)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(9), O(chest), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(chest)]), [I(0)]);
        // Joining the pool, a creature's own money goes into the party's purse.
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(stranger), I(ACTIVE)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(43)]);
        // Changing state within the pool moves nothing more.
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(stranger), I(AVAILABLE)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(stranger)]), [I(43)]);
    }

    /// GETGOLD (0x0066A980) on a creature outside the pool: its own purse (+0xBF0 -> +0x28 -> +0x90) as stored, pushed at
    /// 0x0066A9E1, a negative total too.
    #[test]
    fn getgold_0x0066a980_pushes_a_creatures_own_purse() {
        let mut w = World::default();
        let hero = w.hero();
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(stranger)]), [I(0)]);
        for coppers in [12, -7, i32::MAX] {
            w.set_money(stranger, coppers);
            assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(stranger)]), [I(coppers)]);
        }
    }

    /// 0x0066A980 on a member of the party pool: its inventory (+0x28) is the party's, so the hero and every pool member,
    /// active or parked, answer the one shared total; a creature outside the pool keeps its own.
    #[test]
    fn getgold_0x0066a980_a_pool_member_pushes_the_partys_purse() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        set_follower_state(&mut w, f, ACTIVE);
        set_follower_state(&mut w, g, AVAILABLE);
        w.set_money(stranger, 3);
        w.set_money(hero, 75);
        for o in [hero, f, g] {
            assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(o)]), [I(75)]);
        }
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(stranger)]), [I(3)]);
    }

    /// 0x0066A980 on what is no creature: `GetCreatureById` (0x005D58C0) finds none, the JZ at 0x0066A9B4 skips the reads,
    /// and the 0 in ESI (0x0066A98D) is pushed, though a placeable holds money of its own.
    #[test]
    fn getgold_0x0066a980_pushes_0_for_what_is_not_a_creature() {
        let mut w = World::default();
        let hero = w.hero();
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        w.set_money(chest, 9);
        assert_eq!(w.money(chest), 9);
        let module = w.module();
        for o in [chest, module, OBJECT_INVALID, 9999] {
            assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(o)]), [I(0)]);
        }
    }

    /// 0x0066A980 pops one object (0x0066A98F) and pushes one int (0x0066A9E1): a value beneath its argument stays, under
    /// the answer, for a creature and for anything else.
    #[test]
    fn getgold_0x0066a980_pops_one_object_and_pushes_one_int() {
        let run = |w: &mut World, hero: u32, cells: &[Value]| {
            let mut ops: Vec<crate::scripting::machine::Op> = cells
                .iter()
                .rev()
                .cloned()
                .map(crate::scripting::machine::Op::Const)
                .collect();
            ops.push(crate::scripting::machine::Op::Action {
                command: GET_CREATURE_MONEY,
                args: 1,
            });
            ops.push(crate::scripting::machine::Op::Retn);
            let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
            let mut machine = crate::scripting::machine::Machine::default();
            machine.caller = hero;
            let result = machine.run(&script, &mut crate::scripting::delivery::functions(w));
            (result, machine.stack().to_vec())
        };
        let mut w = World::default();
        let hero = w.hero();
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        w.set_money(hero, 40);
        let (result, stack) = run(&mut w, hero, &[O(hero), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5), I(40)]);
        let (result, stack) = run(&mut w, hero, &[O(chest), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5), I(0)]);
    }

    /// 0x0066A980 only reads the attribute (`SmartData::Attribute::Get` 0x0053CC40): the total, the attribute's changed
    /// mark and the notices are as they were.
    #[test]
    fn getgold_0x0066a980_changes_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        w.set_money(hero, 40);
        w.party_state.money_changed.clear();
        let _ = take_alert_requests(&mut w);
        for _ in 0..2 {
            assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(40)]);
        }
        assert_eq!(w.money(hero), 40);
        assert!(w.party_state.money_changed.is_empty());
        assert!(take_alert_requests(&mut w).is_empty());
    }

    /// SETGOLD (0x0066AA00): `Money::Subtract(old)` then `Money::Add(new)` (0x0066AAB0, 0x0066AACD) leave the total
    /// exactly the amount given, with no clamp, whatever it held before.
    #[test]
    fn setgold_0x0066aa00_sets_the_total_as_given() {
        let mut w = World::default();
        let hero = w.hero();
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(250), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(250)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(-30), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(-30)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(0), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(0)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(i32::MAX), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(i32::MAX)]);
    }

    /// SETGOLD (0x0066AA00): a party pool member's inventory (+0xBF0) is the party's, so setting a member's money sets
    /// the purse the hero and every member read, an active member's or one at camp.
    #[test]
    fn setgold_0x0066aa00_on_a_pool_member_sets_the_party_purse() {
        let mut w = World::default();
        let hero = w.hero();
        let active = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let camp = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(active), I(ACTIVE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(camp), I(AVAILABLE)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(60), O(active), I(0)]);
        for o in [hero, active, camp] {
            assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(o)]), [I(60)]);
        }
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(15), O(camp), I(0)]);
        for o in [hero, active, camp] {
            assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(o)]), [I(15)]);
        }
    }

    /// SETGOLD (0x0066AA00): a creature outside the pool has an inventory, and money, of its own; setting it leaves the
    /// party's purse as it was.
    #[test]
    fn setgold_0x0066aa00_on_a_stranger_leaves_the_party_purse() {
        let mut w = World::default();
        let hero = w.hero();
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(80), O(hero), I(0)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(5), O(stranger), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(stranger)]), [I(5)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(80)]);
    }

    /// SETGOLD (0x0066AA00): `GetCreatureById` (0x005D58C0) finds no creature for a placeable or OBJECT_INVALID, and
    /// the JZ at 0x0066AA6E skips everything: no purse changes and no notice, bNotify set or not.
    #[test]
    fn setgold_0x0066aa00_on_a_non_creature_does_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(20), O(hero), I(0)]);
        let _ = take_alert_requests(&mut w);
        for o in [chest, OBJECT_INVALID] {
            assert!(call(&mut w, hero, SET_CREATURE_MONEY, &[I(99), O(o), I(1)]).is_empty());
            assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(o)]), [I(0)]);
        }
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(20)]);
        assert!(take_alert_requests(&mut w).is_empty());
    }

    /// SETGOLD (0x0066AA00): for an active party member with bNotify set and a changed total, one
    /// `Notifications::AddMoney(new - old)` (0x0066AB09 to 0x0066AB16): a fall is a negative change.
    #[test]
    fn setgold_0x0066aa00_notifies_the_change_for_an_active_member() {
        use crate::gui::AlertRequest::Money;
        let mut w = World::default();
        let hero = w.hero();
        let member = w.add(ObjectType::Creature, "m", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(member), I(ACTIVE)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(100), O(hero), I(0)]);
        let _ = take_alert_requests(&mut w);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(130), O(hero), I(1)]);
        assert_eq!(take_alert_requests(&mut w), [Money(30)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(40), O(member), I(1)]);
        assert_eq!(take_alert_requests(&mut w), [Money(-90)]);
    }

    /// SETGOLD (0x0066AA00): no notice with bNotify 0 (0x0066AAF6), with the total unchanged (0x0066AAFC), or for a
    /// creature `IsInParty` (0x00631830 at 0x0066AAE8) does not answer for: a stranger, or a pool member at camp; the
    /// money is still set.
    #[test]
    fn setgold_0x0066aa00_gives_no_notice_without_notify_change_or_active_member() {
        let mut w = World::default();
        let hero = w.hero();
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        let camp = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(camp), I(AVAILABLE)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(50), O(hero), I(0)]);
        let _ = take_alert_requests(&mut w);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(70), O(hero), I(0)]);
        assert!(take_alert_requests(&mut w).is_empty());
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(70)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(70), O(hero), I(1)]);
        assert!(take_alert_requests(&mut w).is_empty());
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(9), O(stranger), I(1)]);
        assert!(take_alert_requests(&mut w).is_empty());
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(stranger)]), [I(9)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(12), O(camp), I(1)]);
        assert!(take_alert_requests(&mut w).is_empty());
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(12)]);
    }

    /// SETGOLD (0x0066AA00): the notice's change is a 32-bit `SUB EDX,EBX` (0x0066AB0D): from i32::MIN to i32::MAX it
    /// wraps to -1.
    #[test]
    fn setgold_0x0066aa00_change_wraps_in_32_bits() {
        use crate::gui::AlertRequest::Money;
        let mut w = World::default();
        let hero = w.hero();
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(i32::MIN), O(hero), I(0)]);
        let _ = take_alert_requests(&mut w);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(i32::MAX), O(hero), I(1)]);
        assert_eq!(take_alert_requests(&mut w), [Money(-1)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(i32::MAX)]);
    }

    /// ADDGOLD (0x0066AB30): `Money::Add` (0x007C9FE0 at 0x0066ABBC) adds the amount to the total with no clamp: a debit
    /// takes the purse below 0.
    #[test]
    fn addgold_0x0066ab30_adds_with_no_clamp() {
        let mut w = World::default();
        let hero = w.hero();
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(30), O(hero), I(0)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(25), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(55)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(-80), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(-25)]);
    }

    /// ADDGOLD (0x0066AB30): `Money::Add`'s sum is a 32-bit ADD (0x007C9FF8): i32::MAX plus 1 is i32::MIN.
    #[test]
    fn addgold_0x0066ab30_sum_wraps_in_32_bits() {
        let mut w = World::default();
        let hero = w.hero();
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(i32::MAX), O(hero), I(0)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(1), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(i32::MIN)]);
    }

    /// ADDGOLD (0x0066AB30): a pool member's inventory (+0xBF0) is the party's: an add to an active member or one at
    /// camp raises the one purse every member and the hero read.
    #[test]
    fn addgold_0x0066ab30_on_a_pool_member_adds_to_the_party_purse() {
        let mut w = World::default();
        let hero = w.hero();
        let active = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let camp = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(active), I(ACTIVE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(camp), I(AVAILABLE)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(10), O(hero), I(0)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(5), O(active), I(0)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(7), O(camp), I(0)]);
        for o in [hero, active, camp] {
            assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(o)]), [I(22)]);
        }
    }

    /// ADDGOLD (0x0066AB30): a creature outside the pool has a purse of its own; an add to it leaves the party's.
    #[test]
    fn addgold_0x0066ab30_on_a_stranger_leaves_the_party_purse() {
        let mut w = World::default();
        let hero = w.hero();
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(40), O(hero), I(0)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(6), O(stranger), I(0)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(4), O(stranger), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(stranger)]), [I(10)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(40)]);
    }

    /// ADDGOLD (0x0066AB30): `GetCreatureById` (0x005D58C0) finds no creature for a placeable or OBJECT_INVALID; the
    /// JZ at 0x0066AB9E skips the add and the notice.
    #[test]
    fn addgold_0x0066ab30_on_a_non_creature_does_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(20), O(hero), I(0)]);
        let _ = take_alert_requests(&mut w);
        for o in [chest, OBJECT_INVALID] {
            assert!(call(&mut w, hero, ADD_CREATURE_MONEY, &[I(9), O(o), I(1)]).is_empty());
            assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(o)]), [I(0)]);
        }
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(20)]);
        assert!(take_alert_requests(&mut w).is_empty());
    }

    /// ADDGOLD (0x0066AB30): an active member, bNotify set and an amount not 0: one `Notifications::AddMoney(amount)`
    /// (0x0066ABF9 to 0x0066AC04), the amount as given, a debit's negative; not the change of the total.
    #[test]
    fn addgold_0x0066ab30_notifies_the_amount_for_an_active_member() {
        use crate::gui::AlertRequest::Money;
        let mut w = World::default();
        let hero = w.hero();
        let member = w.add(ObjectType::Creature, "m", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(member), I(ACTIVE)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(100), O(hero), I(0)]);
        let _ = take_alert_requests(&mut w);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(12), O(hero), I(1)]);
        assert_eq!(take_alert_requests(&mut w), [Money(12)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(-30), O(member), I(1)]);
        assert_eq!(take_alert_requests(&mut w), [Money(-30)]);
        // From i32::MAX the total wraps, the notice is still the amount.
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(i32::MAX), O(hero), I(0)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(2), O(hero), I(1)]);
        assert_eq!(take_alert_requests(&mut w), [Money(2)]);
    }

    /// ADDGOLD (0x0066AB30): no notice with bNotify 0 (0x0066ABE5), an amount of 0 (0x0066ABEC), or a creature
    /// `IsInParty` (0x00631830, the JZ at 0x0066ABDE) does not answer for: a stranger, a pool member at camp. The money
    /// is still added.
    #[test]
    fn addgold_0x0066ab30_gives_no_notice_without_notify_amount_or_active_member() {
        let mut w = World::default();
        let hero = w.hero();
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        let camp = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(camp), I(AVAILABLE)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(50), O(hero), I(0)]);
        let _ = take_alert_requests(&mut w);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(5), O(hero), I(0)]);
        assert!(take_alert_requests(&mut w).is_empty());
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(55)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(0), O(hero), I(1)]);
        assert!(take_alert_requests(&mut w).is_empty());
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(3), O(stranger), I(1)]);
        assert!(take_alert_requests(&mut w).is_empty());
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(stranger)]), [I(3)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(4), O(camp), I(1)]);
        assert!(take_alert_requests(&mut w).is_empty());
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(59)]);
    }

    /// ADDGOLD (0x0066AB30) pops the amount (0x0066AB4D), the object (0x0066AB6C), then bNotify (0x0066AB80).
    #[test]
    fn addgold_0x0066ab30_pops_amount_object_then_notify() {
        use crate::gui::AlertRequest::Money;
        let mut w = World::default();
        let hero = w.hero();
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(0), O(hero), I(0)]);
        let _ = take_alert_requests(&mut w);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(8), O(hero), I(1)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(8)]);
        assert_eq!(take_alert_requests(&mut w), [Money(8)]);
    }

    /// SETGOLD (0x0066AA00) pops the amount (0x0066AA1D), the object (0x0066AA3C), then bNotify (0x0066AA50).
    #[test]
    fn setgold_0x0066aa00_pops_amount_object_then_notify() {
        use crate::gui::AlertRequest::Money;
        let mut w = World::default();
        let hero = w.hero();
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(0), O(hero), I(0)]);
        let _ = take_alert_requests(&mut w);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(7), O(hero), I(1)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(7)]);
        assert_eq!(take_alert_requests(&mut w), [Money(7)]);
    }
}
