//! The journal script commands' handlers (LogStoryEvent, CloseQuestGroup, RemoveQuest, SetStoryPlot), each a slot of
//! the exe's `CVirtualMachineCommands` table.

use crate::game::party::membership;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::CLOSE_QUEST_GROUP;
use crate::scripting::machine::Machine;

impl Functions<'_> {
    pub(crate) fn log_story_event(&mut self, m: &mut Machine) -> Result<(), String> {
        // LogStoryEvent (0x00666DA0): an id above 0 (`JLE` at 0x00666DF6) is logged with an empty string (0x00666E13).
        let id = m.pop_int()?;
        if id > 0 {
            self.game.world.for_script_log_story_event(id, ""); // CALL 0x00643BF0 at 0x00666E36
        }
        Ok(())
    }

    /// The handler of `CLOSE_QUEST_GROUP | REMOVE_QUEST`.
    pub(crate) fn close_quest_group(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        // CloseQuestGroup (0x00663F00) and RemoveQuest (0x00663FE0): a name among the journal's headings
        // (Journal::IsInPlotGroups 0x006EBAC0, which the plots' load fills with every heading plot) is a group:
        // CloseQuestGroup completes its entries (CompletePlotGroup 0x006F5DA0, no event) and RemoveQuest does nothing;
        // any other name is one plot, which CloseQuestGroup completes (CompletePlot 0x006F5380, no event) and
        // RemoveQuest takes out of the journal's lists (RemovePlot 0x006EF5E0). A cell that is no string fails the
        // command (-639, `JNZ` at 0x00663F52 not taken). Nothing more without a journal, the module's (`GetJournal`
        // 0x005D5810 null without a module: `JZ` at 0x00663F7B, and RemoveQuest's after its call).
        let name = m.pop_string()?; // StackPopString, CALL 0x00A2F4C0 at 0x00663F4B
        if self.game.world.get(self.game.world.module()).is_none() {
            return Ok(()); // CALL 0x005D5810 at 0x00663F72
        }
        // `Journal::IsInPlotGroups` CALL 0x00663F84 (CloseQuestGroup), 0x00664064 (RemoveQuest).
        let group = self.game.world.plots().journal.has_group(&name); // CALL 0x00663F84
        match (command, group) {
            (CLOSE_QUEST_GROUP, true) => self.complete_plot_group(&name, false), // CALL 0x006F5DA0 at 0x00663F96
            (CLOSE_QUEST_GROUP, false) => self.complete_plot(&name, false),      // CALL 0x006F5380 at 0x00663FA2
            (_, false) => {
                self.game.world.plots_mut().journal.remove_plot(&name);
            }
            _ => {}
        }
        Ok(())
    }

    pub(crate) fn set_story_plot(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetStoryPlot (0x00663DA0, plotman.md): the plot's resref, by GUID or resref, as the
        // journal's story plot (`Journal::SetStoryPlot` 0x0064DBA0, CALL at 0x00663E4F); "" for a plot not known
        // (`ForScript_GetPlotResRef` 0x0075F070 leaves its string empty), which clears it. A cell that is no string
        // fails the command (-639, `JNZ` at 0x00663DF3 not taken). Nothing is stored without a party (`GetParty`
        // 0x005D57C0, `JZ` at 0x00663E1A) or a journal, the module's (`GetJournal` 0x005D5810 null without a
        // module, `JZ` at 0x00663E31).
        let plot = m.pop_string()?; // StackPopString, CALL 0x00A2F4C0 at 0x00663DEC
        let party = membership::get_party(self.game.world); // CALL 0x005D57C0 at 0x00663E13
        let journal = self.game.world.get(self.game.world.module()).is_some(); // CALL 0x005D5810 at 0x00663E28
        if party.is_none() || !journal {
            return Ok(());
        }
        let resref = self.plot(&plot).map(|p| p.resref.clone()).unwrap_or_default(); // CALL 0x0075F070 at 0x00663E48
        self.game.world.plots_mut().journal.story_plot = resref;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::scripting::commands::names::{CLOSE_QUEST_GROUP, REMOVE_QUEST, SET_STORY_PLOT};
    use crate::scripting::contract_tests::{Ran, action, run, st};
    use crate::scripting::machine::Op;
    use crate::scripting::value::Value;
    use crate::scripting::value::Value::Int as I;
    use crate::world::World;
    use crate::world::plots::journal::JournalEntry;

    /// Fixture: the one plot's GUID.
    const STORY_GUID: &str = "0123456789ABCDEF0123456789ABCDEF";
    /// Fixture: the one plot's resref.
    const STORY_RESREF: &str = "plt_story";

    /// Runs the one-string journal command `command` over `cell` for the hero, then pushes `after`.
    fn journal_command(w: &mut World, command: u16, cell: Value, after: &[Value]) -> Ran {
        let mut ops = vec![Op::Const(cell), action(command, 1)];
        ops.extend(after.iter().cloned().map(Op::Const));
        ops.push(Op::Retn);
        let hero = w.hero();
        run(w, hero, ops)
    }

    /// Fixture: the one plot of [`STORY_GUID`] and [`STORY_RESREF`] entered.
    fn enter_story(w: &mut World) {
        crate::test_support::enter_plots(
            w,
            [crate::world::plots::plot::PlotData {
                guid: STORY_GUID.into(),
                resref: STORY_RESREF.into(),
                ..Default::default()
            }],
        );
    }

    /// Runs `SetStoryPlot` (750) over `cell` with the one plot of [`STORY_GUID`] and [`STORY_RESREF`] entered.
    fn set_story_plot(w: &mut World, cell: Value) -> Ran {
        enter_story(w);
        journal_command(w, SET_STORY_PLOT, cell, &[])
    }

    /// Runs `CloseQuestGroup` (846) over `cell`.
    fn close_quest_group(w: &mut World, cell: Value) -> Ran {
        journal_command(w, CLOSE_QUEST_GROUP, cell, &[])
    }

    /// Runs `RemoveQuest` (850) over `cell`.
    fn remove_quest(w: &mut World, cell: Value) -> Ran {
        journal_command(w, REMOVE_QUEST, cell, &[])
    }

    /// Fixture: a top-level entry of the journal's active list, filed under `group`.
    fn listed(w: &mut World, resref: &str, group: &str) {
        w.plots_mut().journal.in_progress.push(JournalEntry {
            resref: resref.into(),
            group: group.into(),
            ..Default::default()
        });
    }

    fn active(w: &World) -> Vec<&str> {
        w.plots()
            .journal
            .in_progress
            .iter()
            .map(|e| e.resref.as_str())
            .collect()
    }

    fn completed(w: &World) -> Vec<&str> {
        w.plots().journal.completed.iter().map(|e| e.resref.as_str()).collect()
    }

    /// The three journal commands each answer 0 and push nothing: the script goes on. `SetStoryPlot` (0x00663DA0) at
    /// `XOR EAX,EAX` 0x00663E65, `CloseQuestGroup` (0x00663F00) at 0x00663FB8, `RemoveQuest` (0x00663FE0) at
    /// 0x0066408A.
    #[test]
    fn the_journal_commands_answer_0_and_push_nothing() {
        for (command, name) in [
            (SET_STORY_PLOT, STORY_RESREF),
            (CLOSE_QUEST_GROUP, "quest"),
            (REMOVE_QUEST, "quest"),
        ] {
            let (mut w, _) = crate::test_support::world();
            if command == SET_STORY_PLOT {
                enter_story(&mut w);
            }
            let ran = journal_command(&mut w, command, st(name), &[I(8)]);
            assert!(ran.ok(), "{command}");
            assert_eq!(ran.stack, [I(8)], "{command}");
        }
    }

    /// A cell that is no string fails each journal command and changes nothing: `SetStoryPlot` (0x00663DA0, -639,
    /// `JNZ` at 0x00663DF3 not taken) keeps the story plot, `CloseQuestGroup` (0x00663F00, -639, `JNZ` at 0x00663F52
    /// not taken) completes nothing, `RemoveQuest` (0x00663FE0, -639, `JNZ` at 0x00664032 not taken) removes nothing.
    #[test]
    fn the_journal_commands_fail_on_a_cell_that_is_no_string() {
        for command in [SET_STORY_PLOT, CLOSE_QUEST_GROUP, REMOVE_QUEST] {
            let (mut w, _) = crate::test_support::world();
            w.plots_mut().journal.story_plot = "old".into();
            listed(&mut w, "quest", "");
            if command == SET_STORY_PLOT {
                enter_story(&mut w);
            }
            assert!(!journal_command(&mut w, command, I(3), &[]).ok(), "{command}");
            assert_eq!(w.plots().journal.story_plot, "old");
            assert_eq!(active(&w), ["quest"]);
            assert!(w.plots().journal.completed.is_empty());
        }
    }

    /// With no module there is no journal (`GetJournal` 0x005D5810 null): `SetStoryPlot` (0x00663DA0, `JZ` at
    /// 0x00663E31) stores nothing, `CloseQuestGroup` (0x00663F00, `JZ` at 0x00663F7B) completes nothing and
    /// `RemoveQuest` (0x00663FE0, `JZ` at 0x0066405B) removes nothing.
    #[test]
    fn the_journal_commands_do_nothing_without_a_module() {
        for command in [SET_STORY_PLOT, CLOSE_QUEST_GROUP, REMOVE_QUEST] {
            let (mut w, _) = crate::test_support::world();
            w.plots_mut().journal.story_plot = "old".into();
            listed(&mut w, "quest", "");
            let module = w.module();
            w.destroy(module);
            let name = if command == SET_STORY_PLOT {
                enter_story(&mut w);
                STORY_RESREF
            } else {
                "quest"
            };
            assert!(journal_command(&mut w, command, st(name), &[]).ok(), "{command}");
            assert_eq!(w.plots().journal.story_plot, "old");
            assert_eq!(active(&w), ["quest"]);
            assert!(w.plots().journal.completed.is_empty());
        }
    }

    /// `SetStoryPlot` (0x00663DA0): a plot named by its resref or by its GUID is the story plot, kept as its resref
    /// (`ForScript_GetPlotResRef` 0x0075F070, `Journal::SetStoryPlot` 0x0064DBA0).
    #[test]
    fn set_story_plot_keeps_the_plots_resref_by_guid_or_resref() {
        let (mut w, _) = crate::test_support::world();
        for name in [STORY_RESREF, STORY_GUID] {
            w.plots_mut().journal.story_plot.clear();
            assert!(set_story_plot(&mut w, st(name)).ok());
            assert_eq!(w.plots().journal.story_plot, STORY_RESREF, "{name}");
        }
    }

    /// `SetStoryPlot` (0x00663DA0): a plot not known leaves `ForScript_GetPlotResRef`'s string empty (0x0075F0CE),
    /// which the journal takes all the same: the story plot is cleared.
    #[test]
    fn set_story_plot_clears_the_story_plot_for_a_plot_not_known() {
        let (mut w, _) = crate::test_support::world();
        w.plots_mut().journal.story_plot = STORY_RESREF.into();
        assert!(set_story_plot(&mut w, st("plt_other")).ok());
        assert_eq!(w.plots().journal.story_plot, "");
    }

    /// `SetStoryPlot` (0x00663DA0): with no party (`GetParty` 0x005D57C0 null, `JZ` at 0x00663E1A) nothing is stored.
    #[test]
    fn set_story_plot_stores_nothing_without_a_party() {
        let (mut w, _) = crate::test_support::world();
        w.plots_mut().journal.story_plot = "old".into();
        let party = w.party();
        w.destroy(party);
        assert!(set_story_plot(&mut w, st(STORY_RESREF)).ok());
        assert_eq!(w.plots().journal.story_plot, "old");
    }

    /// `CloseQuestGroup` (0x00663F00): a name among the journal's plot groups (`IsInPlotGroups`, CALL at 0x00663F84)
    /// completes every entry filed under it (`CompletePlotGroup` 0x006F5DA0); an entry of another group stays.
    #[test]
    fn close_quest_group_completes_a_groups_entries() {
        let (mut w, _) = crate::test_support::world();
        w.plots_mut().journal.add_plot_group("grp", 0);
        listed(&mut w, "a", "grp");
        listed(&mut w, "b", "other");
        listed(&mut w, "c", "grp");
        assert!(close_quest_group(&mut w, st("grp")).ok());
        assert_eq!(active(&w), ["b"]);
        assert_eq!(completed(&w), ["a", "c"]);
        assert!(w.plots().journal.completed.iter().all(|e| e.completed));
    }

    /// `CloseQuestGroup` (0x00663F00): `IsInPlotGroups` matches the group without case (0x006EBAC0), but
    /// `CompletePlotGroup` (0x006F5DA0) takes the name as given and matches entries' groups exactly: an entry filed
    /// under another case stays, and the name is not taken as a plot either.
    #[test]
    fn close_quest_group_a_group_found_without_case_completes_exact_matches() {
        let (mut w, _) = crate::test_support::world();
        w.plots_mut().journal.add_plot_group("grp", 0);
        listed(&mut w, "a", "grp");
        listed(&mut w, "GRP", "");
        listed(&mut w, "b", "GRP");
        assert!(close_quest_group(&mut w, st("GRP")).ok());
        assert_eq!(active(&w), ["a", "GRP"]);
        assert_eq!(completed(&w), ["b"]);
    }

    /// `CloseQuestGroup` (0x00663F00): a name that is no group is one plot, completed (`CompletePlot` 0x006F5380, CALL
    /// at 0x00663FA2): marked completed and moved to the completed list.
    #[test]
    fn close_quest_group_completes_a_plot_that_is_no_group() {
        let (mut w, _) = crate::test_support::world();
        listed(&mut w, "quest", "");
        listed(&mut w, "other", "");
        assert!(close_quest_group(&mut w, st("quest")).ok());
        assert_eq!(active(&w), ["other"]);
        assert_eq!(completed(&w), ["quest"]);
        assert!(w.plots().journal.completed[0].completed);
    }

    /// `CloseQuestGroup` (0x00663F00) passes both completes the event flag 0 (`PUSH 0x0` at 0x00663F8B): neither a
    /// group's entries nor a single plot queue the plot-completed event.
    #[test]
    fn close_quest_group_queues_no_plot_completed_event() {
        let (mut w, _) = crate::test_support::world();
        w.plots_mut().journal.add_plot_group("grp", 0);
        listed(&mut w, "a", "grp");
        listed(&mut w, "quest", "");
        assert!(close_quest_group(&mut w, st("grp")).ok());
        assert!(close_quest_group(&mut w, st("quest")).ok());
        assert_eq!(completed(&w), ["a", "quest"]);
        assert!(!w.has_queued(crate::world::plots::told::PLOT_COMPLETED));
    }

    /// `RemoveQuest` (0x00663FE0): a name among the journal's plot groups (`IsInPlotGroups`, CALL at 0x00664064,
    /// without case) does nothing (`JNZ` at 0x0066406B): an entry of that name, or filed under it, stays.
    #[test]
    fn remove_quest_leaves_a_group_alone() {
        let (mut w, _) = crate::test_support::world();
        w.plots_mut().journal.add_plot_group("grp", 0);
        listed(&mut w, "GRP", "");
        listed(&mut w, "a", "GRP");
        assert!(remove_quest(&mut w, st("GRP")).ok());
        assert_eq!(active(&w), ["GRP", "a"]);
    }

    /// `RemoveQuest` (0x00663FE0): any other name goes to `Journal::RemovePlot` (0x006EF5E0, CALL at 0x00664074): the
    /// first entry of that resref, exactly, out of each of the three lists; another entry, or one of the name in
    /// another case, stays.
    #[test]
    fn remove_quest_removes_the_plot_from_each_list() {
        let (mut w, _) = crate::test_support::world();
        listed(&mut w, "quest", "");
        listed(&mut w, "QUEST", "");
        listed(&mut w, "other", "");
        let entry = |resref: &str| JournalEntry {
            resref: resref.into(),
            ..Default::default()
        };
        w.plots_mut().journal.completed = vec![entry("quest"), entry("done")];
        w.plots_mut().journal.orphans = vec![entry("quest"), entry("quest")];
        assert!(remove_quest(&mut w, st("quest")).ok());
        assert_eq!(active(&w), ["QUEST", "other"]);
        assert_eq!(completed(&w), ["done"]);
        let bare: Vec<&str> = w.plots().journal.orphans.iter().map(|e| e.resref.as_str()).collect();
        assert_eq!(bare, ["quest"]);
    }
}
