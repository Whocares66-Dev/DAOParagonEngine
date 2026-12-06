//! The tutorials (issue #162): the control the module keeps at +0x498 (lib-agent-2's reading of the exe, DAOLib dev/PLOTS.md).
//!
//! - `SetPlotFlag`'s tail (0x0076014A, `plots.rs`), taken only when the new value differs from the old (the compare at 0x0075FC78
//!   inside the non-zero test; #183: a flag set again adds nothing): a flag set TRUE of a plot whose entry type's `IsTutorial` (plottypes, 13 and
//!   15) is set, with the client option `ShowTutorials` on, calls `AddTutorial` (0x00693F10): the title is the plot's PlotName
//!   (13008), the text that flag's PlotFlagJournal (13004), the codex resref the plot's, and PlotAllowPausing (13023) decides the
//!   pause. Then, whether or not the option is on, flag + 1 is set TRUE if the plot has it: each flag is a page, and setting the
//!   first adds them all.
//! - An entry goes before the first one with another codex resref, else at the end; there is no dedupe (`AddTutorial` loops over
//!   the list, comparing each entry's codex resref to the new one's with `0x004C0E50`, the inverse of the equality test `0x004C0DE0`,
//!   and on the first true inserts at that index, `0x006CE860`, else appends, `0x006F1340`; the compare's return convention is \[I\],
//!   as `0x00414170` was not read). The order after the add (PLOTS.md, "After the add"): the list's change notice and the open of
//!   scene 0x1E (the popup layer; the call's identity is \[I\]) come first, then the pause test: the plot's AllowPausing (its field
//!   read, `0x0075F350`, is \[I\]) and the game mode (`0x005D5E70`) 0 or 1.
//! - `ConsumeTutorial` (0x00693630): 0 removes the head, 1 clears all; once the list is empty the game is unpaused if the control
//!   paused it. Nothing is marked seen and no codex entry is made.
//! - `Tutorials.Enabled`, the control's +0x74 (`SetEnabled` 0x00692E60): 1 on entering explore (0x0070E820) or combat, 0 on leaving
//!   explore (`GameModeExplore` slot 8, `0x00711480`: nothing when the mode left for is 3; when it is 9, nothing only if a controller
//!   call, `(*(*(*(app+0x114)+0x58)+0x24))->vtable[0x34]`, answers 3, what that means \[I\]; else 0), on leaving the GUI mode
//!   (0x007188C0) and on the Escape menu's show (`GUIMainMenu::OnShow` 0x0072E130, `World::gui_main_menu_on_show`, in any
//!   mode: the menu is a full-screen screen, so it is up in the GUI mode, whose enter keeps the flag). A full-screen screen is the GUI mode
//!   (`World::ask_gui_mode` / `leave_gui_mode`, #202), and the first stacked switch under it leaves that mode (#200: the
//!   world map's travel into the load turns the box off, so it is not over the conversation the new area starts; it comes
//!   back in explore, as in the game, until Close).
//!
//! The host shows `entries` in its popup, calls `consume`, and puts the game's pause where `paused` says.

use crate::gui::GameMode;
use crate::gui::views::Invoke;
use crate::scripting::commands::Functions;
use crate::world::World;

impl Functions<'_> {
    /// `TutorialControl::SendEvent(kind, event)` (0x00693290) on the module's control. Past its gates
    /// ([`TutorialControl::send_event`]) it asks for the controlled creature (0x005D5CC0) and sends nothing where there is
    /// none (0x006932F8). Else the event, made with no creator and no target (`CScriptEvent::CScriptEvent` 0x0069BAC0) and
    /// the mode as its int 0, is delivered at once on that creature to the script named `genev_tutorial`
    /// (`CCObject::DeliverEventScript` 0x006985F0, which gives it the creature as its target): the script has run, on the
    /// creature as its OBJECT_SELF, before the call returns. Whether it was delivered.
    pub fn send_training_event(&mut self, kind: i32, event: Option<u64>) -> bool {
        let mode = self.game.world.interface().training_mode;
        let Some(mode) = self.game.world.interface().tutorials.send_event(mode, kind, event) else {
            return false;
        };
        let controlled = crate::game::party::selection::controlled(self.game.world.party_state());
        if self.game.world.get(controlled).is_none() {
            return false;
        }
        let mut posted = crate::scripting::events::EventData::new(kind);
        posted.data.set_ints(vec![mode]);
        if let Err(error) = self.deliver(controlled, posted, TUTORIAL_EVENT_SCRIPT) {
            self.game.print(format!("training event {kind}: {error}"));
        }
        true
    }

    /// `CClientExoApp::SetPaused(paused, byPlayer = 1)` (0x005D6740), the one call that passes byPlayer
    /// (`UserTogglePauseMessage`, 0x006403C7): as [`crate::world::World::set_paused`], except that in a training mode whose step
    /// waits for `EVENT_TYPE_TRAINING_UNPAUSE` (1069, 0x42D; the test at 0x005D6780 asks only the type and the argument)
    /// the unpause is let through after `SendEvent(1069, 0)` (0x005D67CF), whatever that sent: its script has run before
    /// the game goes on.
    pub fn user_set_paused(&mut self, paused: bool) -> bool {
        if self.game.world.paused() == paused {
            return true;
        }
        if !paused && self.game.world.interface().training_mode != 0 {
            let waits = self
                .game
                .world
                .interface()
                .tutorials
                .waiting
                .is_some_and(|w| w.kind == crate::world::TRAINING_UNPAUSE);
            if !waits {
                refresh_popup(self.game.world); // RefreshPopup, called at 0x005D68F1
                return false;
            }
            self.send_training_event(crate::world::TRAINING_UNPAUSE, None);
        }
        self.game.world.apply_paused(paused);
        true
    }
}

/// A tutorial page waiting to be shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tutorial {
    /// The plot's name, a talk-table string (u32::MAX for none).
    pub title: u32,
    /// The flag's journal text, a talk-table string (u32::MAX for none).
    pub text: u32,
    /// The plot's resref: the codex entry the tutorial belongs to.
    pub codex: String,
    pub allow_pausing: bool,
}

/// What `ConsumeTutorial` takes: 0 the head, 1 all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Consume {
    Head,
    All,
}

impl Consume {
    /// The engine's argument: 0 the head, anything else all.
    pub fn of(mode: i32) -> Self {
        if mode == 0 { Self::Head } else { Self::All }
    }
}

#[derive(Clone, Debug)]
pub struct TutorialControl {
    /// The pages waiting, the head first.
    pub entries: Vec<Tutorial>,
    /// `Tutorials.Enabled` (+0x74).
    pub enabled: bool,
    /// Whether this control has paused the game: the host's pause follows it.
    pub paused: bool,
    /// The client option `ShowTutorials` (on at first; the host sets it from its options).
    pub show: bool,
    /// The training step the control waits on (the attribute at +0x8C, `Tutorials.TrainingStep`; 0 for none), the event type it
    /// waits for (+0x9C) and the one event (+0xA0, by identity; None for any) that counts. 0 from the constructor (0x006939E0:
    /// the attribute from a 0 at 0x00693A80/0x00693A84, then 0x00693A97, 0x00693A9D); the training mode beside them (+0x88, 0
    /// at 0x00693A7A) is `Interface::training_mode`. The
    /// script command BeginTrainingStep stores them (`ForScript_BeginTrainingStep` 0x00693190: +0x9C at 0x00693198, +0xA0 at
    /// 0x006931A7, the step through the attribute's setter at 0x006931B8), and the copy (0x00693D10) carries them.
    pub waiting: Option<Waiting>,
}

/// What `TutorialControl::SendEvent` waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Waiting {
    pub step: i32,
    pub kind: i32,
    pub event: Option<u64>,
}

/// The script `SendEvent` runs on the controlled creature.
pub const TUTORIAL_EVENT_SCRIPT: &str = "genev_tutorial";

/// The movie of scene 0x1E, the popup layer, the scene `RefreshPopup` calls into (the id pushed at 0x00693246).
pub const POPUP_LAYER_MOVIE: &str = "popuplayer";

/// The object and the method `RefreshPopup` calls in that movie: `PopupLayer.RefreshTrainingTutorial` (the string at
/// 0x00B0E8B0, pushed at 0x00693221).
pub const REFRESH_TRAINING_TUTORIAL: (&str, &str) = ("PopupLayer", "RefreshTrainingTutorial");

/// `TutorialControl::RefreshPopup` (0x006931E0): with a GUI system (`[ClientExoApp+0x158]`, tested at 0x0069320F), the
/// popup layer's movie (scene 0x1E) is told to run `PopupLayer.RefreshTrainingTutorial` with the empty string as its one
/// argument (0x00ADEF14; the system's slot +0x58, called at 0x0069324F): the [`Invoke`] told to the host, which hands it
/// to the movie; where no interface plays the movies nothing reads it.
pub fn refresh_popup(world: &mut World) {
    let (object, method) = REFRESH_TRAINING_TUTORIAL;
    world.tell(Invoke {
        argument: Some(String::new()),
        ..Invoke::new(POPUP_LAYER_MOVIE, object, method)
    });
}

impl Default for TutorialControl {
    /// `TutorialControl::TutorialControl` (0x006939E0, made by `CCModule::CCModule` 0x00604410): the list empty (+0x58, from an
    /// empty vector, 0x00693A3A), `Enabled` off (+0x74, from a byte of 0, 0x00693A60), the pause not the control's (+0x84,
    /// 0x00693A74), no training step (the attribute +0x8C made from a 0, 0x00693A80/0x00693A84) and no event waited for
    /// (+0x9C and +0xA0, 0x00693A97/0x00693A9D). The training mode (+0x88, 0 at 0x00693A7A) is `Interface::training_mode`,
    /// 0 from the interface's own default. Its token is `Tutorials` (`TokenManager::SetObject`, 0x00693BF0), with the
    /// members `TutorialList`, `Enabled` and `TrainingStep` (panels/tutorials.rs `get`). `show` is the client option, not the
    /// control's. Left as the C++ object's own: the base constructor and the four vtables (0x00693A0D..0x00693A33), the
    /// names' hashes (`Crc32Wide`; the tree matches the names) and the exception frame.
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            enabled: false,
            paused: false,
            show: true,
            waiting: None,
        }
    }
}

impl World {
    /// `TutorialControl::ConsumeTutorial` (the handler 0x00693630) in the game mode of now: the list consumed
    /// ([`TutorialControl::consume_in`]) and, where that empties a list this control had paused the game for in explore or
    /// combat, the game unpaused (`SetPaused(0, 0)` at 0x006936FA, [`World::set_paused`], refused in a training mode as every unpause is).
    pub fn consume_tutorial(&mut self, what: Consume) {
        let mode = self.game_mode_controller().mode();
        if self.interface_mut().tutorials.consume_in(what, mode) {
            self.set_paused(false);
        }
    }

    /// `GUI::GUIMainMenu::OnShow` (0x0072E130), the Escape menu's show, its part in the world: the module's tutorial control
    /// (+0x498) has `Tutorials.Enabled` turned off (`SetEnabled(0)`, 0x0072E169), whatever the game mode. With no module
    /// (`GetModule` 0x005D4FC0 null, the jump at 0x0072E140) the flag is left as it was. The control's own null test
    /// (0x0072E14D) is left: the control here is a value of the world's interface, always there. The host's: the HUD's hide
    /// (the menu's +0xB8, slot +0x74, 0x0072E179), done with or without a module, and the scene's own show
    /// (`GUIScene::OnShow`, 0x0072E17E).
    pub fn gui_main_menu_on_show(&mut self) {
        if self.get(self.module()).is_some() {
            self.interface_mut().tutorials.enabled = false;
        }
    }
}

/// Part of `TutorialControl::SendEvent`: `TutorialControl::SendEvent(kind, 0)` (0x00693290) where the caller has no script machine to run `genev_tutorial` in at
/// once (`CCParty::SetSelection`, 0x00636B73-0x00636B8C): past the same gates ([`TutorialControl::send_event`]) and with a
/// controlled creature to be its object, the event (the mode its int 0) is run on that creature with `genev_tutorial`
/// for its script, inside the call (`CCObject::DeliverEventScript` 0x006985F0 with L"genev_tutorial", the last call of
/// 0x00693290), paused or not ([`World::deliver_now`]).
pub fn queue_training_event(world: &mut World, kind: i32) {
    let training_mode = world.interface().training_mode;
    let Some(mode) = world.interface().tutorials.send_event(training_mode, kind, None) else {
        return;
    };
    let controlled = crate::game::party::selection::controlled(world.party_state());
    if world.get(controlled).is_none() {
        return;
    }
    let mut event = crate::scripting::events::EventData::new(kind);
    event.target = controlled;
    event.data.set_ints(vec![mode]);
    world.deliver_now(controlled, event, Some(TUTORIAL_EVENT_SCRIPT.to_string()));
}

impl TutorialControl {
    /// `Tutorials.TrainingStep`, the attribute at +0x8C the constructor (0x006939E0) makes from 0 (0x00693A80) and files in
    /// the token (0x00693B95): the step `BeginTrainingStep` stores, 0 while none is waited on.
    pub fn training_step(&self) -> i32 {
        self.waiting.map_or(0, |w| w.step)
    }

    /// The gates of `TutorialControl::SendEvent` (0x00693290; DAOLib dev/PLOTS.md, "Training mode"): the argument is 0
    /// (None) or the one event waited for (+0xA0; 0x006932BE, 0x006932C6), a training mode is set (`mode`, the control's
    /// +0x88, not the step; 0x006932D3) and the event is the type waited for (+0x9C; 0x006932E3). The answer is the mode,
    /// the event's int; none where nothing is to be sent. The delivery is [`Functions::send_training_event`].
    pub fn send_event(&self, mode: i32, kind: i32, event: Option<u64>) -> Option<i32> {
        let w = self.waiting.filter(|w| mode != 0 && w.kind == kind)?;
        (event.is_none() || event == w.event).then_some(mode)
    }

    /// `AddTutorial` (`0x00693F10`): the entry goes before the first with another codex resref (`0x006CE860`), else last
    /// (`0x006F1340`); then the change notice and the popup's open (the host shows `entries` while `enabled`), and only then
    /// the pause test: the entry allows it and `mode` is explore or combat. The answer is whether it pauses the game
    /// (`SetPaused(1, 0)` after +0x84 is set, at 0x006940EC), which the world's caller makes ([`World::set_paused`]).
    pub fn add_tutorial(&mut self, entry: Tutorial, mode: GameMode) -> bool {
        let allows = entry.allow_pausing;
        let at = self
            .entries
            .iter()
            .position(|e| e.codex != entry.codex)
            .unwrap_or(self.entries.len());
        self.entries.insert(at, entry);
        // The notice and the popup's open come here, in the host's drawing of `entries`; then the pause test.
        let pauses = allows && mode.is_explore_or_combat();
        if pauses {
            self.paused = true;
        }
        pauses
    }

    /// `ConsumeTutorial` in a game mode that is not explore or combat: see [`Self::consume_in`].
    pub fn consume(&mut self, what: Consume) {
        self.consume_in(what, GameMode::Explore);
    }

    /// `ConsumeTutorial` (the handler 0x00693630): the head is taken off and deleted, and with `All` this repeats until the list is
    /// empty. Each time the list is then empty and this control has paused the game, the flag is cleared and, in game mode 0 or
    /// 1 (explore or combat), the game is unpaused (`SetPaused(0)`): the answer is whether that happened, which the host does.
    /// In any other mode the flag is cleared and the game stays paused.
    pub fn consume_in(&mut self, what: Consume, mode: GameMode) -> bool {
        let mut unpause = false;
        loop {
            if self.entries.is_empty() {
                break;
            }
            self.entries.remove(0);
            if self.entries.is_empty() && self.paused {
                self.paused = false;
                unpause |= mode.is_explore_or_combat();
            }
            if what == Consume::Head {
                break;
            }
        }
        unpause
    }

    /// `Tutorials.Enabled` as a switch of game mode moves it. The controller call that leaving explore into loading asks
    /// (`0x00711480`) is taken as answering 3 (so nothing changes); the world's switch gives the loading mode's load kind
    /// ([`Self::mode_changed_by`]).
    pub fn mode_changed(&mut self, old: GameMode, new: GameMode) {
        self.mode_changed_by(old, new, 3);
    }

    /// `Tutorials.Enabled` as a switch of game mode moves it, `answer` the controller call's answer when leaving explore for
    /// loading (`0x00711480`): into the GUI mode (3) nothing is done; into loading (9) nothing only if it answers 3, else off.
    /// Leaving combat is the same leave: `GameModeCombat::Leave` (0x0076E630) runs explore's (the CALL at 0x0076E69C).
    pub fn mode_changed_by(&mut self, old: GameMode, new: GameMode, answer: i32) {
        if old == new {
            return;
        }
        if new.is_explore_or_combat() {
            self.enabled = true;
        } else if (old.is_explore_or_combat() && new != GameMode::Gui && (new != GameMode::Loading || answer != 3))
            || old == GameMode::Gui
        {
            // Leaving explore or combat (not into the GUI mode; into loading only unless the call answers 3), leaving the GUI
            // mode (0x007188C0). `SetEnabled`'s only other caller is the Escape menu's show ([`World::gui_main_menu_on_show`]).
            self.enabled = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::World;
    use crate::world::plots::plot::{PlotData, PlotFlagData};

    /// plottypes (worksheet 108): rows 13 and 15 are tutorials.
    fn tut() -> crate::test_support::Fixture {
        crate::test_support::Fixture::default().tables(
            crate::test_support::TableRows::default()
                .int(108, "IsTutorial", 13, 1)
                .int(108, "IsTutorial", 15, 1)
                .int(108, "IsTutorial", crate::test_support::ANY, 0),
        )
    }

    /// The plots "tut" (type 13, pausing), "calm" (a tutorial plot, type 15, whose PlotAllowPausing (13023) is 0) and
    /// "quest" (type 1).
    fn tut_plots() -> crate::test_support::Plots {
        let flag = |id: i32| PlotFlagData {
            id,
            name: format!("F{id}"),
            journal: 100 + id as u32,
            ..PlotFlagData::default()
        };
        crate::test_support::Plots::default()
            .plot(PlotData {
                resref: "tut".into(),
                guid: "AA".into(),
                name: 7,
                entry_type: 13,
                allow_pausing: true,
                flags: vec![flag(0), flag(1), flag(2), flag(4)],
                ..PlotData::default()
            })
            .plot(PlotData {
                resref: "calm".into(),
                guid: "CC".into(),
                name: 8,
                entry_type: 15,
                allow_pausing: false,
                flags: vec![flag(0)],
                ..PlotData::default()
            })
            .plot(PlotData {
                resref: "quest".into(),
                guid: "BB".into(),
                entry_type: 1,
                flags: vec![flag(0), flag(1)],
                ..PlotData::default()
            })
    }

    /// The flag set TRUE as a script sets it, the tutorial plots entered on the world's first set.
    fn set(world: &mut World, plot: &str, flag: i32) {
        if world.plots().manager.plot("tut").is_none() {
            tut_plots().enter(world);
        }
        let data = tut();
        let mut f = crate::scripting::delivery::functions(world);
        f.game.tables = Some(&data);
        f.set_plot_flag(plot, flag, true, 0, false);
    }

    #[test]
    fn a_tutorial_flag_adds_its_page_and_the_following_pages() {
        let mut world = World::default();
        set(&mut world, "tut", 0);
        let list = &world.interface().tutorials;
        let pages: Vec<_> = list
            .entries
            .iter()
            .map(|e| (e.title, e.text, e.codex.as_str()))
            .collect();
        // Flag 0, 1 and 2 are pages (3 is not a flag of the plot: the chain stops).
        assert_eq!(pages, [(7, 100, "tut"), (7, 101, "tut"), (7, 102, "tut")]);
        assert!(list.paused);
        assert!(world.plots().manager.stored_flag("AA", 2));
        assert!(!world.plots().manager.stored_flag("AA", 4));
        // A plot of another type adds nothing.
        set(&mut world, "quest", 0);
        assert_eq!(world.interface().tutorials.entries.len(), 3);
    }

    #[test]
    fn a_flag_set_again_adds_nothing() {
        // SetPlotFlag's tail runs only when the new value differs from the old (0x0075FC78, DAOLib dev/PLOTS.md, #183): a
        // second combat's WR_SetPlotFlag of the same tutorial flag queues nothing, though the pages were consumed.
        let mut world = World::default();
        set(&mut world, "tut", 0);
        world.interface_mut().tutorials.consume(Consume::All);
        assert!(!world.interface().tutorials.paused);
        set(&mut world, "tut", 0);
        assert!(world.interface().tutorials.entries.is_empty());
        assert!(!world.interface().tutorials.paused);
        // The flag read back as set.
        assert!(world.plots().manager.stored_flag("AA", 0));
    }

    #[test]
    fn with_show_tutorials_off_nothing_is_added_but_the_later_flags_are_set() {
        let mut world = World::default();
        world.interface_mut().tutorials.show = false;
        set(&mut world, "tut", 0);
        assert!(world.interface().tutorials.entries.is_empty());
        assert!(!world.interface().tutorials.paused);
        assert!((0..=2).all(|flag| world.plots().manager.stored_flag("AA", flag)));
    }

    /// When a tutorial page that allows pausing is added in explore or combat, the game shall be paused at once; when a
    /// consume empties the list the control had paused it for, it shall be unpaused at once. [AddTutorial 0x00693F10:
    /// `SetPaused(1, 0)` at 0x006940EC; ConsumeTutorial 0x00693630: `SetPaused(0, 0)` at 0x006936FA]
    #[test]
    fn a_pausing_tutorial_pauses_the_game_and_its_consume_unpauses_it() {
        let mut world = World::default();
        set(&mut world, "tut", 0);
        assert!(world.paused(), "the page added");
        world.consume_tutorial(Consume::Head);
        assert!(world.paused(), "pages left");
        world.consume_tutorial(Consume::All);
        assert!(!world.paused(), "the list emptied");
    }

    #[test]
    fn a_pause_the_player_lifts_leaves_the_tutorial_no_longer_holding_it() {
        // GameMode::OnPausedChanged (0x006946E0): the game going on clears the control's +0x84, so the popup's later consume
        // does not unpause a game the player has paused again meanwhile.
        let mut world = World::default();
        set(&mut world, "tut", 0);
        world.set_paused(true);
        assert!(world.interface().tutorials.paused, "pausing leaves the flag");
        world.set_paused(false);
        assert!(!world.interface().tutorials.paused);
        world.set_paused(true);
        let lifts = world
            .interface_mut()
            .tutorials
            .consume_in(Consume::All, GameMode::Explore);
        assert!(!lifts, "nothing of the control's to lift");
    }

    #[test]
    fn consuming_the_head_or_all_unpauses_when_empty() {
        let mut world = World::default();
        set(&mut world, "tut", 0);
        let t = &mut world.interface_mut().tutorials;
        t.consume(Consume::Head);
        assert_eq!(t.entries.len(), 2);
        assert!(t.paused);
        t.consume(Consume::All);
        assert!(t.entries.is_empty());
        assert!(!t.paused);
        // Consuming nothing is harmless.
        t.consume(Consume::Head);
    }

    #[test]
    fn an_entry_goes_before_the_first_of_another_codex() {
        let mut t = TutorialControl::default();
        let e = |codex: &str| Tutorial {
            title: 0,
            text: 0,
            codex: codex.into(),
            allow_pausing: false,
        };
        t.add_tutorial(e("a"), GameMode::Explore);
        t.add_tutorial(e("a"), GameMode::Explore);
        t.add_tutorial(e("b"), GameMode::Explore);
        let order: Vec<_> = t.entries.iter().map(|e| e.codex.as_str()).collect();
        assert_eq!(order, ["b", "a", "a"]);
        // Not pausing, and not paused in another mode either.
        t.add_tutorial(
            Tutorial {
                allow_pausing: true,
                ..e("c")
            },
            GameMode::Dialog,
        );
        assert!(!t.paused);
    }

    fn page(title: u32, codex: &str) -> Tutorial {
        Tutorial {
            title,
            text: 0,
            codex: codex.into(),
            allow_pausing: false,
        }
    }

    fn titles(t: &TutorialControl) -> Vec<u32> {
        t.entries.iter().map(|e| e.title).collect()
    }

    #[test]
    fn an_insert_below_the_size_goes_at_that_index_and_moves_the_rest_up() {
        let mut t = TutorialControl {
            entries: vec![page(1, "a"), page(2, "a"), page(3, "b"), page(4, "c")],
            ..TutorialControl::default()
        };
        // The first entry of another codex than "a" is at index 2: the new one goes there.
        t.add_tutorial(page(5, "a"), GameMode::Explore);
        assert_eq!(titles(&t), [1, 2, 5, 3, 4]);
    }

    #[test]
    fn an_add_to_an_empty_list_makes_the_sole_entry() {
        let mut t = TutorialControl::default();
        t.add_tutorial(page(7, "a"), GameMode::Explore);
        assert_eq!(t.entries, [page(7, "a")]);
    }

    #[test]
    fn with_every_entry_of_the_same_codex_the_add_goes_last() {
        let mut t = TutorialControl {
            entries: vec![page(1, "a"), page(2, "a"), page(3, "a")],
            ..TutorialControl::default()
        };
        t.add_tutorial(page(4, "a"), GameMode::Explore);
        assert_eq!(titles(&t), [1, 2, 3, 4]);
    }

    #[test]
    fn each_add_adds_one_entry_and_replaces_none() {
        let mut t = TutorialControl::default();
        t.add_tutorial(page(1, "a"), GameMode::Explore);
        t.add_tutorial(page(1, "a"), GameMode::Explore);
        assert_eq!(t.entries, [page(1, "a"), page(1, "a")]);
        t.add_tutorial(page(1, "b"), GameMode::Explore);
        assert_eq!(t.entries, [page(1, "b"), page(1, "a"), page(1, "a")]);
    }

    #[test]
    fn enabled_follows_the_game_mode() {
        let mut world = World::default();
        let enabled = |w: &World| w.interface().tutorials.enabled;
        assert!(!enabled(&world));
        world.switch_mode_at_once(GameMode::Combat, false);
        assert!(enabled(&world));
        world.switch_mode_at_once(GameMode::Explore, false);
        assert!(enabled(&world));
        // Into the GUI mode: kept; out of it into dialogue: off.
        world.switch_mode_at_once(GameMode::Gui, false);
        assert!(enabled(&world));
        world.switch_mode_at_once(GameMode::Dialog, false);
        assert!(!enabled(&world));
        // The conversation's end (the host's forced request: a conversation takes no other) back to explore: on; leaving
        // it for a cutscene: off.
        world.switch_mode_at_once(GameMode::Explore, true);
        assert!(enabled(&world));
        world.switch_mode_at_once(GameMode::Cutscene, false);
        assert!(!enabled(&world));
        // The cut's end (the host's forced request: a cut takes no other), then the GUI mode, then back to explore: on
        // throughout.
        world.switch_mode_at_once(GameMode::Explore, true);
        world.switch_mode_at_once(GameMode::Gui, false);
        world.switch_mode_at_once(GameMode::Explore, false);
        assert!(enabled(&world));
        // Explore left for the start menu.
        world.switch_mode_at_once(GameMode::Pregame, false);
        assert!(!enabled(&world));
    }

    /// `GUIMainMenu::OnShow` 0x0072E130: the Escape menu's show turns the tutorials off (0x0072E169), in the GUI mode the
    /// full-screen menu is up in, whose enter kept them on.
    #[test]
    fn the_escape_menus_show_turns_the_tutorials_off_in_the_gui_mode() {
        let mut world = World::default();
        world.switch_mode_at_once(GameMode::Combat, false);
        world.switch_mode_at_once(GameMode::Explore, false);
        world.enter_gui_mode(false);
        assert_eq!(world.game_mode_controller().mode(), GameMode::Gui);
        assert!(world.interface().tutorials.enabled);
        world.gui_main_menu_on_show();
        assert!(!world.interface().tutorials.enabled);
    }

    /// `GUIMainMenu::OnShow` 0x0072E130: the off is whatever the mode (no mode test before `SetEnabled(0)`), combat's too.
    #[test]
    fn the_escape_menus_show_turns_the_tutorials_off_in_any_mode() {
        let mut world = World::default();
        world.switch_mode_at_once(GameMode::Combat, false);
        assert!(world.interface().tutorials.enabled);
        world.gui_main_menu_on_show();
        assert!(!world.interface().tutorials.enabled);
        // Already off: stays off.
        world.gui_main_menu_on_show();
        assert!(!world.interface().tutorials.enabled);
    }

    /// `GUIMainMenu::OnShow` 0x0072E130 then the menu's close: the flag stays off while the menu is up, and leaving the GUI
    /// mode (0x007188C0) back to explore turns it on again with explore's enter (0x0070E820).
    #[test]
    fn the_tutorials_come_back_when_the_escape_menu_closes_to_explore() {
        let mut world = World::default();
        world.switch_mode_at_once(GameMode::Combat, false);
        world.switch_mode_at_once(GameMode::Explore, false);
        world.enter_gui_mode(false);
        world.gui_main_menu_on_show();
        // A tutorial added under the menu: kept, not shown, no pause outside explore or combat.
        let current = world.game_mode_controller().mode();
        world.interface_mut().tutorials.add_tutorial(page(1, "a"), current);
        assert!(!world.interface().tutorials.enabled);
        assert!(!world.interface().tutorials.paused);
        assert_eq!(world.interface().tutorials.entries.len(), 1);
        world.leave_gui_mode();
        assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
        assert!(world.interface().tutorials.enabled);
    }

    /// `GUIMainMenu::OnShow` 0x0072E130 with no module (`GetModule` null, the jump at 0x0072E140 past `SetEnabled`): the
    /// tutorials are left as they were.
    #[test]
    fn with_no_module_the_escape_menus_show_leaves_the_tutorials() {
        let mut world = World::default();
        world.switch_mode_at_once(GameMode::Combat, false);
        assert!(world.interface().tutorials.enabled);
        let module = world.module();
        world.destroy(module);
        assert!(world.get(module).is_none());
        world.gui_main_menu_on_show();
        assert!(world.interface().tutorials.enabled);
    }

    /// `GUIMainMenu::OnShow` 0x0072E130 writes only the enabled flag (`SetEnabled` 0x00692E60: the control's +0x74): the
    /// pages, the control's pause and the training step stay, and a second show changes nothing.
    #[test]
    fn the_escape_menus_show_touches_only_the_enabled_flag() {
        let mut world = World::default();
        world.switch_mode_at_once(GameMode::Combat, false);
        let waiting = Some(Waiting {
            step: 2,
            kind: 5,
            event: None,
        });
        {
            let t = &mut world.interface_mut().tutorials;
            t.entries = vec![page(1, "x"), page(2, "y")];
            t.paused = true;
            t.waiting = waiting;
        }
        let show = world.interface().tutorials.show;
        for _ in 0..2 {
            world.gui_main_menu_on_show();
            let t = &world.interface().tutorials;
            assert!(!t.enabled);
            assert_eq!(titles(t), [1, 2]);
            assert!(t.paused);
            assert_eq!(t.waiting, waiting);
            assert_eq!(t.show, show);
        }
        assert_eq!(world.game_mode_controller().mode(), GameMode::Combat);
    }

    /// `GameModeCombat::Leave` (0x0076E630) runs explore's leave (the CALL 0x00711480 at 0x0076E69C) with the mode left for:
    /// combat left for the start menu (8, neither 3 nor 9) turns the tutorials off (`SetEnabled(0)` at 0x0071150B).
    #[test]
    fn combat_left_for_the_start_menu_turns_the_tutorials_off() {
        let mut world = World::default();
        world.switch_mode_at_once(GameMode::Combat, false);
        assert!(world.interface().tutorials.enabled);
        world.switch_mode_at_once(GameMode::Pregame, false);
        assert_eq!(world.game_mode_controller().mode(), GameMode::Pregame);
        assert!(!world.interface().tutorials.enabled);
    }

    /// `GameModeGUI::Leave` (0x007188C0): `SetEnabled(0)` (0x0071898A) whatever the mode left for. Into a conversation or a
    /// load the flag stays off; into explore or combat their enter (0x0070E820) turns it on again.
    #[test]
    fn gui_leave_0x007188c0_turns_the_tutorials_off_but_explore_or_combat_turns_them_on() {
        for (next, force) in [(GameMode::Dialog, false), (GameMode::Loading, true)] {
            let mut world = World::default();
            world.switch_mode_at_once(GameMode::Combat, false);
            world.switch_mode_at_once(GameMode::Explore, false);
            world.enter_gui_mode(false);
            assert!(
                world.interface().tutorials.enabled,
                "the GUI mode's enter keeps the flag"
            );
            world.switch_mode_at_once(next, force);
            assert_eq!(world.game_mode_controller().mode(), next);
            assert!(!world.interface().tutorials.enabled, "{next:?}");
        }
        for base in [GameMode::Explore, GameMode::Combat] {
            let mut world = World::default();
            world.switch_mode_at_once(GameMode::Combat, false);
            world.switch_mode_at_once(base, false);
            world.enter_gui_mode(false);
            world.gui_main_menu_on_show();
            assert!(!world.interface().tutorials.enabled);
            world.leave_gui_mode();
            assert_eq!(world.game_mode_controller().mode(), base);
            assert!(world.interface().tutorials.enabled, "{base:?}");
        }
    }

    /// `GameModeGUI::Leave` (0x007188C0, 0x007189A4): the game is unpaused (`SetPaused(0, 0)` at 0x007189B3) only where it
    /// was not already paused at the mode's enter (+0x94); entered paused, the leave leaves the pause.
    #[test]
    fn gui_leave_0x007188c0_unpauses_only_what_its_enter_paused() {
        let mut world = World::default();
        world.switch_mode_at_once(GameMode::Explore, false);
        world.enter_gui_mode(false);
        assert!(world.leave_gui_mode(), "entered unpaused: the leave unpauses");
        world.enter_gui_mode(true);
        assert!(!world.leave_gui_mode(), "entered paused: the pause stays");
        assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    }

    /// `GameModeGUI::Leave` (0x007188C0) is the controller's call on any switch out of mode 3: a conversation taking the mode
    /// makes the leave (the tutorials off), and the screens' later close finds the mode no longer 3 and makes no second one
    /// (`World::finish_gui_mode` answers no unpause of its own and leaves the conversation's mode).
    #[test]
    fn gui_leave_0x007188c0_is_made_once_when_another_mode_takes_the_gui_mode() {
        let mut world = World::default();
        world.switch_mode_at_once(GameMode::Combat, false);
        world.switch_mode_at_once(GameMode::Explore, false);
        world.enter_gui_mode(false);
        assert!(world.interface().tutorials.enabled);
        world.switch_mode_at_once(GameMode::Dialog, false);
        assert!(!world.interface().tutorials.enabled);
        assert!(!world.leave_gui_mode());
        assert_eq!(world.game_mode_controller().mode(), GameMode::Dialog);
        assert!(!world.interface().tutorials.enabled);
    }

    /// A full-screen screen stands for the GUI mode (#200): the world map's travel leaves it for the load, so the box is off
    /// through a conversation the new area starts at once, and on again in explore; a screen closed back to explore keeps it.
    #[test]
    fn the_world_maps_travel_leaves_the_gui_mode() {
        let mut world = World::default();
        let enabled = |w: &World| w.interface().tutorials.enabled;
        world.switch_mode_at_once(GameMode::Combat, false);
        world.switch_mode_at_once(GameMode::Explore, false);
        world.enter_gui_mode(false);
        assert!(enabled(&world));
        // The travel's load, then the arrival's conversation, the map gone after the load, then explore.
        world.switch_mode_at_once(GameMode::Loading, true);
        assert!(!enabled(&world));
        world.switch_mode_at_once(GameMode::Dialog, true);
        world.leave_gui_mode();
        assert!(!enabled(&world));
        world.switch_mode_at_once(GameMode::Explore, true);
        assert!(enabled(&world));
        // The map closed with no travel: the GUI mode left for explore.
        world.enter_gui_mode(false);
        world.leave_gui_mode();
        assert!(enabled(&world));
    }

    /// Under a full-screen screen the add's pause test reads the GUI mode: no pause.
    #[test]
    fn a_tutorial_added_under_a_full_screen_screen_does_not_pause() {
        let mut world = World::default();
        world.enter_gui_mode(false);
        set(&mut world, "tut", 0);
        assert_eq!(world.interface().tutorials.entries.len(), 3);
        assert!(!world.interface().tutorials.paused);
    }

    /// AddTutorial 0x00693F10: the codex compare is `wstring::compare != 0` (0x004C0E50), case-sensitive: a resref differing
    /// only in case is another codex, so the page goes before it.
    #[test]
    fn the_codex_compare_is_case_sensitive() {
        let mut t = TutorialControl::default();
        t.add_tutorial(page(1, "tut"), GameMode::Explore);
        t.add_tutorial(page(2, "TUT"), GameMode::Explore);
        assert_eq!(titles(&t), [2, 1]);
    }

    fn pausing(title: u32) -> Tutorial {
        Tutorial {
            allow_pausing: true,
            ..page(title, "a")
        }
    }

    /// AllowPausing and game mode 0 or 1: +0x84 is set and SetPaused(1, 0) (0x006940DD..0x006940EC).
    #[test]
    fn an_add_that_allows_pausing_pauses_in_explore_or_combat() {
        for mode in [GameMode::Explore, GameMode::Combat] {
            let mut t = TutorialControl::default();
            t.add_tutorial(pausing(1), mode);
            assert!(t.paused, "{mode:?}");
            assert_eq!(titles(&t), [1]);
        }
    }

    /// AllowPausing clear (0x006940C5), or another mode (0x006940D9): no pause; the page is still added.
    #[test]
    fn an_add_without_pausing_or_outside_explore_and_combat_does_not_pause() {
        let mut t = TutorialControl::default();
        t.add_tutorial(page(1, "a"), GameMode::Combat);
        assert!(!t.paused);
        for mode in [GameMode::Dialog, GameMode::Gui, GameMode::Cutscene, GameMode::Loading] {
            let mut t = TutorialControl::default();
            t.add_tutorial(pausing(1), mode);
            assert!(!t.paused, "{mode:?}");
            assert_eq!(titles(&t), [1], "{mode:?}");
        }
    }

    /// +0x84 is only ever written 1 by the add (0x006940DD): a later page that does not pause keeps the control's pause, and the
    /// consume that empties the list then lifts it.
    #[test]
    fn an_add_never_clears_the_controls_pause() {
        let mut t = TutorialControl::default();
        t.add_tutorial(pausing(1), GameMode::Explore);
        t.add_tutorial(page(2, "a"), GameMode::Explore);
        t.add_tutorial(pausing(3), GameMode::Dialog);
        assert!(t.paused);
        assert!(t.consume_in(Consume::All, GameMode::Explore));
    }

    /// The page is the plot's name, the set flag's journal text and the plot's resref (0x0075ED50, 0x0075F520 with the flag,
    /// 0x0075F070), and the plot's AllowPausing pauses in explore; a page of a later flag carries that flag's text.
    #[test]
    fn a_page_is_the_plots_name_the_flags_text_and_the_plots_resref() {
        let mut world = World::default();
        world.switch_mode_at_once(GameMode::Explore, false);
        set(&mut world, "tut", 2);
        let t = &world.interface().tutorials;
        assert_eq!(
            t.entries,
            [Tutorial {
                title: 7,
                text: 102,
                codex: "tut".into(),
                allow_pausing: true,
            }]
        );
        assert!(t.paused);
    }

    /// GetPlotAllowPausing 0x0075F350: a plot whose 13023 byte is set answers true (0x0075C5EF), and its tutorial's add pauses
    /// in explore.
    #[test]
    fn a_plot_that_allows_pausing_pauses_at_its_tutorial() {
        let mut world = World::default();
        world.switch_mode_at_once(GameMode::Explore, false);
        set(&mut world, "tut", 2);
        let t = &world.interface().tutorials;
        assert!(t.entries.iter().all(|e| e.allow_pausing));
        assert!(t.paused);
    }

    /// A plot whose 13023 byte is 0 answers false: its page is added, in explore, without a pause.
    #[test]
    fn a_plot_that_does_not_allow_pausing_adds_its_page_without_a_pause() {
        let mut world = World::default();
        world.switch_mode_at_once(GameMode::Explore, false);
        set(&mut world, "calm", 0);
        let t = &world.interface().tutorials;
        assert_eq!(t.entries.len(), 1);
        assert!(!t.entries[0].allow_pausing);
        assert_eq!(t.entries[0].codex, "calm");
        assert!(!t.paused);
    }

    /// No plot (FindPlot null, 0x0075F389) answers false: no pause, and no page, the tail stopping at the missing plot.
    #[test]
    fn a_missing_plot_neither_pauses_nor_adds() {
        let mut world = World::default();
        world.switch_mode_at_once(GameMode::Explore, false);
        set(&mut world, "nothing", 0);
        assert!(world.interface().tutorials.entries.is_empty());
        assert!(!world.interface().tutorials.paused);
    }

    /// The tree's view of a control, as the host's refresh fills it (crates/paragon/src/ui/tutorials.rs `refresh`).
    fn tree_of(t: &TutorialControl) -> crate::gui::tree::Tree {
        use crate::gui::panels::tutorials::{Entry, View};
        crate::gui::tree::Tree {
            tutorials: View {
                enabled: t.enabled,
                entries: t
                    .entries
                    .iter()
                    .map(|e| Entry {
                        title: e.title.to_string(),
                        text: e.text.to_string(),
                        codex: e.codex.clone(),
                    })
                    .collect(),
                training_step: t.training_step(),
            },
            ..crate::gui::tree::Tree::default()
        }
    }

    /// TutorialControl::TutorialControl 0x006939E0: the list (+0x58) is made from an empty vector (0x00693A3A).
    #[test]
    fn a_new_control_has_an_empty_list() {
        assert!(TutorialControl::default().entries.is_empty());
    }

    /// +0x74 is made from a byte of 0 (0x00693A60).
    #[test]
    fn a_new_control_is_not_enabled() {
        assert!(!TutorialControl::default().enabled);
    }

    /// +0x84 = 0 (0x00693A74): a consume that empties the list lifts no pause the control never took.
    #[test]
    fn a_new_control_does_not_hold_the_pause() {
        let mut t = TutorialControl::default();
        assert!(!t.paused);
        t.entries = vec![page(1, "a")];
        assert!(!t.consume_in(Consume::All, GameMode::Explore));
    }

    /// +0x88, +0x8C, +0x9C and +0xA0 from 0 (0x00693A7A..0x00693A9D): no step, no event waited for, so SendEvent sends nothing.
    #[test]
    fn a_new_control_waits_for_no_training_event() {
        let t = TutorialControl::default();
        assert_eq!(t.waiting, None);
        assert_eq!(t.training_step(), 0);
        for kind in [0, 5, crate::world::TRAINING_UNPAUSE] {
            assert_eq!(t.send_event(2, kind, None), None, "event {kind}");
        }
        assert_eq!(World::default().interface().training_mode, 0);
    }

    /// The token Tutorials (0x00693BF0) has TrainingStep (+0x8C, 0x00693B95): 0 at first, then the step BeginTrainingStep
    /// stores (0x00693190), and 0 again once SetTrainingMode resets it.
    #[test]
    fn the_tokens_training_step_reads_the_controls_step() {
        let mut t = TutorialControl::default();
        assert_eq!(tree_of(&t).get("Tutorials.TrainingStep").as_deref(), Some("0"));
        t.waiting = Some(Waiting {
            step: 3,
            kind: 5,
            event: None,
        });
        assert_eq!(tree_of(&t).get("Tutorials.TrainingStep").as_deref(), Some("3"));
        t.waiting = None;
        assert_eq!(tree_of(&t).get("Tutorials.TrainingStep").as_deref(), Some("0"));
    }

    /// The attribute the constructor files as TrainingStep (+0x8C, 0x00693B95) is the one the script commands write:
    /// BeginTrainingStep stores its step through the attribute's setter (0x006931B8), SetTrainingMode to the mode already
    /// set leaves it (the jump at 0x00692F00), and a change of mode sets it back to 0 (0x00692F18).
    #[test]
    fn the_tokens_training_step_follows_the_script_commands() {
        use crate::scripting::commands::names::{BEGIN_TRAINING_STEP, SET_TRAINING_MODE};
        use crate::scripting::value::Value::Int as I;
        use crate::test_support::call;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let step = |w: &World| tree_of(&w.interface().tutorials).get("Tutorials.TrainingStep");
        call(&mut w, hero, SET_TRAINING_MODE, &[I(3)]);
        assert_eq!(w.interface().training_mode, 3);
        assert_eq!(step(&w).as_deref(), Some("0"));
        call(&mut w, hero, BEGIN_TRAINING_STEP, &[I(4), I(7)]);
        assert_eq!(step(&w).as_deref(), Some("4"));
        call(&mut w, hero, SET_TRAINING_MODE, &[I(3)]);
        assert_eq!(step(&w).as_deref(), Some("4"), "the same mode resets nothing");
        call(&mut w, hero, SET_TRAINING_MODE, &[I(0)]);
        assert_eq!(step(&w).as_deref(), Some("0"));
    }

    /// Enabled (+0x74, 0x00693B36) reads the flag, 0 at first; TutorialList (+0x58, 0x00693AD5) reads the list.
    #[test]
    fn the_tokens_enabled_and_list_read_the_control() {
        let mut t = TutorialControl::default();
        let tree = tree_of(&t);
        assert_eq!(tree.get("Tutorials.Enabled").as_deref(), Some("0"));
        assert_eq!(tree.get("Tutorials.TutorialList.0.CodexResRef"), None);
        t.enabled = true;
        t.entries = vec![page(1, "x"), page(2, "y")];
        let tree = tree_of(&t);
        assert_eq!(tree.get("Tutorials.Enabled").as_deref(), Some("1"));
        assert_eq!(tree.get("Tutorials.TutorialList.1.CodexResRef").as_deref(), Some("y"));
    }

    fn paused_with(titles: &[u32]) -> TutorialControl {
        TutorialControl {
            entries: titles.iter().map(|&t| page(t, "a")).collect(),
            paused: true,
            ..TutorialControl::default()
        }
    }

    /// ConsumeTutorial 0x00693630 with byte +4 = 0: one pass, RemoveAt(0) (0x00693699); the rest keep their order.
    #[test]
    fn consume_head_takes_only_the_first_entry() {
        let mut t = paused_with(&[1, 2, 3]);
        let unpause = t.consume_in(Consume::of(0), GameMode::Explore);
        assert_eq!(titles(&t), [2, 3]);
        assert!(!unpause);
    }

    /// Byte +4 non-zero: the loop (0x00693707) runs until the list is empty (0x00693655 / 0x00693663).
    #[test]
    fn consume_all_empties_the_list() {
        let mut t = paused_with(&[1, 2, 3, 4]);
        t.consume_in(Consume::of(1), GameMode::Explore);
        assert!(t.entries.is_empty());
    }

    /// An empty list jumps straight to the return (0x00693650..0x00693663): no flag cleared, no unpause.
    #[test]
    fn consume_on_an_empty_list_changes_nothing() {
        for what in [Consume::Head, Consume::All] {
            let mut t = paused_with(&[]);
            assert!(!t.consume_in(what, GameMode::Explore));
            assert!(t.paused, "the flag is cleared only after an entry is taken");
            assert!(t.entries.is_empty());
        }
    }

    /// The list emptied with +0x84 set: the flag is cleared (0x006936D5) and in mode 0 or 1 SetPaused(0) (0x006936FA).
    #[test]
    fn emptying_the_list_in_explore_or_combat_unpauses() {
        for mode in [GameMode::Explore, GameMode::Combat] {
            let mut t = paused_with(&[1]);
            assert!(t.consume_in(Consume::Head, mode), "{mode:?}");
            assert!(!t.paused);
            let mut t = paused_with(&[1, 2]);
            assert!(t.consume_in(Consume::All, mode), "{mode:?}");
            assert!(!t.paused);
        }
    }

    /// In another mode the flag is still cleared, but SetPaused is jumped past (0x006936E9 / 0x006936EE).
    #[test]
    fn emptying_the_list_in_another_mode_clears_the_flag_but_keeps_the_pause() {
        for mode in [GameMode::Dialog, GameMode::Gui, GameMode::Cutscene] {
            let mut t = paused_with(&[1, 2]);
            assert!(!t.consume_in(Consume::All, mode), "{mode:?}");
            assert!(!t.paused, "{mode:?}");
            assert!(t.entries.is_empty());
        }
    }

    /// A list left with entries jumps past the flag's clear (0x006936C6): the flag and the pause stay.
    #[test]
    fn a_consume_that_leaves_entries_keeps_the_pause() {
        let mut t = paused_with(&[1, 2]);
        assert!(!t.consume_in(Consume::Head, GameMode::Combat));
        assert!(t.paused);
        assert_eq!(titles(&t), [2]);
    }

    /// +0x84 clear (0x006936D3): an emptied list does not unpause a game the control did not pause.
    #[test]
    fn an_emptied_list_without_the_controls_pause_does_not_unpause() {
        let mut t = paused_with(&[1, 2]);
        t.paused = false;
        assert!(!t.consume_in(Consume::All, GameMode::Explore));
        assert!(!t.paused);
        assert!(t.entries.is_empty());
    }

    /// The unpause is SetPaused(0, byPlayer 0) (0x006936FA): a training mode refuses it (0x005D6780), the game stays paused.
    #[test]
    fn a_training_mode_refuses_the_consumes_unpause() {
        let mut world = World::default();
        world.set_paused(true);
        world.interface_mut().training_mode = 2;
        world.interface_mut().tutorials.entries = vec![page(1, "a")];
        world.interface_mut().tutorials.paused = true;
        assert!(
            world
                .interface_mut()
                .tutorials
                .consume_in(Consume::All, GameMode::Explore)
        );
        assert!(!world.set_paused(false));
        assert!(world.paused());
        // Outside a training mode the same unpause goes on.
        world.interface_mut().training_mode = 0;
        assert!(world.set_paused(false));
        assert!(!world.paused());
    }

    /// A consume touches only the list and the pause flag: nothing is marked seen, no codex entry, the rest of the control stays.
    #[test]
    fn a_consume_touches_only_the_list_and_the_pause_flag() {
        let mut t = paused_with(&[1, 2]);
        t.enabled = true;
        t.show = false;
        t.waiting = Some(Waiting {
            step: 1,
            kind: 5,
            event: None,
        });
        let before = t.clone();
        t.consume_in(Consume::All, GameMode::Explore);
        assert_eq!(
            (t.enabled, t.show, t.waiting),
            (before.enabled, before.show, before.waiting)
        );
    }

    /// Leaving explore into the GUI mode does nothing; into loading, nothing only if the controller call answers 3.
    #[test]
    fn leaving_explore_into_loading_asks_the_controller() {
        let mut t = TutorialControl::default();
        for (new, answer, on) in [
            (GameMode::Gui, 0, true),
            (GameMode::Loading, 3, true),
            (GameMode::Loading, 0, false),
        ] {
            t.enabled = true;
            t.mode_changed_by(GameMode::Explore, new, answer);
            assert_eq!(t.enabled, on, "into {new:?}, answer {answer}");
        }
    }
}

#[cfg(test)]
mod send_event_tests {
    use super::*;
    use crate::world::World;

    fn training(mode: i32, kind: i32) -> World {
        let mut w = World::default();
        w.interface_mut().training_mode = mode;
        w.interface_mut().tutorials.waiting = Some(Waiting {
            step: 4,
            kind,
            event: None,
        });
        w.set_paused(true);
        w
    }

    /// SetPaused (0x005D6740): a training mode refuses every unpause, the player's too unless the step waits for 1069
    /// (0x005D6780..0x005D67AF); the player's for that step goes on (its delivery: tests/tutorials.rs).
    #[test]
    fn a_training_mode_refuses_each_unpause_but_the_players_for_the_step_that_asks() {
        let mut w = training(2, 5);
        assert!(!w.set_paused(false));
        assert!(
            !crate::scripting::delivery::functions(&mut w).user_set_paused(false),
            "the step does not wait for 1069"
        );
        assert!(w.paused());

        let mut w = training(2, 1069);
        assert!(!w.set_paused(false), "no script, load or screen unpauses");
        assert!(w.paused());
        assert!(crate::scripting::delivery::functions(&mut w).user_set_paused(false));
        assert!(!w.paused());
    }

    /// `GameModeController::HandleMessage_UserTogglePauseMessage` (0x006403C0) as the host makes it: the paused byte read
    /// (0x006403CF), its negation (0x006403D6 SETZ) asked of SetPaused with byPlayer 1 (0x006403C7 PUSH 0x1). Whether the
    /// world took it, the host's clock following only then.
    fn toggle(w: &mut World) -> bool {
        let pause = !w.paused();
        crate::scripting::delivery::functions(w).user_set_paused(pause)
    }

    /// 0x006403D4-0x006403D6: a running game is asked to pause, and a pause is never refused.
    #[test]
    fn user_toggle_pause_0x006403c0_pauses_a_running_game() {
        let mut w = World::default();
        assert!(!w.paused());
        assert!(toggle(&mut w));
        assert!(w.paused());

        // In a training mode too: the refusal is only of an unpause (0x005D6740).
        let mut w = World::default();
        w.interface_mut().training_mode = 2;
        assert!(toggle(&mut w));
        assert!(w.paused());
    }

    /// Outside a training mode a paused game is asked to go on, and does.
    #[test]
    fn user_toggle_pause_0x006403c0_unpauses_a_paused_game_outside_training() {
        let mut w = training(0, 5);
        assert!(w.paused());
        assert!(toggle(&mut w));
        assert!(!w.paused());
    }

    /// byPlayer 1 (0x006403C7) does not get past a training step that does not wait for 1069: the unpause is refused, the
    /// popup refreshed (SetPaused 0x005D68F1), and the game stays paused.
    #[test]
    fn user_toggle_pause_0x006403c0_is_refused_by_a_training_step_not_waiting_for_the_unpause() {
        let mut w = training(2, crate::world::TRAINING_UNPAUSE + 1);
        assert!(!toggle(&mut w));
        assert!(w.paused());
        assert_eq!(w.told::<crate::gui::views::Invoke>(), [refresh_call()]);
    }

    /// The step waiting for 1069 takes the player's toggle: the game goes on, with nothing refreshed.
    #[test]
    fn user_toggle_pause_0x006403c0_goes_on_for_the_step_that_waits_for_the_unpause() {
        let mut w = training(2, crate::world::TRAINING_UNPAUSE);
        assert!(toggle(&mut w));
        assert!(!w.paused());
        assert!(w.told::<crate::gui::views::Invoke>().is_empty());
    }

    /// Each toggle reads the flag the last one left (0x006403CF), so two bring the game back where it was.
    #[test]
    fn user_toggle_pause_0x006403c0_twice_comes_back() {
        let mut w = World::default();
        assert!(toggle(&mut w));
        assert!(toggle(&mut w));
        assert!(!w.paused());
        let mut w = training(0, 5);
        assert!(toggle(&mut w));
        assert!(toggle(&mut w));
        assert!(w.paused());
    }

    /// Pausing, an unpause of a game not paused, and any unpause outside a training mode are not the refusal's.
    #[test]
    fn outside_a_training_mode_the_unpause_goes_on() {
        let mut w = training(0, 1069);
        assert!(w.set_paused(false));
        assert!(!w.paused());
        let mut w = training(3, 5);
        w.set_paused(true);
        assert!(w.set_paused(true));
        crate::scripting::delivery::functions(&mut w).user_set_paused(false);
        assert!(w.paused());
        let mut free = World::default();
        free.interface_mut().training_mode = 3;
        assert!(free.set_paused(false), "already unpaused: nothing to refuse");
    }

    /// The call RefreshPopup (0x006931E0) makes into the popup layer (scene 0x1E): `PopupLayer.RefreshTrainingTutorial`
    /// with the empty string as its argument.
    fn refresh_call() -> Invoke {
        let (object, method) = REFRESH_TRAINING_TUTORIAL;
        Invoke {
            argument: Some(String::new()),
            ..Invoke::new(POPUP_LAYER_MOVIE, object, method)
        }
    }

    /// SetPaused's refused unpause (0x005D68F1) runs RefreshPopup: one call into the popup layer each time, by any caller,
    /// the player's own included when the step does not wait for 1069.
    #[test]
    fn a_refused_unpause_refreshes_the_training_popup_once() {
        let mut w = training(2, 5);
        assert!(!w.set_paused(false));
        assert_eq!(w.told::<crate::gui::views::Invoke>(), [refresh_call()]);
        assert!(!crate::scripting::delivery::functions(&mut w).user_set_paused(false));
        assert_eq!(w.told::<crate::gui::views::Invoke>(), [refresh_call(), refresh_call()]);

        let mut w = training(2, 1069);
        assert!(!w.set_paused(false), "byPlayer 0 for the 1069 step is refused too");
        assert_eq!(w.told::<crate::gui::views::Invoke>(), [refresh_call()]);
    }

    /// RefreshPopup changes nothing but the call: the game stays paused, the tutorial control as it was.
    #[test]
    fn a_refresh_leaves_the_pause_and_the_tutorials_as_they_were() {
        let mut w = training(2, 5);
        w.interface_mut().tutorials.entries.push(Tutorial {
            title: 1,
            text: 2,
            codex: "tut".into(),
            allow_pausing: true,
        });
        w.interface_mut().tutorials.paused = true;
        let before = w.interface().tutorials.clone();
        assert!(!w.set_paused(false));
        assert!(w.paused());
        let after = &w.interface().tutorials;
        assert_eq!(after.entries, before.entries);
        assert_eq!(after.paused, before.paused);
        assert_eq!(after.waiting, before.waiting);
        assert_eq!(after.enabled, before.enabled);
        assert_eq!(w.told::<crate::gui::views::Invoke>().len(), 1);
    }

    /// An unpause let through (no training mode, or the player's for the 1069 step) and a call that changes nothing
    /// (0x005D6757) do not reach RefreshPopup.
    #[test]
    fn an_unpause_let_through_or_a_call_that_changes_nothing_refreshes_nothing() {
        let mut w = training(0, 5);
        assert!(w.set_paused(false));
        assert!(w.told::<crate::gui::views::Invoke>().is_empty());

        let mut w = training(2, 1069);
        assert!(crate::scripting::delivery::functions(&mut w).user_set_paused(false));
        assert!(w.told::<crate::gui::views::Invoke>().is_empty());

        let mut w = training(2, 5);
        assert!(w.set_paused(true), "already paused");
        assert!(crate::scripting::delivery::functions(&mut w).user_set_paused(true));
        let mut free = World::default();
        free.interface_mut().training_mode = 2;
        assert!(free.set_paused(false), "already unpaused");
        assert!(w.told::<crate::gui::views::Invoke>().is_empty());
        assert!(free.told::<crate::gui::views::Invoke>().is_empty());
    }

    /// A training step hears only the event it waits for: its type, and its own event where one is named (SendEvent 0x00693290).
    #[test]
    fn a_training_step_hears_only_its_event() {
        let mut c = TutorialControl::default();
        assert_eq!(c.send_event(2, 5, None), None);
        c.waiting = Some(Waiting {
            step: 3,
            kind: 5,
            event: Some(7),
        });
        // The event goes with the mode as its int, whatever the step.
        assert_eq!(c.send_event(2, 5, None), Some(2));
        assert_eq!(c.send_event(2, 5, Some(7)), Some(2));
        assert_eq!(c.send_event(2, 5, Some(8)), None);
        assert_eq!(c.send_event(2, 6, None), None);
        // No mode set: nothing is sent.
        assert_eq!(c.send_event(0, 5, None), None);
        c.waiting = Some(Waiting {
            step: 0,
            kind: 5,
            event: None,
        });
        assert_eq!(c.send_event(1, 5, None), Some(1));
    }
}
