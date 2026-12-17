//! The training and tutorial script commands' handlers (BeginTrainingStep, HighlightGuiElement, SetTrainingMode,
//! ShowTutorial), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::gui::GUI_HIGHLIGHTS;
use crate::gui::script_commands::set_training_mode;
use crate::scripting::commands::Functions;
use crate::scripting::commands::machine::helpers::opt_int;
use crate::scripting::machine::Machine;

impl Functions<'_> {
    pub(crate) fn begin_training_step(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // BeginTrainingStep (0x00663760 over 0x00693190): the step, the event the tutorial waits for and its argument
        // (0 by default), kept where TutorialControl::send_event reads them (0x00693290: an event of the type, and the
        // argument 0 or equal), then every GUI highlight cleared (0x0060EAE0). A cell that is no int fails the command
        // (-639, the jumps to 0x00663777). The step is stored only with a module (`GetModule` 0x005D4FC0 null, the jump
        // at 0x006637C8: nothing); the control's own null test (0x006637DC) is left: the control is a value of the
        // world's interface.
        let step = m.pop_int()?; // StackPopInteger, CALL 0x00A2F3C0 at 0x0066376E
        let kind = m.pop_int()?; // StackPopInteger at 0x0066378D
        // BeginTrainingStep (0x00663760): the event argument is popped only for more than 2 arguments, else it is 0
        // (`006637a2 JLE 0x006637b7` after `CMP argc,2` at 0x00663796, the local zeroed at 0x0066379b).
        let arg = opt_int(m, args, 3, 0)?; // StackPopInteger at 0x006637AE
        if !self.has_module() {
            return Ok(());
        }
        let ui = self.game.world.interface_mut(); // ForScript_BeginTrainingStep, CALL 0x00693190 at 0x006637FD
        ui.tutorials.waiting = crate::gui::tutorials::Waiting { step, kind, event: arg };
        ui.gui_highlights = [None; GUI_HIGHLIGHTS];
        Ok(())
    }

    pub(crate) fn highlight_gui_element(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // HighlightGuiElement (0x00663D30 over 0x0060EA60): the element's on flag and argument, for an element below
        // the array's count (unsigned); never turned off by this command.
        let element = usize::try_from(m.pop_int()?).unwrap_or(usize::MAX);
        // HighlightGuiElement (0x00663D30): the argument is popped only for more than 1 argument, else it is 0
        // (`00663d5e JLE 0x00663d73` after `CMP argc,1` at 0x00663d52, the local zeroed at 0x00663d57).
        let arg = opt_int(m, args, 2, 0)?;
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
        if self.has_module() {
            set_training_mode(&mut self.game, mode); // CALL 0x00692E90 at 0x00663751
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
    use crate::gui::tutorials::Waiting;
    use crate::scripting::commands::gui::tests_support::tests::run_one_argument;
    use crate::scripting::commands::names::{
        BEGIN_TRAINING_STEP, HIGHLIGHT_GUI_ELEMENT, PLAY_MUSIC, SET_TRAINING_MODE, SHOW_TUTORIAL, STOP_MUSIC,
    };
    use crate::scripting::contract_tests::{Ran, action, run, st};
    use crate::scripting::machine::Op;
    use crate::scripting::value::Value;
    use crate::scripting::value::Value::Int as I;
    use crate::test_support::call;
    use crate::world::World;

    /// Fixture: every slot highlighted, slot n with the argument n + 1.
    fn highlight_every_slot(w: &mut World, hero: u32) {
        for slot in 0..GUI_HIGHLIGHTS {
            let index = i32::try_from(slot).expect("a small index");
            call(w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(index), I(index + 1)]);
        }
        assert!(w.interface().gui_highlights.iter().all(Option::is_some));
    }

    /// Runs `cells` (pushed in order, the last on top) then `command` with `args` arguments for the hero, then `after`.
    fn command_between(w: &mut World, command: u16, cells: &[Value], args: u8, after: &[Value]) -> Ran {
        let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
        ops.push(action(command, args));
        ops.extend(after.iter().cloned().map(Op::Const));
        ops.push(Op::Retn);
        let hero = w.hero();
        run(w, hero, ops)
    }

    fn begin_training_step(w: &mut World, cells: &[Value], args: u8, after: &[Value]) -> Ran {
        command_between(w, BEGIN_TRAINING_STEP, cells, args, after)
    }

    fn highlight_gui_element(w: &mut World, cells: &[Value], args: u8, after: &[Value]) -> Ran {
        command_between(w, HIGHLIGHT_GUI_ELEMENT, cells, args, after)
    }

    /// `BeginTrainingStep` (0x00663760) with three arguments: a cell that is no int fails the command and stores
    /// nothing.
    #[test]
    fn begin_training_step_0x00663760_fails_on_a_cell_that_is_no_int() {
        let rows = [
            // A step (the top cell) that is no int (-639, `JNZ` at 0x00663775 not taken).
            [I(0), I(7), Value::Float(4.0)],
            // An event type (the second cell) that is no int (-639, `JZ` at 0x00663794).
            [I(0), Value::Float(7.0), I(4)],
            // A third cell that is no int (-639, `JZ` at 0x006637B5).
            [Value::Float(9.0), I(7), I(4)],
        ];
        for cells in rows {
            let (mut w, _) = crate::test_support::world();
            w.interface_mut().gui_highlights[1] = Some(3);
            assert!(!begin_training_step(&mut w, &cells, 3, &[]).ok(), "{cells:?}");
            assert!(w.interface().tutorials.waiting == crate::gui::tutorials::Waiting::default());
            assert_eq!(w.interface().gui_highlights[1], Some(3));
        }
    }

    /// `BeginTrainingStep` (0x00663760): the event argument is popped only for more than 2 arguments (`JLE` at
    /// 0x006637A2), else it is 0 (0x0066379B): a cell below the step and the type stays on the stack, and the step
    /// stores zero as its argument. The command answers 0 (`XOR EAX,EAX` at 0x00663802) and pushes nothing: the
    /// script goes on.
    #[test]
    fn begin_training_step_0x00663760_pops_its_third_argument_only_for_three() {
        let (mut w, _) = crate::test_support::world();
        let ran = begin_training_step(&mut w, &[I(99), I(7), I(4)], 2, &[]);
        assert!(ran.ok());
        assert_eq!(ran.stack, [I(99)]);
        let waiting = w.interface().tutorials.waiting;
        assert_eq!((waiting.step, waiting.kind, waiting.event), (4, 7, 0));
        let ran = begin_training_step(&mut w, &[I(9), I(7), I(4)], 3, &[I(8)]);
        assert!(ran.ok());
        assert_eq!(ran.stack, [I(8)]);
        assert_eq!(w.interface().tutorials.waiting.event, 9);
    }

    /// `BeginTrainingStep` (0x00663760): with no module (`GetModule` null, `JZ` at 0x006637C8) the arguments are popped
    /// and nothing else is done: no step is stored and the highlights stay.
    #[test]
    fn begin_training_step_0x00663760_does_nothing_without_a_module() {
        let (mut w, _) = crate::test_support::world();
        w.interface_mut().gui_highlights[2] = Some(5);
        let module = w.module();
        w.destroy(module);
        let ran = begin_training_step(&mut w, &[I(9), I(7), I(4)], 3, &[]);
        assert!(ran.ok());
        assert!(ran.stack.is_empty());
        assert!(w.interface().tutorials.waiting == crate::gui::tutorials::Waiting::default());
        assert_eq!(w.interface().gui_highlights[2], Some(5));
    }

    /// The step a BeginTrainingStep(step, kind, arg) leaves the tutorial control waiting on (cells pushed last first).
    fn step_after(w: &mut World, step: i32, kind: i32, arg: i32) -> Waiting {
        assert!(begin_training_step(w, &[I(arg), I(kind), I(step)], 3, &[]).ok());
        w.interface().tutorials.waiting
    }

    /// `ForScript_BeginTrainingStep` (0x00693190, called at 0x006637FD) stores the step given through the step
    /// attribute's setter (slot 0x54 of +0x8C, 0x006931B8), a step of 0 as given. The event type is stored (+0x9C,
    /// 0x00693198) and the argument as the one event that counts (+0xA0, 0x006931A7); zero bypasses the comparison only on the sending side.
    #[test]
    fn for_script_begin_training_step_0x00693190_stores_the_step_the_event_type_and_argument() {
        let (mut w, _) = crate::test_support::world();
        for (step, arg, event) in [(4, 9, 9), (0, 9, 9), (4, 0, 0)] {
            let waiting = step_after(&mut w, step, 7, arg);
            assert_eq!((waiting.step, waiting.kind, waiting.event), (step, 7, event));
        }
    }

    /// A new step replaces the one before whatever it waited for: the type and argument are written unconditionally.
    #[test]
    fn for_script_begin_training_step_0x00693190_a_new_step_replaces_the_last() {
        let (mut w, _) = crate::test_support::world();
        step_after(&mut w, 4, 7, 9);
        let waiting = step_after(&mut w, 5, 2, 0);
        assert_eq!(
            waiting,
            Waiting {
                step: 5,
                kind: 2,
                event: 0
            }
        );
    }

    /// Every GUI highlight is turned off: `ForScript_BeginTrainingStep` (0x00693190) calls `SetAllGuiHighlights(false)`
    /// (`PUSH 0x0` at 0x006931CA, 0x006931CC), which calls `SetGuiHighlight` (0x0060EA60) for every slot with the flag
    /// off and argument 0, whatever flag and argument it had; the loop (0x0060EB10..0x0060EB20) runs to the array's
    /// count, so the last slot, 0x1F, is cleared with the first. A slot highlighted after takes its new argument. The
    /// step's event does not matter: a step with argument 0 clears them as one with argument 9.
    #[test]
    fn set_all_gui_highlights_0x0060eae0_turns_every_slot_off_under_begin_training_step() {
        for step in [[I(4), I(7), I(9)], [I(1), I(2), I(0)]] {
            let (mut w, _) = crate::test_support::world();
            let hero = w.hero();
            highlight_every_slot(&mut w, hero);
            call(&mut w, hero, BEGIN_TRAINING_STEP, &step);
            assert_eq!(w.interface().gui_highlights, [None; GUI_HIGHLIGHTS], "{step:?}");
            call(&mut w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(9), I(3)]);
            assert_eq!(w.interface().gui_highlights[9], Some(3), "{step:?}");
        }
    }

    /// Nothing else changes: the training mode (+0x88), the completed sessions and the pause are as they were (the
    /// function writes only +0x8C, +0x9C, +0xA0 and the highlights).
    #[test]
    fn for_script_begin_training_step_0x00693190_changes_nothing_else() {
        let (mut w, _) = crate::test_support::world();
        w.interface_mut().training_mode = 3;
        w.interface_mut().completed_training = 0b10;
        assert!(w.set_paused(true, false));
        step_after(&mut w, 4, 7, 9);
        assert_eq!(
            (w.interface().training_mode, w.interface().completed_training),
            (3, 0b10)
        );
        assert!(w.paused());
    }

    /// `HighlightGuiElement` (0x00663D30, command 848): the argument is popped only for more than 1 argument
    /// (`00663d5e JLE` at 0x00663D5E), else it is 0 (0x00663D57): with one argument the cell below the element is not
    /// popped. The command answers 0 (`XOR EAX,EAX` at 0x00663D93) and pushes nothing: the script goes on.
    #[test]
    fn highlight_gui_element_0x00663d30_pops_its_argument_only_for_two() {
        let (mut w, _) = crate::test_support::world();
        let ran = highlight_gui_element(&mut w, &[I(99), I(2)], 1, &[I(8)]);
        assert!(ran.ok());
        assert_eq!(ran.stack, [I(99), I(8)]);
        assert_eq!(w.interface().gui_highlights[2], Some(0));
        let ran = highlight_gui_element(&mut w, &[I(5), I(3)], 2, &[]);
        assert_eq!(ran.stack, []);
        assert_eq!(w.interface().gui_highlights[3], Some(5));
    }

    /// `HighlightGuiElement` (0x00663D30): an element (the top cell) that is no int fails the command (-639, `JNZ` at
    /// 0x00663D45 not taken); with two arguments an argument that is no int fails it (-639, `JZ` at 0x00663D71) before
    /// `SetGuiHighlight` is called. Nothing is highlighted.
    #[test]
    fn highlight_gui_element_0x00663d30_fails_on_a_cell_that_is_no_int() {
        for cells in [[I(5), Value::Float(2.0)], [Value::Float(5.0), I(2)]] {
            let (mut w, _) = crate::test_support::world();
            assert!(!highlight_gui_element(&mut w, &cells, 2, &[]).ok(), "{cells:?}");
            assert!(w.interface().gui_highlights.iter().all(Option::is_none));
        }
    }

    /// `SetGuiHighlight` (0x0060EA60): an index below the array's count (`JNC` at 0x0060EA87) has its `Highlight` set
    /// to the flag, which `HighlightGuiElement` passes as true (`PUSH 0x1` at 0x00663D8B), and its `HighlightArg` to
    /// the argument. `HighlightGuiElement` reaches every slot of the gui's array, which the constructor (0x00613B40)
    /// makes 0x20 long: the last, 0x1F, is set.
    #[test]
    fn set_gui_highlight_0x0060ea60_turns_an_in_range_slot_on_with_its_argument() {
        /// Fixture: the last of the array's 0x20 slots.
        const LAST_SLOT: usize = 0x1F;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let last = i32::try_from(LAST_SLOT).expect("a small index");
        call(&mut w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(6), I(9)]);
        call(&mut w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(last), I(4)]);
        assert_eq!(w.interface().gui_highlights[6], Some(9));
        assert_eq!(w.interface().gui_highlights[LAST_SLOT], Some(4));
    }

    /// `SetGuiHighlight` (0x0060EA60): the argument's write (0x0060EACF) replaces the slot's earlier one; the flag is
    /// always passed on (`PUSH 0x1` at 0x00663D8B), so an argument of 0 leaves the slot on with 0, never off.
    #[test]
    fn set_gui_highlight_0x0060ea60_replaces_a_slots_argument_and_never_turns_it_off() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        for (argument, kept) in [(2, Some(2)), (8, Some(8)), (0, Some(0))] {
            call(&mut w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(4), I(argument)]);
            assert_eq!(w.interface().gui_highlights[4], kept);
        }
    }

    /// `SetGuiHighlight` (0x0060EA60): an index at the count or past it, compared unsigned (`JNC` at 0x0060EA87),
    /// writes nothing, a negative one included.
    #[test]
    fn set_gui_highlight_0x0060ea60_writes_nothing_past_the_count_or_for_a_negative_index() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let count = i32::try_from(GUI_HIGHLIGHTS).expect("a small count");
        for index in [count, count + 1, -1, i32::MIN] {
            call(&mut w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(index), I(3)]);
        }
        assert!(w.interface().gui_highlights.iter().all(Option::is_none));
    }

    /// `SetGuiHighlight` (0x0060EA60): only the indexed slot is written; the others keep their flag and argument.
    #[test]
    fn set_gui_highlight_0x0060ea60_leaves_the_other_slots() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        call(&mut w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(1), I(5)]);
        call(&mut w, hero, HIGHLIGHT_GUI_ELEMENT, &[I(2), I(7)]);
        let mut expected = [None; GUI_HIGHLIGHTS];
        expected[1] = Some(5);
        expected[2] = Some(7);
        assert_eq!(w.interface().gui_highlights, expected);
    }

    /// `ForScript_SetTrainingMode` (0x00692E90) ending a session calls `SetAllGuiHighlights(false)` (ESI 0 at
    /// 0x0069307A): every slot off.
    #[test]
    fn set_all_gui_highlights_0x0060eae0_turns_every_slot_off_when_a_session_ends() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        w.interface_mut().tutorials.show = true;
        call(&mut w, hero, SET_TRAINING_MODE, &[I(3)]);
        assert_eq!(w.interface().training_mode, 3);
        highlight_every_slot(&mut w, hero);
        call(&mut w, hero, SET_TRAINING_MODE, &[I(0)]);
        assert_eq!(w.interface().gui_highlights, [None; GUI_HIGHLIGHTS]);
    }

    /// `ForScript_SetTrainingMode` (0x00692E90): the same mode again returns before the ending's branch (0x00693064),
    /// so `SetAllGuiHighlights` is not called and the highlights stay.
    #[test]
    fn set_all_gui_highlights_0x0060eae0_not_called_for_the_same_training_mode() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        w.interface_mut().tutorials.show = true;
        call(&mut w, hero, SET_TRAINING_MODE, &[I(3)]);
        highlight_every_slot(&mut w, hero);
        let before = w.interface().gui_highlights;
        call(&mut w, hero, SET_TRAINING_MODE, &[I(3)]);
        assert_eq!(w.interface().gui_highlights, before);
    }

    /// PlayOrStopMusic (0x0065CFD0), PlayMusic's and StopMusic's handler: the name popped as a string (0x0065D01A), 0
    /// answered (0x0065D051) and nothing pushed; the script goes on to the command after it.
    #[test]
    fn play_or_stop_music_0x0065cfd0_pops_the_name_and_goes_on() {
        for command in [PLAY_MUSIC, STOP_MUSIC] {
            let ops = vec![
                Op::Const(st("mus_a")),
                action(command, 1),
                Op::Const(I(9)),
                action(SHOW_TUTORIAL, 1),
                Op::Retn,
            ];
            let ran = run(&mut World::default(), crate::scripting::value::OBJECT_INVALID, ops);
            assert!(ran.ok());
            assert!(
                ran.printed.iter().any(|l| l == "tutorial: 9"),
                "the script ran past the music command"
            );
            assert_eq!(ran.stack, []);
        }
    }

    /// A failed pop (EAX 0: the stack empty, or a top cell that is no int) gives `NEG`/`SBB`/`AND`/`ADD` at
    /// 0x00651798-0x006517A1 the value -0x27F (-639), so the script fails; an int popped gives 0 and the script goes
    /// on. `StackPopInteger` (CALL 0x00A2F3C0 at 0x00651793) takes the one int off the top; the cell beneath it stays.
    #[test]
    fn show_tutorial_0x00651780_fails_the_script_when_no_int_is_popped() {
        assert!(run_one_argument(SHOW_TUTORIAL, &[]).0.is_err());
        assert!(run_one_argument(SHOW_TUTORIAL, &[Value::Float(3.0)]).0.is_err());
        let (result, stack) = run_one_argument(SHOW_TUTORIAL, &[I(5), I(3)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5)]);
    }

    /// The popped int is never used (only EAX, the pop's result, is read from 0x00651798): no tutorial shown, nothing
    /// pushed, the interface as it was.
    #[test]
    fn show_tutorial_0x00651780_changes_nothing() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let before = w.interface().tutorials.enabled;
        let interface = format!("{:?}", w.interface());
        assert_eq!(call(&mut w, hero, SHOW_TUTORIAL, &[I(3)]), []);
        let ui = w.interface();
        assert_eq!(format!("{ui:?}"), interface);
        assert!(ui.tutorials.entries.is_empty());
        assert_eq!(ui.tutorials.enabled, before);
        assert!(!ui.tutorials.paused);
        assert!(ui.gui_shown.is_empty());
    }
}
