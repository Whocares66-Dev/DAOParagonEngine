use crate::scripting::commands::gui::tests_support::tests::st;
use crate::scripting::commands::names::{
    SHOW_CHAMPIONSHIP_SCOREBOARD_GUI, SHOW_GENERAL_SCOREBOARD_GUI, SHOW_TOURNAMENT_SCOREBOARD_GUI,
};
use crate::scripting::contract_tests::{action, run};
use crate::scripting::machine::Op;
use crate::scripting::value::Value::Int as I;

/// The scoreboards' commands, `ScriptCommand::SHOWGENERALSCOREBOARDGUI` 0x00663030,
/// `SHOWCHAMPIONSHIPSCOREBOARDGUI` 0x006630D0 and `SHOWTOURNAMENTSCOREBOARDGUI` 0x00663170, read nothing from the
/// script's stack and push nothing (no StackPop or StackPush call in 0x00663030..0x006630C2,
/// 0x006630D0..0x00663162 and 0x00663170..0x00663202: the arity is 0), and answer 0 on their only path, with no
/// condition before it (`XOR EAX, EAX` at 0x006630B1, 0x00663151 and 0x006631F1): the cells under two calls stay
/// and the script runs on to what follows. The championship's and the tournament's ask for the full-screen scenes
/// "ChampionshipScoreboard" (the name at 0xB07F7C, sent at 0x0066312A) and "TournamentScoreboard" (0xB07FAC, sent
/// at 0x006631CA), which the install has no movie for (dev/GUI_SCENES.md rows 0x19 and 0x1A): the request is the
/// log's line, once per call, and nothing else.
#[test]
fn the_scoreboard_guis_take_nothing_push_nothing_and_the_script_goes_on() {
    for (command, line) in [
        (SHOW_GENERAL_SCOREBOARD_GUI, "gui: general scoreboard"),
        (SHOW_CHAMPIONSHIP_SCOREBOARD_GUI, "gui: championship scoreboard"),
        (SHOW_TOURNAMENT_SCOREBOARD_GUI, "gui: tournament scoreboard"),
    ] {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let ops = vec![
            Op::Const(I(5)),
            Op::Const(st("kept")),
            action(command, 0),
            action(command, 0),
            Op::Const(I(9)),
            Op::Retn,
        ];
        let ran = run(&mut w, hero, ops);
        assert!(ran.ok(), "{line}: the command does not fail");
        assert_eq!(ran.stack, [I(5), st("kept"), I(9)], "{line}");
        assert_eq!(ran.printed, [line, line]);
    }
}
