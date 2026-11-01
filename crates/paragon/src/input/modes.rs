//! The modes' gate (`InputModes`, DAOLib dev/INPUT.md "The modes' groups"; which groups are on when, read for #352):
//! a numbered input is down, and a key's message text is sent, only when the groups on now let it through.
//!
//! - **The groups** are `RegisterInputMessages`' (0x006DC900, tables.rs's [`GROUP_RULES`]): each allows some inputs and
//!   texts, bars others, and may bar every input or text it does not allow, or allow every text.
//! - **Which are on**: three slots and a set. A group goes into one or the other, never both
//!   (`Activate` 0x00890CA0 refuses a group in the set, `Push` 0x00890D40 one in a slot); a refused one is dropped.
//!   - [`Slot::GameMode`] (+0xB0): the game mode's group, put by the mode's Enter and taken by its Leave. The
//!     conversation's goes on at its first line (0x00691716), not on entering the mode. CharGen's Leave takes only
//!     `GameModeCharGen`, so `GameModeCharGen_LevelUp` stays until the next mode's Enter replaces it.
//!   - [`Slot::Interface`] (+0xB4): the top of the interface's context stack (`GuiFSCommand::PushContext`, `PopContext`).
//!   - [`Slot::Cursor`] (+0xB8): what the cursor is over, chosen every frame by the explore and combat modes'
//!     `UpdateInputContext` (0x00710120). The other modes only put and take `CursorOverGUI` (0x00694730), so a cursor
//!     group the explore mode left stays on through a conversation, a cutscene or a screen.
//!   - The set (+0xBC): the console, a focused text field (`GUITextInput`), the controlled creature's
//!     `Effect_DisableInput` and `Effect_DisableMovement`, `TrainingTutorialMode`, `PostCutsceneInputFilter` (2 s after a
//!     conversation or a cutscene) and the movies' `ActivateContext` names.
//! - **The walk** (`AllowsInput` 0x0088EDE0 and `AllowsText` 0x0088F430, one code): a group on that bars it answers no at
//!   once; else yes when one allows it; no group on, no. So the answer does not depend on the order of the walk.
//! - **When it is asked**: a numbered input when it is read (`IsDown`, `AxisPair`); a key's message text when the
//!   mapper collects the frame's messages (0x0087C950, `AllowsText`'s one caller), a barred one dropped, not kept.

use super::tables::{GROUP_RULES, Group, NumberedInput, Rule};
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;

/// The three slots of the groups on (+0xB0, +0xB4, +0xB8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    GameMode = 0,
    /// The interface's context stack's top. Not fed yet: the movies' `CreateContext`, `PushContext` and
    /// `ActivateContext` fscommands (gui.rs) make groups by name at run time, which the gate does not take yet (#352).
    #[allow(dead_code)]
    Interface = 1,
    Cursor = 2,
}

/// One group's rules, folded from `RegisterInputMessages`' calls.
#[derive(Debug, Default)]
struct Rules {
    allowed_inputs: HashSet<NumberedInput>,
    barred_inputs: HashSet<NumberedInput>,
    allowed_texts: HashSet<&'static str>,
    barred_texts: HashSet<&'static str>,
    /// Byte +1: every input not allowed is barred.
    bar_other_inputs: bool,
    /// Byte +0: every text not allowed is barred.
    bar_other_texts: bool,
    /// Byte +0x2C: every text is allowed (0x0088E690).
    allow_all_texts: bool,
}

impl Rules {
    /// `InputModeGroup::AllowsInput` (0x0088EC00).
    fn allows_input(&self, input: NumberedInput) -> bool {
        self.allowed_inputs.contains(&input)
    }

    /// `BarsInput` (0x0088EC40).
    fn bars_input(&self, input: NumberedInput) -> bool {
        self.barred_inputs.contains(&input) || self.bar_other_inputs && !self.allows_input(input)
    }

    /// `AllowsText` (0x0088F1D0).
    fn allows_text(&self, text: &str) -> bool {
        self.allow_all_texts || self.allowed_texts.contains(text)
    }

    /// `BarsText` (0x0088F220).
    fn bars_text(&self, text: &str) -> bool {
        self.barred_texts.contains(text) || self.bar_other_texts && !self.allows_text(text)
    }
}

/// The groups' rules and the groups on now.
#[derive(Resource, Debug)]
pub struct InputModes {
    rules: HashMap<Group, Rules>,
    slots: [Option<Group>; 3],
    pushed: HashSet<Group>,
}

impl Default for InputModes {
    fn default() -> Self {
        let mut rules: HashMap<Group, Rules> = Group::ALL.iter().map(|g| (*g, Rules::default())).collect();
        for (group, rule) in GROUP_RULES {
            let r = rules.get_mut(group).expect("every group is defined");
            match *rule {
                Rule::AllowText(t) => _ = r.allowed_texts.insert(t),
                Rule::BarText(t) => _ = r.barred_texts.insert(t),
                Rule::AllowInput(i) => _ = r.allowed_inputs.insert(i),
                Rule::BarInput(i) => _ = r.barred_inputs.insert(i),
                Rule::BarOtherTexts => r.bar_other_texts = true,
                Rule::BarOtherInputs => r.bar_other_inputs = true,
                Rule::AllowAllTexts => r.allow_all_texts = true,
            }
        }
        Self {
            rules,
            slots: [None; 3],
            pushed: HashSet::default(),
        }
    }
}

impl InputModes {
    /// `Activate` (0x00890CA0): the group into the slot, in place of what was there, unless it is in the set.
    pub fn activate(&mut self, slot: Slot, group: Group) {
        if !self.pushed.contains(&group) {
            self.slots[slot as usize] = Some(group);
        }
    }

    /// `Deactivate` (0x00890DB0): the slot emptied if it holds this group.
    pub fn deactivate(&mut self, slot: Slot, group: Group) {
        if self.slots[slot as usize] == Some(group) {
            self.slots[slot as usize] = None;
        }
    }

    /// `Push` (0x00890D40): the group into the set, unless it is in a slot.
    pub fn push(&mut self, group: Group) {
        if !self.slots.contains(&Some(group)) {
            self.pushed.insert(group);
        }
    }

    /// `Pop` (0x0088F8B0): the group out of the set.
    pub fn pop(&mut self, group: Group) {
        self.pushed.remove(&group);
    }

    /// The group in a slot.
    #[cfg(test)]
    fn slot(&self, slot: Slot) -> Option<Group> {
        self.slots[slot as usize]
    }

    /// Whether the group is in the set.
    #[cfg(test)]
    fn is_pushed(&self, group: Group) -> bool {
        self.pushed.contains(&group)
    }

    fn on(&self) -> impl Iterator<Item = &Rules> {
        self.slots
            .iter()
            .flatten()
            .chain(self.pushed.iter())
            .filter_map(|g| self.rules.get(g))
    }

    /// `AllowsInput` (0x0088EDE0): no group on bars the input and one allows it.
    pub fn allows_input(&self, input: NumberedInput) -> bool {
        !self.on().any(|r| r.bars_input(input)) && self.on().any(|r| r.allows_input(input))
    }

    /// `AllowsText` (0x0088F430): no group on bars the message text and one allows it.
    pub fn allows_text(&self, text: &str) -> bool {
        !self.on().any(|r| r.bars_text(text)) && self.on().any(|r| r.allows_text(text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_on_lets_nothing_through() {
        let modes = InputModes::default();
        assert!(!modes.allows_input(NumberedInput::MoveCharacterForward));
        assert!(!modes.allows_text("SkipCutsceneMessage"));
    }

    #[test]
    fn the_explore_mode_takes_its_own_and_not_a_cutscenes() {
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        assert!(modes.allows_text("SaveGameMessage -1 2"));
        assert!(!modes.allows_text("SkipCutsceneMessage"));
        modes.activate(Slot::GameMode, Group::GameModeCutscene);
        assert!(modes.allows_text("SkipCutsceneMessage"));
        assert!(!modes.allows_text("SaveGameMessage -1 2"));
    }

    #[test]
    fn a_group_is_in_a_slot_or_the_set_never_both() {
        let mut modes = InputModes::default();
        modes.push(Group::Console);
        modes.activate(Slot::Interface, Group::Console);
        assert_eq!(modes.slot(Slot::Interface), None);
        modes.pop(Group::Console);
        modes.activate(Slot::Interface, Group::Console);
        modes.push(Group::Console);
        assert!(!modes.is_pushed(Group::Console));
        modes.deactivate(Slot::Interface, Group::GameModeExplore);
        assert_eq!(modes.slot(Slot::Interface), Some(Group::Console));
    }

    #[test]
    fn disable_all_bars_what_the_explore_mode_allows() {
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        assert!(modes.allows_text("SaveGameMessage -1 2"));
        modes.push(Group::DisableAll);
        assert!(!modes.allows_text("SaveGameMessage -1 2"));
    }
}
