//! The money script commands' handlers (GetCreatureMoney, SetCreatureMoney, AddCreatureMoney), each a slot of the exe's
//! `CVirtualMachineCommands` table.

use crate::game::party::membership::in_party;
use crate::gui::GameMode;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::SET_CREATURE_MONEY;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;

impl Functions<'_> {
    // Money, a creature's alone, in copper: a member of the party pool's is the party's purse,
    // shared (the exe replaces its inventory with the party's when it joins the pool, its
    // money moved in: DAOLib dev/script_commands/inventory.md), kept on the party object;
    // SetFollowerState moves a joining creature's own money in. The notice (bNotify) is
    // the interface's.
    pub(crate) fn get_creature_money(&self, m: &mut Machine) -> Result<(), String> {
        // GetCreatureMoney (0x0066A980): 0 for anything not a creature.
        let o = m.pop_object()?;
        let v = if self.is_creature(o) {
            self.game.world.money(o)
        } else {
            0
        };
        m.push(Value::Int(v));
        Ok(())
    }

    /// The handler of `SET_CREATURE_MONEY | ADD_CREATURE_MONEY`.
    pub(crate) fn set_creature_money(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        // SetCreatureMoney (0x0066AA00 = SETGOLD) and AddCreatureMoney (0x0066AB30 = ADDGOLD): nothing for anything
        // not a creature; for an active party member with bNotify set and non-zero delta, `Notifications::AddMoney`.
        // `AddMoney` (0x00629690) is called inside the command and returns at its head in the loading mode
        // (`GetGameMode() == GM_LOADING`), so the mode asked is the one the command runs in: the notice is raised only
        // outside it, as `ItemsReceived` and the quest and codex notices are, and the host's interface asks no mode
        // when it takes the notice a frame later.
        let coppers = m.pop_int()?;
        let o = m.pop_object()?;
        let notify = m.pop_int()? != 0;
        if self.is_creature(o) {
            let delta = if command == SET_CREATURE_MONEY {
                let old = self.game.world.money(o);
                self.game.world.set_money(o, coppers);
                coppers.wrapping_sub(old)
            } else {
                self.game.world.purse_add(o, coppers);
                coppers
            };
            if notify
                && delta != 0
                && in_party(self.game.world, o)
                && self.game.world.game_mode_controller().mode() != GameMode::Loading
            {
                self.game.world.tell(crate::gui::AlertRequest::Money(delta));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::game::party::membership::{ACTIVE, AVAILABLE, set_follower_state};
    use crate::gui::AlertRequest::Money;
    use crate::gui::interface_queues::take_alert_requests;
    use crate::math::Vec3;
    use crate::scripting::commands::names::{
        ADD_CREATURE_MONEY, GET_CREATURE_MONEY, SET_CREATURE_MONEY, SET_FOLLOWER_STATE,
    };
    use crate::scripting::contract_tests::call_counted;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::test_support::call;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// The party's purse as the hero reads it.
    fn purse(w: &mut World) -> i32 {
        let hero = w.hero();
        money_of(w, hero)
    }

    /// GetCreatureMoney of `o`, the hero running it.
    fn money_of(w: &mut World, o: u32) -> i32 {
        let hero = w.hero();
        match call(w, hero, GET_CREATURE_MONEY, &[O(o)])[..] {
            [I(coppers)] => coppers,
            ref other => panic!("GetCreatureMoney pushed {other:?}"),
        }
    }

    /// SetCreatureMoney or AddCreatureMoney (`command`) of `coppers` on `o`, bNotify `notify`, the hero running it.
    fn give(w: &mut World, command: u16, coppers: i32, o: u32, notify: i32) {
        let hero = w.hero();
        assert!(call(w, hero, command, &[I(coppers), O(o), I(notify)]).is_empty());
    }

    /// A world whose pool holds the hero, an ACTIVE member and a member at camp (AVAILABLE), the purse at `coppers` and
    /// the alerts taken; with a stranger outside the pool: (world, active, camp, stranger).
    fn pool_of_three(coppers: i32) -> (World, u32, u32, u32) {
        let mut w = World::default();
        let active = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let camp = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        set_follower_state(&mut w, active, ACTIVE);
        set_follower_state(&mut w, camp, AVAILABLE);
        let hero = w.hero();
        give(&mut w, SET_CREATURE_MONEY, coppers, hero, 0);
        let _ = take_alert_requests(&mut w);
        (w, active, camp, stranger)
    }

    /// Joining the pool, a creature's own money goes into the party's purse; changing state within the pool moves
    /// nothing more.
    #[test]
    fn joining_the_pool_moves_a_creatures_money_into_the_purse() {
        let (mut w, _, _, stranger) = pool_of_three(40);
        give(&mut w, SET_CREATURE_MONEY, 3, stranger, 0);
        let hero = w.hero();
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(stranger), I(ACTIVE)]);
        assert_eq!(purse(&mut w), 43);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(stranger), I(AVAILABLE)]);
        assert_eq!(money_of(&mut w, stranger), 43);
    }

    /// GETGOLD (0x0066A980) on a creature outside the pool: its own purse (+0xBF0 -> +0x28 -> +0x90) as stored, pushed
    /// at 0x0066A9E1, a negative total too. On a member of the party pool its inventory (+0x28) is the party's, so the
    /// hero and every pool member, active or parked, answer the one shared total.
    #[test]
    fn getgold_0x0066a980_pushes_the_creatures_purse() {
        let (mut w, active, camp, stranger) = pool_of_three(0);
        assert_eq!(money_of(&mut w, stranger), 0);
        for coppers in [12, -7, i32::MAX] {
            w.set_money(stranger, coppers);
            assert_eq!(money_of(&mut w, stranger), coppers);
        }
        let hero = w.hero();
        w.set_money(stranger, 3);
        w.set_money(hero, 75);
        for o in [hero, active, camp] {
            assert_eq!(money_of(&mut w, o), 75);
        }
        assert_eq!(money_of(&mut w, stranger), 3);
    }

    /// 0x0066A980 on what is no creature: `GetCreatureById` (0x005D58C0) finds none, the JZ at 0x0066A9B4 skips the
    /// reads, and the 0 in ESI (0x0066A98D) is pushed, though a placeable holds money of its own.
    #[test]
    fn getgold_0x0066a980_pushes_0_for_what_is_not_a_creature() {
        let mut w = World::default();
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        w.set_money(chest, 9);
        assert_eq!(w.money(chest), 9);
        let module = w.module();
        for o in [chest, module, OBJECT_INVALID, 9999] {
            assert_eq!(money_of(&mut w, o), 0);
        }
    }

    /// 0x0066A980 pops one object (0x0066A98F) and pushes one int (0x0066A9E1): a value beneath its argument stays,
    /// under the answer, for a creature and for anything else.
    #[test]
    fn getgold_0x0066a980_pops_one_object_and_pushes_one_int() {
        let mut w = World::default();
        let hero = w.hero();
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        w.set_money(hero, 40);
        for (o, coppers) in [(hero, 40), (chest, 0)] {
            let ran = call_counted(&mut w, hero, GET_CREATURE_MONEY, 1, &[O(o), I(5)]);
            assert!(ran.ok(), "{:?}", ran.result);
            assert_eq!(ran.stack, [I(5), I(coppers)]);
        }
    }

    /// 0x0066A980 only reads the attribute (`SmartData::Attribute::Get` 0x0053CC40): the total, the attribute's changed
    /// mark and the notices are as they were.
    #[test]
    fn getgold_0x0066a980_changes_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        w.set_money(hero, 40);
        w.party_state_mut().money_changed.clear();
        let _ = take_alert_requests(&mut w);
        for _ in 0..2 {
            assert_eq!(purse(&mut w), 40);
        }
        assert_eq!(w.money(hero), 40);
        assert!(w.party_state().money_changed.is_empty());
        assert!(take_alert_requests(&mut w).is_empty());
    }

    /// SETGOLD (0x0066AA00): `Money::Subtract(old)` then `Money::Add(new)` (0x0066AAB0, 0x0066AACD) leave the total
    /// exactly the amount given, with no clamp, whatever it held before. ADDGOLD (0x0066AB30): `Money::Add` (0x007C9FE0
    /// at 0x0066ABBC) adds the amount to the total with no clamp: a debit takes the purse below 0; its sum is a 32-bit
    /// ADD (0x007C9FF8): i32::MAX plus 1 is i32::MIN.
    #[test]
    fn setgold_0x0066aa00_and_addgold_0x0066ab30_set_and_add_with_no_clamp() {
        let mut w = World::default();
        let hero = w.hero();
        for (command, coppers, total) in [
            (SET_CREATURE_MONEY, 250, 250),
            (SET_CREATURE_MONEY, -30, -30),
            (SET_CREATURE_MONEY, 0, 0),
            (SET_CREATURE_MONEY, i32::MAX, i32::MAX),
            (SET_CREATURE_MONEY, 30, 30),
            (ADD_CREATURE_MONEY, 25, 55),
            (ADD_CREATURE_MONEY, -80, -25),
            (SET_CREATURE_MONEY, i32::MAX, i32::MAX),
            (ADD_CREATURE_MONEY, 1, i32::MIN),
        ] {
            give(&mut w, command, coppers, hero, 0);
            assert_eq!(purse(&mut w), total, "{command} {coppers}");
        }
    }

    /// A party pool member's inventory (+0xBF0) is the party's, so SETGOLD (0x0066AA00) and ADDGOLD (0x0066AB30) on a
    /// member, an active one or one at camp, set or raise the one purse the hero and every member read. A creature
    /// outside the pool has an inventory, and money, of its own; setting or adding to it leaves the party's purse as it
    /// was.
    #[test]
    fn setgold_0x0066aa00_and_addgold_0x0066ab30_on_a_pool_member_change_the_party_purse() {
        let (mut w, active, camp, stranger) = pool_of_three(0);
        let hero = w.hero();
        for (command, coppers, o, total) in [
            (SET_CREATURE_MONEY, 60, active, 60),
            (SET_CREATURE_MONEY, 15, camp, 15),
            (SET_CREATURE_MONEY, 10, hero, 10),
            (ADD_CREATURE_MONEY, 5, active, 15),
            (ADD_CREATURE_MONEY, 7, camp, 22),
        ] {
            give(&mut w, command, coppers, o, 0);
            for member in [hero, active, camp] {
                assert_eq!(money_of(&mut w, member), total, "{command} {coppers}");
            }
        }
        give(&mut w, SET_CREATURE_MONEY, 5, stranger, 0);
        give(&mut w, ADD_CREATURE_MONEY, 4, stranger, 0);
        assert_eq!(money_of(&mut w, stranger), 9);
        assert_eq!(purse(&mut w), 22);
    }

    /// `GetCreatureById` (0x005D58C0) finds no creature for a placeable or OBJECT_INVALID, and the JZ skips everything,
    /// SETGOLD's at 0x0066AA6E and ADDGOLD's at 0x0066AB9E: no purse changes and no notice, bNotify set or not.
    #[test]
    fn setgold_0x0066aa00_and_addgold_0x0066ab30_on_a_non_creature_do_nothing() {
        let (mut w, ..) = pool_of_three(20);
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        for o in [chest, OBJECT_INVALID] {
            give(&mut w, SET_CREATURE_MONEY, 99, o, 1);
            give(&mut w, ADD_CREATURE_MONEY, 9, o, 1);
            assert_eq!(money_of(&mut w, o), 0);
        }
        assert_eq!(purse(&mut w), 20);
        assert!(take_alert_requests(&mut w).is_empty());
    }

    /// SETGOLD (0x0066AA00) pops the amount (0x0066AA1D), the object (0x0066AA3C), then bNotify (0x0066AA50): for an
    /// active party member with bNotify set and a changed total, one `Notifications::AddMoney(new - old)` (0x0066AB09
    /// to 0x0066AB16): a fall is a negative change. The change is a 32-bit `SUB EDX,EBX` (0x0066AB0D): from i32::MIN to
    /// i32::MAX it wraps to -1.
    #[test]
    fn setgold_0x0066aa00_notifies_the_change_for_an_active_member() {
        let (mut w, active, ..) = pool_of_three(100);
        let hero = w.hero();
        give(&mut w, SET_CREATURE_MONEY, 130, hero, 1);
        assert_eq!(take_alert_requests(&mut w), [Money(30)]);
        give(&mut w, SET_CREATURE_MONEY, 40, active, 1);
        assert_eq!(take_alert_requests(&mut w), [Money(-90)]);
        give(&mut w, SET_CREATURE_MONEY, i32::MIN, hero, 0);
        give(&mut w, SET_CREATURE_MONEY, i32::MAX, hero, 1);
        assert_eq!(take_alert_requests(&mut w), [Money(-1)]);
        assert_eq!(purse(&mut w), i32::MAX);
    }

    /// ADDGOLD (0x0066AB30) pops the amount (0x0066AB4D), the object (0x0066AB6C), then bNotify (0x0066AB80): an active
    /// member, bNotify set and an amount not 0: one `Notifications::AddMoney(amount)` (0x0066ABF9 to 0x0066AC04), the
    /// amount as given, a debit's negative; not the change of the total.
    #[test]
    fn addgold_0x0066ab30_notifies_the_amount_for_an_active_member() {
        let (mut w, active, ..) = pool_of_three(100);
        let hero = w.hero();
        give(&mut w, ADD_CREATURE_MONEY, 12, hero, 1);
        assert_eq!(take_alert_requests(&mut w), [Money(12)]);
        assert_eq!(purse(&mut w), 112);
        give(&mut w, ADD_CREATURE_MONEY, -30, active, 1);
        assert_eq!(take_alert_requests(&mut w), [Money(-30)]);
        // From i32::MAX the total wraps, the notice is still the amount.
        give(&mut w, SET_CREATURE_MONEY, i32::MAX, hero, 0);
        give(&mut w, ADD_CREATURE_MONEY, 2, hero, 1);
        assert_eq!(take_alert_requests(&mut w), [Money(2)]);
    }

    /// No notice, the money still set or added, with bNotify 0 (SETGOLD 0x0066AAF6, ADDGOLD 0x0066ABE5), with the total
    /// unchanged (SETGOLD 0x0066AAFC) or an amount of 0 (ADDGOLD 0x0066ABEC), or for a creature `IsInParty` (0x00631830
    /// at 0x0066AAE8, the JZ at 0x0066ABDE) does not answer for: a stranger, or a pool member at camp.
    #[test]
    fn setgold_0x0066aa00_and_addgold_0x0066ab30_give_no_notice_without_notify_change_or_active_member() {
        let (mut w, _, camp, stranger) = pool_of_three(50);
        let hero = w.hero();
        for (command, coppers, o, notify, (holder, total)) in [
            (SET_CREATURE_MONEY, 70, hero, 0, (hero, 70)),
            (SET_CREATURE_MONEY, 70, hero, 1, (hero, 70)),
            (SET_CREATURE_MONEY, 9, stranger, 1, (stranger, 9)),
            (SET_CREATURE_MONEY, 12, camp, 1, (hero, 12)),
            (ADD_CREATURE_MONEY, 5, hero, 0, (hero, 17)),
            (ADD_CREATURE_MONEY, 0, hero, 1, (hero, 17)),
            (ADD_CREATURE_MONEY, 3, stranger, 1, (stranger, 12)),
            (ADD_CREATURE_MONEY, 4, camp, 1, (hero, 21)),
        ] {
            give(&mut w, command, coppers, o, notify);
            assert!(take_alert_requests(&mut w).is_empty(), "{command} {coppers} {o}");
            assert_eq!(money_of(&mut w, holder), total, "{command} {coppers} {o}");
        }
    }

    /// `Notifications::AddMoney` (0x00629690) returns at its head in the loading mode (`GetGameMode() == GM_LOADING`),
    /// asked inside SETGOLD (0x0066AA00) and ADDGOLD (0x0066AB30) as they run: a grant made while loading sets or adds
    /// the money and raises no notice, whatever the mode is when the interface next takes its notices, and one made
    /// just before a load is raised though the mode has turned to loading by then.
    #[test]
    fn setgold_0x0066aa00_and_addgold_0x0066ab30_notify_by_the_mode_they_run_in() {
        use crate::gui::GameMode;

        let (mut w, active, ..) = pool_of_three(100);
        let hero = w.hero();
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Loading);
        give(&mut w, SET_CREATURE_MONEY, 130, hero, 1);
        give(&mut w, ADD_CREATURE_MONEY, 12, active, 1);
        assert_eq!(purse(&mut w), 142, "the money is set and added all the same");
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
        assert!(
            take_alert_requests(&mut w).is_empty(),
            "raised in the loading mode: none, though the mode is explore when the notices are taken"
        );

        give(&mut w, ADD_CREATURE_MONEY, 8, hero, 1);
        give(&mut w, SET_CREATURE_MONEY, 100, active, 1);
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Loading);
        assert_eq!(
            take_alert_requests(&mut w),
            [Money(8), Money(-50)],
            "raised in explore: kept, though the mode is loading when the notices are taken"
        );
    }
}
