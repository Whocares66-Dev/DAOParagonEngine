//! The script commands' handlers of the game's settings and platform (ReadIniEntry, the options, the time, the add-ins,
//! the debug console), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::gui::script_commands::NOTHING_YET;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use std::sync::Arc;

#[expect(
    clippy::unnecessary_wraps,
    reason = "a script command's handler answers a Result, the handler table's slot type, whether or not it can fail"
)]
#[expect(
    clippy::unused_self,
    reason = "a script command's handler is a member of the commands object, as the exe's CVirtualMachineCommands handlers are, and the handler table calls each alike whether or not it reads the object"
)]
impl Functions<'_> {
    pub(crate) fn set_zoom_level(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetZoomLevel (0x00666790; DAOLib dev/CAMERA.md): the explore controller's pending zoom (+0x50), clamp(z, 0,
        // 1) x 2 - 1, which the camera's update takes (camera.rs).
        let z = m.pop_float()?;
        // 0x006667CC: `TEST AH,0x41` is also true for an unordered compare, so a NaN takes the <= 0 path and stores -1.
        let z = if z.is_nan() { 0.0 } else { z.clamp(0.0, 1.0) };
        self.game.world.interface_mut().camera_zoom = Some(z + z - 1.0); // 0x006667E1: value + value - 1.0
        Ok(())
    }

    /// The handler of the commands `NOTHING_YET` lists, which pops `cells` cells and does nothing, but for the three
    /// whose exe handlers test the call's count (`count`), which pop as those do: TakeScreenshot (0x00653700) four
    /// integers and a string for any argument at all; Screenshot (0x0064E7B0) two strings, then an integer for more
    /// than 2 arguments; OpenJournalPRCTab (0x00666CB0) a string for any argument at all.
    pub(crate) fn take_screenshot(&self, m: &mut Machine, command: u16, count: u8) -> Result<(), String> {
        use crate::scripting::commands::names::{OPEN_JOURNAL_PRC_TAB, SCREENSHOT, TAKE_SCREENSHOT};

        let Some(&(_, cells)) = NOTHING_YET.iter().find(|n| n.0 == command) else {
            return Err(format!("script function {command} is not one NOTHING_YET lists"));
        };
        match command {
            TAKE_SCREENSHOT => {
                if count > 0 {
                    for _ in 0..4 {
                        m.pop_int()?;
                    }
                    m.pop_string()?;
                }
                return Ok(());
            }
            SCREENSHOT => {
                m.pop_string()?;
                m.pop_string()?;
                if count > 2 {
                    m.pop_int()?;
                }
                return Ok(());
            }
            OPEN_JOURNAL_PRC_TAB => {
                if count > 0 {
                    m.pop_string()?;
                }
                return Ok(());
            }
            _ => {}
        }
        for _ in 0..cells {
            m.pop()?;
        }
        Ok(())
    }

    pub(crate) fn debug_console_command(&mut self, m: &mut Machine) -> Result<(), String> {
        // DEBUG_ConsoleCommand (0x0064E990): the console's Execute (slot 4, 0x008425C0) with the flag 0, its answer
        // pushed.
        let line = m.pop_string()?;
        let answer = self.console_command(&line)?;
        m.push(Value::String(Arc::from(answer)));
        Ok(())
    }

    // ReadIniEntry 0x00674E90 (DAOLib dev/script_commands/item_prop.md): the heading, then the value label popped.
    // The heading OnlineOptions (an ordinal, case-sensitive compare, 0x004C0E50 at 0x00674FAB) answers "Access Denied"
    // without reading. Any other heading reads DragonAge.ini (the host's `ini_value`, ReadIniString 0x004E1BF0): a
    // missing or empty value, one of exactly 254 or 255 characters (0x004E1C66, 0x004E1C6E) and one equal to
    // "(UNASSIGNED)" (the string at [0x00BF4890], compared at 0x004E1C8B) all answer "". Last (0x006750C0 to
    // 0x006750F2), a run started with the command line's runcutscene (EclipseGame +0x251, set by
    // ProcessCommandLineOption 0x00404ED5) answers "1" (0x00AE8078) for ("DebugOptions", "SkipCharGen"), both
    // compared without case (WideEqualNoCase folds A to Z only).
    pub(crate) fn read_ini_entry(&self, m: &mut Machine) -> Result<(), String> {
        let heading = m.pop_string()?;
        let label = m.pop_string()?;
        let text = if &*heading == "OnlineOptions" {
            "Access Denied".to_owned()
        } else if self.game.tables().run_cutscene_launch()
            && heading.eq_ignore_ascii_case("DebugOptions")
            && label.eq_ignore_ascii_case("SkipCharGen")
        {
            "1".to_owned()
        } else {
            self.game
                .tables()
                .ini_value(&heading, &label)
                // ReadIniString 0x004E1BF0 fails on a count of 0xFF (CMP at 0x004E1C66) or 0xFE (0x004E1C6E).
                .filter(|v| !matches!(v.encode_utf16().count(), 0xFE | 0xFF) && v != "(UNASSIGNED)")
                .unwrap_or_default()
        };
        m.push(Value::String(Arc::from(text.as_str())));
        Ok(())
    }

    // SetCheatUsedFlag 0x00665890 (ForScript_SetCheatUsedFlag 0x00643570: the save's version struct's field 0x3E87 set
    // to 1 when the struct has it). Kept here; the host's save writer is to write it (the VERS struct's cheat byte).
    pub(crate) fn set_cheat_used_flag(&mut self) -> Result<(), String> {
        let ui = self.game.world.interface_mut();
        ui.cheat_used = true;
        Ok(())
    }

    // ToggleGamePause (0x0066A7A0): `SetPaused(bPause != 0, 0)` (0x0066A7EB, 0x0066A7F8) when the top cell is an int;
    // a pop that fails (`StackPopInteger` 0x00A2F3C0 answers 0 and pops nothing for a cell that is no int, or an empty
    // stack: `JNZ` at 0x0066A7B2 not taken) does not fail the command but toggles, `SetPaused(!paused, 0)` (the pause
    // byte read at 0x0066A7C2, `SETZ` at 0x0066A7C9). Either way it answers 0, a training mode's refusal included.
    pub(crate) fn toggle_game_pause(&mut self, m: &mut Machine) -> Result<(), String> {
        let paused = match m.stack().last().and_then(Value::int) {
            Some(_) => m.pop_int()? != 0,      // StackPopInteger, CALL 0x0066A7AB
            None => !self.game.world.paused(), // CALL 0x00838210 at 0x0066A7C2
        };
        self.game.world.set_paused(paused); // CALL 0x005D6740
        Ok(())
    }

    // GetTime: the timer's running total in seconds (the scripts' AI timers count seconds). A load leaves it
    // alone (`WorldTimer::Load` sets the day and ms offsets, not the total: DAOLib dev/SAVES.md).
    // GetTime 0x00653C50: handler (DAOLib dev/script_commands)
    pub(crate) fn get_time(&self, m: &mut Machine) -> Result<(), String> {
        m.push(Value::Int(self.game.world.clock().now as i32));
        Ok(())
    }

    // GetPlayTime: this playthrough's seconds, from the save's time played. `ForScript_GetPlayTime` 0x0069D340 adds
    // each call the whole seconds the frame clock has moved since the last call (a truncation per call), so its total
    // can be up to a second behind this one, which truncates the sum.
    // GetPlayTime 0x00666B40 (ForScript_GetPlayTime 0x0069D340: the frame clock's whole seconds, the change since its
    // last reading added to the running total). Each reading's added change telescopes to the clock's whole seconds now
    // less those at the sample the reset or load took (`World::set_clocks`, `reset_play_time`), which is what
    // truncating `play_time` gives.
    pub(crate) fn get_play_time(&self, m: &mut Machine) -> Result<(), String> {
        m.push(Value::Int(self.game.world.play_time() as i32));
        Ok(())
    }

    // GetPRCEnabled (0x0066D6D0, DAOLib dev/script_commands/item_prop.md): the add-in of that UID
    // (exactly as given) installed, enabled and authorised. Here: installed, enabled in AddIns.xml and its
    // content readable (core's Index::Whole), Paragon's stand-in for "authorised": an add-in whose archives
    // can't be read can't be played. "" or an unknown UID: 0.
    pub(crate) fn get_prc_enabled(&self, m: &mut Machine) -> Result<(), String> {
        let uid = m.pop_string()?;
        let whole = !uid.is_empty() && self.game.tables().addin_whole(&uid);
        m.push(Value::Int(whole.into()));
        Ok(())
    }

    // GetPlatform: PLATFORM_PC.
    // GetPlatform 0x00651AB0: handler (DAOLib dev/script_commands)
    pub(crate) fn get_platform(&self, m: &mut Machine) -> Result<(), String> {
        m.push(Value::Int(1));
        Ok(())
    }

    // BuyDownload, IsPRC: no DLC store to send to, no add-in loaded; FALSE.
    // BuyDownload 0x00666B80: handler (DAOLib dev/script_commands)
    pub(crate) fn buy_download(&self, m: &mut Machine) -> Result<(), String> {
        m.pop_string()?;
        m.push(Value::Int(0));
        Ok(())
    }

    // IsPRC 0x00652260: handler (DAOLib dev/script_commands)
    pub(crate) fn is_prc(&self, m: &mut Machine) -> Result<(), String> {
        m.pop_string()?;
        m.pop_int()?;
        m.push(Value::Int(0));
        Ok(())
    }

    // GetGraphicsDetailLevel: the host's option.
    pub(crate) fn get_graphics_detail_level(&self, m: &mut Machine) -> Result<(), String> {
        m.push(Value::Int(self.game.world.interface().graphics_detail_level));
        Ok(())
    }

    // The options the host sets (DragonAge.ini): GetAutoPauseCombatStatus 0x0065E520, GetShowSpecialMoveFloaties
    // 0x00666340 and GetGamePlotAssist 0x00666B10 read them from ClientOptions.
    pub(crate) fn get_auto_pause_combat_status(&self, m: &mut Machine) -> Result<(), String> {
        m.push(Value::Int(self.game.world.interface().auto_pause_combat.into()));
        Ok(())
    }

    pub(crate) fn get_show_special_move_floaties(&self, m: &mut Machine) -> Result<(), String> {
        m.push(Value::Int(
            self.game.world.interface().show_special_move_floaties.into(),
        ));
        Ok(())
    }

    pub(crate) fn get_game_plot_assist(&self, m: &mut Machine) -> Result<(), String> {
        m.push(Value::Int(self.game.world.interface().plot_assist));
        Ok(())
    }

    // Debug helpers off (GetDebugHelpersEnabled 0x00653C30: always 0).
    pub(crate) fn get_debug_helpers_enabled(&self, m: &mut Machine) -> Result<(), String> {
        m.push(Value::Int(0));
        Ok(())
    }

    // StackPushInteger, 0x00653C38
    // IsPRCAvailable (0x0066D930): 1 where the add-in manager lists any add-in (the vector's size over 0x2A4 above 0:
    // 0x0066D97B, `SETG` at 0x0066D97E, answered at 0x0066D9C8..0x0066D9D2), else the online features' list (+0x6D1C,
    // 0x1D0 an entry: 0x0066D99B..0x0066D9C0). That list is filled over the network by the store's offers; Paragon
    // makes no such connection, so it lists none and only the add-ins count.
    pub(crate) fn is_prc_available(&self, m: &mut Machine) -> Result<(), String> {
        let listed = self.game.tables().addin_count() > 0; // the manager's list, CALL 0x0066D955
        m.push(Value::Int(listed.into())); // StackPushInteger, CALL 0x0066D9DF
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::scripting::commands::gui::tests_support::tests::run_one_argument;
    use crate::scripting::commands::names::{
        BUY_DOWNLOAD, GET_AUTO_PAUSE_COMBAT_STATUS, GET_DEBUG_HELPERS_ENABLED, GET_GAME_PLOT_ASSIST,
        GET_GRAPHICS_DETAIL_LEVEL, GET_PLATFORM, GET_PLAY_TIME, GET_SHOW_SPECIAL_MOVE_FLOATIES, GET_TIME,
        SET_CHEAT_USED_FLAG, SET_ZOOM_LEVEL, SHOW_TUTORIAL,
    };
    use crate::scripting::contract_tests::{action, run, st};
    use crate::scripting::machine::Op;
    use crate::scripting::value::Value::Int as I;
    use crate::scripting::value::{OBJECT_INVALID, Value};
    use crate::world::World;

    /// `command` run with no arguments over the cells `cells` (the last on top) in the world `w`: the run's result and
    /// the stack it leaves.
    fn run_no_arguments_in(w: &mut World, command: u16, cells: &[Value]) -> (Result<(), String>, Vec<Value>) {
        let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
        ops.extend([action(command, 0), Op::Retn]);
        let ran = run(w, OBJECT_INVALID, ops);
        (ran.result.map_err(|e| e.to_string()), ran.stack)
    }

    /// The options the host sets, each read afresh at each call (a change between two calls shows in the second) and
    /// pushed as an int over the cells beneath, which stay (no pop: the arity is 0), the script going on.
    #[test]
    fn the_option_getters_push_the_option_read_at_each_call() {
        type Set = fn(&mut World, i32);
        let rows: [(u16, Set, &[i32]); 4] = [
            // `ScriptCommand::GETGRAPHICSDETAILLEVEL` 0x00654CE0 pushes the ClientOptions attribute at +0x4F0 (read at
            // 0x00654CEC, pushed by StackPushInteger at 0x00654CF8) as the script's integer: whatever level the host
            // set. It pops nothing (no StackPop call in 0x00654CE0..0x00654D0B).
            (
                GET_GRAPHICS_DETAIL_LEVEL,
                |w, v| w.interface_mut().graphics_detail_level = v,
                &[0, 1, 2, 4],
            ),
            // GetAutoPauseCombatStatus (0x0065E520): ClientOptions +0xB8 read (CALL 0x00838210 at 0x0065E52C),
            // zero-extended (0x0065E537) and pushed as an int (CALL 0x00A2D650 at 0x0065E53B).
            (
                GET_AUTO_PAUSE_COMBAT_STATUS,
                |w, v| w.interface_mut().auto_pause_combat = v != 0,
                &[1, 0, 1, 0],
            ),
            // GetShowSpecialMoveFloaties (0x00666340): ClientOptions +0xF8 read (CALL 0x00838210 at 0x0066634C),
            // zero-extended (0x00666357) and pushed as an int (CALL 0x00A2D650 at 0x0066635B); 0 returned once the push
            // succeeds (0x00666360..0x00666369).
            (
                GET_SHOW_SPECIAL_MOVE_FLOATIES,
                |w, v| w.interface_mut().show_special_move_floaties = v != 0,
                &[1, 0, 1],
            ),
            // GetGamePlotAssist (0x00666B10): the dword at ClientOptions +0xA8 (SmartData::Attribute::Get at
            // 0x00666B1C) pushed as it is (StackPushInteger at 0x00666B28): no clamp, no mapping; 0 returned once the
            // push succeeds (0x00666B2D..0x00666B36).
            (
                GET_GAME_PLOT_ASSIST,
                |w, v| w.interface_mut().plot_assist = v,
                &[0, 1, 2, 7, -3],
            ),
        ];
        for (command, set, values) in rows {
            let mut w = World::default();
            for &v in values {
                set(&mut w, v);
                let (result, stack) = run_no_arguments_in(&mut w, command, &[I(7), st("s")]);
                assert!(result.is_ok(), "{command}: {v}");
                assert_eq!(stack, [I(7), st("s"), I(v)], "{command}: {v}");
            }
        }
    }

    /// `ScriptCommand::GETGRAPHICSDETAILLEVEL` 0x00654CE0 answers 3, the game's highest level, until the host sets the
    /// option.
    #[test]
    fn get_graphics_detail_level_0x00654ce0_answers_3_until_the_host_sets_it() {
        assert_eq!(
            run_no_arguments_in(&mut World::default(), GET_GRAPHICS_DETAIL_LEVEL, &[]).1,
            [I(3)]
        );
    }

    /// The getters of a constant push it whatever the world, over the cells already there, which stay, and the script
    /// goes on past the call.
    #[test]
    fn the_constant_getters_push_their_constant() {
        let rows = [
            // `PUSH 0x1` at 0x00651AB6 into StackPushInteger (0x00651AB8): 1, PLATFORM_PC. No pop is called between
            // 0x00651AB0 and 0x00651ACB; a push that succeeds gives `NEG`/`SBB`/`AND`/`ADD` at 0x00651ABD-0x00651AC6
            // the value 0.
            (GET_PLATFORM, 1),
            // `PUSH 0x0` at 0x00653C36 into StackPushInteger (0x00653C38), no pop before it: 0 (FALSE).
            (GET_DEBUG_HELPERS_ENABLED, 0),
        ];
        for (command, answer) in rows {
            for mut w in [World::default(), crate::test_support::world().0] {
                let (result, stack) = run_no_arguments_in(&mut w, command, &[I(5)]);
                assert!(result.is_ok());
                assert_eq!(stack, [I(5), I(answer)], "{command}");
            }
        }
        // The instruction after the call runs (ShowTutorial pops the 9).
        let ops = vec![
            action(GET_PLATFORM, 0),
            Op::Const(I(9)),
            action(SHOW_TUTORIAL, 1),
            Op::Retn,
        ];
        let ran = run(&mut World::default(), OBJECT_INVALID, ops);
        assert!(ran.ok());
        assert_eq!(ran.stack, [I(1)]);
    }

    #[test]
    fn set_zoom_level_0x00666790_stores_minus_one_for_nan() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        crate::test_support::call(&mut w, hero, SET_ZOOM_LEVEL, &[Value::Float(f32::NAN)]);
        assert_eq!(w.interface().camera_zoom, Some(-1.0));
        crate::test_support::call(&mut w, hero, SET_ZOOM_LEVEL, &[Value::Float(0.75)]);
        assert_eq!(w.interface().camera_zoom, Some(0.5));
    }

    /// `SetCheatUsedFlag` (0x00665890 over 0x00643570) takes no argument: a cell already on the stack stays there,
    /// nothing is pushed (`RET 0x8` after `XOR EAX,EAX`, 0x006658A4), and the script goes on: the command answers 0 on
    /// both paths and never fails, a second call included. The version struct's cheat byte (0x3E87) is written 1 (`MOV
    /// byte ptr [ESP+0xb],0x1` at 0x006435B0, `SetUInt8` at 0x006435B5): the game's cheat flag is set; the byte is only
    /// ever written 1, never read first, so a second call leaves the flag set.
    #[test]
    fn set_cheat_used_flag_0x00665890_sets_the_flag_and_the_script_goes_on() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        assert!(!w.interface().cheat_used);
        let ops = vec![
            Op::Const(I(5)),
            action(SET_CHEAT_USED_FLAG, 0),
            action(SET_CHEAT_USED_FLAG, 0),
            Op::Const(I(9)),
            Op::Retn,
        ];
        let ran = run(&mut w, hero, ops);
        assert!(ran.ok());
        assert_eq!(ran.stack, [I(5), I(9)]);
        assert!(w.interface().cheat_used);
    }

    /// The world timer's total seconds (slot +0x14 of ClientExoApp+0xD4, 0x00653C6B) through `_ftol2_sse` (0x00653C6D),
    /// which truncates: 12.9 s answers 12, under a second 0. No pop between 0x00653C50 and 0x00653C8C: a cell already
    /// on the stack stays under the pushed seconds.
    #[test]
    fn get_time_0x00653c50_pushes_the_timers_whole_seconds() {
        let mut w = World::default();
        for (now, seconds) in [(0.5, 0), (3.0, 3), (12.9, 12)] {
            w.tick(now);
            assert_eq!(
                run_no_arguments_in(&mut w, GET_TIME, &[I(5)]).1,
                [I(5), I(seconds)],
                "{now}"
            );
        }
    }

    /// The total moves on with the frames, and stands while the world is held (WorldTimer::Update 0x00A358F0 adds
    /// nothing with the freeze byte +0x58 set, 0x00A358F6): GetTime answers the same seconds through a cutscene, more
    /// after it.
    #[test]
    fn get_time_0x00653c50_stands_while_the_world_is_held() {
        let mut w = World::default();
        w.tick(4.0);
        assert_eq!(run_no_arguments_in(&mut w, GET_TIME, &[]).1, [I(4)]);
        w.set_held(true);
        w.tick(9.0);
        assert_eq!(run_no_arguments_in(&mut w, GET_TIME, &[]).1, [I(4)]);
        w.set_held(false);
        w.tick(11.0);
        assert_eq!(run_no_arguments_in(&mut w, GET_TIME, &[]).1, [I(6)]);
    }

    /// GetTimePlayedSecond (0x00666B40): `ForScript_GetPlayTime` (CALL 0x0069D340 at 0x00666B57) pushed as an int: the
    /// whole seconds played since the play time was reset. It pops nothing: the cells beneath stay, one cell is added,
    /// and the script goes on (0 returned once the push succeeds, 0x00666B68..0x00666B71).
    #[test]
    fn get_time_played_second_0x00666b40_pushes_the_play_time() {
        let mut w = World::default();
        w.tick(5.0);
        w.reset_play_time();
        w.tick(47.0);
        let (result, stack) = run_no_arguments_in(&mut w, GET_PLAY_TIME, &[I(9), Value::Float(1.5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(9), Value::Float(1.5), I(42)]);
    }

    /// The count is of whole seconds crossed since the reset's sample (the truncation at 0x0069D355, the change added
    /// at 0x0069D368): reset at 10.7 s, 10.9 s answers 0 and 11.1 s answers 1.
    #[test]
    fn get_time_played_second_0x00666b40_counts_whole_seconds_crossed() {
        let mut w = World::default();
        w.tick(10.7);
        w.reset_play_time();
        w.tick(10.9);
        assert_eq!(run_no_arguments_in(&mut w, GET_PLAY_TIME, &[]).1, [I(0)]);
        w.tick(11.1);
        assert_eq!(run_no_arguments_in(&mut w, GET_PLAY_TIME, &[]).1, [I(1)]);
    }

    /// A reading does not reset the count: two readings 3 s apart differ by 3, and the same instant read twice answers
    /// the same.
    #[test]
    fn get_time_played_second_0x00666b40_reading_does_not_reset_the_count() {
        let mut w = World::default();
        w.reset_play_time();
        w.tick(4.0);
        assert_eq!(run_no_arguments_in(&mut w, GET_PLAY_TIME, &[]).1, [I(4)]);
        assert_eq!(run_no_arguments_in(&mut w, GET_PLAY_TIME, &[]).1, [I(4)]);
        w.tick(7.0);
        assert_eq!(run_no_arguments_in(&mut w, GET_PLAY_TIME, &[]).1, [I(7)]);
    }

    /// BuyDownload (0x00666B80) with no online store target (OnlineFeatures +0x6D24 null, `JZ` at 0x00666C15): FALSE
    /// (EDI cleared at 0x00666BCC, pushed at 0x00666C5A), whether the name is empty or not. It pops the name alone
    /// (StackPopString at 0x00666BCE): the cells beneath stay, one int is pushed, and the script goes on (0 at
    /// 0x00666C81).
    #[test]
    fn buy_download_0x00666b80_answers_false_with_no_store() {
        for name in ["", "dlc_stone_prisoner"] {
            let (result, stack) = run_one_argument(BUY_DOWNLOAD, &[I(5), st("under"), st(name)]);
            assert!(result.is_ok());
            assert_eq!(stack, [I(5), st("under"), I(0)], "name {name:?}");
        }
    }

    /// A top cell that is no string (an int, a resource, none) fails the command with -639 (0x00666BE8), nothing
    /// pushed.
    #[test]
    fn buy_download_0x00666b80_fails_the_script_when_the_pop_fails() {
        for cells in [vec![], vec![I(7)], vec![Value::Resource("dlc".into())]] {
            assert!(run_one_argument(BUY_DOWNLOAD, &cells).0.is_err());
        }
    }
}
