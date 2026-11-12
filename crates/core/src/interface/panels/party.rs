//! The party picker's screen (#147): what it shows (`PartyPicker.*`) and when the mode controller takes its request. Moved from the
//! app's ui/party.rs (#392); the open and close rules are [`crate::screens`].

use crate::GameMode;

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

/// Whether the mode controller takes a request for the picker's mode now (0x00640C60, DAOLib dev/CUTSCENES.md "Who takes
/// it"): the picker's request is on the stack, so the current mode takes it where it is a base mode (slot 10: explore, combat,
/// dead, fixed, fly-cam), or finished (slot 11), or interruptible (slot 12) (0x00640C84-0x00640CC1). GameModeGUI is interruptible
/// while a full-screen screen is up (0x00718740) and finished once it is closed (0x00718730), and GameModeCharGen the same by its
/// byte +2 (0x00719260 and 0x00719250): either way they take it. A conversation, the start menu and a cutscene (until it has
/// ended: `IsFinished` 0x006922D0) override neither slot, so their stubs answer false and the request waits; a movie
/// (`IsFinished` 0x006DC3A0) and loading (0x006C51E0, 0x006C58C0) answer from state the host holds, which this takes as not yet.
pub fn mode_takes_picker(mode: GameMode) -> bool {
    mode.is_base() || matches!(mode, GameMode::Gui | GameMode::CharGen)
}
