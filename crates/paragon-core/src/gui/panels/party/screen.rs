use super::{PickerStageEntry, StagePan};
use crate::{
    gui::{GameMode, full_screen::Screen, tree::Tree},
    world::World,
};

/// What the picker's screen shows: the chosen in order (the hero first), the locked, the follower under the pointer.
#[derive(Clone, Debug, Default)]
pub struct PickerView {
    pub chosen: Vec<u32>,
    pub locked: Vec<u32>,
    /// The follower under the pointer: its id, name and description.
    pub over: Option<(u32, String, String)>,
    /// Each follower's name, tag, portrait token and portrait tint, for the movie's paths.
    pub names: std::collections::HashMap<u32, (String, String, Option<String>, i32)>,
    /// The `partypicker` 2DA's tags in its ID order: the entries' order (paragon-core's `picker_offered`).
    pub order: Vec<String>,
    /// The stage's entries ([`super::build_entries`], the mode's +0x88): one for each creature the stage shows.
    pub entries: Vec<PickerStageEntry>,
    /// The movie's PanCameraLeft and PanCameraRight since the stage's camera last ran, in the order they came: each
    /// made on the game's one rig (the mode's +0x58 is the game-mode controller's) by the stage's camera
    /// (picker_stage.rs, [`StagePan::apply`]).
    pub pans: Vec<StagePan>,
}

impl PickerView {
    /// Whether choosing `who` on the stage would add or remove them: not one locked in, and to add, a slot is free.
    fn can_toggle(&self, who: u32) -> bool {
        use crate::game_modes::screens::{PICKER_FREE, PICKER_MOST};
        !self.locked.contains(&who)
            && (self.chosen.contains(&who) || self.chosen.len() < PICKER_MOST || self.chosen.contains(&PICKER_FREE))
    }

    /// A path below `PartyPicker`.
    pub fn get(&self, rest: &[&str]) -> Option<String> {
        use crate::gui::panels::openers::{index, join_comma};
        use std::fmt::Write;
        match rest {
            ["SelectedPartyMember", n, tail @ ..] => {
                let idx = index(n)?;
                if idx >= crate::game_modes::screens::PICKER_MOST {
                    return None;
                }
                let id = self
                    .chosen
                    .get(idx)
                    .copied()
                    .unwrap_or(crate::game_modes::screens::PICKER_FREE);
                if id == crate::game_modes::screens::PICKER_FREE {
                    return None;
                }
                let (name, tag, portrait, tint) = self.names.get(&id)?;
                match tail {
                    [] | ["ID"] => Some(id.to_string()),
                    ["Name"] => Some(name.clone()),
                    ["Tag"] => Some(tag.clone()),
                    ["Portrait"] => portrait.clone(),
                    ["PortraitProperties", "PortraitTint"] => Some(tint.to_string()),
                    _ => None,
                }
            }
            // Left: the list's own text. The exe's is empty whatever the slots hold (an array attribute's `GetText`,
            // SmartData/Attribute.h), and its observers are told of a choice by the list's notice (`NotifyObservers`
            // after the slot's write in `SelectEntry` 0x00766040 and `DeselectEntry` 0x007661B0). The picker's lists
            // send no notice here (they are no `crate::gui::tree::lists::List`), so the four slots' ids, a free one
            // `PICKER_FREE`'s, are the text an observer of the list sees change.
            ["SelectedPartyMember"] => Some(join_comma(&self.chosen, |out, id| write!(out, "{id}"))),
            ["LockedPartyMembers", n] => self.locked.get(index(n)?).map(u32::to_string),
            ["LockedPartyMembers"] => Some(self.locked.len().to_string()),
            ["MouseOverName"] => Some(self.over.as_ref().map_or_else(String::new, |o| o.1.clone())),
            ["MouseOverDescription"] => Some(self.over.as_ref().map_or_else(String::new, |o| o.2.clone())),
            _ => None,
        }
    }
}

impl Tree {
    /// A path below `PartyPicker`: the picker's own, and for the console's movie (partypicker.gfx) the highlighted
    /// follower (`HighlightedPartyMember`, the creature the PC's names by `MouseOverName`) and whether A would add or
    /// remove them (`AddRemoveEnabled`).
    pub(crate) fn party_picker_path(&self, rest: &[&str]) -> Option<String> {
        let picker = self.picker.as_ref()?;
        let over = picker.over.as_ref();
        match rest {
            ["HighlightedPartyMember"] => Some(
                over.map_or(crate::scripting::value::OBJECT_INVALID, |o| o.0)
                    .to_string(),
            ),
            ["HighlightedPartyMember", "Name"] => Some(over?.1.clone()),
            ["HighlightedPartyMember", tail @ ..] => self.member_fields(self.creature(over?.0)?, false, tail),
            ["AddRemoveEnabled"] => Some(super::super::openers::flag(
                over.is_some_and(|o| picker.can_toggle(o.0)),
            )),
            _ => picker.get(rest),
        }
    }
}

/// The picker's messages, each its handler's (ClearPartyPickerMessage's 0x00767230 among them). True where it was one;
/// what the host's log is told goes to `log`.
pub fn message(message: &str, t: &mut Tree, world: &mut World, log: &mut Vec<String>) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    let name = name.strip_prefix("GameModeController.").unwrap_or(name);
    // The HUD's Change Party button (navbar's PartyPickerButton, enabled while `Party.PartyPickerGUIStatus` is 2) sends
    // `GameModeController.ShowPartyPicker` (the string is in the install's navbar.gfx): the engine's
    // ShowPartyPickerMessage (messages.csv; the explore mode's and GameModeGUI's handler 0x007183A0), the same message
    // ShowPartyPickerGUI sends (0x006635E0), so the same request. The handler tests no status.
    if matches!(name, "ShowPartyPicker" | "ShowPartyPickerMessage") {
        world.set_game_mode(GameMode::PartyPicker, false); // CALL 0x007183B1
        return true;
    }
    let status = world.interface().party_picker;
    let Some(picker) = t.picker.as_mut() else {
        return false;
    };
    match name {
        "UnselectPartyMember" | "UnselectPartyMemberMessage" => {
            if let Ok(slot) = args.trim().parse::<usize>()
                && !crate::game_modes::screens::handle_message_unselect_party_member_message(
                    world,
                    &mut picker.chosen,
                    &picker.locked,
                    status,
                    slot,
                )
            {
                // Nothing deselected: the Click (0x00767100).
                t.gui_sounds.push(crate::game_modes::screens::PICKER_CLICK);
            }
        }
        "ClearPartyPicker" | "ClearPartyPickerMessage" => {
            // A Click for each slot that deselected nothing (0x00767284).
            let clicks = crate::game_modes::screens::picker_clear(world, &mut picker.chosen, &picker.locked, status);
            t.gui_sounds
                .extend(std::iter::repeat_n(crate::game_modes::screens::PICKER_CLICK, clicks));
        }
        // Always handled (`MOV AL, 0x1` at 0x007659D5 and 0x00765A25), made on the game's rig by the stage's camera.
        "PanCameraLeft" | "PanCameraLeftMessage" => {
            picker.pans.push(StagePan::Left);
        }
        "PanCameraRight" | "PanCameraRightMessage" => {
            picker.pans.push(StagePan::Right);
        }
        "SelectPartyMemberUnderCursor" | "SelectPartyMemberUnderCursorMessage" => {
            // The message comes as text with no pointer (the remote's or a script's), over no interface; the entry
            // under the cursor is the one the update last picked (+0x9C).
            if let Some(o) = picker.over.as_ref().map(|o| o.0)
                && crate::game_modes::screens::handle_message_select_party_member_under_cursor_message(
                    world,
                    &mut picker.chosen,
                    &t.picker_phase,
                    status,
                    false,
                    Some(o),
                )
            {
                log.push(format!("party picker: {o} toggled, chosen {:?}", picker.chosen));
            }
        }
        "SubmitPartyChanges" | "SubmitPartyChangesMessage" => {
            // Ignored while the mode opens (+0xA0, 0x0076708C) or leaves (+0xA1; 0x00767060).
            if t.picker_phase.opening || t.picker_phase.closing {
                return true;
            }
            // The states and events (DROPPED, ADDED, CLOSED, queued in the engine's order), then the exit.
            // `GameModePartyPicker::ApplyPartyChanges` (0x00766C10) iterates all stage entries (`this->entries`,
            // sorted by sort key in `SortAndPlaceEntries`), not a `partypicker.gda`-filtered subset.
            let entries: Vec<u32> = if picker.entries.is_empty() {
                crate::game_modes::screens::picker_pool(world)
            } else {
                let mut indices: Vec<usize> = (0..picker.entries.len()).collect();
                indices.sort_by_key(|&i| picker.entries[i].key);
                indices.into_iter().map(|i| picker.entries[i].creature).collect()
            };
            crate::game_modes::screens::picker_submit(world, &entries, &picker.chosen);
            handle_message_exit_party_picker_message(t);
        }
        // Escape raises no event at all (DAOLib PARTY.md:403).
        "ExitPartyPickerMessage" => handle_message_exit_party_picker_message(t),
        _ => return false,
    }
    true
}

/// `HandleMessage_ExitPartyPickerMessage` (0x00765960): the cover scene 0x22 shown
/// ([`gui_fade_to_black_loading_on_show`]), the closing flag set (+0xA1, 0x00765981) and its wait begun (+0xD4 = 0,
/// 0x0076597B); the rest of the phase as it was. The mode finishes in the host's closing step. No test of the state: a
/// second exit begins the wait again, the cover already up and its byte as it was.
pub fn handle_message_exit_party_picker_message(t: &mut Tree) {
    gui_fade_to_black_loading_on_show(t);
    t.picker_phase.waited = 0.0;
    t.picker_phase.closing = true;
}

/// The cover scene 0x22 shown (`ShowScene` 0x0060AEB0) and its `GUIFadeToBlackLoading::OnShow` 0x007281C0: its
/// fade-complete byte (+0xC0) cleared as it comes up (0x007281C0), then the scene's own show (`GUIScene::OnShow`
/// 0x00A55820). `ShowScene` shows a scene only where it is not up already (+0xBC, 0x0060AFA3): a cover already up is
/// left, its byte as it was. The picker's enter (CALL at 0x0076D156) and exit (0x00765975) call the GUI system's slot
/// 0x34, `ShowScene`, not `ShowAndPushScene` (0x00610CE0): the cover is on no full-screen stack, so it asks for no GUI
/// mode (#508).
pub fn gui_fade_to_black_loading_on_show(t: &mut Tree) {
    if t.up(Screen::FadeToBlackLoading) {
        return;
    }
    t.full_screens.show(Screen::FadeToBlackLoading);
    t.fade_complete = false;
}

/// The cover's message: `GUIFadeToBlackLoading.FadeComplete` (the movie's fscommand, load_fade.gfx's string; the
/// message `FadeCompleteMessage`, handler 0x007281B0) sets the scene's byte at +0xC0. The movie is the sender: the
/// string is in the install's load_fade.gfx.
pub fn fade_message(message: &str, t: &mut Tree) -> bool {
    let name = message.split_once(' ').map_or(message, |(n, _)| n);
    let name = name.strip_prefix("GUIFadeToBlackLoading.").unwrap_or(name);
    if matches!(name, "FadeComplete" | "FadeCompleteMessage") {
        t.fade_complete = true;
        return true;
    }
    false
}

/// The pause the scene's show finds, which it lifts (`GUIPartyPicker::OnShow` 0x0072B5B0); its `Close` (0x0072B550)
/// puts it back.
pub fn kept_pause_lifted(world: &mut World) -> bool {
    let kept = world.paused();
    world.set_paused(false, false); // 0x0072B5E6
    kept
}

/// The stage made current while the picker is up and the area played made current again at its close: the frame-effect
/// side of `CCArea::ActivateSavingPrevious` 0x00707040 (the controlled creature's area kept at +0x6E8, then
/// `SetSceneActive` 0x0067C3B0 with true, whose `SetCurrentFrameEffects` 0x0067B1B0 puts the stage's list and curve in
/// force) and of `RestorePreviousActive` 0x00707020 (`SetSceneActive` on the kept area, so its list and curve again).
/// `current` is what the frame has in force (the app's: the area's frame effects and its colour grade), `previous` the
/// area kept, some while the stage is current. The stage is made current once per opening: the area kept is the one
/// played, never the stage itself. `stage` is none until the stage's set is made (its layout read): nothing is made
/// current before.
///
/// The rest of 0x00707040: the stage's byte +0x45C (the store at 0x0070707C, and `SetSceneActive`'s own at 0x0067C3DB)
/// is
/// [`crate::world::area_list::ModuleLists::stage_area`], which the host sets while the stage is switched to.
///
/// Left, both of the stage's rooms, which the host does not keep (its stage is a set drawn beside the area played, with
/// no room darkness and no room of its own in the area's rules):
/// - `SetFocusObject` (0x0067F5C0, the CALL at 0x0070708B) of the room at the origin (`RoomAt` 0x0067B3A0 of (0, 0,
///   0)): the scene's focus room (`ISceneInstance::SetFocusObject` 0x00537F70) and `SelectFrameBufferEffects`
///   (0x0067E350), which takes that room's own list (`CRoom` +0x260) where it has entries and eases to it over 2 s, and
///   otherwise the stage's list (+0x5F4): the one `SetSceneActive` put in force the call before, so nothing is eased
///   (the compare at 0x0067E381) and the list in force is the one given here. No area's rooms' own lists are read yet
///   (0x0067F5C0 has no port).
/// - The loop over the stage's rooms (+0x658, 0x00707090 to 0x007070D9): each `CRoom::SetSeen` (0x005D2210, slot +0x58)
///   in view and not at once, so each room's darkness fades from the level it had (1 from the constructor, 0x005D36DF)
///   to none over [`crate::world::rooms::FADE_SECONDS`]. The set is drawn at no darkness, where that fade ends; the
///   fade is not run.
pub fn make_stage_current<T: Clone>(up: bool, stage: Option<&T>, previous: &mut Option<T>, current: &mut T) {
    match (up, previous.take(), stage) {
        (true, None, Some(stage)) => *previous = Some(std::mem::replace(current, stage.clone())),
        (false, Some(kept), _) => *current = kept,
        (_, kept, _) => *previous = kept,
    }
}

#[cfg(test)]
#[path = "screen_tests.rs"]
mod tests;
