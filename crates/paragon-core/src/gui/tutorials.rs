//! The tutorials (issue #162): the control the module keeps at +0x498 (lib-agent-2's reading of the exe, DAOLib
//! dev/PLOTS.md).
//!
//! - `SetPlotFlag`'s tail (0x0076014A, `plots.rs`), taken only when the new value differs from the old (the compare at
//!   0x0075FC78 inside the non-zero test; #183: a flag set again adds nothing): a flag set TRUE of a plot whose entry
//!   type's `IsTutorial` (plottypes, 13 and
//!   15) is set, with the client option `ShowTutorials` on, calls `AddTutorial` (0x00693F10): the title is the plot's
//!   PlotName (13008), the text that flag's PlotFlagJournal (13004), the codex resref the plot's, and PlotAllowPausing
//!   (13023) decides the pause. Then, whether or not the option is on, flag + 1 is set TRUE if the plot has it: each
//!   flag is a page, and setting the first adds them all.
//! - An entry goes before the first one with another codex resref, else at the end; there is no dedupe (`AddTutorial`
//!   loops over the list, comparing each entry's codex resref to the new one's with `0x004C0E50`, the inverse of the
//!   equality test `0x004C0DE0`, and on the first true inserts at that index, `0x006CE860`, else appends, `0x006F1340`;
//!   the compare's return convention is \[I\]: `0x00414170` has no decompile). The order after the add (PLOTS.md,
//!   "After the add"): the list's change notice and the open of scene 0x1E (the popup layer; the call's identity is
//!   \[I\]) come first, then the pause test: the plot's AllowPausing (its field read, `0x0075F350`, is \[I\]) and the
//!   game mode (`0x005D5E70`) 0 or 1.
//! - `ConsumeTutorial` (0x00693630): 0 removes the head, 1 clears all; once the list is empty the game is unpaused if
//!   the control paused it. Nothing is marked seen and no codex entry is made.
//! - `Tutorials.Enabled`, the control's +0x74 (`SetEnabled` 0x00692E60): 1 on entering explore (0x0070E820) or combat,
//!   0 on leaving explore (`GameModeExplore` slot 8, `0x00711480`: nothing when the mode left for is 3; when it is 9,
//!   nothing only if a controller call, `(*(*(*(app+0x114)+0x58)+0x24))->vtable[0x34]`, answers 3, what that means
//!   \[I\]; else 0), on leaving the GUI mode (0x007188C0) and on the Escape menu's show (`GUIMainMenu::OnShow`
//!   0x0072E130, `World::gui_main_menu_on_show`, in any mode: the menu is a full-screen screen, so it is up in the GUI
//!   mode, whose enter keeps the flag). A full-screen screen is the GUI mode (`World::ask_gui_mode` / `leave_gui_mode`,
//!   #202), and the first stacked switch under it leaves that mode (#200: the world map's travel into the load turns
//!   the box off, so it is not over the conversation the new area starts; it comes back in explore, as in the game,
//!   until Close).
//!
//! The host shows `entries` in its popup, calls `consume`, and puts the game's pause where `paused` says.

mod training;
pub(crate) use training::deliver_training_event;
mod world;

#[cfg(test)]
mod control_tests;
#[cfg(test)]
mod plot_tests;
#[cfg(test)]
mod send_event_tests;

use crate::gui::GameMode;

pub use training::{TUTORIAL_EVENT_SCRIPT, refresh_popup, send_training_event, user_set_paused};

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
    /// The training step the control waits on (the attribute at +0x8C, `Tutorials.TrainingStep`; 0 for none), the event
    /// type it waits for (+0x9C) and the one event (+0xA0, by identity) that counts. 0 from the
    /// constructor (0x006939E0: the attribute from a 0 at 0x00693A80/0x00693A84, then 0x00693A97, 0x00693A9D); the
    /// training mode beside them (+0x88, 0 at 0x00693A7A) is `Interface::training_mode`. The script command
    /// BeginTrainingStep stores them (`ForScript_BeginTrainingStep` 0x00693190: +0x9C at 0x00693198, +0xA0 at
    /// 0x006931A7, the step through the attribute's setter at 0x006931B8), and the copy (0x00693D10) carries them.
    pub waiting: Waiting,
    /// Monotonic counter bumped on each [`Self::add_tutorial`] call (`TutorialControl::AddTutorial` 0x00693F10) so the
    /// host/tree knows to reopen `Screen::PopupLayer` if closed.
    pub popup_generation: u64,
}

/// What `TutorialControl::SendEvent` waits for: all 0 until a step is begun, an event of type 0 then counting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Waiting {
    pub step: i32,
    pub kind: i32,
    pub event: i32,
}

impl Default for TutorialControl {
    /// `TutorialControl::TutorialControl` (0x006939E0, made by `CCModule::CCModule` 0x00604410): the list empty (+0x58,
    /// from an empty vector, 0x00693A3A), `Enabled` off (+0x74, from a byte of 0, 0x00693A60), the pause not the
    /// control's (+0x84, 0x00693A74), no training step (the attribute +0x8C made from a 0, 0x00693A80/0x00693A84) and
    /// no event waited for (+0x9C and +0xA0, 0x00693A97/0x00693A9D). The training mode (+0x88, 0 at 0x00693A7A) is
    /// `Interface::training_mode`, 0 from the interface's own default. Its token is `Tutorials`
    /// (`TokenManager::SetObject`, 0x00693BF0), with the members `TutorialList`, `Enabled` and `TrainingStep`
    /// (panels/tutorials.rs `get`). `show` is the client option, not the control's. Left as the C++ object's own: the
    /// base constructor and the four vtables (0x00693A0D..0x00693A33), the names' hashes (`Crc32Wide`; the tree matches
    /// the names) and the exception frame.
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            enabled: false,
            paused: false,
            show: true,
            waiting: Waiting::default(),
            popup_generation: 0,
        }
    }
}

impl TutorialControl {
    /// `Tutorials.TrainingStep`, the attribute at +0x8C the constructor (0x006939E0) makes from 0 (0x00693A80) and
    /// files in the token (0x00693B95): the step `BeginTrainingStep` stores, 0 while none is waited on.
    pub fn training_step(&self) -> i32 {
        self.waiting.step
    }

    /// `TutorialControl::AddTutorial` (0x00693F10): the entry goes before the first with another codex resref
    /// (`0x006CE860`), else last (`0x006F1340`); then the change notice and the popup's open (`PopupLayer` reopened if
    /// closed, signaled via [`Self::popup_generation`] and [`crate::gui::tree::Tree::sync_tutorials_popup`]), and only
    /// then the pause test: the entry allows it and `mode` is explore or combat. The answer is whether it pauses the
    /// game (`SetPaused(1, 0)` after +0x84 is set, at 0x006940EC), which the world's caller makes
    /// ([`crate::world::World::set_paused`]).
    pub fn add_tutorial(&mut self, entry: Tutorial, mode: GameMode) -> bool {
        let allows = entry.allow_pausing;
        let at = self
            .entries
            .iter()
            .position(|e| e.codex != entry.codex)
            .unwrap_or(self.entries.len());
        self.entries.insert(at, entry);
        self.popup_generation = self.popup_generation.wrapping_add(1);
        let pauses = allows && mode.is_explore_or_combat();
        if pauses {
            self.paused = true;
        }
        pauses
    }

    /// `ConsumeTutorial` (the handler 0x00693630): the head is taken off and deleted, and with `All` this repeats until
    /// the list is empty. Each time the list is then empty and this control has paused the game, the flag is cleared
    /// and, in game mode 0 or 1 (explore or combat), the game is unpaused (`SetPaused(0)`): the answer is whether that
    /// happened, which the host does. In any other mode the flag is cleared and the game stays paused.
    pub fn consume_in(&mut self, what: Consume, mode: GameMode) -> bool {
        if self.entries.is_empty() {
            return false;
        }
        match what {
            Consume::Head => {
                self.entries.remove(0);
            }
            Consume::All => self.entries.clear(),
        }
        self.entries.is_empty() && std::mem::take(&mut self.paused) && mode.is_explore_or_combat()
    }

    /// `Tutorials.Enabled` as a switch of game mode moves it, `answer` the controller call's answer when leaving
    /// explore for loading (`0x00711480`): into the GUI mode (3) nothing is done; into loading (9) nothing only if it
    /// answers 3, else off. Leaving combat is the same leave: `GameModeCombat::Leave` (0x0076E630) runs explore's (the
    /// CALL at 0x0076E69C).
    pub fn mode_changed_by(&mut self, old: GameMode, new: GameMode, answer: i32) {
        if new.is_explore_or_combat() {
            self.enabled = true;
        } else if old.is_explore_or_combat() && new != GameMode::Gui && (new != GameMode::Loading || answer != 3) {
            // Leaving explore or combat (not into the GUI mode; into loading only unless the call answers 3). The GUI
            // mode's leave (0x007188C0) is its own, with a module; `SetEnabled`'s only other caller is the Escape
            // menu's show ([`crate::world::World::gui_main_menu_on_show`]).
            self.enabled = false;
        }
    }
}
