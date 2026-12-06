//! The training and tutorial script commands' handlers (BeginTrainingStep, HighlightGuiElement, SetTrainingMode, ShowTutorial), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::gui::GUI_HIGHLIGHTS;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;

impl Functions<'_> {
    pub(crate) fn begin_training_step(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // BeginTrainingStep (0x00663760 over 0x00693190): the step, the event the tutorial waits for and its argument
        // (0 for any), kept where TutorialControl::send_event reads them (0x00693290: an event of the type, and the argument
        // 0 or equal), then every GUI highlight cleared (0x0060EAE0). A cell that is no int fails the command (-639, the
        // jumps to 0x00663777); the argument is popped only for more than 2 arguments (`Functions::call` puts a 0 under a
        // shorter call). The step is stored only with a module (`GetModule` 0x005D4FC0 null, the jump at 0x006637C8:
        // nothing); the control's own null test (0x006637DC) is left: the control is a value of the world's interface.
        let step = m.pop_int()?; // StackPopInteger, CALL 0x00A2F3C0 at 0x0066376E
        let kind = m.pop_int()?; // StackPopInteger at 0x0066378D
        // BeginTrainingStep (0x00663760): the event argument is popped only for more than 2 arguments, else it is 0
        // (`006637a2 JLE 0x006637b7` after `CMP argc,2` at 0x00663796, the local zeroed at 0x0066379b).
        let arg = if args > 2 { m.pop_int()? } else { 0 }; // StackPopInteger at 0x006637AE
        if self.game.world.get(self.game.world.module()).is_none() {
            return Ok(());
        }
        let ui = self.game.world.interface_mut(); // ForScript_BeginTrainingStep, CALL 0x00693190 at 0x006637FD
        ui.tutorials.waiting = Some(crate::gui::tutorials::Waiting {
            step,
            kind,
            event: (arg != 0).then_some(arg as u64),
        });
        ui.gui_highlights = [None; GUI_HIGHLIGHTS];
        Ok(())
    }

    pub(crate) fn highlight_gui_element(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // HighlightGuiElement (0x00663D30 over 0x0060EA60): the element's on flag and argument, for an element below the
        // array's count (unsigned); never turned off by this command.
        let element = usize::try_from(m.pop_int()?).unwrap_or(usize::MAX);
        // HighlightGuiElement (0x00663D30): the argument is popped only for more than 1 argument, else it is 0
        // (`00663d5e JLE 0x00663d73` after `CMP argc,1` at 0x00663d52, the local zeroed at 0x00663d57).
        let arg = if args > 1 { m.pop_int()? } else { 0 };
        if let Some(slot) = self.game.world.interface_mut().gui_highlights.get_mut(element) {
            *slot = Some(arg);
        }
        Ok(())
    }

    // SetTrainingMode (0x006636F0): the int popped (a cell that is no int fails the command, -639: `JNZ` at
    // 0x0066370A), then `ForScript_SetTrainingMode` on the module's tutorial control (CALL 0x00692E90 at 0x00663751)
    // only with a module (`GetModule` 0x005D4FC0 null, the jump at 0x00663726: nothing). The control's own null test
    // (0x0066373A) is left: the control here is a value of the world's interface, always there. It answers 0.
    pub(crate) fn set_training_mode_command(&mut self, m: &mut Machine) -> Result<(), String> {
        let mode = m.pop_int()?; // StackPopInteger, CALL 0x00A2F3C0 at 0x00663703
        if self.game.world.get(self.game.world.module()).is_some() {
            self.set_training_mode(mode)?; // CALL 0x00692E90 at 0x00663751
        }
        Ok(())
    }

    // ShowTutorial 0x00651780: handler (DAOLib dev/script_commands)
    pub(crate) fn show_tutorial(&mut self, m: &mut Machine) -> Result<(), String> {
        let id = m.pop_int()?;
        self.game.print(format!("tutorial: {id}"));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::gui::GUI_HIGHLIGHTS;

    use crate::scripting::commands::gui::tests_support::tests::run_one_argument;
    use crate::scripting::commands::names::{BEGIN_TRAINING_STEP, HIGHLIGHT_GUI_ELEMENT, SET_TRAINING_MODE};

    use crate::scripting::value::Value;
    use crate::scripting::value::Value::Int as I;

    /// Fixture: every slot highlighted, slot n with the argument n + 1.
    fn highlight_every_slot(w: &mut crate::world::World, hero: u32) {
        for slot in 0..GUI_HIGHLIGHTS {
            let index = i32::try_from(slot).expect("a small index");
            crate::test_support::call(w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(index), I(index + 1)]);
        }
        assert!(w.interface().gui_highlights.iter().all(Option::is_some));
    }

    /// Runs `cells` (pushed in order, the last on top) then BeginTrainingStep with `args` arguments, then `after`; the
    /// script's result and the stack it leaves.
    fn begin_training_step(
        w: &mut crate::world::World,
        cells: &[Value],
        args: u8,
        after: &[Value],
    ) -> (Result<(), ()>, Vec<Value>) {
        use crate::scripting::machine::{Machine, Op, Script};
        let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: BEGIN_TRAINING_STEP,
            args,
        });
        ops.extend(after.iter().cloned().map(Op::Const));
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let result = machine
            .run(&script, &mut crate::scripting::delivery::functions(w))
            .map_err(|_| ());
        (result, machine.stack().to_vec())
    }

    /// `BeginTrainingStep` (0x00663760): a step (the top cell) that is no int fails the command (-639, `JNZ` at 0x00663775
    /// not taken) and stores nothing.
    #[test]
    fn begin_training_step_0x00663760_fails_on_a_step_that_is_no_int() {
        let (mut w, _) = crate::test_support::world();
        w.interface_mut().gui_highlights[1] = Some(3);
        let (result, _) = begin_training_step(&mut w, &[I(0), I(7), Value::Float(4.0)], 3, &[]);
        assert!(result.is_err());
        assert!(w.interface().tutorials.waiting.is_none());
        assert_eq!(w.interface().gui_highlights[1], Some(3));
    }

    /// `BeginTrainingStep` (0x00663760): an event type (the second cell) that is no int fails the command (-639, `JZ` at
    /// 0x00663794) and stores nothing.
    #[test]
    fn begin_training_step_0x00663760_fails_on_a_type_that_is_no_int() {
        let (mut w, _) = crate::test_support::world();
        w.interface_mut().gui_highlights[1] = Some(3);
        let (result, _) = begin_training_step(&mut w, &[I(0), Value::Float(7.0), I(4)], 3, &[]);
        assert!(result.is_err());
        assert!(w.interface().tutorials.waiting.is_none());
        assert_eq!(w.interface().gui_highlights[1], Some(3));
    }

    /// `BeginTrainingStep` (0x00663760): with three arguments a third cell that is no int fails the command (-639, `JZ` at
    /// 0x006637B5) and stores nothing.
    #[test]
    fn begin_training_step_0x00663760_fails_on_a_third_argument_that_is_no_int() {
        let (mut w, _) = crate::test_support::world();
        let (result, _) = begin_training_step(&mut w, &[Value::Float(9.0), I(7), I(4)], 3, &[]);
        assert!(result.is_err());
        assert!(w.interface().tutorials.waiting.is_none());
    }

    /// `BeginTrainingStep` (0x00663760): the event argument is popped only for more than 2 arguments (`JLE` at 0x006637A2),
    /// else it is 0 (0x0066379B): a cell below the step and the type stays on the stack, and the step waits for any event of
    /// its type.
    #[test]
    fn begin_training_step_0x00663760_pops_its_third_argument_only_for_three() {
        let (mut w, _) = crate::test_support::world();
        let (result, stack) = begin_training_step(&mut w, &[I(99), I(7), I(4)], 2, &[]);
        assert!(result.is_ok());
        assert!(matches!(stack.as_slice(), [Value::Int(99)]));
        let waiting = w.interface().tutorials.waiting.unwrap();
        assert_eq!((waiting.step, waiting.kind, waiting.event), (4, 7, None));
        let (_, stack) = begin_training_step(&mut w, &[I(9), I(7), I(4)], 3, &[]);
        assert!(stack.is_empty());
        assert_eq!(w.interface().tutorials.waiting.unwrap().event, Some(9));
    }

    /// `BeginTrainingStep` (0x00663760): with no module (`GetModule` null, `JZ` at 0x006637C8) the arguments are popped and
    /// nothing else is done: no step is stored and the highlights stay.
    #[test]
    fn begin_training_step_0x00663760_does_nothing_without_a_module() {
        let (mut w, _) = crate::test_support::world();
        w.interface_mut().gui_highlights[2] = Some(5);
        let module = w.module();
        w.destroy(module);
        let (result, stack) = begin_training_step(&mut w, &[I(9), I(7), I(4)], 3, &[]);
        assert!(result.is_ok());
        assert!(stack.is_empty());
        assert!(w.interface().tutorials.waiting.is_none());
        assert_eq!(w.interface().gui_highlights[2], Some(5));
    }

    /// The step a BeginTrainingStep(step, kind, arg) leaves the tutorial control waiting on (cells pushed last first).
    fn step_after(w: &mut crate::world::World, step: i32, kind: i32, arg: i32) -> crate::gui::tutorials::Waiting {
        let (result, _) = begin_training_step(w, &[I(arg), I(kind), I(step)], 3, &[]);
        assert!(result.is_ok());
        w.interface().tutorials.waiting.expect("a step is stored")
    }

    /// `ForScript_BeginTrainingStep` (0x00693190, called at 0x006637FD) stores the step given through the step attribute's
    /// setter (slot 0x54 of +0x8C, 0x006931B8).
    #[test]
    fn for_script_begin_training_step_0x00693190_stores_the_step() {
        let (mut w, _) = crate::test_support::world();
        assert_eq!(step_after(&mut w, 4, 7, 9).step, 4);
        assert_eq!(step_after(&mut w, 0, 7, 9).step, 0, "a step of 0 is stored as given");
    }

    /// The event type is stored (+0x9C, 0x00693198) and the argument as the one event that counts (+0xA0, 0x006931A7); an
    /// argument of 0 is any event of the type, as `TutorialControl::SendEvent` reads it.
    #[test]
    fn for_script_begin_training_step_0x00693190_stores_the_event_type_and_argument() {
        let (mut w, _) = crate::test_support::world();
        let waiting = step_after(&mut w, 4, 7, 9);
        assert_eq!((waiting.kind, waiting.event), (7, Some(9)));
        let waiting = step_after(&mut w, 4, 7, 0);
        assert_eq!((waiting.kind, waiting.event), (7, None), "0: any event of the type");
    }

    /// A new step replaces the one before whatever it waited for: the type and argument are written unconditionally.
    #[test]
    fn for_script_begin_training_step_0x00693190_a_new_step_replaces_the_last() {
        let (mut w, _) = crate::test_support::world();
        step_after(&mut w, 4, 7, 9);
        let waiting = step_after(&mut w, 5, 2, 0);
        assert_eq!(
            waiting,
            crate::gui::tutorials::Waiting {
                step: 5,
                kind: 2,
                event: None
            }
        );
    }

    /// Every GUI highlight is turned off (`SetAllGuiHighlights(false)`, 0x006931CC), the first slot to the last.
    #[test]
    fn for_script_begin_training_step_0x00693190_turns_every_highlight_off() {
        let (mut w, _) = crate::test_support::world();
        w.interface_mut().gui_highlights[0] = Some(1);
        w.interface_mut().gui_highlights[GUI_HIGHLIGHTS - 1] = Some(2);
        step_after(&mut w, 4, 7, 9);
        assert_eq!(w.interface().gui_highlights, [None; GUI_HIGHLIGHTS]);
    }

    /// Nothing else changes: the training mode (+0x88), the completed sessions and the pause are as they were (the function
    /// writes only +0x8C, +0x9C, +0xA0 and the highlights).
    #[test]
    fn for_script_begin_training_step_0x00693190_changes_nothing_else() {
        let (mut w, _) = crate::test_support::world();
        w.interface_mut().training_mode = 3;
        w.interface_mut().completed_training = 0b10;
        assert!(w.set_paused(true));
        step_after(&mut w, 4, 7, 9);
        assert_eq!(
            (w.interface().training_mode, w.interface().completed_training),
            (3, 0b10)
        );
        assert!(w.paused());
    }

    /// `BeginTrainingStep` (0x00663760) answers 0 (`XOR EAX,EAX` at 0x00663802) and pushes nothing: the script goes on.
    #[test]
    fn begin_training_step_0x00663760_answers_0_and_pushes_nothing() {
        let (mut w, _) = crate::test_support::world();
        let (result, stack) = begin_training_step(&mut w, &[I(0), I(7), I(4)], 3, &[I(8)]);
        assert!(result.is_ok());
        assert!(matches!(stack.as_slice(), [Value::Int(8)]));
    }

    /// `HighlightGuiElement` (0x00663D30, command 848): the argument is popped only for more than 1 argument (`00663d5e JLE`),
    /// else it is 0.
    #[test]
    fn highlight_gui_element_0x00663d30_pops_its_argument_only_for_two() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        assert_eq!(crate::test_support::call(&mut w, hero, 848, &[I(2)]), []);
        assert_eq!(w.interface().gui_highlights[2], Some(0));
        crate::test_support::call(&mut w, hero, 848, &[I(3), I(5)]);
        assert_eq!(w.interface().gui_highlights[3], Some(5));
    }

    /// `HighlightGuiElement` (0x00663D30) reaches every slot of the gui's array, which the constructor (0x00613B40) makes 0x20
    /// long: the last, 0x1F, is set as `SetGuiHighlight` (0x0060EA60) bounds an index by the array's count.
    #[test]
    fn highlight_gui_element_0x00663d30_reaches_the_arrays_last_slot() {
        /// Fixture: the last of the array's 0x20 slots.
        const LAST_SLOT: usize = 0x1F;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let element = i32::try_from(LAST_SLOT).expect("a small index");
        crate::test_support::call(&mut w, hero, 848, &[I(element), I(4)]);
        assert_eq!(w.interface().gui_highlights[LAST_SLOT], Some(4));
    }

    /// Runs `HighlightGuiElement` (848) in a script: `cells` pushed in order (the last is the top: the element), the action
    /// called with `args` arguments, then `after` pushed; the script's result and the stack left.
    fn highlight_gui_element(
        w: &mut crate::world::World,
        cells: &[Value],
        args: u8,
        after: &[Value],
    ) -> (Result<(), ()>, Vec<Value>) {
        use crate::scripting::machine::{Machine, Op, Script};
        let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: HIGHLIGHT_GUI_ELEMENT,
            args,
        });
        ops.extend(after.iter().cloned().map(Op::Const));
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let result = machine
            .run(&script, &mut crate::scripting::delivery::functions(w))
            .map_err(|_| ());
        (result, machine.stack().to_vec())
    }

    /// `HighlightGuiElement` (0x00663D30): an element (the top cell) that is no int fails the command (-639, `JNZ` at
    /// 0x00663D45 not taken) and highlights nothing.
    #[test]
    fn highlight_gui_element_0x00663d30_fails_on_an_element_that_is_no_int() {
        let (mut w, _) = crate::test_support::world();
        let (result, _) = highlight_gui_element(&mut w, &[I(5), Value::Float(2.0)], 2, &[]);
        assert!(result.is_err());
        assert!(w.interface().gui_highlights.iter().all(Option::is_none));
    }

    /// `HighlightGuiElement` (0x00663D30): with two arguments an argument that is no int fails the command (-639, `JZ` at
    /// 0x00663D71) before `SetGuiHighlight` is called: the element's slot stays off.
    #[test]
    fn highlight_gui_element_0x00663d30_fails_on_an_argument_that_is_no_int() {
        let (mut w, _) = crate::test_support::world();
        let (result, _) = highlight_gui_element(&mut w, &[Value::Float(5.0), I(2)], 2, &[]);
        assert!(result.is_err());
        assert_eq!(w.interface().gui_highlights[2], None);
    }

    /// `HighlightGuiElement` (0x00663D30): with one argument the cell below the element is not popped (`JLE` at 0x00663D5E)
    /// and the argument is 0 (0x00663D57).
    #[test]
    fn highlight_gui_element_0x00663d30_leaves_the_cell_below_for_one_argument() {
        let (mut w, _) = crate::test_support::world();
        let (result, stack) = highlight_gui_element(&mut w, &[I(99), I(2)], 1, &[]);
        assert!(result.is_ok());
        assert!(matches!(stack.as_slice(), [Value::Int(99)]));
        assert_eq!(w.interface().gui_highlights[2], Some(0));
    }

    /// `HighlightGuiElement` (0x00663D30) always passes the flag on (`PUSH 0x1` at 0x00663D8B): an argument of 0 leaves the
    /// slot on with 0, never off.
    #[test]
    fn highlight_gui_element_0x00663d30_never_turns_a_slot_off() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        crate::test_support::call(&mut w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(3), I(5)]);
        crate::test_support::call(&mut w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(3), I(0)]);
        assert_eq!(w.interface().gui_highlights[3], Some(0));
    }

    /// `HighlightGuiElement` (0x00663D30) answers 0 (`XOR EAX,EAX` at 0x00663D93) and pushes nothing: the script goes on.
    #[test]
    fn highlight_gui_element_0x00663d30_answers_0_and_pushes_nothing() {
        let (mut w, _) = crate::test_support::world();
        let (result, stack) = highlight_gui_element(&mut w, &[I(3), I(2)], 2, &[I(8)]);
        assert!(result.is_ok());
        assert!(matches!(stack.as_slice(), [Value::Int(8)]));
    }

    /// `SetGuiHighlight` (0x0060EA60): an index below the array's count (`JNC` at 0x0060EA87) has its `Highlight` set to the
    /// flag, which `HighlightGuiElement` passes as true (`PUSH 0x1` at 0x00663D8B), and its `HighlightArg` to the argument.
    #[test]
    fn set_gui_highlight_0x0060ea60_turns_an_in_range_slot_on_with_its_argument() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        crate::test_support::call(&mut w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(6), I(9)]);
        assert_eq!(w.interface().gui_highlights[6], Some(9));
    }

    /// `SetGuiHighlight` (0x0060EA60): the argument's write (0x0060EACF) replaces the slot's earlier one.
    #[test]
    fn set_gui_highlight_0x0060ea60_replaces_a_slots_argument() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        crate::test_support::call(&mut w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(4), I(2)]);
        crate::test_support::call(&mut w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(4), I(8)]);
        assert_eq!(w.interface().gui_highlights[4], Some(8));
    }

    /// `SetGuiHighlight` (0x0060EA60): an index at the count or past it, compared unsigned (`JNC` at 0x0060EA87), writes
    /// nothing, a negative one included.
    #[test]
    fn set_gui_highlight_0x0060ea60_writes_nothing_past_the_count_or_for_a_negative_index() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let count = i32::try_from(GUI_HIGHLIGHTS).expect("a small count");
        for index in [count, count + 1, -1, i32::MIN] {
            crate::test_support::call(&mut w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(index), I(3)]);
        }
        assert!(w.interface().gui_highlights.iter().all(Option::is_none));
    }

    /// `SetGuiHighlight` (0x0060EA60): only the indexed slot is written; the others keep their flag and argument.
    #[test]
    fn set_gui_highlight_0x0060ea60_leaves_the_other_slots() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        crate::test_support::call(&mut w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(1), I(5)]);
        crate::test_support::call(&mut w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(2), I(7)]);
        let mut expected = [None; GUI_HIGHLIGHTS];
        expected[1] = Some(5);
        expected[2] = Some(7);
        assert_eq!(w.interface().gui_highlights, expected);
    }

    /// `SetAllGuiHighlights` (0x0060EAE0) calls `SetGuiHighlight` (0x0060EA60) for every slot with the flag off and argument 0:
    /// `BeginTrainingStep` (0x00663760) leaves each slot off, and a slot highlighted after takes its new argument.
    #[test]
    fn set_gui_highlight_0x0060ea60_off_for_every_slot_under_begin_training_step() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        crate::test_support::call(&mut w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(0), I(5)]);
        crate::test_support::call(&mut w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(9), I(1)]);
        crate::test_support::call(&mut w, hero, BEGIN_TRAINING_STEP, &[I(1), I(2), I(0)]);
        assert_eq!(w.interface().gui_highlights, [None; GUI_HIGHLIGHTS]);
        crate::test_support::call(&mut w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(9), I(3)]);
        assert_eq!(w.interface().gui_highlights[9], Some(3));
    }

    /// `SetAllGuiHighlights` (0x0060EAE0): the loop (0x0060EB10..0x0060EB20) runs to the array's count, so the last slot,
    /// 0x1F, is cleared with the first.
    #[test]
    fn set_all_gui_highlights_0x0060eae0_clears_up_to_the_last_slot() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        highlight_every_slot(&mut w, hero);
        crate::test_support::call(&mut w, hero, BEGIN_TRAINING_STEP, &[I(1), I(2), I(0)]);
        assert_eq!(w.interface().gui_highlights[0], None);
        assert_eq!(w.interface().gui_highlights[GUI_HIGHLIGHTS - 1], None);
    }

    /// `ForScript_BeginTrainingStep` (0x00693190) calls `SetAllGuiHighlights(false)` (`PUSH 0x0` at 0x006931CA): every slot
    /// off, whatever flag and argument it had.
    #[test]
    fn set_all_gui_highlights_0x0060eae0_turns_every_slot_off_under_begin_training_step() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        highlight_every_slot(&mut w, hero);
        crate::test_support::call(&mut w, hero, BEGIN_TRAINING_STEP, &[I(4), I(7), I(9)]);
        assert_eq!(w.interface().gui_highlights, [None; GUI_HIGHLIGHTS]);
    }

    /// `ForScript_SetTrainingMode` (0x00692E90) ending a session calls `SetAllGuiHighlights(false)` (ESI 0 at 0x0069307A):
    /// every slot off.
    #[test]
    fn set_all_gui_highlights_0x0060eae0_turns_every_slot_off_when_a_session_ends() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        w.interface_mut().tutorials.show = true;
        crate::test_support::call(&mut w, hero, SET_TRAINING_MODE, &[I(3)]);
        assert_eq!(w.interface().training_mode, 3);
        highlight_every_slot(&mut w, hero);
        crate::test_support::call(&mut w, hero, SET_TRAINING_MODE, &[I(0)]);
        assert_eq!(w.interface().gui_highlights, [None; GUI_HIGHLIGHTS]);
    }

    /// `ForScript_SetTrainingMode` (0x00692E90): the same mode again returns before the ending's branch (0x00693064), so
    /// `SetAllGuiHighlights` is not called and the highlights stay.
    #[test]
    fn set_all_gui_highlights_0x0060eae0_not_called_for_the_same_training_mode() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        w.interface_mut().tutorials.show = true;
        crate::test_support::call(&mut w, hero, SET_TRAINING_MODE, &[I(3)]);
        highlight_every_slot(&mut w, hero);
        let before = w.interface().gui_highlights;
        crate::test_support::call(&mut w, hero, SET_TRAINING_MODE, &[I(3)]);
        assert_eq!(w.interface().gui_highlights, before);
    }

    /// PlayOrStopMusic (0x0065CFD0), PlayMusic's and StopMusic's handler: the name popped as a string (0x0065D01A), 0 answered
    /// (0x0065D051) and nothing pushed; the script goes on to the command after it.
    #[test]
    fn play_or_stop_music_0x0065cfd0_pops_the_name_and_goes_on() {
        use crate::scripting::commands::names::{PLAY_MUSIC, SHOW_TUTORIAL, STOP_MUSIC};
        use crate::{
            scripting::machine::{Machine, Op, Script},
            world::World,
        };
        use std::sync::Arc;
        for command in [PLAY_MUSIC, STOP_MUSIC] {
            let mut w = World::default();
            let ops = vec![
                Op::Const(Value::String("mus_a".into())),
                Op::Action { command, args: 1 },
                Op::Const(I(9)),
                Op::Action {
                    command: SHOW_TUTORIAL,
                    args: 1,
                },
                Op::Retn,
            ];
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            let mut f = crate::scripting::delivery::functions(&mut w);
            assert!(machine.run(&script, &mut f).is_ok());
            assert!(
                f.game.printed().iter().any(|l| l == "tutorial: 9"),
                "the script ran past the music command"
            );
            assert_eq!(machine.stack(), []);
        }
    }

    /// `StackPopInteger` (CALL 0x00A2F3C0 at 0x00651793) takes the one int off the top; the cell beneath it stays.
    #[test]
    fn show_tutorial_0x00651780_pops_its_one_int_only() {
        use crate::scripting::commands::names::SHOW_TUTORIAL;
        let (result, stack) = run_one_argument(SHOW_TUTORIAL, &[I(5), I(3)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5)]);
    }

    /// The popped int is never used (only EAX, the pop's result, is read from 0x00651798): no tutorial shown, nothing
    /// pushed, the interface as it was.
    #[test]
    fn show_tutorial_0x00651780_changes_nothing() {
        use crate::scripting::commands::names::SHOW_TUTORIAL;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let before = format!("{:?}", w.interface());
        assert_eq!(crate::test_support::call(&mut w, hero, SHOW_TUTORIAL, &[I(3)]), []);
        assert_eq!(format!("{:?}", w.interface()), before);
    }

    /// A failed pop (EAX 0: the stack empty, or a top cell that is no int) gives `NEG`/`SBB`/`AND`/`ADD` at
    /// 0x00651798-0x006517A1 the value -0x27F (-639), so the script fails; an int popped gives 0 and the script goes on.
    #[test]
    fn show_tutorial_0x00651780_fails_the_script_when_no_int_is_popped() {
        use crate::scripting::commands::names::SHOW_TUTORIAL;
        assert!(run_one_argument(SHOW_TUTORIAL, &[]).0.is_err());
        assert!(run_one_argument(SHOW_TUTORIAL, &[Value::Float(3.0)]).0.is_err());
        let (result, stack) = run_one_argument(SHOW_TUTORIAL, &[I(3)]);
        assert!(result.is_ok());
        assert_eq!(stack, []);
    }
}
