use crate::gui::GameMode;
use crate::scripting::commands::gui::tests_support::tests::{show_party_picker_gui, st};
use crate::scripting::commands::names::{GET_PARTY_PICKER_GUI_STATUS, SET_PARTY_PICKER_GUI_STATUS};
use crate::scripting::contract_tests::{action, run};
use crate::scripting::machine::Op;
use crate::scripting::value::Value::Int as I;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::World;

/// `ScriptCommand::SHOWPARTYPICKERGUI` 0x006635E0 reads nothing from the script's stack (`RET 0x8` at 0x0066365A,
/// no StackPop call), answers 0 on its only path (`XOR EAX, EAX` at 0x00663649) and pushes nothing: the cells under
/// the call stay and the script runs on to what follows.
#[test]
fn show_party_picker_gui_0x006635e0_takes_no_argument() {
    let mut w = World::default();
    let under = vec![Op::Const(I(5)), Op::Const(st("kept"))];
    let (ran, stack, _) = show_party_picker_gui(&mut w, under);
    assert!(ran, "the command does not fail");
    assert_eq!(stack, [I(5), st("kept")]);
}

/// `ScriptCommand::SHOWPARTYPICKERGUI` 0x006635E0: ShowPartyPickerMessage's handler (0x007183A0) calls
/// `SetGameMode(0xC, 0, 0)` (CALL 0x006414A0 at 0x007183B1): one request for the party picker on the controller's
/// stack, unforced and with no cutscene or conversation data.
#[test]
fn show_party_picker_gui_0x006635e0_files_the_party_picker_unforced() {
    let mut w = World::default();
    let (ran, _, log) = show_party_picker_gui(&mut w, Vec::new());
    assert!(ran, "the command does not fail");
    assert_eq!(w.game_mode_controller().requests().len(), 1);
    let request = w.game_mode_controller().requests().front().unwrap();
    assert_eq!((request.mode, request.force), (GameMode::PartyPicker, false));
    assert!(request.data.is_none());
    assert_eq!(
        w.game_mode_controller().base_request_mode(),
        GameMode::Explore,
        "the picker is no base mode: the base slot is untouched"
    );
    assert_eq!(log, ["gui: party picker"]);
}

/// `ScriptCommand::SHOWPARTYPICKERGUI` 0x006635E0 tests nothing: the message always goes to the mode at index 0
/// (0x00663612..0x00663620) and 0x007183A0 has no branch, so the request is filed with the picker's GUI status at 0
/// (or any value) and from combat as from explore.
#[test]
fn show_party_picker_gui_0x006635e0_asks_whatever_the_status_or_mode() {
    for (status, mode) in [(0, GameMode::Explore), (1, GameMode::Explore), (2, GameMode::Combat)] {
        let mut w = World::default();
        w.ask_and_take(mode, true);
        w.game_mode_controller_mut().clear_requests();
        w.interface_mut().party_picker = status;
        let (ran, _, _) = show_party_picker_gui(&mut w, Vec::new());
        assert!(ran, "the command does not fail");
        assert_eq!(
            w.game_mode_controller()
                .requests()
                .iter()
                .map(|r| r.mode)
                .collect::<Vec<_>>(),
            [GameMode::PartyPicker],
            "status {status}, mode {mode:?}"
        );
        assert_eq!(w.interface().party_picker, status, "the status is not touched");
    }
}

/// `ScriptCommand::SHOWPARTYPICKERGUI` 0x006635E0 only files the request (`GameModeController::SetGameMode`
/// 0x006414A0 switches nothing): the mode is unchanged after the call, and the controller's update takes it.
#[test]
fn show_party_picker_gui_0x006635e0_switches_nothing_in_the_call() {
    let mut w = World::default();
    let (ran, _, _) = show_party_picker_gui(&mut w, Vec::new());
    assert!(ran, "the command does not fail");
    assert_eq!(
        w.game_mode_controller().mode(),
        GameMode::Explore,
        "filed, not switched"
    );
    w.tick(w.clock().now);
    assert_eq!(
        w.game_mode_controller().mode(),
        GameMode::PartyPicker,
        "the update takes it"
    );
}

/// Runs `cells` pushed in order, then each of `commands` (with its argument count), then `Retn` in `w`: whether the
/// run succeeded and the stack left.
fn run_party_picker_status(w: &mut World, cells: &[Value], commands: &[(u16, u8)]) -> (bool, Vec<Value>) {
    let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
    ops.extend(commands.iter().map(|&(command, args)| action(command, args)));
    ops.push(Op::Retn);
    let ran = run(w, OBJECT_INVALID, ops);
    (ran.ok(), ran.stack)
}

/// `ScriptCommand::SETPARTYPICKERGUISTATUS` 0x00663660 pops one int (StackPopInteger, CALL 0x00A2F3C0 at
/// 0x00663673) and no more, answers 0 on success (`XOR EAX, EAX` at 0x0066369F) and pushes nothing: the cell under
/// it stays, the command's arity is 1, and the script runs on.
#[test]
fn set_party_picker_gui_status_0x00663660_pops_one_int() {
    let mut w = World::default();
    let (ran, stack) = run_party_picker_status(&mut w, &[st("kept"), I(2)], &[(SET_PARTY_PICKER_GUI_STATUS, 1)]);
    assert!(ran, "the command does not fail");
    assert_eq!(stack, [st("kept")]);
}

/// `ScriptCommand::SETPARTYPICKERGUISTATUS` 0x00663660 stores the int as given in the party's attribute (+0x74, the
/// setter at 0x0066369D), with no clamp: GetPartyPickerGUIStatus (0x006636B0, `Attribute::Get` on party+0x74, the
/// attribute the set writes) answers it back in the same script for 0, 2, a negative or any other value.
#[test]
fn set_party_picker_gui_status_0x00663660_stores_the_int_as_given() {
    for status in [0, 1, 2, 3, -3, -5, 1000] {
        let mut w = World::default();
        let (ran, stack) = run_party_picker_status(
            &mut w,
            &[I(status)],
            &[(SET_PARTY_PICKER_GUI_STATUS, 1), (GET_PARTY_PICKER_GUI_STATUS, 0)],
        );
        assert!(ran, "status {status}");
        assert_eq!(stack, [I(status)], "GetPartyPickerGUIStatus answers what was set");
        assert_eq!(w.interface().party_picker, status);
    }
}

/// `ScriptCommand::SETPARTYPICKERGUISTATUS` 0x00663660: the attribute holds one value, so a second call replaces
/// the first.
#[test]
fn set_party_picker_gui_status_0x00663660_a_later_call_replaces_the_status() {
    let mut w = World::default();
    let (ran, stack) = run_party_picker_status(
        &mut w,
        &[I(1), I(2)],
        &[
            (SET_PARTY_PICKER_GUI_STATUS, 1),
            (SET_PARTY_PICKER_GUI_STATUS, 1),
            (GET_PARTY_PICKER_GUI_STATUS, 0),
        ],
    );
    assert!(ran);
    assert_eq!(stack, [I(1)], "the second call's value, the cell pushed first");
    assert_eq!(w.interface().party_picker, 1);
}

/// `ScriptCommand::SETPARTYPICKERGUISTATUS` 0x00663660: a top cell that is no int, or an empty stack, fails the pop
/// (`JNZ` at 0x0066367A not taken) and the command answers -639 (0xFFFFFD81, 0x0066367C) before the store: the
/// script fails and the status set before stays.
#[test]
fn set_party_picker_gui_status_0x00663660_fails_without_an_int_and_keeps_the_status() {
    for cells in [vec![Value::Float(2.0)], vec![st("2")], Vec::new()] {
        let mut w = World::default();
        w.interface_mut().party_picker = 2;
        let (ran, _) = run_party_picker_status(&mut w, &cells, &[(SET_PARTY_PICKER_GUI_STATUS, 1)]);
        assert!(!ran, "{cells:?}: the script fails");
        assert_eq!(w.interface().party_picker, 2, "{cells:?}: the status is kept");
    }
}

/// `ScriptCommand::GETPARTYPICKERGUISTATUS` 0x006636B0 pops nothing (no StackPop call in 0x006636B0..0x006636DF):
/// the cells under the call stay beneath its answer, the command's arity is 0, and it answers 0 after a push that
/// takes (0x006636D1..0x006636DA): the script runs on.
#[test]
fn get_party_picker_gui_status_0x006636b0_takes_no_argument() {
    let mut w = World::default();
    w.interface_mut().party_picker = 2;
    let (ran, stack) = run_party_picker_status(&mut w, &[I(7), st("kept")], &[(GET_PARTY_PICKER_GUI_STATUS, 0)]);
    assert!(ran, "the command does not fail");
    assert_eq!(stack, [I(7), st("kept"), I(2)]);
}

/// `ScriptCommand::GETPARTYPICKERGUISTATUS` 0x006636B0 pushes one int, the party's status (`Attribute::Get` on
/// party+0x74 at 0x006636C0, pushed at 0x006636CC), as it was stored, with no mapping or clamp.
#[test]
fn get_party_picker_gui_status_0x006636b0_pushes_the_stored_status() {
    for status in [0, 1, 2, 3, -5, 1000] {
        let mut w = World::default();
        w.interface_mut().party_picker = status;
        let (ran, stack) = run_party_picker_status(&mut w, &[], &[(GET_PARTY_PICKER_GUI_STATUS, 0)]);
        assert!(ran, "status {status}");
        assert_eq!(stack, [I(status)], "status {status}");
    }
}

/// `ScriptCommand::GETPARTYPICKERGUISTATUS` 0x006636B0 only reads (0x006636C0): two calls push the same value, and
/// the status is unchanged after.
#[test]
fn get_party_picker_gui_status_0x006636b0_reading_changes_nothing() {
    let mut w = World::default();
    w.interface_mut().party_picker = 2;
    let get = (GET_PARTY_PICKER_GUI_STATUS, 0);
    let (ran, stack) = run_party_picker_status(&mut w, &[], &[get, get]);
    assert!(ran);
    assert_eq!(stack, [I(2), I(2)]);
    assert_eq!(w.interface().party_picker, 2);
}
