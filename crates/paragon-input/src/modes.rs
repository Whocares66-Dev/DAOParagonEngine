//! The modes' gate (`InputModes`, DAOLib dev/INPUT.md "The modes' groups"; which groups are on when, read for #352):
//! a numbered input is down, and a key's message text is sent, only when the groups on now let it through.
//!
//! - **The groups** are named. `RegisterInputMessages` (0x006DC900, tables.rs's [`GROUP_RULES`]) makes the engine's,
//!   each allowing some inputs and texts, barring others, and maybe barring every input or text it does not allow, or
//!   allowing every text; the interface's movies make their own by name (`CreateContext`, `EnableGameMessage`,
//!   `BlockGameMessage`, `BlockGameMessagesByDefault`; DAOLib dev/GUI.md's fscommand table).
//! - **Which are on**: three slots and a set. A group goes into one or the other, never both (`Activate` 0x00890CA0
//!   refuses a group in the set, `Push` 0x00890D40 one in a slot); a refused one is dropped, as is a name no group has.
//!   - [`Slot::GameMode`] (+0xB0): the game mode's group, put by the mode's Enter and taken by its Leave (the switch's,
//!     explore.rs). The conversation's goes on at its first line (0x00691716), which its Enter shows in the same
//!     switch. CharGen's Leave takes only `GameModeCharGen`, so `GameModeCharGen_LevelUp` stays until the next mode's
//!     Enter replaces it.
//!   - [`Slot::Interface`] (+0xB4): the top of the interface's context stack (`PushContext` 0x005205A0, `PopContext`
//!     0x0051FA40, which takes the name off the stack and puts back the one under it).
//!   - [`Slot::Cursor`] (+0xB8): what the cursor is over, chosen every frame by the explore and combat modes'
//!     `UpdateInputContext` (0x00710120). The other modes only put and take `CursorOverGUI` (0x00694730), so a cursor
//!     group the explore mode left stays on through a conversation, a cutscene or a screen.
//!   - The set (+0xBC): the console, a focused text field (`GUITextInput`), the controlled creature's
//!     `Effect_DisableInput` and `Effect_DisableMovement`, `TrainingTutorialMode`, `PostCutsceneInputFilter` (2 s after
//!     a conversation or a cutscene) and the movies' `ActivateContext` names.
//! - **The walk** (`AllowsInput` 0x0088EDE0 and `AllowsText` 0x0088F430, one code): a group on that bars it answers no
//!   at once; else yes when one allows it; no group on, no. So the answer does not depend on the order of the walk.
//! - **When it is asked**: a numbered input when it is read (`IsDown`, `AxisPair`); a key's message text when the
//!   mapper collects the frame's messages (0x0087C950, `AllowsText`'s one caller), a barred one dropped, not kept.

mod contexts;
mod rules;

use self::rules::{Decision, Rules};
use crate::tables::{GROUP_RULES, Group, NumberedInput, Rule};
use std::collections::{HashMap, HashSet};

/// The three slots of the groups on (+0xB0, +0xB4, +0xB8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    GameMode = 0,
    Interface = 1,
    Cursor = 2,
}

/// A group, by its place among the groups made: the engine's first, in [`Group`]'s order, then the movies'.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GroupId(u16);

impl From<Group> for GroupId {
    fn from(group: Group) -> Self {
        Self(group as u16)
    }
}

/// The groups, their rules and which are on now.
#[derive(Debug)]
pub struct InputModes {
    groups: Vec<Rules>,
    by_name: HashMap<Box<str>, GroupId>,
    slots: [Option<GroupId>; 3],
    pushed: HashSet<GroupId>,
    /// The interface's context stack (0x00C315BC): names, a group's or not, its top's group in [`Slot::Interface`].
    contexts: Vec<Box<str>>,
}

impl Default for InputModes {
    fn default() -> Self {
        let mut modes = Self {
            groups: Vec::new(),
            by_name: HashMap::default(),
            slots: [None; 3],
            pushed: HashSet::default(),
            contexts: Vec::new(),
        };
        for group in Group::ALL {
            let id = modes.create(group.name());
            debug_assert_eq!(id, GroupId::from(group));
        }
        for &(group, rule) in GROUP_RULES {
            modes.rules_mut(group).register(rule);
        }
        // Improvement over the exe. Paragon polls gamepads on desktop. While aiming,
        // East cancels and must not also issue a secondary action on the selection.
        for cursor in [
            Group::TargetingModeOverValidTarget,
            Group::TargetingModeOverInvalidTarget,
            Group::TargetingModeOverGUI,
        ] {
            let rules = modes.rules_mut(cursor);
            rules.register(Rule::BarText("PerformSecondaryActionOnTargetMessage"));
            rules.register(Rule::BarText("PerformDefaultActionOnTargetMessage"));
        }
        modes
    }
}

impl InputModes {
    /// The group of a name, made if there is none (0x00890AE0, `CreateContext` 0x0051BF70's).
    pub fn create(&mut self, name: &str) -> GroupId {
        if let Some(id) = self.by_name.get(name) {
            return *id;
        }
        let id = GroupId(self.groups.len() as u16);
        self.groups.push(Rules::default());
        self.by_name.insert(name.into(), id);
        id
    }

    /// The group of a name, if one was made.
    pub fn named(&self, name: &str) -> Option<GroupId> {
        self.by_name.get(name).copied()
    }

    fn rules_mut(&mut self, group: impl Into<GroupId>) -> &mut Rules {
        &mut self.groups[group.into().0 as usize]
    }

    /// `InputModeGroup::Allow` (0x0088F810, `EnableGameMessage` 0x0051C1B0's): the group lets the text through.
    pub fn allow_text(&mut self, group: GroupId, text: &str) {
        self.rules_mut(group).allow_text(text);
    }

    /// 0x0088F860 (`BlockGameMessage` 0x0051C2A0's): the group stops the text.
    pub fn bar_text(&mut self, group: GroupId, text: &str) {
        self.rules_mut(group).bar_text(text);
    }

    /// `BlockGameMessagesByDefault` (0x0051C390): the group stops every text it does not allow.
    pub fn block_game_messages_by_default(&mut self, group: GroupId) {
        self.rules_mut(group).block_other_texts();
    }

    /// `Activate` (0x00890CA0): the group into the slot, in place of what was there, unless it is in the set.
    pub fn activate(&mut self, slot: Slot, group: impl Into<GroupId>) {
        let group = group.into();
        if !self.pushed.contains(&group) {
            self.slots[slot as usize] = Some(group);
        }
    }

    /// `Deactivate` (0x00890DB0): the slot emptied if it holds this group.
    pub fn deactivate(&mut self, slot: Slot, group: impl Into<GroupId>) {
        if self.slots[slot as usize] == Some(group.into()) {
            self.slots[slot as usize] = None;
        }
    }

    /// `Push` (0x00890D40): the group into the set, unless it is in a slot.
    pub fn push(&mut self, group: impl Into<GroupId>) {
        let group = group.into();
        if !self.slots.contains(&Some(group)) {
            self.pushed.insert(group);
        }
    }

    /// `Pop` (0x0088F8B0): the group out of the set.
    pub fn pop(&mut self, group: impl Into<GroupId>) {
        self.pushed.remove(&group.into());
    }

    /// The group in a slot.
    pub fn slot(&self, slot: Slot) -> Option<GroupId> {
        self.slots[slot as usize]
    }

    /// Whether the group is in the set.
    pub fn is_pushed(&self, group: impl Into<GroupId>) -> bool {
        self.pushed.contains(&group.into())
    }

    fn allows(&self, decide: impl Fn(&Rules) -> Decision) -> bool {
        let mut allowed = false;
        for group in self.slots.iter().flatten().chain(&self.pushed) {
            match decide(&self.groups[group.0 as usize]) {
                Decision::Bar => return false,
                Decision::Allow => allowed = true,
                Decision::Unspecified => {}
            }
        }
        allowed
    }

    /// `AllowsInput` (0x0088EDE0): no group on bars the input and one allows it.
    pub fn allows_input(&self, input: NumberedInput) -> bool {
        self.allows(|rules| rules.input(input))
    }

    /// `AllowsText` (0x0088F430): no group on bars the message text and one allows it.
    pub fn allows_text(&self, text: &str) -> bool {
        self.allows(|rules| rules.text(text))
    }
}

#[cfg(test)]
mod tests;
