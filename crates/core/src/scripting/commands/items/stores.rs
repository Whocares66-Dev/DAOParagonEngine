//! The stores' script commands: a store's money, the most it pays for a sale, and its two percentages. Each finds its store
//! by the object popped (the object's "as a store" cast, slot +0x50, which only a `Store` answers); for anything else a
//! getter pushes its default and a setter does nothing. The prices they change are [`crate::game::store::Store`]'s.

use crate::game::store::{get, get_mut};
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;

/// What the getters push for an object that is no store: no money and no limit (-1, 0x0065A980 and 0x0065A9F0).
const NO_STORE_COPPER: i32 = -1;
/// What GetStoreMarkUp and GetStoreMarkDown push for an object that is no store: 100 (0x0065AB50).
const NO_STORE_PERCENT: i32 = 100;

impl Functions<'_> {
    /// GetStoreMoney (448) and SetStoreMoney (449): one handler in the exe (`ScriptCommand::STOREGETMONEY_STORESETMONEY`
    /// 0x0065A980, registered for both by `InitializeCommands`, 0x00677881 and 0x00677897). It pops the object and
    /// pushes its store's money, -1 where the object is no store. So SetStoreMoney sets nothing: nMoney is never popped,
    /// and the script's stack is then two cells off what its compiler expected, as in the exe (whose VM does not check the
    /// depth). No shipped script calls it.
    pub(crate) fn get_store_money(&mut self, m: &mut Machine) -> Result<(), String> {
        let store = m.pop_object()?;
        m.push(Value::Int(
            get(self.game.world, store).map_or(NO_STORE_COPPER, |s| s.money()),
        ));
        Ok(())
    }

    /// GetStoreMaxBuyPrice (`ScriptCommand::STOREGETMAXBUYPRICE` 0x0065A9F0): the most the store pays for a sale, -1 where
    /// the object is no store.
    pub(crate) fn get_store_max_buy_price(&mut self, m: &mut Machine) -> Result<(), String> {
        let store = m.pop_object()?;
        m.push(Value::Int(
            get(self.game.world, store).map_or(NO_STORE_COPPER, |s| s.max_buy_price()),
        ));
        Ok(())
    }

    /// GetStoreMarkUp (452) and GetStoreMarkDown (313): one handler in the exe
    /// (`ScriptCommand::STOREGETMARKUP_STOREGETMARKDOWN` 0x0065AB50, registered for both, 0x006778D9 and 0x00677905).
    /// It pushes the most the store pays for a sale (+0x478), not either percentage; 100 where the object is no store. No
    /// shipped script calls either.
    pub(crate) fn get_store_mark_up_or_down(&mut self, m: &mut Machine) -> Result<(), String> {
        let store = m.pop_object()?;
        m.push(Value::Int(
            get(self.game.world, store).map_or(NO_STORE_PERCENT, |s| s.max_buy_price()),
        ));
        Ok(())
    }

    /// SetStoreMaxBuyPrice (`ScriptCommand::STORESETMAXBUYPRICE` 0x0065AA60): the object, then the copper, set as given.
    pub(crate) fn set_store_max_buy_price(&mut self, m: &mut Machine) -> Result<(), String> {
        let store = m.pop_object()?;
        let copper = m.pop_int()?;
        if let Some(s) = get_mut(self.game.world, store) {
            s.set_max_buy_price(copper);
        }
        Ok(())
    }

    /// SetStoreMarkUp (`ScriptCommand::STORESETMARKUP` 0x0065AAD0): the object, then the percentage, set as given.
    pub(crate) fn set_store_mark_up(&mut self, m: &mut Machine) -> Result<(), String> {
        let store = m.pop_object()?;
        let percent = m.pop_int()?;
        if let Some(s) = get_mut(self.game.world, store) {
            s.set_markup(percent);
        }
        Ok(())
    }

    /// SetStoreMarkDown (`ScriptCommand::STORESETMARKDOWN` 0x0065ABC0): the object, then the percentage, set as given.
    pub(crate) fn set_store_mark_down(&mut self, m: &mut Machine) -> Result<(), String> {
        let store = m.pop_object()?;
        let percent = m.pop_int()?;
        if let Some(s) = get_mut(self.game.world, store) {
            s.set_markdown(percent);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {

    use crate::game::store::{charges, get as data, marks, pays};
    use crate::scripting::commands::items::store_tests_support::tests::{Scene, scene, stock_of};
    use crate::scripting::commands::names::{
        GET_STORE_MARK_DOWN, GET_STORE_MARK_UP, GET_STORE_MAX_BUY_PRICE, GET_STORE_MONEY, SET_STORE_MARK_DOWN,
        SET_STORE_MARK_UP, SET_STORE_MAX_BUY_PRICE, SET_STORE_MONEY,
    };
    use crate::scripting::machine::Machine;
    use crate::scripting::value::{OBJECT_INVALID, Value};
    use crate::world::World;

    /// Runs one script command over the cells pushed in order (the last on top) and gives its result and the stack left.
    fn run(w: &mut World, command: u16, args: u8, cells: &[Value]) -> (Result<(), String>, Vec<Value>) {
        use crate::scripting::machine::{Op, Script};
        use std::sync::Arc;
        let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
        ops.push(Op::Action { command, args });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let result = machine
            .run(&script, &mut crate::scripting::delivery::functions(w))
            .map_err(|e| e.to_string());
        (result, machine.stack().to_vec())
    }

    fn store_with_gold(gold: i32) -> Scene {
        scene(stock_of(&[], |d| d.money = Some(gold)))
    }

    #[test]
    fn get_store_money_pushes_the_stores_money() {
        let mut s = store_with_gold(500);
        let store = s.store;
        let (result, stack) = run(&mut s.world, GET_STORE_MONEY, 1, &[Value::Object(store)]);
        assert!(result.is_ok());
        assert_eq!(stack, [Value::Int(500)]);
    }

    #[test]
    fn get_store_money_pushes_an_infinite_stores_minus_one_as_kept() {
        let mut s = store_with_gold(-1);
        let store = s.store;
        let (_, stack) = run(&mut s.world, GET_STORE_MONEY, 1, &[Value::Object(store)]);
        assert_eq!(stack, [Value::Int(-1)]);
        // Money of 0 is pushed as 0, not taken for "no store".
        let mut s = store_with_gold(0);
        let store = s.store;
        let (_, stack) = run(&mut s.world, GET_STORE_MONEY, 1, &[Value::Object(store)]);
        assert_eq!(stack, [Value::Int(0)]);
    }

    #[test]
    fn get_store_money_of_a_non_store_or_no_object_pushes_minus_one() {
        let mut s = store_with_gold(500);
        let hero = s.hero;
        for o in [hero, OBJECT_INVALID, 987_654] {
            let (result, stack) = run(&mut s.world, GET_STORE_MONEY, 1, &[Value::Object(o)]);
            assert!(result.is_ok());
            assert_eq!(stack, [Value::Int(-1)], "object {o}");
        }
    }

    #[test]
    fn get_store_money_with_no_object_to_pop_fails_and_pushes_nothing() {
        let mut s = store_with_gold(500);
        for cells in [vec![], vec![Value::Int(7)], vec![Value::String("store".into())]] {
            let (result, stack) = run(&mut s.world, GET_STORE_MONEY, 1, &cells);
            assert!(result.is_err());
            assert!(stack.len() <= cells.len(), "nothing pushed");
            assert!(!stack.contains(&Value::Int(500)));
        }
    }

    #[test]
    fn set_store_money_pushes_the_money_leaves_n_money_and_sets_nothing() {
        let mut s = store_with_gold(500);
        let store = s.store;
        let (result, stack) = run(
            &mut s.world,
            SET_STORE_MONEY,
            2,
            &[Value::Int(42), Value::Object(store)],
        );
        assert!(result.is_ok());
        assert_eq!(stack, [Value::Int(42), Value::Int(500)]);
        assert_eq!(s.gold(), 500);
    }

    #[test]
    fn get_store_max_buy_price_pushes_the_limit_as_kept_not_the_money() {
        for limit in [300, 0, -1] {
            let mut s = scene(stock_of(&[], |d| {
                d.money = Some(500);
                d.max_buy_price = Some(limit);
            }));
            let store = s.store;
            let (result, stack) = run(&mut s.world, GET_STORE_MAX_BUY_PRICE, 1, &[Value::Object(store)]);
            assert!(result.is_ok());
            assert_eq!(stack, [Value::Int(limit)]);
        }
    }

    #[test]
    fn get_store_max_buy_price_of_a_non_store_or_no_object_pushes_minus_one() {
        let mut s = scene(stock_of(&[], |d| d.max_buy_price = Some(300)));
        let hero = s.hero;
        for o in [hero, OBJECT_INVALID, 987_654] {
            let (result, stack) = run(&mut s.world, GET_STORE_MAX_BUY_PRICE, 1, &[Value::Object(o)]);
            assert!(result.is_ok());
            assert_eq!(stack, [Value::Int(-1)], "object {o}");
        }
    }

    #[test]
    fn get_store_max_buy_price_with_no_object_to_pop_fails_and_pushes_nothing() {
        let mut s = scene(stock_of(&[], |d| d.max_buy_price = Some(300)));
        for cells in [vec![], vec![Value::Int(7)], vec![Value::String("store".into())]] {
            let (result, stack) = run(&mut s.world, GET_STORE_MAX_BUY_PRICE, 1, &cells);
            assert!(result.is_err());
            assert!(stack.len() <= cells.len(), "nothing pushed");
            assert!(!stack.contains(&Value::Int(300)));
        }
    }

    fn priced_store() -> Scene {
        scene(stock_of(&[], |d| {
            d.money = Some(500);
            d.max_buy_price = Some(300);
        }))
    }

    #[test]
    fn set_store_max_buy_price_writes_the_int_as_given_and_nothing_else() {
        for v in [1000, 0, -1, -50] {
            let mut s = priced_store();
            let store = s.store;
            let (result, _) = run(
                &mut s.world,
                SET_STORE_MAX_BUY_PRICE,
                2,
                &[Value::Int(v), Value::Object(store)],
            );
            assert!(result.is_ok());
            let d = data(&s.world, store).unwrap();
            assert_eq!(
                (d.max_buy_price(), d.money(), d.markup(), d.markdown()),
                (v, 500, 150, 25)
            );
        }
    }

    #[test]
    fn set_store_max_buy_price_on_a_non_store_or_no_object_changes_nothing() {
        let mut s = priced_store();
        let hero = s.hero;
        for o in [hero, OBJECT_INVALID, 987_654] {
            let (result, stack) = run(
                &mut s.world,
                SET_STORE_MAX_BUY_PRICE,
                2,
                &[Value::Int(9), Value::Object(o)],
            );
            assert!(result.is_ok());
            assert!(stack.is_empty(), "both arguments consumed");
            assert_eq!(data(&s.world, s.store).unwrap().max_buy_price(), 300);
        }
    }

    #[test]
    fn set_store_max_buy_price_with_a_failed_pop_fails_and_sets_nothing() {
        let mut s = priced_store();
        let store = s.store;
        // The object pop fails (an int on top), and the int pop fails (nothing, or a string, under the store).
        for cells in [
            vec![Value::Int(9), Value::Int(9)],
            vec![Value::Object(store)],
            vec![Value::String("x".into()), Value::Object(store)],
        ] {
            let (result, _) = run(&mut s.world, SET_STORE_MAX_BUY_PRICE, 2, &cells);
            assert!(result.is_err());
            assert_eq!(data(&s.world, store).unwrap().max_buy_price(), 300);
        }
    }

    #[test]
    fn set_store_max_buy_price_pushes_nothing() {
        let mut s = priced_store();
        let store = s.store;
        let (result, stack) = run(
            &mut s.world,
            SET_STORE_MAX_BUY_PRICE,
            2,
            &[Value::Int(77), Value::Int(9), Value::Object(store)],
        );
        assert!(result.is_ok());
        assert_eq!(stack, [Value::Int(77)]);
    }

    #[test]
    fn set_store_mark_up_writes_the_int_as_given_and_nothing_else() {
        for v in [300, 0, -20] {
            let mut s = priced_store();
            let store = s.store;
            let (result, _) = run(
                &mut s.world,
                SET_STORE_MARK_UP,
                2,
                &[Value::Int(v), Value::Object(store)],
            );
            assert!(result.is_ok());
            let d = data(&s.world, store).unwrap();
            assert_eq!(
                (d.markup(), d.markdown(), d.money(), d.max_buy_price()),
                (v, 25, 500, 300)
            );
        }
    }

    #[test]
    fn set_store_mark_up_changes_what_the_store_charges() {
        let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
        let store = s.store;
        let sword = s.world_first(store);
        // The sword is worth 7: at the mark-up of 150 the store asks trunc(1.5 * 7) = 10.
        assert_eq!(charges(&s.world, store, sword, 1), 10);
        let (result, _) = run(
            &mut s.world,
            SET_STORE_MARK_UP,
            2,
            &[Value::Int(200), Value::Object(store)],
        );
        assert!(result.is_ok());
        assert_eq!(charges(&s.world, store, sword, 1), 14);
        assert_eq!(marks(&s.world, store), (200, 25));
    }

    #[test]
    fn set_store_mark_up_on_a_non_store_or_no_object_changes_nothing() {
        let mut s = priced_store();
        let hero = s.hero;
        for o in [hero, OBJECT_INVALID, 987_654] {
            let (result, stack) = run(&mut s.world, SET_STORE_MARK_UP, 2, &[Value::Int(9), Value::Object(o)]);
            assert!(result.is_ok());
            assert!(stack.is_empty(), "both arguments consumed");
            assert_eq!(data(&s.world, s.store).unwrap().markup(), 150);
        }
    }

    #[test]
    fn set_store_mark_up_with_a_failed_pop_fails_and_sets_nothing() {
        let mut s = priced_store();
        let store = s.store;
        for cells in [
            vec![Value::Int(9), Value::Int(9)],
            vec![Value::Object(store)],
            vec![Value::String("x".into()), Value::Object(store)],
        ] {
            let (result, _) = run(&mut s.world, SET_STORE_MARK_UP, 2, &cells);
            assert!(result.is_err());
            assert_eq!(data(&s.world, store).unwrap().markup(), 150);
        }
    }

    #[test]
    fn set_store_mark_up_pushes_nothing() {
        let mut s = priced_store();
        let store = s.store;
        let (result, stack) = run(
            &mut s.world,
            SET_STORE_MARK_UP,
            2,
            &[Value::Int(77), Value::Int(9), Value::Object(store)],
        );
        assert!(result.is_ok());
        assert_eq!(stack, [Value::Int(77)]);
    }

    #[test]
    fn set_store_mark_down_takes_the_store_from_the_top_and_the_int_under_it() {
        let mut s = priced_store();
        let store = s.store;
        // The store as the object on top, the mark-down under it: it is set.
        let (result, _) = run(
            &mut s.world,
            SET_STORE_MARK_DOWN,
            2,
            &[Value::Int(60), Value::Object(store)],
        );
        assert!(result.is_ok());
        assert_eq!(data(&s.world, store).unwrap().markdown(), 60);
        // The two the other way round: the object pop finds an int and the command fails.
        let (result, _) = run(
            &mut s.world,
            SET_STORE_MARK_DOWN,
            2,
            &[Value::Object(store), Value::Int(70)],
        );
        assert!(result.is_err());
        assert_eq!(data(&s.world, store).unwrap().markdown(), 60);
    }

    #[test]
    fn set_store_mark_down_writes_the_int_as_given() {
        for v in [300, 0, -20, 1_000_000] {
            let mut s = priced_store();
            let store = s.store;
            let (result, _) = run(
                &mut s.world,
                SET_STORE_MARK_DOWN,
                2,
                &[Value::Int(v), Value::Object(store)],
            );
            assert!(result.is_ok());
            assert_eq!(data(&s.world, store).unwrap().markdown(), v);
        }
    }

    #[test]
    fn set_store_mark_down_leaves_the_other_values() {
        let mut s = priced_store();
        let store = s.store;
        let (result, _) = run(
            &mut s.world,
            SET_STORE_MARK_DOWN,
            2,
            &[Value::Int(80), Value::Object(store)],
        );
        assert!(result.is_ok());
        let d = data(&s.world, store).unwrap();
        assert_eq!(
            (d.markdown(), d.markup(), d.money(), d.max_buy_price()),
            (80, 150, 500, 300)
        );
    }

    #[test]
    fn set_store_mark_down_changes_what_the_store_pays_not_what_it_charges() {
        let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
        let store = s.store;
        let sword = s.world_first(store);
        // The sword is worth 7: at the mark-down of 25 the store pays trunc(0.25 * 7) = 1, and asks 10 at 150.
        assert_eq!(
            (pays(&s.world, store, sword, 1), charges(&s.world, store, sword, 1)),
            (1, 10)
        );
        let (result, _) = run(
            &mut s.world,
            SET_STORE_MARK_DOWN,
            2,
            &[Value::Int(200), Value::Object(store)],
        );
        assert!(result.is_ok());
        assert_eq!(
            (pays(&s.world, store, sword, 1), charges(&s.world, store, sword, 1)),
            (14, 10)
        );
        assert_eq!(marks(&s.world, store), (150, 200));
    }

    #[test]
    fn set_store_mark_down_on_a_non_store_or_no_object_changes_nothing() {
        let mut s = priced_store();
        let hero = s.hero;
        for o in [hero, OBJECT_INVALID, 987_654] {
            let (result, stack) = run(&mut s.world, SET_STORE_MARK_DOWN, 2, &[Value::Int(9), Value::Object(o)]);
            assert!(result.is_ok(), "object {o}");
            assert!(stack.is_empty(), "both arguments consumed");
            assert_eq!(data(&s.world, s.store).unwrap().markdown(), 25);
        }
    }

    #[test]
    fn set_store_mark_down_pushes_nothing() {
        let mut s = priced_store();
        let store = s.store;
        let (result, stack) = run(
            &mut s.world,
            SET_STORE_MARK_DOWN,
            2,
            &[Value::Int(77), Value::Int(9), Value::Object(store)],
        );
        assert!(result.is_ok());
        assert_eq!(stack, [Value::Int(77)]);
    }

    #[test]
    fn set_store_mark_down_with_a_failed_pop_fails_and_sets_nothing() {
        let mut s = priced_store();
        let store = s.store;
        // The object pop fails (an int on top), and the int pop fails (nothing, or a string, under the store).
        for cells in [
            vec![Value::Int(9), Value::Int(9)],
            vec![Value::Object(store)],
            vec![Value::String("x".into()), Value::Object(store)],
        ] {
            let (result, _) = run(&mut s.world, SET_STORE_MARK_DOWN, 2, &cells);
            assert!(result.is_err());
            assert_eq!(data(&s.world, store).unwrap().markdown(), 25);
        }
    }

    #[test]
    fn get_store_mark_up_and_mark_down_push_the_max_buy_price() {
        for command in [GET_STORE_MARK_UP, GET_STORE_MARK_DOWN] {
            for limit in [300, -1] {
                let mut s = scene(stock_of(&[], |d| {
                    d.money = Some(500);
                    d.max_buy_price = Some(limit);
                }));
                let store = s.store;
                let (result, stack) = run(&mut s.world, command, 1, &[Value::Object(store)]);
                assert!(result.is_ok());
                // The store's mark-up is 150 and its mark-down 25: neither is what is pushed.
                assert_eq!(stack, [Value::Int(limit)], "command {command}");
            }
        }
    }

    #[test]
    fn get_store_mark_up_and_mark_down_of_a_non_store_or_no_object_push_one_hundred() {
        let mut s = priced_store();
        let hero = s.hero;
        for command in [GET_STORE_MARK_UP, GET_STORE_MARK_DOWN] {
            for o in [hero, OBJECT_INVALID, 987_654] {
                let (result, stack) = run(&mut s.world, command, 1, &[Value::Object(o)]);
                assert!(result.is_ok());
                assert_eq!(stack, [Value::Int(100)], "command {command}, object {o}");
            }
        }
    }

    #[test]
    fn get_store_mark_up_and_mark_down_with_no_object_to_pop_fail_and_push_nothing() {
        let mut s = priced_store();
        for command in [GET_STORE_MARK_UP, GET_STORE_MARK_DOWN] {
            for cells in [vec![], vec![Value::Int(7)], vec![Value::String("store".into())]] {
                let (result, stack) = run(&mut s.world, command, 1, &cells);
                assert!(result.is_err());
                assert!(stack.len() <= cells.len(), "nothing pushed");
                assert!(!stack.contains(&Value::Int(300)));
                assert!(!stack.contains(&Value::Int(100)));
            }
        }
    }
}
