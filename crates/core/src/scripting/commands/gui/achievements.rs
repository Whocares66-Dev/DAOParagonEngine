//! The achievement script commands' handlers, each a slot of the exe's `CVirtualMachineCommands` table.

use crate::gui::script_commands::{
    FIRST_ACHIEVEMENT_TARGET, achievement_id, achievement_target, largest_achievement_id, unlock_achievement_by_index,
};
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::tables::achievements;

impl Functions<'_> {
    // SetGameCompletionPercentage 0x00663CD0.
    pub(crate) fn set_game_completion_percentage(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetGameCompletionPercentage (the call at 0x00663D18 into ForScript_SetGameCompletionPercentage 0x0073BF80,
        // inventory.md): clamped to 0..100. Anything not above 0 (`TEST AH,0x41` at 0x0073BF8A, true for a NaN's
        // unordered compare and for -0.0) becomes the FLDZ's +0.0 (0x0073BF80), so no -0.0 is kept; 100 or more is
        // the float 100.0 (0x00AE752C, `JP` at 0x0073BFAC).
        let p = m.pop_float()?;
        self.game.world.interface_mut().completion = if p > 0.0 { p.min(100.0) } else { 0.0 };
        Ok(())
    }

    // UnlockAchievementByID 0x00651BE0 (0x0047DAC0): one record serves the id and the name, the table's row and its
    // `AchievementID`; a row with no name cannot unlock (`unlock_achievement_by_index`).
    pub(crate) fn unlock_achievement_by_id(&mut self, m: &mut Machine) -> Result<(), String> {
        let tables = self.game.tables();
        let id = m.pop_int()?;
        unlock_achievement_by_index(self.game.world.interface_mut(), Some(tables), id); // CALL 0x0047DAC0 at 0x00651CB0
        Ok(())
    }

    pub(crate) fn get_has_achievement_by_id(&mut self, m: &mut Machine) -> Result<(), String> {
        let ui = self.game.world.interface_mut();
        let id = m.pop_int()?;
        m.push(Value::Int(ui.achievements.contains(&id).into()));
        Ok(())
    }

    // IncrementAchievementCountByID 0x00651E20 (ForScript_IncrementAchievementCountByID 0x0047EB30: adds to record `index` (0x124 bytes each) count +0x114 and, once it reaches the record's target +0x110, pins it there and, if not yet unlocked (+0x10C), unlocks it with `UnlockAchievementByIndex`; a bad index does nothing). The records and their targets are those the offline achievements' initialiser makes of achievements.gda (below).
    pub(crate) fn increment_achievement_count_by_id(&mut self, m: &mut Machine) -> Result<(), String> {
        let tables = self.game.tables();
        let ui = self.game.world.interface_mut();
        // The threshold is achievements.gda's `UnlockedAt`, which `InitializeOfflineAchievements` 0x00486B80 reads into
        // the record (column 0xE43D219B; 1 where the cell is empty, -1 where it is below 0: `achievement_target`): on reaching it the count is held there and, if the
        // record was not unlocked, it is (`UnlockAchievementByIndex` 0x0047DAC0) and the command answers TRUE; else FALSE.
        // An id from 0 to the table's largest has a record (the array is sized to the largest id plus one); one with
        // no row holds the default `Achievement` (target `FIRST_ACHIEVEMENT_TARGET`, count 0, not unlocked), which counts and unlocks as the
        // rest (the call at 0x00651E72). Ids above the largest, or negative, have none: FALSE, no state.
        let id = m.pop_int()?;
        let by = m.pop_int()?;
        let threshold = if achievements::achievement_id(tables, id).is_some() {
            Some(achievement_target(tables, id))
        } else {
            largest_achievement_id(tables)
                .filter(|&largest| (0..=largest).contains(&id))
                .map(|_| FIRST_ACHIEVEMENT_TARGET)
        };
        let unlocked = match threshold {
            None => false,
            Some(t) => {
                let count = ui.achievement_counts.entry(id).or_default();
                *count = count.wrapping_add(by); // `ADD [EAX + 0x114], ECX` at 0x0047EB8B
                if *count >= t {
                    *count = t;
                    // TRUE where the record was not unlocked before (+0x10C read at 0x0047EB79), whether or
                    // not the unlock takes (a record with no name stays locked and answers TRUE again).
                    let was_locked = !ui.achievements.contains(&id);
                    if was_locked {
                        unlock_achievement_by_index(ui, Some(tables), id); // CALL 0x0047DAC0 at 0x0047EBDF
                    }
                    was_locked
                } else {
                    false
                }
            }
        };
        m.push(Value::Int(unlocked.into()));
        Ok(())
    }

    // UnlockAchievement 0x00651BE0 (0x0047D7C0): the record whose name is the string (exact), the same record
    // `UnlockAchievementByID` unlocks; no such record, nothing.
    pub(crate) fn unlock_achievement(&mut self, m: &mut Machine) -> Result<(), String> {
        let name = m.pop_string()?;
        if let Some(id) = achievement_id(self.game.tables(), &name) {
            self.game.world.interface_mut().unlock_achievement(id, name.to_string());
        }
        Ok(())
    }

    // GetHasAchievement 0x00651CF0: `OnlineFeatures::HasAchievementByName` 0x0047A610.
    pub(crate) fn get_has_achievement(&mut self, m: &mut Machine) -> Result<(), String> {
        let name = m.pop_string()?;
        let has = self
            .game
            .world
            .interface()
            .has_achievement_by_name(Some(self.game.tables()), &name);
        m.push(Value::Int(has.into()));
        Ok(())
    }

    // GetAchievementCountByID 0x00666810: handler (DAOLib dev/script_commands)
    pub(crate) fn get_achievement_count_by_id(&mut self, m: &mut Machine) -> Result<(), String> {
        let ui = self.game.world.interface_mut();
        let id = m.pop_int()?;
        m.push(Value::Int(ui.achievement_counts.get(&id).copied().unwrap_or(0)));
        Ok(())
    }

    // GetOnlineStatistic: no online services; nothing counted.
    // GetOnlineStatistic 0x00652050 (ForScript_GetOnlineStatistic 0x00480980: asks the service, only with the online layer on; the answer comes back later by a callback): nothing here, 0.0.
    pub(crate) fn get_online_statistic(&mut self, m: &mut Machine) -> Result<(), String> {
        m.pop_string()?;
        m.pop_int()?;
        m.push(Value::Float(0.0));
        Ok(())
    }
}

#[cfg(test)]
mod tests {

    use crate::scripting::commands::gui::tests_support::tests::{
        run_one_argument, run_one_argument_in, run_one_argument_over,
    };

    use crate::scripting::value::Value;
    use crate::scripting::value::Value::Int as I;

    /// The one handler (0x00651BE0) for UnlockAchievement and UnlockAchievementByID: a pop that fails (StackPopString at
    /// 0x00651C35 for a cell that is no string, a resource's included; StackPopInteger at 0x00651C8B for one that is no int;
    /// either on an empty stack) returns -0x27F (-639, 0x00651C4F) and the script fails, before any unlock.
    #[test]
    fn unlock_achievement_0x00651be0_fails_the_script_when_the_pop_fails() {
        use crate::scripting::commands::names::{UNLOCK_ACHIEVEMENT, UNLOCK_ACHIEVEMENT_BY_ID};
        let resource = Value::Resource("ACH_A".into());
        assert!(run_one_argument(UNLOCK_ACHIEVEMENT, &[]).0.is_err());
        assert!(run_one_argument(UNLOCK_ACHIEVEMENT, &[I(7)]).0.is_err());
        assert!(run_one_argument(UNLOCK_ACHIEVEMENT, &[resource]).0.is_err());
        assert!(run_one_argument(UNLOCK_ACHIEVEMENT_BY_ID, &[]).0.is_err());
        assert!(
            run_one_argument(UNLOCK_ACHIEVEMENT_BY_ID, &[Value::String("7".into())])
                .0
                .is_err()
        );
    }

    /// A pop that succeeds ends at `XOR EAX,EAX` (0x00651CC6): 0, nothing pushed, the cell beneath the argument untouched
    /// and the script going on.
    #[test]
    fn unlock_achievement_0x00651be0_takes_its_argument_alone_and_goes_on() {
        use crate::scripting::commands::names::{UNLOCK_ACHIEVEMENT, UNLOCK_ACHIEVEMENT_BY_ID};
        let (result, stack) = run_one_argument(UNLOCK_ACHIEVEMENT, &[I(5), Value::String("ACH_A".into())]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5)]);
        let (result, stack) = run_one_argument(UNLOCK_ACHIEVEMENT_BY_ID, &[I(5), I(7)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5)]);
    }

    /// GetHasAchievement (0x00651CF0, command 0x275) for a name whose record is not unlocked, or that no record has, pushes 0
    /// (BL left 0 from 0x00651D23, pushed at 0x00651DD7).
    #[test]
    fn get_has_achievement_0x00651cf0_answers_0_for_a_name_not_unlocked() {
        use crate::scripting::commands::names::GET_HAS_ACHIEVEMENT;
        let mut w = crate::world::World::default();
        w.interface_mut().unlock_achievement(7, "ACH_A".to_owned());
        // Achievement 7's record, named ACH_A.
        let rows = crate::test_support::TableRows::default()
            .text(crate::tables::achievements::ID, "AchievementID", 7, "ACH_A")
            .ids(crate::tables::achievements::ID, &[7]);
        let (result, stack) =
            run_one_argument_over(&mut w, &rows, GET_HAS_ACHIEVEMENT, &[Value::String("ACH_B".into())]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(0)]);
        let (_, stack) = run_one_argument_over(&mut w, &rows, GET_HAS_ACHIEVEMENT, &[Value::String("ACH_A".into())]);
        assert_eq!(stack, [I(1)]);
    }

    /// GetHasAchievementByID (command 0x25B) pushes the record's unlocked byte (+0x10C, `HasAchievementByIndex` 0x0047A5C0 at
    /// 0x00651DC2) as 1 or 0.
    #[test]
    fn get_has_achievement_0x00651cf0_by_id_answers_the_records_unlocked_byte() {
        use crate::scripting::commands::names::GET_HAS_ACHIEVEMENT_BY_ID;
        let mut w = crate::world::World::default();
        assert_eq!(
            run_one_argument_in(&mut w, GET_HAS_ACHIEVEMENT_BY_ID, &[I(7)]).1,
            [I(0)]
        );
        w.interface_mut().unlock_achievement(7, "ACH_A".to_owned());
        assert_eq!(
            run_one_argument_in(&mut w, GET_HAS_ACHIEVEMENT_BY_ID, &[I(7)]).1,
            [I(1)]
        );
        assert_eq!(
            run_one_argument_in(&mut w, GET_HAS_ACHIEVEMENT_BY_ID, &[I(8)]).1,
            [I(0)]
        );
    }

    /// An id with no record, negative or past the records (compared unsigned, `JNC` at 0x0047A5F0), pushes 0.
    #[test]
    fn get_has_achievement_0x00651cf0_by_id_answers_0_for_an_id_without_a_record() {
        use crate::scripting::commands::names::GET_HAS_ACHIEVEMENT_BY_ID;
        let mut w = crate::world::World::default();
        w.interface_mut().unlock_achievement(7, "ACH_A".to_owned());
        for id in [-1, i32::MIN, 400, i32::MAX] {
            let (result, stack) = run_one_argument_in(&mut w, GET_HAS_ACHIEVEMENT_BY_ID, &[I(id)]);
            assert!(result.is_ok());
            assert_eq!(stack, [I(0)], "id {id}");
        }
    }

    /// A pop that fails (StackPopString at 0x00651D44 for a cell that is no string, a resource's included; StackPopInteger at
    /// 0x00651D9D for one that is no int; either on an empty stack) returns -0x27F (-639, 0x00651D5E): the script fails and
    /// no answer is pushed.
    #[test]
    fn get_has_achievement_0x00651cf0_fails_the_script_when_the_pop_fails() {
        use crate::scripting::commands::names::{GET_HAS_ACHIEVEMENT, GET_HAS_ACHIEVEMENT_BY_ID};
        for (command, cells) in [
            (GET_HAS_ACHIEVEMENT, vec![]),
            (GET_HAS_ACHIEVEMENT, vec![I(7)]),
            (GET_HAS_ACHIEVEMENT, vec![Value::Resource("ACH_A".into())]),
            (GET_HAS_ACHIEVEMENT_BY_ID, vec![]),
            (GET_HAS_ACHIEVEMENT_BY_ID, vec![Value::String("7".into())]),
        ] {
            let (result, stack) = run_one_argument(command, &cells);
            assert!(result.is_err(), "{command} over {cells:?}");
            assert!(
                !stack.contains(&I(0)) && !stack.contains(&I(1)),
                "{command} over {cells:?}"
            );
        }
    }

    /// A pop that succeeds pushes one int (0x00651DD7) over the cells beneath the argument, which stay, and returns 0
    /// (0x00651DFD): the script goes on.
    #[test]
    fn get_has_achievement_0x00651cf0_pushes_one_int_over_the_stack_beneath() {
        use crate::scripting::commands::names::{GET_HAS_ACHIEVEMENT, GET_HAS_ACHIEVEMENT_BY_ID};
        let (result, stack) = run_one_argument(GET_HAS_ACHIEVEMENT, &[I(5), Value::String("ACH_A".into())]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5), I(0)]);
        let (result, stack) = run_one_argument(GET_HAS_ACHIEVEMENT_BY_ID, &[I(5), I(7)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5), I(0)]);
    }

    /// GetAchievementCount (0x00666810): the id popped (0x00666833) and the record's count (+0x114, loaded at 0x0066687F)
    /// pushed as an int (0x00666896), the cell beneath untouched.
    #[test]
    fn get_achievement_count_0x00666810_pushes_the_records_count() {
        use crate::scripting::commands::names::GET_ACHIEVEMENT_COUNT_BY_ID;
        let mut w = crate::world::World::default();
        w.interface_mut().achievement_counts.insert(7, 3);
        w.interface_mut().achievement_counts.insert(8, 11);
        let (result, stack) = run_one_argument_in(&mut w, GET_ACHIEVEMENT_COUNT_BY_ID, &[I(5), I(7)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5), I(3)]);
        let (_, stack) = run_one_argument_in(&mut w, GET_ACHIEVEMENT_COUNT_BY_ID, &[I(8)]);
        assert_eq!(stack, [I(11)]);
    }

    /// An achievements table (268) of one row, id 3, named "ACH_C", whose `UnlockedAt` is 5.
    struct OneAchievement;

    impl crate::world::game::Data for OneAchievement {
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            (table == crate::gui::script_commands::ACHIEVEMENTS).then_some(1)
        }
        fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
            (table == crate::gui::script_commands::ACHIEVEMENTS && index == 0).then_some(3)
        }
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == crate::gui::script_commands::ACHIEVEMENTS && column == "UnlockedAt" && row == 3).then_some(5)
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == crate::tables::achievements::ID && column == "AchievementID" && row == 3)
                .then(|| "ACH_C".to_owned())
        }
        fn string(&self, _: i32) -> Option<String> {
            None
        }
    }

    /// The count GetAchievementCount reads is the one IncrementAchievementCountByID (0x0047EB30) keeps, held at the
    /// record's target once reached: 4, then 4 more, on a target of 5 answer 4, then 5.
    #[test]
    fn get_achievement_count_0x00666810_reads_the_count_increment_keeps() {
        use crate::scripting::commands::names::{GET_ACHIEVEMENT_COUNT_BY_ID, INCREMENT_ACHIEVEMENT_COUNT_BY_ID};
        use crate::scripting::machine::{Machine, Op, Script};
        use std::sync::Arc;
        let mut ops = Vec::new();
        for _ in 0..2 {
            ops.push(Op::Const(I(4)));
            ops.push(Op::Const(I(3)));
            ops.push(Op::Action {
                command: INCREMENT_ACHIEVEMENT_COUNT_BY_ID,
                args: 2,
            });
            ops.push(Op::Const(I(3)));
            ops.push(Op::Action {
                command: GET_ACHIEVEMENT_COUNT_BY_ID,
                args: 1,
            });
        }
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut w = crate::world::World::default();
        let mut machine = Machine::default();
        let mut functions = crate::scripting::delivery::functions(&mut w);
        functions.game.tables = Some(&OneAchievement);
        assert!(machine.run(&script, &mut functions).is_ok());
        // Each increment's answer (FALSE, then TRUE as it unlocks) under the count read after it.
        assert_eq!(machine.stack().to_vec(), [I(0), I(4), I(1), I(5)]);
    }

    /// An id with no count (never incremented, negative, or past the records: GetAchievement's default record,
    /// 0x0047A790) answers 0.
    #[test]
    fn get_achievement_count_0x00666810_answers_0_for_an_id_without_a_count() {
        use crate::scripting::commands::names::GET_ACHIEVEMENT_COUNT_BY_ID;
        let mut w = crate::world::World::default();
        w.interface_mut().achievement_counts.insert(7, 3);
        for id in [0, 8, -1, 100_000] {
            let (result, stack) = run_one_argument_in(&mut w, GET_ACHIEVEMENT_COUNT_BY_ID, &[I(id)]);
            assert!(result.is_ok());
            assert_eq!(stack, [I(0)], "id {id}");
        }
    }

    /// A top cell that is no int (or none) fails the command with -639 (0x0066683C), nothing pushed.
    #[test]
    fn get_achievement_count_0x00666810_fails_the_script_when_the_pop_fails() {
        use crate::scripting::commands::names::GET_ACHIEVEMENT_COUNT_BY_ID;
        for cells in [vec![], vec![Value::String("7".into())], vec![Value::Float(7.0)]] {
            assert!(run_one_argument(GET_ACHIEVEMENT_COUNT_BY_ID, &cells).0.is_err());
        }
    }
}
