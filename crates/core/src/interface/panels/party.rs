//! The party picker's screen (#147): what it shows (`PartyPicker.*`) and when the mode controller takes its request. Moved from the
//! app's ui/party.rs (#392); the open and close rules are [`crate::screens`].

use crate::interface::tree::{Screen, Tree};
use crate::{GameMode, World};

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
    /// PanCameraLeft (-1) and PanCameraRight (1), queued for the stage's camera (gui_picker_stage.rs).
    pub pans: Vec<f32>,
}

impl PickerView {
    /// A path below `PartyPicker`.
    pub fn get(&self, rest: &[&str]) -> Option<String> {
        match rest {
            ["SelectedPartyMember", n, tail @ ..] => {
                let id = *self.chosen.get(n.parse::<usize>().ok()?)?;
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
            ["SelectedPartyMember"] => Some(self.chosen.iter().map(u32::to_string).collect::<Vec<_>>().join(",")),
            ["LockedPartyMembers", n] => self.locked.get(n.parse::<usize>().ok()?).map(u32::to_string),
            ["LockedPartyMembers"] => Some(self.locked.len().to_string()),
            ["MouseOverName"] => Some(self.over.as_ref().map_or_else(String::new, |o| o.1.clone())),
            ["MouseOverDescription"] => Some(self.over.as_ref().map_or_else(String::new, |o| o.2.clone())),
            _ => None,
        }
    }
}

/// The picker's messages, each its handler's (ClearPartyPickerMessage's 0x00767230 among them). True where it was one; what
/// the host's log is told goes to `log`.
pub fn message(message: &str, t: &mut Tree, world: &mut World, log: &mut Vec<String>) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    let name = name.strip_prefix("GameModeController.").unwrap_or(name);
    // The HUD's Change Party button (navbar's PartyPickerButton, enabled while `Party.PartyPickerGUIStatus` is 2) sends
    // `GameModeController.ShowPartyPicker` (the string is in the install's navbar.gfx): the engine's ShowPartyPickerMessage (messages.csv;
    // the explore mode's and GameModeGUI's handler 0x007183A0), the same message ShowPartyPickerGUI sends (0x006635E0), so the
    // same request. The handler tests no status.
    if matches!(name, "ShowPartyPicker" | "ShowPartyPickerMessage") {
        world.interface.set_game_mode(GameMode::PartyPicker, false); // CALL 0x007183B1
        return true;
    }
    let status = world.interface.party_picker;
    let Some(picker) = t.picker.as_mut() else {
        return false;
    };
    match name {
        "UnselectPartyMember" | "UnselectPartyMemberMessage" => {
            if let Ok(slot) = args.trim().parse::<usize>()
                && !crate::screens::picker_unselect_slot(world, &mut picker.chosen, status, slot)
            {
                // Nothing deselected: the Click (0x00767100).
                t.gui_sounds.push(crate::screens::PICKER_CLICK);
            }
        }
        "ClearPartyPicker" | "ClearPartyPickerMessage" => {
            // A Click for each slot that deselected nothing (0x00767284).
            let clicks = crate::screens::picker_clear(world, &mut picker.chosen, status);
            t.gui_sounds
                .extend(std::iter::repeat_n(crate::screens::PICKER_CLICK, clicks));
        }
        "PanCameraLeft" | "PanCameraLeftMessage" => picker.pans.push(-1.0),
        "PanCameraRight" | "PanCameraRightMessage" => picker.pans.push(1.0),
        "SelectPartyMemberUnderCursorMessage" => {
            if let Some((o, _, _)) = picker.over.clone()
                && crate::screens::picker_toggle(world, &mut picker.chosen, status, o)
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
            let picker = t.picker.as_ref().unwrap();
            let offered = crate::screens::picker_offered(world, &picker.order);
            crate::screens::picker_submit(world, &offered, &picker.chosen);
            handle_message_exit_party_picker_message(t);
        }
        // Escape raises no event at all (DAOLib PARTY.md:403).
        "ExitPartyPickerMessage" => handle_message_exit_party_picker_message(t),
        _ => return false,
    }
    true
}

/// `HandleMessage_ExitPartyPickerMessage` (0x00765960): the cover scene 0x22 shown (its byte cleared, OnShow 0x007281C0), the
/// closing flag set and its wait begun (+0xD4 = 0); the mode finishes in the host's closing step. No test of the state: a second exit
/// shows the scene again and begins the wait again.
pub fn handle_message_exit_party_picker_message(t: &mut Tree) {
    if !t.up(Screen::FadeToBlackLoading) {
        t.pushed.push(Screen::FadeToBlackLoading);
    }
    t.fade_complete = false;
    t.picker_phase = crate::mode_effects::PartyPickerPhase {
        closing: true,
        ..Default::default()
    };
}

/// The cover's message: `GUIFadeToBlackLoading.FadeComplete` (the movie's fscommand, load_fade.gfx's string; the message
/// `FadeCompleteMessage`, handler 0x007281B0) sets the scene's byte at +0xC0. The movie is the sender: the string is in the install's
/// load_fade.gfx.
pub fn fade_message(message: &str, t: &mut Tree) -> bool {
    let name = message.split_once(' ').map_or(message, |(n, _)| n);
    let name = name.strip_prefix("GUIFadeToBlackLoading.").unwrap_or(name);
    if matches!(name, "FadeComplete" | "FadeCompleteMessage") {
        t.fade_complete = true;
        return true;
    }
    false
}

/// The pause the scene's show finds, which it lifts (`GUIPartyPicker::OnShow` 0x0072B5B0); its `Close` (0x0072B550) puts it back.
pub fn kept_pause_lifted(world: &mut World) -> bool {
    let kept = world.paused();
    world.set_paused(false); // 0x0072B5E6
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `GUIPartyPicker::OnShow` 0x0072B5B0 keeps the pause and lifts it; `Close` 0x0072B550 puts it back.
    #[test]
    fn the_pickers_scene_lifts_the_pause_and_gives_it_back() {
        let mut world = World::default();
        world.set_paused(true);
        let kept = kept_pause_lifted(&mut world);
        assert!(kept);
        assert!(!world.paused());
        world.set_paused(kept);
        assert!(world.paused());
    }

    /// `HandleMessage_ExitPartyPickerMessage` (0x00765960): the cover scene shown and its byte cleared, the closing begun;
    /// a second exit begins the wait again and shows no second cover.
    #[test]
    fn exit_party_picker_0x00765960_shows_the_cover_and_begins_the_close() {
        let mut t = Tree {
            fade_complete: true,
            ..Default::default()
        };
        handle_message_exit_party_picker_message(&mut t);
        assert!(t.up(Screen::FadeToBlackLoading));
        assert!(!t.fade_complete);
        assert!(t.picker_phase.closing && !t.picker_phase.opening);
        t.fade_complete = true;
        handle_message_exit_party_picker_message(&mut t);
        assert!(!t.fade_complete, "the byte is cleared again");
        let covers = t.pushed.iter().filter(|s| **s == Screen::FadeToBlackLoading).count();
        assert_eq!(covers, 1);
    }

    /// `FadeCompleteMessage`'s handler (0x007281B0) sets the cover's byte; another of the cover's messages is not taken.
    #[test]
    fn fade_complete_0x007281b0_sets_the_covers_byte() {
        let mut t = Tree::default();
        assert!(!fade_message("GUIFadeToBlackLoading.Other", &mut t));
        assert!(!t.fade_complete);
        assert!(fade_message("GUIFadeToBlackLoading.FadeComplete", &mut t));
        assert!(t.fade_complete);
    }

    /// `SubmitPartyChanges` is ignored while the mode opens (+0xA0, 0x0076708C) or leaves (+0xA1, 0x00767060): the message
    /// is taken and nothing is done.
    #[test]
    fn submit_party_changes_is_ignored_while_the_mode_opens_or_leaves() {
        for (opening, closing) in [(true, false), (false, true)] {
            let mut world = World::default();
            let mut t = Tree {
                picker: Some(PickerView::default()),
                ..Default::default()
            };
            t.picker_phase.opening = opening;
            t.picker_phase.closing = closing;
            let mut log = Vec::new();
            assert!(message(
                "GameModeController.SubmitPartyChanges",
                &mut t,
                &mut world,
                &mut log
            ));
            assert!(!t.up(Screen::FadeToBlackLoading), "no exit");
            assert_eq!(t.picker_phase.closing, closing);
        }
    }

    /// The picker's own messages are taken only while its view is up; `ShowPartyPicker` always is, its handler (0x007183A0)
    /// filing the mode's request with no test of a status.
    #[test]
    fn show_party_picker_0x007183a0_is_taken_with_no_picker_up() {
        let mut world = World::default();
        let mut t = Tree::default();
        let mut log = Vec::new();
        assert!(!message(
            "GameModeController.ClearPartyPicker",
            &mut t,
            &mut world,
            &mut log
        ));
        assert!(message(
            "GameModeController.ShowPartyPicker",
            &mut t,
            &mut world,
            &mut log
        ));
    }
}
