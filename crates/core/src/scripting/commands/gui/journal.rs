//! The journal script commands' handlers (LogStoryEvent, CloseQuestGroup, RemoveQuest, SetStoryPlot), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::scripting::commands::Functions;
use crate::scripting::commands::names::CLOSE_QUEST_GROUP;
use crate::scripting::machine::Machine;

impl Functions<'_> {
    pub(super) fn log_story_event(&mut self, m: &mut Machine) -> Result<(), String> {
        // LogStoryEvent (0x00666DA0): an id above 0 (`JLE` at 0x00666DF6) is logged with an empty string (0x00666E13).
        let id = m.pop_int()?;
        if id > 0 {
            self.world.for_script_log_story_event(id, ""); // CALL 0x00643BF0 at 0x00666E36
        }
        Ok(())
    }

    /// The handler of `CLOSE_QUEST_GROUP | REMOVE_QUEST`.
    pub(super) fn close_quest_group(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        // CloseQuestGroup (0x00663F00) and RemoveQuest (0x00663FE0): a name in the journal's plot groups
        // (Journal::IsInPlotGroups 0x006EBAC0: the groups list, and every plot of entry type 14 that the plot manager's
        // load adds to it) is a group: CloseQuestGroup completes its entries (CompletePlotGroup 0x006F5DA0, no event) and
        // RemoveQuest does nothing; any other name is one plot, which CloseQuestGroup completes (CompletePlot 0x006F5380,
        // no event) and RemoveQuest takes out of the journal's lists (RemovePlot 0x006EF5E0).
        // A cell that is no string fails the command (-639, `JNZ` at 0x00663F52 not taken). Nothing more without a journal,
        // the module's (`GetJournal` 0x005D5810 null without a module: `JZ` at 0x00663F7B, and RemoveQuest's after its call).
        let name = m.pop_string()?; // StackPopString, CALL 0x00A2F4C0 at 0x00663F4B
        if self.world.get(self.world.module()).is_none() {
            return Ok(()); // CALL 0x005D5810 at 0x00663F72
        }
        // `Journal::IsInPlotGroups` CALL 0x00663F84 (CloseQuestGroup), 0x00664064 (RemoveQuest).
        let group = self.world.journal.has_group(&name) /* CALL 0x00663F84 */
            || self
                .plot(&name)
                .is_some_and(|p| p.entry_type == crate::world::plots::PLOT_GROUP_TYPE);
        match (command, group) {
            (CLOSE_QUEST_GROUP, true) => self.complete_plot_group(&name, false), // CALL 0x006F5DA0 at 0x00663F96
            (CLOSE_QUEST_GROUP, false) => self.complete_plot(&name, false),      // CALL 0x006F5380 at 0x00663FA2
            (_, false) => {
                self.world.journal.remove_plot(&name);
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn set_story_plot(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetStoryPlot (0x00663DA0, plotman.md): the plot's resref, by GUID or resref, as the
        // journal's story plot (`Journal::SetStoryPlot` 0x0064DBA0, CALL at 0x00663E4F); "" for a plot not known
        // (`ForScript_GetPlotResRef` 0x0075F070 leaves its string empty), which clears it. A cell that is no string
        // fails the command (-639, `JNZ` at 0x00663DF3 not taken). Nothing is stored without a party (`GetParty`
        // 0x005D57C0, `JZ` at 0x00663E1A) or a journal, the module's (`GetJournal` 0x005D5810 null without a
        // module, `JZ` at 0x00663E31).
        let plot = m.pop_string()?; // StackPopString, CALL 0x00A2F4C0 at 0x00663DEC
        let party = crate::game::party::membership::get_party(self.world); // CALL 0x005D57C0 at 0x00663E13
        let journal = self.world.get(self.world.module()).is_some(); // CALL 0x005D5810 at 0x00663E28
        if party.is_none() || !journal {
            return Ok(());
        }
        let resref = self.plot(&plot).map(|p| p.resref.clone()).unwrap_or_default(); // CALL 0x0075F070 at 0x00663E48
        self.world.interface.story_plot = resref;
        Ok(())
    }
}

#[cfg(test)]
mod tests {

    use crate::scripting::commands::gui::tests_support::tests::string;

    use crate::scripting::value::Value;
    use crate::scripting::value::Value::Int as I;

    /// A plot manager holding one plot, found by its GUID or its resref (`PlotManager::FindPlot` 0x0075E850).
    struct StoryPlots;

    /// Fixture: the one plot's GUID.
    const STORY_GUID: &str = "0123456789ABCDEF0123456789ABCDEF";
    /// Fixture: the one plot's resref.
    const STORY_RESREF: &str = "plt_story";

    impl crate::world::game::Data for StoryPlots {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn plot(&self, plot: &str) -> Option<std::sync::Arc<crate::world::plots::PlotData>> {
            (plot == STORY_GUID || plot == STORY_RESREF).then(|| {
                std::sync::Arc::new(crate::world::plots::PlotData {
                    guid: STORY_GUID.into(),
                    resref: STORY_RESREF.into(),
                    ..crate::world::plots::PlotData::default()
                })
            })
        }
    }

    /// Runs `SetStoryPlot` (750) over `cell` with the plots above, then pushes `after`: the result and the stack left.
    fn set_story_plot(w: &mut crate::world::World, cell: Value, after: &[Value]) -> (Result<(), ()>, Vec<Value>) {
        use crate::scripting::commands::names::SET_STORY_PLOT;
        use crate::scripting::{
            commands::Functions,
            machine::{Machine, Op, Script},
        };
        let mut ops = vec![
            Op::Const(cell),
            Op::Action {
                command: SET_STORY_PLOT,
                args: 1,
            },
        ];
        ops.extend(after.iter().cloned().map(Op::Const));
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let mut functions = Functions::new(w);
        functions.data = Some(&StoryPlots);
        let result = machine.run(&script, &mut functions).map_err(|_| ());
        (result, machine.stack().to_vec())
    }

    /// `SetStoryPlot` (0x00663DA0): a cell that is no string fails the command (-639, `JNZ` at 0x00663DF3 not taken) and the
    /// story plot stays.
    #[test]
    fn set_story_plot_0x00663da0_fails_on_a_cell_that_is_no_string() {
        let (mut w, _) = crate::test_support::world();
        w.interface.story_plot = "old".into();
        let (result, _) = set_story_plot(&mut w, I(3), &[]);
        assert!(result.is_err());
        assert_eq!(w.interface.story_plot, "old");
    }

    /// `SetStoryPlot` (0x00663DA0): a plot named by its resref or by its GUID is the story plot, kept as its resref
    /// (`ForScript_GetPlotResRef` 0x0075F070, `Journal::SetStoryPlot` 0x0064DBA0).
    #[test]
    fn set_story_plot_0x00663da0_keeps_the_plots_resref_by_guid_or_resref() {
        let (mut w, _) = crate::test_support::world();
        let (result, _) = set_story_plot(&mut w, string(STORY_RESREF), &[]);
        assert!(result.is_ok());
        assert_eq!(w.interface.story_plot, STORY_RESREF);
        w.interface.story_plot.clear();
        let (result, _) = set_story_plot(&mut w, string(STORY_GUID), &[]);
        assert!(result.is_ok());
        assert_eq!(w.interface.story_plot, STORY_RESREF);
    }

    /// `SetStoryPlot` (0x00663DA0): a plot not known leaves `ForScript_GetPlotResRef`'s string empty (0x0075F0CE), which
    /// the journal takes all the same: the story plot is cleared.
    #[test]
    fn set_story_plot_0x00663da0_clears_the_story_plot_for_a_plot_not_known() {
        let (mut w, _) = crate::test_support::world();
        w.interface.story_plot = STORY_RESREF.into();
        let (result, _) = set_story_plot(&mut w, string("plt_other"), &[]);
        assert!(result.is_ok());
        assert_eq!(w.interface.story_plot, "");
    }

    /// `SetStoryPlot` (0x00663DA0): with no party (`GetParty` 0x005D57C0 null, `JZ` at 0x00663E1A) nothing is stored.
    #[test]
    fn set_story_plot_0x00663da0_stores_nothing_without_a_party() {
        let (mut w, _) = crate::test_support::world();
        w.interface.story_plot = "old".into();
        let party = w.party();
        w.destroy(party);
        let (result, _) = set_story_plot(&mut w, string(STORY_RESREF), &[]);
        assert!(result.is_ok());
        assert_eq!(w.interface.story_plot, "old");
    }

    /// `SetStoryPlot` (0x00663DA0): with no module there is no journal (`GetJournal` 0x005D5810 null, `JZ` at 0x00663E31):
    /// nothing is stored.
    #[test]
    fn set_story_plot_0x00663da0_stores_nothing_without_a_module() {
        let (mut w, _) = crate::test_support::world();
        w.interface.story_plot = "old".into();
        let module = w.module();
        w.destroy(module);
        let (result, _) = set_story_plot(&mut w, string(STORY_RESREF), &[]);
        assert!(result.is_ok());
        assert_eq!(w.interface.story_plot, "old");
    }

    /// `SetStoryPlot` (0x00663DA0) answers 0 (`XOR EAX,EAX` at 0x00663E65) and pushes nothing: the script goes on.
    #[test]
    fn set_story_plot_0x00663da0_answers_0_and_pushes_nothing() {
        let (mut w, _) = crate::test_support::world();
        let (result, stack) = set_story_plot(&mut w, string(STORY_RESREF), &[I(8)]);
        assert!(result.is_ok());
        assert!(matches!(stack.as_slice(), [Value::Int(8)]));
    }

    /// Runs `CloseQuestGroup` (846) over `cell`, then pushes `after`: the result and the stack left.
    fn close_quest_group(w: &mut crate::world::World, cell: Value, after: &[Value]) -> (Result<(), ()>, Vec<Value>) {
        quest_command(w, crate::scripting::commands::names::CLOSE_QUEST_GROUP, cell, after)
    }

    /// Runs `RemoveQuest` (850) over `cell`, then pushes `after`: the result and the stack left.
    fn remove_quest(w: &mut crate::world::World, cell: Value, after: &[Value]) -> (Result<(), ()>, Vec<Value>) {
        quest_command(w, crate::scripting::commands::names::REMOVE_QUEST, cell, after)
    }

    /// Runs the one-string journal command `command` over `cell`, then pushes `after`: the result and the stack left.
    fn quest_command(
        w: &mut crate::world::World,
        command: u16,
        cell: Value,
        after: &[Value],
    ) -> (Result<(), ()>, Vec<Value>) {
        use crate::scripting::{
            commands::Functions,
            machine::{Machine, Op, Script},
        };
        let mut ops = vec![Op::Const(cell), Op::Action { command, args: 1 }];
        ops.extend(after.iter().cloned().map(Op::Const));
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let result = machine.run(&script, &mut Functions::new(w)).map_err(|_| ());
        (result, machine.stack().to_vec())
    }

    /// Fixture: a top-level entry of the journal's active list, filed under `group`.
    fn listed(w: &mut crate::world::World, resref: &str, group: &str) {
        w.journal.active.push(crate::world::plots::journal::JournalEntry {
            resref: resref.into(),
            group: group.into(),
            ..Default::default()
        });
    }

    fn active(w: &crate::world::World) -> Vec<&str> {
        w.journal.active.iter().map(|e| e.resref.as_str()).collect()
    }

    fn completed(w: &crate::world::World) -> Vec<&str> {
        w.journal.completed.iter().map(|e| e.resref.as_str()).collect()
    }

    /// `CloseQuestGroup` (0x00663F00): a cell that is no string fails the command (-639, `JNZ` at 0x00663F52 not taken) and
    /// nothing is completed.
    #[test]
    fn close_quest_group_0x00663f00_fails_on_a_cell_that_is_no_string() {
        let (mut w, _) = crate::test_support::world();
        listed(&mut w, "quest", "");
        let (result, _) = close_quest_group(&mut w, I(3), &[]);
        assert!(result.is_err());
        assert_eq!(active(&w), ["quest"]);
        assert!(w.journal.completed.is_empty());
    }

    /// `CloseQuestGroup` (0x00663F00): with no module there is no journal (`GetJournal` 0x005D5810 null, `JZ` at 0x00663F7B):
    /// nothing is completed.
    #[test]
    fn close_quest_group_0x00663f00_completes_nothing_without_a_module() {
        let (mut w, _) = crate::test_support::world();
        listed(&mut w, "quest", "");
        let module = w.module();
        w.destroy(module);
        let (result, _) = close_quest_group(&mut w, string("quest"), &[]);
        assert!(result.is_ok());
        assert_eq!(active(&w), ["quest"]);
        assert!(w.journal.completed.is_empty());
    }

    /// `CloseQuestGroup` (0x00663F00): a name among the journal's plot groups (`IsInPlotGroups`, CALL at 0x00663F84) completes
    /// every entry filed under it (`CompletePlotGroup` 0x006F5DA0); an entry of another group stays.
    #[test]
    fn close_quest_group_0x00663f00_completes_a_groups_entries() {
        let (mut w, _) = crate::test_support::world();
        w.journal.add_plot_group("grp", 0);
        listed(&mut w, "a", "grp");
        listed(&mut w, "b", "other");
        listed(&mut w, "c", "grp");
        let (result, _) = close_quest_group(&mut w, string("grp"), &[]);
        assert!(result.is_ok());
        assert_eq!(active(&w), ["b"]);
        assert_eq!(completed(&w), ["a", "c"]);
        assert!(w.journal.completed.iter().all(|e| e.completed));
    }

    /// `CloseQuestGroup` (0x00663F00): `IsInPlotGroups` matches the group without case (0x006EBAC0), but `CompletePlotGroup`
    /// (0x006F5DA0) takes the name as given and matches entries' groups exactly: an entry filed under another case stays, and
    /// the name is not taken as a plot either.
    #[test]
    fn close_quest_group_0x00663f00_a_group_found_without_case_completes_exact_matches() {
        let (mut w, _) = crate::test_support::world();
        w.journal.add_plot_group("grp", 0);
        listed(&mut w, "a", "grp");
        listed(&mut w, "GRP", "");
        listed(&mut w, "b", "GRP");
        let (result, _) = close_quest_group(&mut w, string("GRP"), &[]);
        assert!(result.is_ok());
        assert_eq!(active(&w), ["a", "GRP"]);
        assert_eq!(completed(&w), ["b"]);
    }

    /// `CloseQuestGroup` (0x00663F00): a name that is no group is one plot, completed (`CompletePlot` 0x006F5380, CALL at
    /// 0x00663FA2): marked completed and moved to the completed list.
    #[test]
    fn close_quest_group_0x00663f00_completes_a_plot_that_is_no_group() {
        let (mut w, _) = crate::test_support::world();
        listed(&mut w, "quest", "");
        listed(&mut w, "other", "");
        let (result, _) = close_quest_group(&mut w, string("quest"), &[]);
        assert!(result.is_ok());
        assert_eq!(active(&w), ["other"]);
        assert_eq!(completed(&w), ["quest"]);
        assert!(w.journal.completed[0].completed);
    }

    /// `CloseQuestGroup` (0x00663F00) passes both completes the event flag 0 (`PUSH 0x0` at 0x00663F8B): neither a group's
    /// entries nor a single plot queue the plot-completed event.
    #[test]
    fn close_quest_group_0x00663f00_queues_no_plot_completed_event() {
        let (mut w, _) = crate::test_support::world();
        w.journal.add_plot_group("grp", 0);
        listed(&mut w, "a", "grp");
        listed(&mut w, "quest", "");
        let (group, _) = close_quest_group(&mut w, string("grp"), &[]);
        let (plot, _) = close_quest_group(&mut w, string("quest"), &[]);
        assert!(group.is_ok() && plot.is_ok());
        assert_eq!(completed(&w), ["a", "quest"]);
        assert!(!w.has_queued(crate::world::plots::PLOT_COMPLETED));
    }

    /// `CloseQuestGroup` (0x00663F00) answers 0 (`XOR EAX,EAX` at 0x00663FB8) and pushes nothing: the script goes on.
    #[test]
    fn close_quest_group_0x00663f00_answers_0_and_pushes_nothing() {
        let (mut w, _) = crate::test_support::world();
        let (result, stack) = close_quest_group(&mut w, string("quest"), &[I(8)]);
        assert!(result.is_ok());
        assert!(matches!(stack.as_slice(), [Value::Int(8)]));
    }

    /// `RemoveQuest` (0x00663FE0): a cell that is no string fails the command (-639, `JNZ` at 0x00664032 not taken) and
    /// nothing is removed.
    #[test]
    fn remove_quest_0x00663fe0_fails_on_a_cell_that_is_no_string() {
        let (mut w, _) = crate::test_support::world();
        listed(&mut w, "quest", "");
        let (result, _) = remove_quest(&mut w, I(3), &[]);
        assert!(result.is_err());
        assert_eq!(active(&w), ["quest"]);
    }

    /// `RemoveQuest` (0x00663FE0): with no module there is no journal (`GetJournal` 0x005D5810 null, `JZ` at 0x0066405B):
    /// nothing is removed.
    #[test]
    fn remove_quest_0x00663fe0_removes_nothing_without_a_module() {
        let (mut w, _) = crate::test_support::world();
        listed(&mut w, "quest", "");
        let module = w.module();
        w.destroy(module);
        let (result, _) = remove_quest(&mut w, string("quest"), &[]);
        assert!(result.is_ok());
        assert_eq!(active(&w), ["quest"]);
    }

    /// `RemoveQuest` (0x00663FE0): a name among the journal's plot groups (`IsInPlotGroups`, CALL at 0x00664064, without
    /// case) does nothing (`JNZ` at 0x0066406B): an entry of that name, or filed under it, stays.
    #[test]
    fn remove_quest_0x00663fe0_leaves_a_group_alone() {
        let (mut w, _) = crate::test_support::world();
        w.journal.add_plot_group("grp", 0);
        listed(&mut w, "GRP", "");
        listed(&mut w, "a", "GRP");
        let (result, _) = remove_quest(&mut w, string("GRP"), &[]);
        assert!(result.is_ok());
        assert_eq!(active(&w), ["GRP", "a"]);
    }

    /// `RemoveQuest` (0x00663FE0): any other name goes to `Journal::RemovePlot` (0x006EF5E0, CALL at 0x00664074): the first
    /// entry of that resref, exactly, out of each of the three lists; another entry, or one of the name in another case, stays.
    #[test]
    fn remove_quest_0x00663fe0_removes_the_plot_from_each_list() {
        let (mut w, _) = crate::test_support::world();
        listed(&mut w, "quest", "");
        listed(&mut w, "QUEST", "");
        listed(&mut w, "other", "");
        let entry = |resref: &str| crate::world::plots::journal::JournalEntry {
            resref: resref.into(),
            ..Default::default()
        };
        w.journal.completed = vec![entry("quest"), entry("done")];
        w.journal.bare = vec![entry("quest"), entry("quest")];
        let (result, _) = remove_quest(&mut w, string("quest"), &[]);
        assert!(result.is_ok());
        assert_eq!(active(&w), ["QUEST", "other"]);
        assert_eq!(completed(&w), ["done"]);
        let bare: Vec<&str> = w.journal.bare.iter().map(|e| e.resref.as_str()).collect();
        assert_eq!(bare, ["quest"]);
    }

    /// `RemoveQuest` (0x00663FE0) answers 0 (`XOR EAX,EAX` at 0x0066408A) and pushes nothing: the script goes on.
    #[test]
    fn remove_quest_0x00663fe0_answers_0_and_pushes_nothing() {
        let (mut w, _) = crate::test_support::world();
        let (result, stack) = remove_quest(&mut w, string("quest"), &[I(8)]);
        assert!(result.is_ok());
        assert!(matches!(stack.as_slice(), [Value::Int(8)]));
    }
}
