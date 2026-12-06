//! The scoreboard script commands' handlers, each a slot of the exe's `CVirtualMachineCommands` table.

use crate::gui::{BracketEntry, ScoreboardEntry};
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::SET_CHAMPIONSHIP_SCOREBOARD_ENTRY;
use crate::scripting::machine::Machine;

impl Functions<'_> {
    pub(crate) fn add_general_scoreboard_entry(&mut self, m: &mut Machine) -> Result<(), String> {
        // AddGeneralScoreboardEntry (0x00663210, ForScript_AddGeneralScoreboardEntry 0x0072D860): an entry appended to the scoreboard scene's list, no cap.
        // The name, then five ints (victories, defeats, fatalities, qualified, dead); a cell of another kind fails the
        // command (-639, the jumps to 0x00663262). The two flags are any non-zero (`SETNZ` at 0x00663319, 0x00663320).
        // Left: the two null tests before the append. The GUI system (`ClientExoApp`+0x158, 0x00663304) is there
        // while a script runs, and its slot 0x60 (`GUISystem::Scene` 0x00523FD0, a lookup in the scene map at +0x58,
        // called with 0x18 at 0x0066330F) always finds the scene: the system's constructor makes
        // `GUIGeneralScoreboard` and adds it under 0x18 (`AddScene` 0x005240D0 at 0x006153A8) whatever the install
        // has, shown or not, so an entry added before ShowGeneralScoreboardGUI is kept.
        let name = m.pop_string()?.to_string();
        let (victories, defeats, fatalities) = (m.pop_int()?, m.pop_int()?, m.pop_int()?);
        let (qualified, dead) = (m.pop_int()? != 0, m.pop_int()? != 0);
        let entry = ScoreboardEntry {
            name,
            victories,
            defeats,
            fatalities,
            qualified,
            dead,
        };
        self.game.world.interface_mut().general_scoreboard.push(entry);
        Ok(())
    }

    /// The handler of `SET_CHAMPIONSHIP_SCOREBOARD_ENTRY | SET_TOURNAMENT_SCOREBOARD_ENTRY`.
    pub(crate) fn set_championship_scoreboard_entry(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        // SetChampionshipScoreboardEntry (0x00663380, ForScript_SetChampionshipScoreboardEntry 0x0072C210, ids 0 to 30) and SetTournamentScoreboardEntry (0x006634B0, ForScript_SetTournamentScoreboardEntry 0x0072B690, ids 0 to
        // 14): the fixed slot's name, winner (or defeated) and is-player flags; an id out of range (compared unsigned) is
        // dropped.
        // SetChampionshipScoreboardEntry pops the id, the name, the winner flag and the is-player flag (0x006633C1,
        // 0x006633E6, 0x00663419, 0x00663435); a cell of another kind fails the command (-639, 0x006633FC). The flags
        // are any non-zero (`SETNZ` at 0x00663460, 0x00663468). Left: its two null tests before the write. The GUI
        // system (`ClientExoApp`+0x158, 0x0066344A) is there while a script runs, and its slot 0x60
        // (`GUISystem::Scene` 0x00523FD0, a lookup in the scene map at +0x58, called with 0x19 at 0x00663455) always
        // finds the scene: the system's constructor makes `GUIChampionshipScoreboard` (0x0072C890) and adds it under
        // 0x19 (`AddScene` 0x005240D0 at 0x006153E1) whatever the install has, shown or not, so an entry set before
        // ShowChampionshipScoreboardGUI is kept.
        let id = usize::try_from(m.pop_int()?).unwrap_or(usize::MAX);
        let name = m.pop_string()?.to_string();
        let (flag, is_player) = (m.pop_int()? != 0, m.pop_int()? != 0);
        let ui = self.game.world.interface_mut();
        let slots = if command == SET_CHAMPIONSHIP_SCOREBOARD_ENTRY {
            &mut ui.championship_scoreboard
        } else {
            &mut ui.tournament_scoreboard
        };
        if let Some(slot) = slots.get_mut(id) {
            *slot = BracketEntry { name, flag, is_player };
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {

    use crate::scripting::commands::gui::tests_support::tests::{entry, st};

    use crate::scripting::value::Value;
    use crate::scripting::value::Value::Int as I;

    /// Runs SetTournamentScoreboardEntry with `cells` as its four arguments (the first on top, as the compiler pushes them):
    /// whether the command succeeded and the stack left.
    fn set_tournament(w: &mut crate::world::World, cells: &[Value]) -> (bool, Vec<Value>) {
        use crate::scripting::commands::names::SET_TOURNAMENT_SCOREBOARD_ENTRY;
        use crate::scripting::machine::{Machine, Op, Script};
        let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: SET_TOURNAMENT_SCOREBOARD_ENTRY,
            args: 4,
        });
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let ran = machine
            .run(&script, &mut crate::scripting::delivery::functions(w))
            .is_ok();
        (ran, machine.stack().to_vec())
    }

    fn all_empty(w: &crate::world::World) -> bool {
        w.interface()
            .tournament_scoreboard
            .iter()
            .all(|e| *e == crate::gui::BracketEntry::default())
    }

    /// `ScriptCommand::SETTOURNAMENTSCOREBOARDENTRY` 0x006634B0 pops the id (0x006634F1), the name (0x00663516), then the
    /// defeated flag (0x00663549) and the is-player flag (0x00663565), handed in that order to
    /// `ForScript_SetTournamentScoreboardEntry` (0x0072B690); it answers nothing.
    #[test]
    fn set_tournament_scoreboard_entry_0x006634b0_pops_id_name_flag_then_is_player() {
        let mut w = crate::world::World::default();
        let (ran, stack) = set_tournament(&mut w, &[I(3), st("Knight"), I(1), I(0)]);
        assert!(ran);
        assert!(stack.is_empty());
        assert_eq!(w.interface().tournament_scoreboard[3], entry("Knight", true, false));
        let (ran, _) = set_tournament(&mut w, &[I(4), st("Hero"), I(0), I(1)]);
        assert!(ran);
        assert_eq!(w.interface().tournament_scoreboard[4], entry("Hero", false, true));
    }

    /// Both flags are any non-zero (`SETNZ` at 0x00663590 and 0x00663598): a negative or large int is true, 0 alone false.
    #[test]
    fn set_tournament_scoreboard_entry_0x006634b0_flags_are_any_non_zero() {
        let mut w = crate::world::World::default();
        for (value, set) in [(0, false), (1, true), (-1, true), (7, true), (i32::MIN, true)] {
            let (ran, _) = set_tournament(&mut w, &[I(0), st("a"), I(value), I(value)]);
            assert!(ran);
            assert_eq!(
                w.interface().tournament_scoreboard[0],
                entry("a", set, set),
                "flags of {value}"
            );
        }
    }

    /// The id is bounded unsigned against 15 (`CMP EDI,0xF / JNC` at 0x0072B695): 0 and 14 are slots; 15, a larger id and a
    /// negative one write nothing, and the command still succeeds.
    #[test]
    fn set_tournament_scoreboard_entry_0x006634b0_ids_0_to_14_alone_are_slots() {
        use crate::gui::TOURNAMENT_SLOTS;
        let last = i32::try_from(TOURNAMENT_SLOTS).expect("a small count") - 1;
        let mut w = crate::world::World::default();
        for id in [last + 1, 1000, -1, i32::MIN] {
            let (ran, stack) = set_tournament(&mut w, &[I(id), st("out"), I(1), I(1)]);
            assert!(ran, "an id of {id} does not fail the command");
            assert!(stack.is_empty());
            assert!(all_empty(&w), "an id of {id} writes nothing");
        }
        assert_eq!(w.interface().tournament_scoreboard.len(), TOURNAMENT_SLOTS);
        set_tournament(&mut w, &[I(0), st("first"), I(0), I(0)]);
        set_tournament(&mut w, &[I(last), st("last"), I(1), I(0)]);
        assert_eq!(w.interface().tournament_scoreboard[0], entry("first", false, false));
        assert_eq!(
            w.interface().tournament_scoreboard[TOURNAMENT_SLOTS - 1],
            entry("last", true, false)
        );
    }

    /// An id cell that is no int fails the command (-639: `JZ` at 0x006634F8 to 0x0066352C) before anything is written.
    #[test]
    fn set_tournament_scoreboard_entry_0x006634b0_an_id_that_is_no_int_fails() {
        let mut w = crate::world::World::default();
        let (ran, _) = set_tournament(&mut w, &[st("2"), st("a"), I(1), I(1)]);
        assert!(!ran);
        assert!(all_empty(&w));
    }

    /// A name cell that is no string fails the command (-639: `JNZ` at 0x0066351D not taken), the slot unwritten.
    #[test]
    fn set_tournament_scoreboard_entry_0x006634b0_a_name_that_is_no_string_fails() {
        let mut w = crate::world::World::default();
        let (ran, _) = set_tournament(&mut w, &[I(2), I(5), I(1), I(1)]);
        assert!(!ran);
        assert!(all_empty(&w));
    }

    /// A flag cell that is no int, either of them, fails the command (-639: `JZ` at 0x00663550 and 0x0066356C), the slot
    /// unwritten.
    #[test]
    fn set_tournament_scoreboard_entry_0x006634b0_a_flag_that_is_no_int_fails() {
        let mut w = crate::world::World::default();
        let (ran, _) = set_tournament(&mut w, &[I(2), st("a"), st("x"), I(1)]);
        assert!(!ran);
        assert!(all_empty(&w));
        let (ran, _) = set_tournament(&mut w, &[I(2), st("a"), I(1), st("x")]);
        assert!(!ran);
        assert!(all_empty(&w));
    }

    /// A second set of a slot replaces its name, flag and is-player (the writes to the entry's +0x58, +0x80 and +0x90 in
    /// 0x0072B690); the championship bracket is left alone.
    #[test]
    fn set_tournament_scoreboard_entry_0x006634b0_a_second_set_replaces_the_slot() {
        let mut w = crate::world::World::default();
        let championship = w.interface().championship_scoreboard.clone();
        set_tournament(&mut w, &[I(5), st("first"), I(1), I(1)]);
        set_tournament(&mut w, &[I(5), st("second"), I(0), I(0)]);
        assert_eq!(w.interface().tournament_scoreboard[5], entry("second", false, false));
        let set = w
            .interface()
            .tournament_scoreboard
            .iter()
            .filter(|e| **e != crate::gui::BracketEntry::default())
            .count();
        assert_eq!(set, 1);
        assert_eq!(w.interface().championship_scoreboard, championship);
    }
}
