//! The script commands' handlers that open the game's screens (SetGameMode, the cutscene, the start menu, the inventory, the party picker, the store, the death screen), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::store::visit;
use crate::gui::GameMode;
use crate::gui::full_screen::Screen;
use crate::gui::panels::openers;
use crate::gui::panels::openers::ScreenAsk;
use crate::gui::script_commands::GUIS;
use crate::gui::script_commands::{set_death_hint, set_load_hint};
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::objects::placeables;
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    pub(crate) fn set_load_hint(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let hint = m.pop_int()?; // CALL 0x00A2F3C0 at 0x00660F17
        // SETLOADHINT 0x00660EE0 (COMMAND_SETLOADHINT 322): the 2DA reference is popped for 2 or more arguments alone
        // (`CMP argc,2 / JL` at 0x00660F38), else it stays 206 (0xCE, set at 0x00660F3D).
        let table = if args >= 2 { m.pop_int()? } else { 206 }; // CALL 0x00A2F3C0 at 0x00660F52 (206 for a shorter call: `Functions::call`)
        // Looked up at the call: a table or row not found returns before ForScript_SetLoadHint (0x00660F8A,
        // 0x00660FA6), the earlier hint kept.
        if let Some(strref) = set_load_hint(self.game.tables(), table, hint) {
            self.game.world.interface_mut().load_hint = Some(strref);
        }
        Ok(())
    }

    pub(crate) fn set_game_mode(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetGameMode(nGameMode) (0x0065E4E0, then GameModeController::SetGameMode 0x006414A0, the CALL at 0x0065E511, with force 0 and
        // no data). A number script.ldf does not name (outside -1 to 12) indexes the controller's mode table at
        // +0x58 unbounded (0x006414D8): undefined in the exe, and no script asks for one (every call names a GM_*
        // constant), so it is dropped here.
        // The request is filed only: the controller takes it at its next update (`World::tick`), so GetGameMode in the same run
        // still answers the old mode, and requests made in one frame collapse to the last (0x006414A0).
        let mode = m.pop_int()?;
        match GameMode::try_from(mode) {
            Ok(mode) => self.game.world.set_game_mode(mode, false), // CALL 0x0065E511
            Err(mode) => self.game.print(format!("SetGameMode: no game mode {mode}, dropped")),
        }
        Ok(())
    }

    pub(crate) fn load_cutscene(&mut self, m: &mut Machine) -> Result<(), String> {
        // LoadCutscene(rCutscene, oPlayer, bPlayImmediately, aTags, aReplacements,
        // bActorsHaveWeapons): the cutscene is loaded and plays at once, in GM_CUTSCENE (5),
        // PlayCutscene doing nothing after (DAOLib dev/CUTSCENES.md); the host plays it and runs
        // its end script. oPlayer, bPlayImmediately and bActorsHaveWeapons are popped and not
        // used; each tag of aTags is the name of the actor played by the object at the same place of aReplacements, bound
        // as the cut loads (`BindObjectIdToActorByTag` 0x007E3390: `cutscene::player::bind_object_id_to_actor_by_tag`).
        // The cut's name is a resource: LoadCutscene pops it with StackPopResource (CALL 0x00A2F5F0 at 0x0066D2A3), as
        // shipped scripts push it (bhm000ar_generic_area's `bhmcs_intro.cut`, the Harrowing's intro).
        let cutscene = m.stack_pop_resource()?.to_string(); // CALL 0x00A2F5F0 at 0x0066D2A3
        m.pop()?;
        m.pop()?;
        let tags = m.pop()?;
        let objects = m.pop()?;
        m.pop()?;
        let replacements = match (tags, objects) {
            (Value::Array(_, tags), Value::Array(_, objects)) => tags
                .to_vec()
                .iter()
                .zip(&objects.to_vec())
                .filter_map(|(t, o)| match (t, o) {
                    (Value::String(t), Value::Object(o)) => Some((t.to_string(), *o)),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        self.game.world.ask_cutscene(cutscene, replacements);
        Ok(())
    }

    pub(crate) fn show_start_menu(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // ShowStartMenu (0x0066A5A0, DAOLib dev/script_commands/game_modes.md): the game
        // unpaused (0x005DD310, SetPaused(false, false)), then SetGameMode(8) asked for, unforced; entering
        // GameModePregame (0x0064CB50) tears the module down first (0x005D6A50). The music object's byte +0x94
        // (0x0066A61D) is set to bShowCredits: "end-of-game credits", which the credits' start (0x005BBA20) plays
        // `music/_EndOfGameCredits` for (`end_credits_music`). The pregame data's scene (+4) is 62, the credits, with
        // bShowCredits, else -1 (`pregame_scene`). A pending module (g_eclipseGame+0xF0) would be loaded in
        // PREGAME's place, but only `-autologin` or command.ini writes it (0x00404B10), so a normal game always
        // takes the PREGAME path (game_modes.md "Byte and pending module"); the telemetry is not sent. The
        // credits' scene and the main menu are the host's.
        // The flag is popped only with an argument (`CMP argc,0 / JLE` at 0x0066A5DC; 0 else, 0x0066A5D4: `Functions::call`
        // puts it under a call without one); a cell that is no int fails the command with -639 (0x0066A5F2).
        // SHOWSTARTMENU 0x0066A5A0: bShowCredits is popped for 1 or more arguments alone (`CMP argc,0 / JLE` at
        // 0x0066A5DC), else it stays 0 (0x0066A5D4).
        let credits = (if args >= crate::scripting::commands::SHOW_START_MENU_CREDITS_ARGS {
            m.pop_int()?
        } else {
            0
        }) != 0; // StackPopInteger, CALL 0x0066A5E9
        self.game.world.interface_mut().end_credits_music = credits; // 0x0066A61D
        // `ReturnToStartMenu(credits)`, the CALL at 0x0066A633: unpaused through SetPaused, the pregame scene, and GM_PREGAME
        // filed, not switched (the controller's update takes it).
        self.game.world.return_to_start_menu(credits); // CALL 0x0066A633
        self.game.print(if credits {
            "gui: start menu, credits first".to_owned()
        } else {
            "gui: start menu".to_owned()
        });
        Ok(())
    }

    pub(crate) fn open_inventory(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // OpenInventory(oObject, oPlayer, bCanAddItems) (0x0065FA40, DAOLib dev/PLACEABLES.md, "Containers and the
        // loot panel"; dev/script_commands/inventory.md): nothing unless oObject is an object (GetObjectById
        // 0x005D5BE0), oPlayer a creature (GetCreatureById 0x005D58C0) and oObject has an inventory (its vtable +0x34,
        // 0x00750EC0 = this+0x440 for a creature, a placeable or a store; null for the rest). A placeable (vtable
        // +0x24) gets +0x618 = !bCanAddItems, what the emptied-container check reads (loot.rs). Then
        // `GUI::ShowContainerGUIMessage(oObject, bCanAddItems != 0)` (0x0064DC00) to the GUI system: the inventory
        // (scene 8) as the container's view (0x0060C670), the host's.
        let container = m.pop_object()?;
        let player = m.pop_object()?;
        let can_add = (if args > 2 { m.pop_int()? } else { 0 }) != 0;
        let opener = self
            .game
            .world
            .get(player)
            .is_some_and(|p| p.kind == ObjectType::Creature);
        let kind = self.game.world.get(container).map(|o| o.kind);
        let inventory = matches!(
            kind,
            Some(ObjectType::Creature | ObjectType::Placeable | ObjectType::Store)
        );
        if opener && inventory {
            if kind == Some(ObjectType::Placeable)
                && self.game.world.get(container).is_some()
                && let Some(h) = self.game.world.placeable_mut(container)
            {
                h.container.cannot_add_items = !can_add;
            }
            self.game.world.interface_mut().open_container = Some(container);
            self.game.world.interface_mut().open_container_can_add = can_add;
            // `ShowContainerGUIMessage` sent to the GUI system (0x0060C670), which shows the inventory as the
            // container's view (0x0060C530).
            openers::ask(self.game.world, crate::gui::panels::openers::ScreenAsk::Container);
            // The panel's opening plays the placeable's sound (`GUIInventory::OnShow` 0x00731280 ->
            // `CCPlaceable::PlayOpenContainerSound` 0x0074C2B0).
            let sound = self
                .game
                .world
                .get(container)
                .filter(|o| o.kind == ObjectType::Placeable)
                .and(self.game.world.model_state(container))
                .and_then(|m| placeables::open_container_sound(self.game.tables, m.appearance));
            self.game.world.interface_mut().open_container_sound = sound;
        }
        self.game.print("gui: inventory".to_owned());
        Ok(())
    }

    pub(crate) fn open_item_upgrade_gui(&mut self) -> Result<(), String> {
        // OpenItemUpgradeGUI (0x0065AC40, DAOLib dev/script_commands/stores.md): no arguments, no conditions:
        // `SetFullScreenGUIMessage("ItemUpgrade")` to the GUI system (0x0060B260: the scene by name, 0x25, GUI mode 3,
        // the scene opened).
        openers::ask(self.game.world, ScreenAsk::FullScreen(Screen::ItemUpgrade)); // Messages::Send at 0x0065AC9A
        self.game.print("gui: item upgrade".to_owned());
        Ok(())
    }

    pub(crate) fn begin_slideshow(&mut self, m: &mut Machine) -> Result<(), String> {
        // BeginSlideshow(rConversation) (0x0065DC30, DAOLib dev/script_commands/dialog.md, dev/PLOTS.md): the name cut
        // at the first '.', a conversation built from it with no participants and forced (0x0068CEE0(-1, -1, name,
        // 1)) and game mode 4 asked for with it (0x006414A0). A conversation that does not open (`Conversation::Open`
        // 0x007EF310: no name, no resource, no conversation header) makes `Create` answer null (0x0068CF81), so no data
        // is made and no mode is asked for: nothing happens and the script goes on.
        let name = m.stack_pop_resource()?; // StackPopResource, 0x0065DC7A
        let stem = name.split('.').next().unwrap_or_default().to_owned();
        self.game.print(format!("gui: slideshow {stem}"));
        let opens = self.game.tables().conversation_opens(&stem); // `Conversation::Open` CALL 0x0068CF49
        if opens {
            self.game.world.interface_mut().slideshow = Some(stem);
        }
        Ok(())
    }

    pub(crate) fn play_movie(&mut self, m: &mut Machine) -> Result<(), String> {
        // PlayMovie(sMovie) (0x0065ECB0, ForScript_PlayMovie 0x006DC680, DAOLib
        // dev/script_commands/cutscene.md): the name as given is queued when it is not empty
        // (`GameModeMovie::QueueMovie` 0x006DC660), and mode 10 is asked unforced whatever the name (0x006DC6CE), so an
        // empty name gives a movie mode that finds its queue empty and finishes at its first update (0x006DC200). The
        // host plays the queue (paragon's video.rs) and ends the mode as it empties (`World::finish_movie`). Under the
        // mode's no-movies byte (+0x99, DragonAge.ini's [DebugOptions] DisableMovies) nothing is done (`World::play_movie`).
        // StackPopResource at 0x0065ECFB: a top cell that is no resource (an int, a string, the empty stack) fails the
        // command with -639 (`JNZ` at 0x0065ED02) before the movie is queued or the mode asked for.
        let name = m.stack_pop_resource()?.to_string(); // StackPopResource at 0x0065ECFB
        // Queued, filed (ForScript_PlayMovie's `SetGameMode(10, 0)`, the CALL at 0x006DC6D0), the OnMovie ducking event
        // played (0x006DC6FD) and the not-finished byte set (0x006DC713): the controller takes the mode at its update.
        self.game.world.play_movie(&name); // CALL 0x0065ED44, ForScript_PlayMovie 0x006DC680
        self.game.print(format!("gui: movie {name}"));
        Ok(())
    }

    pub(crate) fn show_crafting_gui(&mut self, m: &mut Machine) -> Result<(), String> {
        // ShowCraftingGUI(nCraftingSkillID) (0x00663AB0): a skill of 0 sends nothing (`JZ` at 0x00663B1C); any other is
        // sent as ShowCraftingGUIMessage (0x0060B300: the crafting scene's Skill, the screen opened unless it is up).
        let skill = m.pop_int()?;
        if skill != 0 {
            openers::ask(self.game.world, ScreenAsk::Crafting { skill });
        }
        self.game.print(format!("gui: crafting {skill}"));
        Ok(())
    }

    pub(crate) fn show_chanters_gui(&mut self, m: &mut Machine) -> Result<(), String> {
        // ShowChantersGUI(nBoard): the board is built for the screen (chanters.rs).
        let board = m.pop_int()?;
        self.show_chanters(board);
        self.game.print(format!("gui: chanter's board {board}"));
        Ok(())
    }

    /// The handler of the commands `GUIS` lists.
    pub(crate) fn play_cutscene(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let Some(&(_, args, name)) = GUIS.iter().find(|g| g.0 == command) else {
            return Err(format!("script function {command} is not one GUIS lists"));
        };
        // The first argument, where it is a name, says which (the movie, the cutscene, ...).
        let mut what = String::new();
        for i in 0..args {
            if let (0, Value::String(s) | Value::Resource(s)) = (i, m.pop()?) {
                what = s.to_string();
            }
        }
        self.game.print(if what.is_empty() {
            format!("gui: {name}")
        } else {
            format!("gui: {name} {what}")
        });
        Ok(())
    }

    pub(crate) fn set_death_hint(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let hint = m.pop_int()?; // CALL 0x00A2F3C0 at 0x00660DF7
        // SETDEATHHINT 0x00660DC0 (COMMAND_SETDEATHHINT 321: `00676ff5 PUSH 0x660dc0 / PUSH 0x141`): the 2DA reference
        // is popped for 2 or more arguments alone (`00660e25`), else it stays 205 (0xCD).
        let table = if args >= 2 { m.pop_int()? } else { 205 }; // CALL 0x00A2F3C0 at 0x00660E32 (205 for a shorter call: `Functions::call`)
        if let Some(strref) = set_death_hint(self.game.tables(), table, hint) {
            self.game.world.interface_mut().death_hint = Some(strref);
        }
        Ok(())
    }

    pub(crate) fn show_death_screen(&mut self, m: &mut Machine) -> Result<(), String> {
        // ShowDeathScreen(bCaptured) (0x00660D60, DAOLib dev/script_commands/spells_combat.md): CapturedOnDeath is
        // 1 alone, then the game mode dead (2) always; the screen is the host's (GameModeDead shows GUIDeath).
        let captured = m.pop_int()? == 1;
        self.game.world.interface_mut().captured_on_death = captured;
        // Filed (SHOWDEATHSCREEN's `SetGameMode(2, 0)`, the CALL at 0x00660DB1).
        self.game.world.set_game_mode(GameMode::Dead, false); // CALL 0x00660DB1
        self.game
            .print(format!("gui: death screen{}", if captured { ", captured" } else { "" }));
        Ok(())
    }

    pub(crate) fn show_party_picker_gui(&mut self) -> Result<(), String> {
        // ShowPartyPickerGUI (0x006635E0, DAOLib dev/script_commands/inventory.md "Which modes take it", corrected
        // 2026-10-23): ShowPartyPickerMessage always goes to the mode at index 0 (explore), whatever the mode, whose
        // handler (0x007183A0) only asks SetGameMode(12, 0, 0), with no test of the mode: taken at once from explore,
        // combat or GUI, and under a conversation or a cutscene (not interruptible) it waits until they end (`GameModeController::TakeRequest` 0x00640C60: a mode that is neither a base mode, finished nor interruptible takes no request, 0x00640CAE; a conversation's and a cutscene's modes override neither).
        // Filed here (CALL 0x007183B1); the controller's update takes it, and the host's party picker runs its enter.
        self.game.world.set_game_mode(GameMode::PartyPicker, false); // CALL 0x007183B1
        self.game.print("gui: party picker".into());
        Ok(())
    }

    pub(crate) fn open_store(&mut self, m: &mut Machine) -> Result<(), String> {
        // OpenStore (0x0065A8B0): a store object alone is sent OpenStoreMessage, whose handler binds it to the data
        // tree's `Store` and sends `SetFullScreenGUIMessage("Store")` (0x007EB9D0: the GUI mode, which pauses); anything
        // else nothing.
        let store = m.pop_object()?;
        if visit::open(self.game.world, store) {
            openers::ask(self.game.world, ScreenAsk::FullScreen(Screen::Store));
            self.game.print("gui: store".into());
        }
        Ok(())
    }

    pub(crate) fn set_party_picker_stage(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetPartyPickerStage (0x0065F8F0, DAOLib dev/script_commands/plotman.md): the stage
        // area's name, then the table's, into the module, unchecked (`CCModule::SetSharedCharAreaName` 0x00652370 and
        // `SetSharedChar2DAName` 0x006523D0; the picker reads the table back by `GetPartyPicker` 0x0062EE20). The party picker's GUI
        // and stage are the host's.
        let area = m.pop_string()?.to_string();
        let table = m.pop_string()?.to_string();
        self.game.world.interface_mut().party_picker_area = area;
        self.game.world.interface_mut().party_picker_table = table;
        Ok(())
    }

    // SetPartyPickerGUIStatus 0x00663660: handler (DAOLib dev/script_commands)
    pub(crate) fn set_party_picker_gui_status(&mut self, m: &mut Machine) -> Result<(), String> {
        let ui = self.game.world.interface_mut();
        ui.party_picker = m.pop_int()?;
        Ok(())
    }

    // GetPartyPickerGUIStatus 0x006636B0: handler (DAOLib dev/script_commands)
    pub(crate) fn get_party_picker_gui_status(&mut self, m: &mut Machine) -> Result<(), String> {
        let ui = self.game.world.interface_mut();
        m.push(Value::Int(ui.party_picker));
        Ok(())
    }
}

#[cfg(test)]
mod tests {

    use crate::scripting::commands::gui::tests_support::tests::{
        run_one_argument, run_one_argument_in, show_party_picker_gui, st,
    };

    use crate::scripting::value::Value;
    use crate::scripting::value::Value::Int as I;

    /// `ScriptCommand::SHOWGENERALSCOREBOARDGUI` 0x00663030 reads nothing from the script's stack (no StackPop call in
    /// 0x00663030..0x006630C2): a cell under the call is still there after it, and the command's arity is 0.
    #[test]
    fn show_general_scoreboard_gui_0x00663030_takes_no_argument() {
        use crate::scripting::commands::names::SHOW_GENERAL_SCOREBOARD_GUI;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let under = [I(5), Value::String("kept".into())];
        let stack = crate::test_support::call_counted(&mut w, hero, SHOW_GENERAL_SCOREBOARD_GUI, &under, 0);
        assert_eq!(stack.len(), 2, "both cells under the call are left");
        assert!(stack.contains(&I(5)));
        assert!(stack.contains(&Value::String("kept".into())));
    }

    /// `ScriptCommand::SHOWGENERALSCOREBOARDGUI` 0x00663030 answers 0 on its only path (`XOR EAX, EAX` at 0x006630B1), with
    /// no condition before it: the script runs on to what follows, each time it is called.
    #[test]
    fn show_general_scoreboard_gui_0x00663030_always_succeeds_and_the_script_goes_on() {
        use crate::scripting::commands::names::SHOW_GENERAL_SCOREBOARD_GUI;
        use crate::scripting::machine::{Machine, Op, Script};
        let (mut w, _) = crate::test_support::world();
        let show = || Op::Action {
            command: SHOW_GENERAL_SCOREBOARD_GUI,
            args: 0,
        };
        let ops = vec![show(), show(), Op::Const(I(9)), Op::Retn];
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut crate::scripting::delivery::functions(&mut w));
        assert!(ran.is_ok(), "the command does not fail");
        assert_eq!(
            machine.stack().to_vec(),
            [I(9)],
            "the instruction after the two calls ran"
        );
    }

    /// `ScriptCommand::SHOWGENERALSCOREBOARDGUI` 0x00663030 is void: it pushes nothing for the script (no StackPush call
    /// in the function).
    #[test]
    fn show_general_scoreboard_gui_0x00663030_pushes_no_result() {
        use crate::scripting::commands::names::SHOW_GENERAL_SCOREBOARD_GUI;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let stack = crate::test_support::call(&mut w, hero, SHOW_GENERAL_SCOREBOARD_GUI, &[]);
        assert!(stack.is_empty(), "{stack:?}");
    }

    /// `ScriptCommand::SHOWCHAMPIONSHIPSCOREBOARDGUI` 0x006630D0 reads nothing from the script's stack (no StackPop call
    /// in 0x006630D0..0x00663162): the cells under the call are still there after it, and the command's arity is 0.
    #[test]
    fn show_championship_scoreboard_gui_0x006630d0_takes_no_argument() {
        use crate::scripting::commands::names::SHOW_CHAMPIONSHIP_SCOREBOARD_GUI;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let under = [I(5), Value::String("kept".into())];
        let stack = crate::test_support::call_counted(&mut w, hero, SHOW_CHAMPIONSHIP_SCOREBOARD_GUI, &under, 0);
        assert_eq!(stack.len(), 2, "both cells under the call are left");
        assert!(stack.contains(&I(5)));
        assert!(stack.contains(&Value::String("kept".into())));
    }

    /// `ScriptCommand::SHOWCHAMPIONSHIPSCOREBOARDGUI` 0x006630D0 answers 0 on its only path (`XOR EAX, EAX` at
    /// 0x00663151), pushing nothing: the script runs on to what follows, each time it is called.
    #[test]
    fn show_championship_scoreboard_gui_0x006630d0_returns_zero_and_the_script_goes_on() {
        use crate::scripting::commands::names::SHOW_CHAMPIONSHIP_SCOREBOARD_GUI;
        use crate::scripting::machine::{Machine, Op, Script};
        let (mut w, _) = crate::test_support::world();
        let show = || Op::Action {
            command: SHOW_CHAMPIONSHIP_SCOREBOARD_GUI,
            args: 0,
        };
        let ops = vec![show(), show(), Op::Const(I(9)), Op::Retn];
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut crate::scripting::delivery::functions(&mut w));
        assert!(ran.is_ok(), "the command does not fail");
        assert_eq!(
            machine.stack().to_vec(),
            [I(9)],
            "only the instruction after the two calls left a value"
        );
    }

    /// `ScriptCommand::SHOWCHAMPIONSHIPSCOREBOARDGUI` 0x006630D0 asks for the full-screen scene "ChampionshipScoreboard"
    /// (the name at 0xB07F7C, sent at 0x0066312A); the install has no movie for it (dev/GUI_SCENES.md row 0x19), so the
    /// request is the log's line for the championship scoreboard, once per call, and nothing else.
    #[test]
    fn show_championship_scoreboard_gui_0x006630d0_requests_the_championship_scoreboard() {
        use crate::scripting::commands::names::SHOW_CHAMPIONSHIP_SCOREBOARD_GUI;
        use crate::scripting::machine::{Machine, Op, Script};
        let (mut w, _) = crate::test_support::world();
        let ops = vec![
            Op::Action {
                command: SHOW_CHAMPIONSHIP_SCOREBOARD_GUI,
                args: 0,
            },
            Op::Retn,
        ];
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let mut functions = crate::scripting::delivery::functions(&mut w);
        machine.run(&script, &mut functions).unwrap();
        assert_eq!(functions.game.printed(), ["gui: championship scoreboard"]);
    }

    /// `ScriptCommand::SHOWTOURNAMENTSCOREBOARDGUI` 0x00663170 reads nothing from the script's stack (no StackPop call
    /// in 0x00663170..0x00663202): the cells under the call are still there after it, and the command's arity is 0.
    #[test]
    fn show_tournament_scoreboard_gui_0x00663170_takes_no_argument() {
        use crate::scripting::commands::names::SHOW_TOURNAMENT_SCOREBOARD_GUI;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let under = [I(5), Value::String("kept".into())];
        let stack = crate::test_support::call_counted(&mut w, hero, SHOW_TOURNAMENT_SCOREBOARD_GUI, &under, 0);
        assert_eq!(stack.len(), 2, "both cells under the call are left");
        assert!(stack.contains(&I(5)));
        assert!(stack.contains(&Value::String("kept".into())));
    }

    /// `ScriptCommand::SHOWTOURNAMENTSCOREBOARDGUI` 0x00663170 answers 0 on its only path (`XOR EAX, EAX` at
    /// 0x006631F1), pushing nothing: the script runs on to what follows, each time it is called.
    #[test]
    fn show_tournament_scoreboard_gui_0x00663170_returns_zero_and_the_script_goes_on() {
        use crate::scripting::commands::names::SHOW_TOURNAMENT_SCOREBOARD_GUI;
        use crate::scripting::machine::{Machine, Op, Script};
        let (mut w, _) = crate::test_support::world();
        let show = || Op::Action {
            command: SHOW_TOURNAMENT_SCOREBOARD_GUI,
            args: 0,
        };
        let ops = vec![show(), show(), Op::Const(I(9)), Op::Retn];
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut crate::scripting::delivery::functions(&mut w));
        assert!(ran.is_ok(), "the command does not fail");
        assert_eq!(
            machine.stack().to_vec(),
            [I(9)],
            "only the instruction after the two calls left a value"
        );
    }

    /// `ScriptCommand::SHOWTOURNAMENTSCOREBOARDGUI` 0x00663170 asks for the full-screen scene "TournamentScoreboard"
    /// (the name at 0xB07FAC, sent at 0x006631CA); the install has no movie for it (dev/GUI_SCENES.md row 0x1A), so the
    /// request is the log's line for the tournament scoreboard, once per call, and nothing else.
    #[test]
    fn show_tournament_scoreboard_gui_0x00663170_requests_the_tournament_scoreboard() {
        use crate::scripting::commands::names::SHOW_TOURNAMENT_SCOREBOARD_GUI;
        use crate::scripting::machine::{Machine, Op, Script};
        let (mut w, _) = crate::test_support::world();
        let ops = vec![
            Op::Action {
                command: SHOW_TOURNAMENT_SCOREBOARD_GUI,
                args: 0,
            },
            Op::Retn,
        ];
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let mut functions = crate::scripting::delivery::functions(&mut w);
        machine.run(&script, &mut functions).unwrap();
        assert_eq!(functions.game.printed(), ["gui: tournament scoreboard"]);
    }

    /// `ScriptCommand::SHOWPARTYPICKERGUI` 0x006635E0 reads nothing from the script's stack (`RET 0x8` at 0x0066365A, no
    /// StackPop call): the cells under the call stay.
    #[test]
    fn show_party_picker_gui_0x006635e0_takes_no_argument() {
        use crate::scripting::machine::Op;
        let mut w = crate::world::World::default();
        let under = vec![Op::Const(I(5)), Op::Const(Value::String("kept".into()))];
        let (ran, stack, _) = show_party_picker_gui(&mut w, under);
        assert!(ran, "the command does not fail");
        assert_eq!(stack, [I(5), Value::String("kept".into())]);
    }

    /// `ScriptCommand::SHOWPARTYPICKERGUI` 0x006635E0 answers 0 on its only path (`XOR EAX, EAX` at 0x00663649) and pushes
    /// nothing: the script runs on to what follows.
    #[test]
    fn show_party_picker_gui_0x006635e0_returns_zero_and_the_script_goes_on() {
        use crate::scripting::commands::names::SHOW_PARTY_PICKER_GUI;
        use crate::scripting::machine::{Machine, Op, Script};
        let mut w = crate::world::World::default();
        let show = || Op::Action {
            command: SHOW_PARTY_PICKER_GUI,
            args: 0,
        };
        let ops = vec![show(), Op::Const(I(9)), Op::Retn];
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let ran = machine.run(&script, &mut crate::scripting::delivery::functions(&mut w));
        assert!(ran.is_ok(), "the command does not fail");
        assert_eq!(
            machine.stack().to_vec(),
            [I(9)],
            "only the instruction after the call left a value"
        );
    }

    /// `ScriptCommand::SHOWPARTYPICKERGUI` 0x006635E0: ShowPartyPickerMessage's handler (0x007183A0) calls
    /// `SetGameMode(0xC, 0, 0)` (CALL 0x006414A0 at 0x007183B1): one request for the party picker on the controller's stack,
    /// unforced and with no cutscene or conversation data.
    #[test]
    fn show_party_picker_gui_0x006635e0_files_the_party_picker_unforced() {
        use crate::gui::GameMode;
        let mut w = crate::world::World::default();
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
    /// (0x00663612..0x00663620) and 0x007183A0 has no branch, so the request is filed with the picker's GUI status at 0 (or
    /// any value) and from combat as from explore.
    #[test]
    fn show_party_picker_gui_0x006635e0_asks_whatever_the_status_or_mode() {
        use crate::gui::GameMode;
        for (status, mode) in [(0, GameMode::Explore), (1, GameMode::Explore), (2, GameMode::Combat)] {
            let mut w = crate::world::World::default();
            w.switch_mode_at_once(mode, true);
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

    /// Runs `cells` pushed in order, then each of `commands` (with its argument count), then `Retn` in `w`: whether the run
    /// succeeded and the stack left.
    fn run_party_picker_status(
        w: &mut crate::world::World,
        cells: &[Value],
        commands: &[(u16, u8)],
    ) -> (bool, Vec<Value>) {
        use crate::scripting::machine::{Machine, Op, Script};
        let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
        ops.extend(commands.iter().map(|&(command, args)| Op::Action { command, args }));
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let ran = machine
            .run(&script, &mut crate::scripting::delivery::functions(w))
            .is_ok();
        (ran, machine.stack().to_vec())
    }

    /// `ScriptCommand::SETPARTYPICKERGUISTATUS` 0x00663660 pops one int (StackPopInteger, CALL 0x00A2F3C0 at 0x00663673)
    /// and no more: the cell under it stays, and the command's arity is 1.
    #[test]
    fn set_party_picker_gui_status_0x00663660_pops_one_int() {
        use crate::scripting::commands::names::SET_PARTY_PICKER_GUI_STATUS;
        let mut w = crate::world::World::default();
        let (ran, stack) = run_party_picker_status(
            &mut w,
            &[Value::String("kept".into()), I(2)],
            &[(SET_PARTY_PICKER_GUI_STATUS, 1)],
        );
        assert!(ran, "the command does not fail");
        assert_eq!(stack, [Value::String("kept".into())]);
    }

    /// `ScriptCommand::SETPARTYPICKERGUISTATUS` 0x00663660 stores the int as given in the party's attribute (+0x74, the
    /// setter at 0x0066369D), with no clamp: GetPartyPickerGUIStatus (0x006636B0, `Attribute::Get` on party+0x74) answers it
    /// back for 0, 2, a negative or any other value.
    #[test]
    fn set_party_picker_gui_status_0x00663660_stores_the_int_as_given() {
        use crate::scripting::commands::names::{GET_PARTY_PICKER_GUI_STATUS, SET_PARTY_PICKER_GUI_STATUS};
        for status in [0, 1, 2, 3, -5, 1000] {
            let mut w = crate::world::World::default();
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

    /// `ScriptCommand::SETPARTYPICKERGUISTATUS` 0x00663660: the attribute holds one value, so a second call replaces the
    /// first.
    #[test]
    fn set_party_picker_gui_status_0x00663660_a_later_call_replaces_the_status() {
        use crate::scripting::commands::names::{GET_PARTY_PICKER_GUI_STATUS, SET_PARTY_PICKER_GUI_STATUS};
        let mut w = crate::world::World::default();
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

    /// `ScriptCommand::SETPARTYPICKERGUISTATUS` 0x00663660 answers 0 on success (`XOR EAX, EAX` at 0x0066369F) and pushes
    /// nothing: the script runs on to what follows.
    #[test]
    fn set_party_picker_gui_status_0x00663660_returns_zero_and_pushes_nothing() {
        use crate::scripting::commands::names::SET_PARTY_PICKER_GUI_STATUS;
        let mut w = crate::world::World::default();
        let (ran, stack) = run_party_picker_status(&mut w, &[I(2)], &[(SET_PARTY_PICKER_GUI_STATUS, 1)]);
        assert!(ran, "the command does not fail");
        assert!(stack.is_empty(), "{stack:?}");
    }

    /// `ScriptCommand::SETPARTYPICKERGUISTATUS` 0x00663660: a top cell that is no int, or an empty stack, fails the pop
    /// (`JNZ` at 0x0066367A not taken) and the command answers -639 (0xFFFFFD81, 0x0066367C) before the store: the script
    /// fails and the status set before stays.
    #[test]
    fn set_party_picker_gui_status_0x00663660_fails_without_an_int_and_keeps_the_status() {
        use crate::scripting::commands::names::SET_PARTY_PICKER_GUI_STATUS;
        for cells in [vec![Value::Float(2.0)], vec![Value::String("2".into())], Vec::new()] {
            let mut w = crate::world::World::default();
            w.interface_mut().party_picker = 2;
            let (ran, _) = run_party_picker_status(&mut w, &cells, &[(SET_PARTY_PICKER_GUI_STATUS, 1)]);
            assert!(!ran, "{cells:?}: the script fails");
            assert_eq!(w.interface().party_picker, 2, "{cells:?}: the status is kept");
        }
    }

    /// `ScriptCommand::GETPARTYPICKERGUISTATUS` 0x006636B0 pops nothing (no StackPop call in 0x006636B0..0x006636DF): the
    /// cells under the call stay beneath its answer, and the command's arity is 0.
    #[test]
    fn get_party_picker_gui_status_0x006636b0_takes_no_argument() {
        use crate::scripting::commands::names::GET_PARTY_PICKER_GUI_STATUS;
        let mut w = crate::world::World::default();
        w.interface_mut().party_picker = 2;
        let (ran, stack) = run_party_picker_status(
            &mut w,
            &[I(7), Value::String("kept".into())],
            &[(GET_PARTY_PICKER_GUI_STATUS, 0)],
        );
        assert!(ran, "the command does not fail");
        assert_eq!(stack, [I(7), Value::String("kept".into()), I(2)]);
    }

    /// `ScriptCommand::GETPARTYPICKERGUISTATUS` 0x006636B0 pushes one int, the party's status (`Attribute::Get` on
    /// party+0x74 at 0x006636C0, pushed at 0x006636CC), as it was stored, with no mapping or clamp.
    #[test]
    fn get_party_picker_gui_status_0x006636b0_pushes_the_stored_status() {
        use crate::scripting::commands::names::GET_PARTY_PICKER_GUI_STATUS;
        for status in [0, 1, 2, 3, -5, 1000] {
            let mut w = crate::world::World::default();
            w.interface_mut().party_picker = status;
            let (ran, stack) = run_party_picker_status(&mut w, &[], &[(GET_PARTY_PICKER_GUI_STATUS, 0)]);
            assert!(ran, "status {status}");
            assert_eq!(stack, [I(status)], "status {status}");
        }
    }

    /// `ScriptCommand::GETPARTYPICKERGUISTATUS` 0x006636B0 reads the attribute SetPartyPickerGUIStatus (0x00663660) writes
    /// (both on party+0x74): a set then a get in one script answers the value set.
    #[test]
    fn get_party_picker_gui_status_0x006636b0_answers_what_set_stored() {
        use crate::scripting::commands::names::{GET_PARTY_PICKER_GUI_STATUS, SET_PARTY_PICKER_GUI_STATUS};
        let mut w = crate::world::World::default();
        let (ran, stack) = run_party_picker_status(
            &mut w,
            &[I(-3)],
            &[(SET_PARTY_PICKER_GUI_STATUS, 1), (GET_PARTY_PICKER_GUI_STATUS, 0)],
        );
        assert!(ran);
        assert_eq!(stack, [I(-3)]);
    }

    /// `ScriptCommand::GETPARTYPICKERGUISTATUS` 0x006636B0 only reads (0x006636C0): two calls push the same value, and the
    /// status is unchanged after.
    #[test]
    fn get_party_picker_gui_status_0x006636b0_reading_changes_nothing() {
        use crate::scripting::commands::names::GET_PARTY_PICKER_GUI_STATUS;
        let mut w = crate::world::World::default();
        w.interface_mut().party_picker = 2;
        let get = (GET_PARTY_PICKER_GUI_STATUS, 0);
        let (ran, stack) = run_party_picker_status(&mut w, &[], &[get, get]);
        assert!(ran);
        assert_eq!(stack, [I(2), I(2)]);
        assert_eq!(w.interface().party_picker, 2);
    }

    /// `ScriptCommand::GETPARTYPICKERGUISTATUS` 0x006636B0 answers 0 after a push that takes (0x006636D1..0x006636DA): the
    /// script runs on to what follows.
    #[test]
    fn get_party_picker_gui_status_0x006636b0_returns_zero_and_the_script_goes_on() {
        use crate::scripting::commands::names::GET_PARTY_PICKER_GUI_STATUS;
        use crate::scripting::machine::{Machine, Op, Script};
        let mut w = crate::world::World::default();
        w.interface_mut().party_picker = 1;
        let ops = vec![
            Op::Action {
                command: GET_PARTY_PICKER_GUI_STATUS,
                args: 0,
            },
            Op::Const(I(9)),
            Op::Retn,
        ];
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let ran = machine.run(&script, &mut crate::scripting::delivery::functions(&mut w));
        assert!(ran.is_ok(), "the command does not fail");
        assert_eq!(
            machine.stack().to_vec(),
            [I(1), I(9)],
            "the instruction after the call ran"
        );
    }

    /// `ScriptCommand::SHOWPARTYPICKERGUI` 0x006635E0 only files the request (`GameModeController::SetGameMode` 0x006414A0
    /// switches nothing): the mode is unchanged after the call, and the controller's update takes it.
    #[test]
    fn show_party_picker_gui_0x006635e0_switches_nothing_in_the_call() {
        use crate::gui::GameMode;
        let mut w = crate::world::World::default();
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

    /// ShowCraftingGUI (0x00663AB0) sends its skill to `HandleMessage_ShowCraftingGUIMessage` (0x0060B300), which makes it
    /// the crafting scene's Skill (0x0060B34D): the message carries it.
    #[test]
    fn show_crafting_gui_message_0x0060b300_takes_the_skill_as_the_scenes() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        crate::test_support::call(
            &mut w,
            hero,
            crate::scripting::commands::names::SHOW_CRAFTING_GUI,
            &[I(5)],
        );
        assert_eq!(
            w.interface().screen_asks,
            [crate::gui::panels::openers::ScreenAsk::Crafting { skill: 5 }]
        );
    }

    /// ShowCraftingGUI (0x00663AB0): a skill of 0 sends no message (`JZ` at 0x00663B1C); an earlier one stands.
    #[test]
    fn show_crafting_gui_0x00663ab0_sends_nothing_for_skill_zero() {
        use crate::scripting::commands::names::SHOW_CRAFTING_GUI;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        crate::test_support::call(&mut w, hero, SHOW_CRAFTING_GUI, &[I(0)]);
        assert!(w.interface().screen_asks.is_empty());
        crate::test_support::call(&mut w, hero, SHOW_CRAFTING_GUI, &[I(3)]);
        crate::test_support::call(&mut w, hero, SHOW_CRAFTING_GUI, &[I(0)]);
        assert_eq!(
            w.interface().screen_asks,
            [crate::gui::panels::openers::ScreenAsk::Crafting { skill: 3 }]
        );
    }

    /// ShowCraftingGUI (0x00663AB0): StackPopInteger failing (a cell that is no int, or none) returns -639 (0x00663AFE),
    /// failing the script, before any message is sent.
    #[test]
    fn show_crafting_gui_0x00663ab0_fails_the_script_without_an_int() {
        use crate::scripting::commands::names::SHOW_CRAFTING_GUI;
        let mut w = crate::world::World::default();
        assert!(run_one_argument_in(&mut w, SHOW_CRAFTING_GUI, &[]).0.is_err());
        assert!(
            run_one_argument_in(&mut w, SHOW_CRAFTING_GUI, &[Value::Float(5.0)])
                .0
                .is_err()
        );
        assert!(
            run_one_argument_in(&mut w, SHOW_CRAFTING_GUI, &[Value::String("5".into())])
                .0
                .is_err()
        );
        assert!(w.interface().screen_asks.is_empty());
    }

    /// ShowCraftingGUI (0x00663AB0) answers 0 (`XOR EAX, EAX` at 0x00663B66) and pushes nothing for the script.
    #[test]
    fn show_crafting_gui_0x00663ab0_succeeds_and_pushes_nothing() {
        use crate::scripting::commands::names::SHOW_CRAFTING_GUI;
        let mut w = crate::world::World::default();
        let (result, stack) = run_one_argument_in(&mut w, SHOW_CRAFTING_GUI, &[I(4)]);
        assert!(result.is_ok());
        assert!(stack.is_empty());
        let (result, stack) = run_one_argument_in(&mut w, SHOW_CRAFTING_GUI, &[I(0)]);
        assert!(result.is_ok());
        assert!(stack.is_empty());
    }

    /// PlayCutscene run over the cells `cells` (the last on top) with one argument: the run's result and the stack it leaves.
    fn play_cutscene(cells: &[Value]) -> (Result<(), String>, Vec<Value>) {
        run_one_argument(crate::scripting::commands::names::PLAY_CUTSCENE, cells)
    }

    /// SetGameMode (0x0065E4E0): StackPopInteger (0x0065E4EB) failing returns -639 (0x0065E4F4) before any mode is asked for.
    #[test]
    fn set_game_mode_0x0065e4e0_fails_the_script_without_an_int() {
        use crate::gui::GameMode;
        use crate::scripting::commands::names::SET_GAME_MODE;
        let mut w = crate::world::World::default();
        assert!(run_one_argument_in(&mut w, SET_GAME_MODE, &[]).0.is_err());
        assert!(
            run_one_argument_in(&mut w, SET_GAME_MODE, &[Value::Float(1.0)])
                .0
                .is_err()
        );
        assert!(
            run_one_argument_in(&mut w, SET_GAME_MODE, &[Value::String("1".into())])
                .0
                .is_err()
        );
        assert_eq!(
            w.game_mode_controller().base_request_mode(),
            crate::gui::GameMode::Explore
        );
        assert!(w.game_mode_controller().requests().is_empty());
        w.tick(1.0);
        assert_eq!(w.game_mode_controller().mode(), GameMode::Explore);
    }

    /// `SetGameMode(mode, 0, 0)` (CALL 0x006414A0 at 0x0065E511): filed unforced, with no data, and nothing switched in the
    /// call; the controller's next update takes it.
    #[test]
    fn set_game_mode_0x0065e4e0_files_the_mode_unforced() {
        use crate::gui::GameMode;
        use crate::scripting::commands::names::SET_GAME_MODE;
        let mut w = crate::world::World::default();
        assert!(
            run_one_argument_in(&mut w, SET_GAME_MODE, &[I(GameMode::Combat as i32)])
                .0
                .is_ok()
        );
        assert_eq!(w.game_mode_controller().mode(), GameMode::Explore);
        assert_eq!(
            (
                w.game_mode_controller().base_request_mode(),
                w.game_mode_controller().base_request_force()
            ),
            (GameMode::Combat, false)
        );
        w.tick(1.0);
        assert_eq!(w.game_mode_controller().mode(), GameMode::Combat);

        let mut w = crate::world::World::default();
        assert!(
            run_one_argument_in(&mut w, SET_GAME_MODE, &[I(GameMode::PartyPicker as i32)])
                .0
                .is_ok()
        );
        assert_eq!(w.game_mode_controller().mode(), GameMode::Explore);
        let request = w.game_mode_controller().requests().front().expect("the request filed");
        assert_eq!((request.mode, request.force), (GameMode::PartyPicker, false));
        assert!(request.data.is_none());
    }

    /// `XOR EAX,EAX` at 0x0065E516: 0, nothing pushed, the cell beneath the mode untouched.
    #[test]
    fn set_game_mode_0x0065e4e0_pops_the_mode_alone() {
        use crate::gui::GameMode;
        use crate::scripting::commands::names::SET_GAME_MODE;
        let (result, stack) = run_one_argument(SET_GAME_MODE, &[I(5), I(GameMode::Combat as i32)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5)]);
    }

    /// `StackPopObject` (CALL 0x00A2F6D0 at 0x00651253) takes the one object off the top; the cell beneath it stays.
    #[test]
    fn play_cutscene_0x00651240_pops_its_one_object_only() {
        let (result, stack) = play_cutscene(&[I(5), Value::Object(7)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5)]);
    }

    /// The popped object is never used (only EAX, the pop's result, is read from 0x00651258): no cutscene, no GUI, nothing
    /// pushed, the interface as it was.
    #[test]
    fn play_cutscene_0x00651240_changes_nothing() {
        use crate::scripting::commands::names::PLAY_CUTSCENE;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let before = format!("{:?}", w.interface());
        assert_eq!(
            crate::test_support::call(&mut w, hero, PLAY_CUTSCENE, &[Value::Object(hero)]),
            []
        );
        assert_eq!(format!("{:?}", w.interface()), before);
    }

    /// A failed pop (EAX 0) gives `NEG`/`SBB`/`AND`/`ADD` at 0x00651258-0x00651261 the value -0x27F (-639), so the script
    /// fails; a pop that succeeds gives 0 and the script goes on.
    #[test]
    fn play_cutscene_0x00651240_fails_the_script_on_an_empty_stack() {
        let (result, _) = play_cutscene(&[]);
        assert!(result.is_err());
        let (result, stack) = play_cutscene(&[Value::Object(7)]);
        assert!(result.is_ok());
        assert_eq!(stack, []);
    }

    /// PlayMovie (0x0065ECB0): the popped name passed as given to ForScript_PlayMovie (CALL 0x006DC680 at 0x0065ED44),
    /// which queues a non-empty name (0x006DC6B3) and files mode 10 unforced (0x006DC6D0), not switched in the call.
    #[test]
    fn play_movie_0x0065ecb0_queues_the_name_and_files_the_movie_mode() {
        use crate::gui::GameMode;
        use crate::scripting::commands::names::PLAY_MOVIE;
        let mut w = crate::world::World::default();
        let before = w.game_mode_controller().mode();
        let (result, _) = run_one_argument_in(&mut w, PLAY_MOVIE, &[Value::Resource("Intro.bik".into())]);
        assert!(result.is_ok());
        assert_eq!(w.interface().movies, ["Intro.bik"]);
        assert_eq!(w.game_mode_controller().mode(), before);
        assert!(w.game_mode_controller().request_waiting());
        assert!(w.interface().movie.active);
        w.tick(1.0);
        assert_eq!(w.game_mode_controller().mode(), GameMode::Movie);
    }

    /// An empty name queues nothing (`JBE` at 0x006DC6B7) but still files mode 10 (0x006DC6D0).
    #[test]
    fn play_movie_0x0065ecb0_files_the_mode_for_an_empty_name() {
        use crate::gui::GameMode;
        use crate::scripting::commands::names::PLAY_MOVIE;
        let mut w = crate::world::World::default();
        let (result, _) = run_one_argument_in(&mut w, PLAY_MOVIE, &[Value::Resource("".into())]);
        assert!(result.is_ok());
        assert!(w.interface().movies.is_empty());
        assert!(w.game_mode_controller().request_waiting());
        w.tick(1.0);
        assert_eq!(w.game_mode_controller().mode(), GameMode::Movie);
    }

    /// `GameModeMovie::QueueMovie` (0x006DC660): each name is appended behind the ones before (push_back, 0x006DC674), exactly
    /// as given, so movies a script queues one after another keep its order.
    #[test]
    fn queue_movie_0x006dc660_appends_each_name_as_given_in_order() {
        use crate::scripting::commands::names::PLAY_MOVIE;
        let mut w = crate::world::World::default();
        for name in ["Intro.bik", "second", "Third.BIK"] {
            let (result, _) = run_one_argument_in(&mut w, PLAY_MOVIE, &[Value::Resource(name.into())]);
            assert!(result.is_ok());
        }
        assert_eq!(w.interface().movies, ["Intro.bik", "second", "Third.BIK"]);
    }

    /// `GameModeMovie::QueueMovie` (0x006DC660): an empty name (length +0x14 of 0, `JBE` at 0x006DC668) is dropped, the list
    /// already queued left as it was, and a later name still goes behind it.
    #[test]
    fn queue_movie_0x006dc660_an_empty_name_leaves_the_list_as_it_was() {
        use crate::scripting::commands::names::PLAY_MOVIE;
        let mut w = crate::world::World::default();
        for name in ["a", "", "b"] {
            let (result, _) = run_one_argument_in(&mut w, PLAY_MOVIE, &[Value::Resource(name.into())]);
            assert!(result.is_ok());
        }
        assert_eq!(w.interface().movies, ["a", "b"]);
    }

    /// `ForScript_PlayMovie` (0x006DC680): each call plays `audio_categories/ducking/OnMovie` once, with no object and no
    /// place (`ForScript_PlaySound(path, 0, 0, 0)`, the CALL at 0x006DC6FD), an empty name's call too; a pop that fails
    /// (0x0065ED02) ends PlayMovie before ForScript_PlayMovie, so no event is played.
    #[test]
    fn play_movie_0x006dc680_plays_the_on_movie_event_once_per_call() {
        use crate::gui::sound::SoundRequest;
        use crate::scripting::commands::names::PLAY_MOVIE;
        let mut w = crate::world::World::default();
        w.forget_told::<crate::gui::sound::SoundRequest>();
        for name in ["Intro.bik", ""] {
            let (result, _) = run_one_argument_in(&mut w, PLAY_MOVIE, &[Value::Resource(name.into())]);
            assert!(result.is_ok());
        }
        assert_eq!(
            w.told::<crate::gui::sound::SoundRequest>(),
            [
                SoundRequest::Engine(crate::audio::ducking::ON_MOVIE),
                SoundRequest::Engine(crate::audio::ducking::ON_MOVIE)
            ]
        );
        let mut w = crate::world::World::default();
        w.forget_told::<crate::gui::sound::SoundRequest>();
        let (result, _) = run_one_argument_in(&mut w, PLAY_MOVIE, &[I(1)]);
        assert!(result.is_err());
        assert!(
            w.told::<crate::gui::sound::SoundRequest>().is_empty(),
            "no event without the call"
        );
    }

    /// `ForScript_PlayMovie` (0x006DC680): the not-finished byte (+0x84) is set (0x006DC713), so the movie mode, once taken, is
    /// not finished until its `Finish` clears the byte.
    #[test]
    fn play_movie_0x006dc680_sets_the_not_finished_byte() {
        use crate::gui::GameMode;
        use crate::scripting::commands::names::PLAY_MOVIE;
        let mut w = crate::world::World::default();
        assert!(!w.interface().movie.active, "fixture: no movie asked for");
        let (result, _) = run_one_argument_in(&mut w, PLAY_MOVIE, &[Value::Resource("Intro.bik".into())]);
        assert!(result.is_ok());
        assert!(w.interface().movie.active);
        w.tick(1.0);
        assert_eq!(w.game_mode_controller().mode(), GameMode::Movie);
        assert!(w.interface().movie.active, "still playing: only Finish clears it");
        w.interface_mut().movie.finish();
        assert!(!w.interface().movie.active);
    }

    /// `ForScript_PlayMovie` (0x006DC680): past the name's queueing (0x006DC6BA) the mode is asked for (0x006DC6D0), then
    /// the event played (0x006DC6FD), then the byte set (0x006DC713), one after the other in the one call: the request
    /// made for a caller with no name of its own (`PlayStartupMovies`, the CALL at 0x006DC835) does all three, queues no
    /// name, and its event goes behind the sounds already asked for.
    #[test]
    fn play_movie_0x006dc680_files_the_mode_then_plays_the_event_then_sets_the_byte() {
        use crate::gui::GameMode;
        use crate::gui::sound::SoundRequest;
        let mut w = crate::world::World::default();
        let earlier = SoundRequest::Stop {
            event: "earlier".into(),
        };
        w.tell(earlier.clone());
        let before = w.game_mode_controller().mode();
        w.play_movie("");
        assert!(w.interface().movies.is_empty());
        assert!(w.game_mode_controller().request_waiting());
        assert_eq!(w.game_mode_controller().mode(), before, "filed, not switched");
        assert_eq!(
            w.told::<crate::gui::sound::SoundRequest>(),
            [earlier, SoundRequest::Engine(crate::audio::ducking::ON_MOVIE)]
        );
        assert!(w.interface().movie.active);
        w.tick(1.0);
        assert_eq!(w.game_mode_controller().mode(), GameMode::Movie);
    }

    /// `ForScript_PlayMovie` (0x006DC680, the `JNZ` at 0x006DC6AD): with the movie mode's no-movies byte set (+0x99, the
    /// constructor's copy of `[DebugOptions] DisableMovies`, 0x006DC62D) nothing is done: no name queued, no mode asked for,
    /// no ducking event, the byte +0x84 left clear.
    #[test]
    fn play_movie_0x006dc680_does_nothing_with_the_no_movies_byte_set() {
        let mut w = crate::world::World::default();
        w.interface_mut().movie.disabled = true;
        w.play_movie("intro.bik");
        assert!(w.interface().movies.is_empty());
        assert!(!w.game_mode_controller().request_waiting());
        assert!(w.told::<crate::gui::sound::SoundRequest>().is_empty());
        assert!(!w.interface().movie.active);
    }

    /// `GameModeMovie::PlayStartupMovies` (0x006DC730): with a list and the no-movies byte clear the list's end is to go to
    /// the start menu (+0x98) and the mode is asked for with no name (the CALL at 0x006DC835); with the byte set, or no
    /// list, nothing, and the answer false (0x006DC861).
    #[test]
    fn play_startup_movies_0x006dc730_asks_for_the_list_unless_the_no_movies_byte_is_set() {
        let list = ["a.bik".to_owned()];
        let mut w = crate::world::World::default();
        assert!(w.play_startup_movies(&list));
        assert!(w.interface().movie.return_to_start_menu);
        assert!(
            w.interface().movies.is_empty(),
            "the list is the host's, no name of its own queued"
        );
        assert!(w.game_mode_controller().request_waiting());
        for (disabled, names) in [(true, &list[..]), (false, &[][..])] {
            let mut w = crate::world::World::default();
            w.interface_mut().movie.disabled = disabled;
            assert!(!w.play_startup_movies(names));
            assert!(!w.interface().movie.return_to_start_menu);
            assert!(!w.game_mode_controller().request_waiting());
        }
    }

    /// `XOR EAX,EAX` at 0x0065ED68: 0, nothing pushed, the cell beneath the name untouched.
    #[test]
    fn play_movie_0x0065ecb0_pops_the_name_alone() {
        use crate::scripting::commands::names::PLAY_MOVIE;
        let (result, stack) = run_one_argument(PLAY_MOVIE, &[I(5), Value::Resource("intro".into())]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5)]);
    }

    /// Runs 5 then `cell` then OpenStore then `Retn` in `w`: whether the run succeeded, the stack left and the log.
    fn open_store_run(w: &mut crate::world::World, cell: Value) -> (bool, Vec<Value>, Vec<String>) {
        use crate::scripting::commands::names::OPEN_STORE;
        use crate::scripting::machine::{Machine, Op, Script};
        let ops = vec![
            Op::Const(I(5)),
            Op::Const(cell),
            Op::Action {
                command: OPEN_STORE,
                args: 1,
            },
            Op::Retn,
        ];
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut functions = crate::scripting::delivery::functions(w);
        let ran = machine.run(&script, &mut functions).is_ok();
        let log = functions.game.take_printed();
        (ran, machine.stack().to_vec(), log)
    }

    fn add_object(w: &mut crate::world::World, kind: crate::world::state::object::ObjectType) -> u32 {
        let module = w.module();
        w.add(kind, "o", "o", module, crate::math::Vec3::ZERO)
    }

    /// `ScriptCommand::OPENSTORE` 0x0065A8B0: a store (its virtual +0x50 answers the store) is sent OpenStoreMessage
    /// (`Messages::Send` at 0x0065A945), whose handler (0x007EB9D0) binds it to the `Store` token and asks for the
    /// full-screen `Store` GUI: the store screen opens over that store.
    #[test]
    fn open_store_0x0065a8b0_opens_the_store_screen_over_a_store() {
        let mut w = crate::world::World::default();
        let store = add_object(&mut w, crate::world::state::object::ObjectType::Store);
        let (ran, _, log) = open_store_run(&mut w, Value::Object(store));
        assert!(ran);
        assert_eq!(w.interface().store, Some(store));
        assert_eq!(log, ["gui: store"]);
    }

    /// `Store::HandleMessage_OpenStoreMessage` 0x007EB9D0: the `Store` token is bound to each store sent the message,
    /// unconditionally (`TokenManager::SetObject` at 0x007EBA41 overwrites), so a second store opened replaces the first.
    #[test]
    fn handle_message_open_store_message_0x007eb9d0_a_later_store_rebinds_the_token() {
        let mut w = crate::world::World::default();
        let first = add_object(&mut w, crate::world::state::object::ObjectType::Store);
        let second = add_object(&mut w, crate::world::state::object::ObjectType::Store);
        open_store_run(&mut w, Value::Object(first));
        assert_eq!(w.interface().store, Some(first));
        let (ran, _, log) = open_store_run(&mut w, Value::Object(second));
        assert!(ran);
        assert_eq!(w.interface().store, Some(second));
        assert_eq!(log, ["gui: store"]);
        // The first again: the token follows the last store sent the message.
        open_store_run(&mut w, Value::Object(first));
        assert_eq!(w.interface().store, Some(first));
    }

    /// 0x007EB9D0 asks for the full-screen `Store` GUI at every message (`SetFullScreenGUIMessage("Store")` sent at
    /// 0x007EBA9F, no test before it): opening the store already bound asks again, still over that store.
    #[test]
    fn handle_message_open_store_message_0x007eb9d0_asks_for_the_screen_each_time() {
        let mut w = crate::world::World::default();
        let store = add_object(&mut w, crate::world::state::object::ObjectType::Store);
        for _ in 0..2 {
            let (ran, _, log) = open_store_run(&mut w, Value::Object(store));
            assert!(ran);
            assert_eq!(w.interface().store, Some(store));
            assert_eq!(log, ["gui: store"]);
        }
    }

    /// An object that is no store (the virtual +0x50 answers null, `JZ` at 0x0065A921) is sent nothing: the screen is not
    /// opened, and a store opened before is kept.
    #[test]
    fn open_store_0x0065a8b0_an_object_that_is_no_store_opens_nothing() {
        let mut w = crate::world::World::default();
        let store = add_object(&mut w, crate::world::state::object::ObjectType::Store);
        let hero = w.hero();
        let chest = add_object(&mut w, crate::world::state::object::ObjectType::Placeable);
        for o in [hero, chest] {
            let (ran, _, log) = open_store_run(&mut w, Value::Object(o));
            assert!(ran, "{o:#x} does not fail the command");
            assert_eq!(w.interface().store, None, "{o:#x}");
            assert!(log.is_empty());
        }
        open_store_run(&mut w, Value::Object(store));
        open_store_run(&mut w, Value::Object(chest));
        assert_eq!(w.interface().store, Some(store));
    }

    /// An id with no object (`GetObjectById` null, `JZ` at 0x0065A912): OBJECT_INVALID, an id never made and a destroyed
    /// store open nothing, and the command succeeds.
    #[test]
    fn open_store_0x0065a8b0_an_id_with_no_object_opens_nothing() {
        let mut w = crate::world::World::default();
        let gone = add_object(&mut w, crate::world::state::object::ObjectType::Store);
        w.destroy(gone);
        for o in [crate::scripting::value::OBJECT_INVALID, 0x7FFF_0000, gone] {
            let (ran, _, _) = open_store_run(&mut w, Value::Object(o));
            assert!(ran, "{o:#x}");
            assert_eq!(w.interface().store, None, "{o:#x}");
        }
    }

    /// A cell that is no object (`StackPopObject` fails, `JNZ` at 0x0065A8E6 not taken) fails the command, -639
    /// (0x0065A8E8), before anything is looked up: nothing opens.
    #[test]
    fn open_store_0x0065a8b0_a_cell_that_is_no_object_fails() {
        let mut w = crate::world::World::default();
        for cell in [I(1), Value::Float(1.0), Value::String("store".into())] {
            let (ran, _, _) = open_store_run(&mut w, cell);
            assert!(!ran);
            assert_eq!(w.interface().store, None);
        }
    }

    /// OpenStore answers 0 (`XOR EAX,EAX` at 0x0065A95E) on every path past the pop and pushes nothing: the 5 under its
    /// argument is all that is left, whether the object was a store or not.
    #[test]
    fn open_store_0x0065a8b0_pops_its_object_and_pushes_nothing() {
        let mut w = crate::world::World::default();
        let store = add_object(&mut w, crate::world::state::object::ObjectType::Store);
        let hero = w.hero();
        for o in [store, hero, crate::scripting::value::OBJECT_INVALID] {
            let (ran, stack, _) = open_store_run(&mut w, Value::Object(o));
            assert!(ran, "{o:#x}");
            assert_eq!(stack, [I(5)], "{o:#x}");
        }
    }

    /// A hint host: tables 205, 206 and 272, each with rows 1 to 4 whose StrRef (by its column hash alone) is given here;
    /// row 5 of 205 and of 206 has a StrRef of 0 and row 6 of -1.
    struct Hints;

    impl crate::world::game::Data for Hints {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_int_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<i32> {
            if column_hash != crate::gui::script_commands::STRREF_HASH as i32 {
                return None;
            }
            match (table, row) {
                (205 | 206, 5) => Some(0),
                (205 | 206, 6) => Some(-1),
                (205 | 206 | 272, 1..=4) => Some(table * 100 + row),
                _ => None,
            }
        }
    }

    /// Runs SetDeathHint with `cells` (the first on top) and the [`Hints`] host, or none: whether it ran and the stack left.
    fn set_death_hint_with(w: &mut crate::world::World, cells: &[Value], host: bool) -> (bool, Vec<Value>) {
        use crate::scripting::commands::names::SET_DEATH_HINT;
        use crate::scripting::machine::{Machine, Op, Script};
        let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: SET_DEATH_HINT,
            args: cells.len() as u8,
        });
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut f = crate::scripting::delivery::functions(w);
        if host {
            f.game.tables = Some(&Hints);
        }
        let ran = machine.run(&script, &mut f).is_ok();
        (ran, machine.stack().to_vec())
    }

    /// `ScriptCommand::SETDEATHHINT` 0x00660DC0: the hint is the StrRef (hash 0x406341BE, 0x00660E7A) of the row in the
    /// table, read by the table's int getter (0x00660E82).
    #[test]
    fn set_death_hint_0x00660dc0_reads_the_rows_strref_by_its_hash() {
        assert_eq!(crate::gui::script_commands::set_death_hint(&Hints, 272, 3), Some(27203));
        assert_eq!(crate::gui::script_commands::set_death_hint(&Hints, 205, 1), Some(20501));
    }

    /// One argument: the table stays 205, deathhints (0x00660E1D), the second pop skipped (`JL` at 0x00660E25).
    #[test]
    fn set_death_hint_0x00660dc0_takes_table_205_with_one_argument() {
        let mut w = crate::world::World::default();
        let (ran, _) = set_death_hint_with(&mut w, &[I(2)], true);
        assert!(ran);
        assert_eq!(w.interface().death_hint, Some(20502));
    }

    /// Two arguments: the second is popped (0x00660E32) and is the table.
    #[test]
    fn set_death_hint_0x00660dc0_takes_the_second_argument_as_the_table() {
        let mut w = crate::world::World::default();
        let (ran, _) = set_death_hint_with(&mut w, &[I(2), I(272)], true);
        assert!(ran);
        assert_eq!(w.interface().death_hint, Some(27202));
    }

    /// The StrRef read is made a LocString as it is (0x00660E88-0x00660E91): 0 and a negative one are set too.
    #[test]
    fn set_death_hint_0x00660dc0_sets_a_strref_of_0_or_below() {
        let mut w = crate::world::World::default();
        set_death_hint_with(&mut w, &[I(1)], true);
        set_death_hint_with(&mut w, &[I(5)], true);
        assert_eq!(w.interface().death_hint, Some(0));
        set_death_hint_with(&mut w, &[I(6)], true);
        assert_eq!(w.interface().death_hint, Some(u32::MAX));
    }

    /// A row the table has not: the getter answers false (`JZ` at 0x00660E86) and the earlier hint stays.
    #[test]
    fn set_death_hint_0x00660dc0_keeps_the_hint_for_a_row_not_found() {
        let mut w = crate::world::World::default();
        set_death_hint_with(&mut w, &[I(3)], true);
        let (ran, _) = set_death_hint_with(&mut w, &[I(99)], true);
        assert!(ran);
        assert_eq!(w.interface().death_hint, Some(20503));
    }

    /// A table the install has not: `FindTable` answers null (`JZ` at 0x00660E6A) and the earlier hint stays; so too with no
    /// tables at all.
    #[test]
    fn set_death_hint_0x00660dc0_keeps_the_hint_for_a_table_not_found() {
        let mut w = crate::world::World::default();
        set_death_hint_with(&mut w, &[I(3), I(272)], true);
        let (ran, _) = set_death_hint_with(&mut w, &[I(3), I(17)], true);
        assert!(ran);
        assert_eq!(w.interface().death_hint, Some(27203));
        let (ran, _) = set_death_hint_with(&mut w, &[I(1)], false);
        assert!(ran);
        assert_eq!(w.interface().death_hint, Some(27203));
    }

    /// After the death screen's close (`GUIDeath::Close` 0x0072E250 empties the hint), a row not found keeps that empty
    /// hint, not the one from before the close; a row found sets its own.
    #[test]
    fn set_death_hint_0x00660dc0_after_gui_death_close_0x0072e250_keeps_the_emptied_hint() {
        let mut w = crate::world::World::default();
        set_death_hint_with(&mut w, &[I(3)], true);
        crate::game_modes::screens::gui_death_close(w.interface_mut());
        let (ran, _) = set_death_hint_with(&mut w, &[I(99)], true);
        assert!(ran);
        assert_eq!(w.interface().death_hint, None);
        set_death_hint_with(&mut w, &[I(2)], true);
        assert_eq!(w.interface().death_hint, Some(20502));
    }

    /// The command pushes nothing (0x00660EC1); a failed pop of either int fails it (-639, 0x00660E00): with nothing to pop,
    /// or a table that is not an int.
    #[test]
    fn set_death_hint_0x00660dc0_pushes_nothing_and_fails_a_failed_pop() {
        let mut w = crate::world::World::default();
        let (ran, stack) = set_death_hint_with(&mut w, &[I(1), I(205)], true);
        assert!(ran);
        assert!(stack.is_empty());
        let (ran, _) = set_death_hint_with(&mut w, &[I(1), st("x")], true);
        assert!(!ran);
        assert_eq!(w.interface().death_hint, Some(20501));
        let (ran, _) = set_death_hint_with(&mut w, &[st("x")], true);
        assert!(!ran);
    }

    /// Runs SetLoadHint with `cells` (the first on top) and the [`Hints`] host, or none: whether it ran and the stack left.
    fn set_load_hint_with(w: &mut crate::world::World, cells: &[Value], host: bool) -> (bool, Vec<Value>) {
        use crate::scripting::commands::names::SET_LOAD_HINT;
        use crate::scripting::machine::{Machine, Op, Script};
        let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: SET_LOAD_HINT,
            args: cells.len() as u8,
        });
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut f = crate::scripting::delivery::functions(w);
        if host {
            f.game.tables = Some(&Hints);
        }
        let ran = machine.run(&script, &mut f).is_ok();
        (ran, machine.stack().to_vec())
    }

    /// `ScriptCommand::SETLOADHINT` 0x00660EE0: the hint is the StrRef (hash 0x406341BE, 0x00660F9A) of the row in the
    /// table, read by the table's int getter (0x00660FA2), and set through the command.
    #[test]
    fn set_load_hint_0x00660ee0_reads_the_rows_strref_by_its_hash() {
        assert_eq!(crate::gui::script_commands::set_load_hint(&Hints, 272, 3), Some(27203));
        assert_eq!(crate::gui::script_commands::set_load_hint(&Hints, 206, 1), Some(20601));
        let mut w = crate::world::World::default();
        let (ran, _) = set_load_hint_with(&mut w, &[I(2), I(272)], true);
        assert!(ran);
        assert_eq!(w.interface().load_hint, Some(27202));
    }

    /// One argument: the table stays 206, loadhints (0x00660F3D), the second pop skipped (`JL` at 0x00660F45).
    #[test]
    fn set_load_hint_0x00660ee0_takes_table_206_with_one_argument() {
        let mut w = crate::world::World::default();
        let (ran, _) = set_load_hint_with(&mut w, &[I(2)], true);
        assert!(ran);
        assert_eq!(w.interface().load_hint, Some(20602));
    }

    /// The StrRef read is made a LocString as it is (0x00660FA8-0x00660FB1): 0 and a negative one are set too.
    #[test]
    fn set_load_hint_0x00660ee0_sets_a_strref_of_0_or_below() {
        let mut w = crate::world::World::default();
        set_load_hint_with(&mut w, &[I(1)], true);
        set_load_hint_with(&mut w, &[I(5)], true);
        assert_eq!(w.interface().load_hint, Some(0));
        set_load_hint_with(&mut w, &[I(6)], true);
        assert_eq!(w.interface().load_hint, Some(u32::MAX));
    }

    /// A row the table has not (`JZ` at 0x00660FA6) or a table the install has not (`JZ` at 0x00660F8A), or no tables at
    /// all: the command succeeds and the earlier hint stays.
    #[test]
    fn set_load_hint_0x00660ee0_keeps_the_hint_for_a_row_or_table_not_found() {
        let mut w = crate::world::World::default();
        set_load_hint_with(&mut w, &[I(3)], true);
        let (ran, _) = set_load_hint_with(&mut w, &[I(99)], true);
        assert!(ran);
        assert_eq!(w.interface().load_hint, Some(20603));
        let (ran, _) = set_load_hint_with(&mut w, &[I(3), I(17)], true);
        assert!(ran);
        assert_eq!(w.interface().load_hint, Some(20603));
        let (ran, _) = set_load_hint_with(&mut w, &[I(1)], false);
        assert!(ran);
        assert_eq!(w.interface().load_hint, Some(20603));
    }

    /// Each found row replaces the hint whole: the last found is kept, and the death hint's command leaves it.
    #[test]
    fn set_load_hint_0x00660ee0_the_last_found_row_wins() {
        let mut w = crate::world::World::default();
        set_load_hint_with(&mut w, &[I(3)], true);
        set_load_hint_with(&mut w, &[I(4), I(272)], true);
        assert_eq!(w.interface().load_hint, Some(27204));
        set_death_hint_with(&mut w, &[I(1)], true);
        assert_eq!(w.interface().load_hint, Some(27204));
        set_load_hint_with(&mut w, &[I(1)], true);
        assert_eq!(w.interface().load_hint, Some(20601));
    }

    /// The command pushes nothing (0x00660FD7); a failed pop of either int fails it (-639, 0x00660F20) and sets nothing.
    #[test]
    fn set_load_hint_0x00660ee0_pushes_nothing_and_fails_a_failed_pop() {
        let mut w = crate::world::World::default();
        let (ran, stack) = set_load_hint_with(&mut w, &[I(1), I(206)], true);
        assert!(ran);
        assert!(stack.is_empty());
        let (ran, _) = set_load_hint_with(&mut w, &[I(2), st("x")], true);
        assert!(!ran);
        assert_eq!(w.interface().load_hint, Some(20601));
        let (ran, _) = set_load_hint_with(&mut w, &[st("x")], true);
        assert!(!ran);
        assert_eq!(w.interface().load_hint, Some(20601));
    }
}
