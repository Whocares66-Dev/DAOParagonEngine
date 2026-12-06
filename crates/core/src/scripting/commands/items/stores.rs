//! The stores' script commands: a store's money, the most it pays for a sale, and its two percentages. Each finds its
//! store by the object popped (the object's "as a store" cast, slot +0x50, which only a `Store` answers); for anything
//! else a getter pushes its default and a setter does nothing. The prices they change are
//! [`crate::game::store::Store`]'s.

use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;

/// What the getters push for an object that is no store: no money and no limit (-1, 0x0065A980 and 0x0065A9F0).
const NO_STORE_COPPER: i32 = -1;
/// What GetStoreMarkUp and GetStoreMarkDown push for an object that is no store: 100 (0x0065AB50).
const NO_STORE_PERCENT: i32 = 100;

impl Functions<'_> {
    /// GetStoreMoney (448) and SetStoreMoney (449): one handler in the exe
    /// (`ScriptCommand::STOREGETMONEY_STORESETMONEY` 0x0065A980, registered for both by `InitializeCommands`,
    /// 0x00677881 and 0x00677897). It pops the object and pushes its store's money, -1 where the object is no store. So
    /// SetStoreMoney sets nothing: nMoney is never popped, and the script's stack is then two cells off what its
    /// compiler expected, as in the exe (whose VM does not check the depth). No shipped script calls it.
    pub(crate) fn get_store_money(&mut self, m: &mut Machine) -> Result<(), String> {
        let store = m.pop_object()?;
        m.push(Value::Int(
            self.game
                .world
                .store(store)
                .map_or(NO_STORE_COPPER, crate::game::store::Store::money),
        ));
        Ok(())
    }

    /// GetStoreMaxBuyPrice (`ScriptCommand::STOREGETMAXBUYPRICE` 0x0065A9F0): the most the store pays for a sale, -1
    /// where the object is no store.
    pub(crate) fn get_store_max_buy_price(&mut self, m: &mut Machine) -> Result<(), String> {
        let store = m.pop_object()?;
        m.push(Value::Int(
            self.game
                .world
                .store(store)
                .map_or(NO_STORE_COPPER, crate::game::store::Store::max_buy_price),
        ));
        Ok(())
    }

    /// GetStoreMarkUp (452) and GetStoreMarkDown (313): one handler in the exe
    /// (`ScriptCommand::STOREGETMARKUP_STOREGETMARKDOWN` 0x0065AB50, registered for both, 0x006778D9 and 0x00677905).
    /// It pushes the most the store pays for a sale (+0x478), not either percentage; 100 where the object is no store.
    /// No shipped script calls either.
    pub(crate) fn get_store_mark_up_or_down(&mut self, m: &mut Machine) -> Result<(), String> {
        let store = m.pop_object()?;
        m.push(Value::Int(
            self.game
                .world
                .store(store)
                .map_or(NO_STORE_PERCENT, crate::game::store::Store::max_buy_price),
        ));
        Ok(())
    }

    /// SetStoreMaxBuyPrice (`ScriptCommand::STORESETMAXBUYPRICE` 0x0065AA60): the object, then the copper, set as
    /// given.
    pub(crate) fn set_store_max_buy_price(&mut self, m: &mut Machine) -> Result<(), String> {
        let store = m.pop_object()?;
        let copper = m.pop_int()?;
        if let Some(s) = self.game.world.store_mut(store) {
            s.set_max_buy_price(copper);
        }
        Ok(())
    }

    /// SetStoreMarkUp (`ScriptCommand::STORESETMARKUP` 0x0065AAD0): the object, then the percentage, set as given.
    pub(crate) fn set_store_mark_up(&mut self, m: &mut Machine) -> Result<(), String> {
        let store = m.pop_object()?;
        let percent = m.pop_int()?;
        if let Some(s) = self.game.world.store_mut(store) {
            s.set_markup(percent);
        }
        Ok(())
    }

    /// SetStoreMarkDown (`ScriptCommand::STORESETMARKDOWN` 0x0065ABC0): the object, then the percentage, set as given.
    pub(crate) fn set_store_mark_down(&mut self, m: &mut Machine) -> Result<(), String> {
        let store = m.pop_object()?;
        let percent = m.pop_int()?;
        if let Some(s) = self.game.world.store_mut(store) {
            s.set_markdown(percent);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::game::items::contract_tests::{Bench, Scene, StoreTables, scene, stock_of};
    use crate::game::store::{charges, marks, pays};
    use crate::scripting::commands::names::{
        GET_STORE_MARK_DOWN, GET_STORE_MARK_UP, GET_STORE_MAX_BUY_PRICE, GET_STORE_MONEY, SET_STORE_MARK_DOWN,
        SET_STORE_MARK_UP, SET_STORE_MAX_BUY_PRICE, SET_STORE_MONEY,
    };
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::scripting::value::{OBJECT_INVALID, Value};

    /// Runs one script command over the cells pushed in order (the last on top), with no tables, and gives its result
    /// and the stack left.
    fn run(b: &mut Bench<StoreTables>, command: u16, args: u8, cells: &[Value]) -> (Result<(), String>, Vec<Value>) {
        b.run_command_over(None, cells.to_vec(), OBJECT_INVALID, command, args)
    }

    /// A store of no stock with `money` and the most it pays for a sale `max_buy_price`; its mark-up is 150 and its
    /// mark-down 25.
    fn store_with(money: i32, max_buy_price: i32) -> Scene {
        scene(stock_of(&[], |d| {
            d.money = Some(money);
            d.max_buy_price = Some(max_buy_price);
        }))
    }

    fn priced_store() -> Scene {
        store_with(500, 300)
    }

    /// The getters push the store's value as kept: GetStoreMoney its money (an infinite store's -1 as it is, and 0 not
    /// taken for "no store"), GetStoreMaxBuyPrice the most it pays for a sale, not the money; GetStoreMarkUp and
    /// GetStoreMarkDown that same limit too, neither the mark-up (150) nor the mark-down (25).
    #[test]
    fn the_store_getters_push_the_stores_value() {
        let rows = [
            (GET_STORE_MONEY, &[(500, 300), (-1, 300), (0, 300)][..], 0),
            (GET_STORE_MAX_BUY_PRICE, &[(500, 300), (500, 0), (500, -1)][..], 1),
            (GET_STORE_MARK_UP, &[(500, 300), (500, -1)][..], 1),
            (GET_STORE_MARK_DOWN, &[(500, 300), (500, -1)][..], 1),
        ];
        for (command, stores, pushed) in rows {
            for &(money, limit) in stores {
                let mut s = store_with(money, limit);
                let store = s.store;
                let (result, stack) = run(&mut s.b, command, 1, &[O(store)]);
                assert!(result.is_ok());
                assert_eq!(stack, [I([money, limit][pushed])], "command {command}");
            }
        }
    }

    /// For an object that is no store, or no object, the getters push their default: -1 for the money and the limit,
    /// 100 for the mark-up and mark-down.
    #[test]
    fn the_store_getters_of_a_non_store_or_no_object_push_their_default() {
        let mut s = priced_store();
        let hero = s.hero;
        for (command, default) in [
            (GET_STORE_MONEY, -1),
            (GET_STORE_MAX_BUY_PRICE, -1),
            (GET_STORE_MARK_UP, 100),
            (GET_STORE_MARK_DOWN, 100),
        ] {
            for o in [hero, OBJECT_INVALID, 987_654] {
                let (result, stack) = run(&mut s.b, command, 1, &[O(o)]);
                assert!(result.is_ok());
                assert_eq!(stack, [I(default)], "command {command}, object {o}");
            }
        }
    }

    /// With no object to pop the getters fail and push nothing.
    #[test]
    fn the_store_getters_with_no_object_to_pop_fail_and_push_nothing() {
        let mut s = priced_store();
        for command in [
            GET_STORE_MONEY,
            GET_STORE_MAX_BUY_PRICE,
            GET_STORE_MARK_UP,
            GET_STORE_MARK_DOWN,
        ] {
            for cells in [vec![], vec![I(7)], vec![Value::String("store".into())]] {
                let (result, stack) = run(&mut s.b, command, 1, &cells);
                assert!(result.is_err());
                assert!(stack.len() <= cells.len(), "nothing pushed");
                for kept in [500, 300, 100] {
                    assert!(!stack.contains(&I(kept)), "command {command}");
                }
            }
        }
    }

    #[test]
    fn set_store_money_pushes_the_money_leaves_n_money_and_sets_nothing() {
        let mut s = scene(stock_of(&[], |d| d.money = Some(500)));
        let store = s.store;
        let (result, stack) = run(&mut s.b, SET_STORE_MONEY, 2, &[I(42), O(store)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(42), I(500)]);
        assert_eq!(s.gold(), 500);
    }

    /// The setters, each with the place in [`values`] of the value it writes.
    const SETTERS: [(u16, usize); 3] = [
        (SET_STORE_MAX_BUY_PRICE, 1),
        (SET_STORE_MARK_UP, 2),
        (SET_STORE_MARK_DOWN, 3),
    ];

    /// [`priced_store`]'s values.
    const PRICED: [i32; 4] = [500, 300, 150, 25];

    /// The store's money, limit, mark-up and mark-down.
    fn values(s: &Scene) -> [i32; 4] {
        let d = s.b.w.store(s.store).unwrap();
        [d.money(), d.max_buy_price(), d.markup(), d.markdown()]
    }

    /// Each setter takes the store from the top and the int under it, writes the int as given and nothing else, and
    /// pushes nothing: the cell under its two arguments is all that is left, and with nothing under them the stack is
    /// left empty.
    #[test]
    fn the_store_setters_write_the_int_as_given_and_nothing_else() {
        for (command, at) in SETTERS {
            for v in [1000, 300, 0, -1, -20, -50, 1_000_000] {
                for beneath in [vec![I(77)], vec![]] {
                    let mut s = priced_store();
                    let store = s.store;
                    let mut cells = beneath.clone();
                    cells.extend([I(v), O(store)]);
                    let (result, stack) = run(&mut s.b, command, 2, &cells);
                    assert!(result.is_ok());
                    assert_eq!(stack, beneath);
                    let mut want = PRICED;
                    want[at] = v;
                    assert_eq!(values(&s), want, "command {command}");
                }
            }
        }
    }

    /// On an object that is no store, or no object, a setter changes nothing, its two arguments consumed.
    #[test]
    fn the_store_setters_on_a_non_store_or_no_object_change_nothing() {
        for (command, _) in SETTERS {
            let mut s = priced_store();
            let hero = s.hero;
            for o in [hero, OBJECT_INVALID, 987_654] {
                let (result, stack) = run(&mut s.b, command, 2, &[I(9), O(o)]);
                assert!(result.is_ok(), "command {command}, object {o}");
                assert!(stack.is_empty(), "both arguments consumed");
                assert_eq!(values(&s), PRICED);
            }
        }
    }

    /// A setter whose pop fails (the object's, an int on top or the two the other way round; the int's, nothing or a
    /// string under the store) fails and sets nothing.
    #[test]
    fn the_store_setters_with_a_failed_pop_fail_and_set_nothing() {
        for (command, _) in SETTERS {
            let mut s = priced_store();
            let store = s.store;
            for cells in [
                vec![I(9), I(9)],
                vec![O(store), I(70)],
                vec![O(store)],
                vec![Value::String("x".into()), O(store)],
            ] {
                let (result, _) = run(&mut s.b, command, 2, &cells);
                assert!(result.is_err(), "command {command}, {cells:?}");
                assert_eq!(values(&s), PRICED);
            }
        }
    }

    #[test]
    fn set_store_mark_up_changes_what_the_store_charges() {
        let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
        let store = s.store;
        let sword = s.world_first(store);
        // The sword is worth 7: at the mark-up of 150 the store asks trunc(1.5 * 7) = 10.
        assert_eq!(charges(&s.b.w, store, sword, 1), 10);
        let (result, _) = run(&mut s.b, SET_STORE_MARK_UP, 2, &[I(200), O(store)]);
        assert!(result.is_ok());
        assert_eq!(charges(&s.b.w, store, sword, 1), 14);
        assert_eq!(marks(&s.b.w, store), (200, 25));
    }

    #[test]
    fn set_store_mark_down_changes_what_the_store_pays_not_what_it_charges() {
        let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
        let store = s.store;
        let sword = s.world_first(store);
        // The sword is worth 7: at the mark-down of 25 the store pays trunc(0.25 * 7) = 1, and asks 10 at 150.
        assert_eq!(
            (pays(&s.b.w, store, sword, 1), charges(&s.b.w, store, sword, 1)),
            (1, 10)
        );
        let (result, _) = run(&mut s.b, SET_STORE_MARK_DOWN, 2, &[I(200), O(store)]);
        assert!(result.is_ok());
        assert_eq!(
            (pays(&s.b.w, store, sword, 1), charges(&s.b.w, store, sword, 1)),
            (14, 10)
        );
        assert_eq!(marks(&s.b.w, store), (150, 200));
    }
}
