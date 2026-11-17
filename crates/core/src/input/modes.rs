//! The modes' gate (`InputModes`, DAOLib dev/INPUT.md "The modes' groups"; which groups are on when, read for #352):
//! a numbered input is down, and a key's message text is sent, only when the groups on now let it through.
//!
//! - **The groups** are named. `RegisterInputMessages` (0x006DC900, tables.rs's [`GROUP_RULES`]) makes the engine's,
//!   each allowing some inputs and texts, barring others, and maybe barring every input or text it does not allow, or
//!   allowing every text; the interface's movies make their own by name (`CreateContext`, `EnableGameMessage`,
//!   `BlockGameMessage`, `BlockGameMessagesByDefault`; DAOLib dev/GUI.md's fscommand table).
//! - **Which are on**: three slots and a set. A group goes into one or the other, never both
//!   (`Activate` 0x00890CA0 refuses a group in the set, `Push` 0x00890D40 one in a slot); a refused one is dropped, as is
//!   a name no group has.
//!   - [`Slot::GameMode`] (+0xB0): the game mode's group, put by the mode's Enter and taken by its Leave (the switch's,
//!     explore.rs). The conversation's goes on at its first line (0x00691716), which its Enter shows in the same switch.
//!     CharGen's Leave takes only `GameModeCharGen`, so `GameModeCharGen_LevelUp` stays until the next mode's Enter
//!     replaces it.
//!   - [`Slot::Interface`] (+0xB4): the top of the interface's context stack (`PushContext` 0x005205A0, `PopContext`
//!     0x0051FA40, which takes the name off the stack and puts back the one under it).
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

/// One group's rules.
#[derive(Debug, Default)]
struct Rules {
    allowed_inputs: HashSet<NumberedInput>,
    barred_inputs: HashSet<NumberedInput>,
    allowed_texts: HashSet<Box<str>>,
    barred_texts: HashSet<Box<str>>,
    /// Byte +1: every input not allowed is barred.
    bar_other_inputs: bool,
    /// Byte +0: every text not allowed is barred (`BlockGameMessagesByDefault` 0x0051C390 sets it too).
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
        for (group, rule) in GROUP_RULES {
            let r = modes.rules_mut(*group);
            match *rule {
                Rule::AllowText(t) => _ = r.allowed_texts.insert(t.into()),
                Rule::BarText(t) => _ = r.barred_texts.insert(t.into()),
                Rule::AllowInput(i) => _ = r.allowed_inputs.insert(i),
                Rule::BarInput(i) => _ = r.barred_inputs.insert(i),
                Rule::BarOtherTexts => r.bar_other_texts = true,
                Rule::BarOtherInputs => r.bar_other_inputs = true,
                Rule::AllowAllTexts => r.allow_all_texts = true,
            }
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
        self.rules_mut(group).allowed_texts.insert(text.into());
    }

    /// 0x0088F860 (`BlockGameMessage` 0x0051C2A0's): the group stops the text.
    pub fn bar_text(&mut self, group: GroupId, text: &str) {
        self.rules_mut(group).barred_texts.insert(text.into());
    }

    /// `BlockGameMessagesByDefault` (0x0051C390): the group stops every text it does not allow.
    pub fn block_game_messages_by_default(&mut self, group: GroupId) {
        self.rules_mut(group).bar_other_texts = true;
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

    /// `PushContext` (0x005205A0): the name onto the interface's stack, whether a group has it or not, and its group, if
    /// one has it now, into the slot (`Activate` 0x00890CA0 by name).
    pub fn push_context(&mut self, name: &str) {
        self.contexts.push(name.into());
        if let Some(group) = self.named(name) {
            self.activate(Slot::Interface, group);
        }
    }

    /// `PopContext` (0x0051FA40): the stack cut at the name's first place from the bottom (0x0051F550), it and all above
    /// it gone (0x0051F910), and the name now on top put in the slot (`Activate` 0x00890CA0), or, the stack empty, the
    /// popped name taken from it (`Deactivate` 0x00890DB0). One stack for the whole interface, by name: a movie's pushes
    /// above its own context go with it. Both are by name, the group looked up at the pop: a name no group has changes
    /// no slot, though it is on the stack and its pop cuts it.
    pub fn pop_context(&mut self, name: &str) {
        let Some(at) = self.contexts.iter().position(|n| &**n == name) else {
            return;
        };
        self.contexts.truncate(at);
        match self.contexts.last() {
            Some(top) => {
                if let Some(group) = self.named(top) {
                    self.activate(Slot::Interface, group);
                }
            }
            None => {
                if let Some(group) = self.named(name) {
                    self.deactivate(Slot::Interface, group);
                }
            }
        }
    }

    /// The group in a slot.
    #[cfg(test)]
    pub(crate) fn slot(&self, slot: Slot) -> Option<GroupId> {
        self.slots[slot as usize]
    }

    /// Whether the group is in the set.
    pub fn is_pushed(&self, group: impl Into<GroupId>) -> bool {
        self.pushed.contains(&group.into())
    }

    fn on(&self) -> impl Iterator<Item = &Rules> {
        self.slots
            .iter()
            .flatten()
            .chain(self.pushed.iter())
            .map(|g| &self.groups[g.0 as usize])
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

    /// `Activate` (0x00890CA0) stores only at +0xB0 indexed by the slot (0x00890D2A): the other slots and the set keep
    /// what they hold.
    #[test]
    fn activate_changes_only_the_slot_it_is_given() {
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        modes.activate(Slot::Cursor, Group::CursorOverFriendlyNPC);
        modes.push(Group::Console);
        modes.activate(Slot::Interface, Group::TutorialActive);
        assert_eq!(modes.slot(Slot::Interface), Some(Group::TutorialActive.into()));
        assert_eq!(modes.slot(Slot::GameMode), Some(Group::GameModeExplore.into()));
        assert_eq!(modes.slot(Slot::Cursor), Some(Group::CursorOverFriendlyNPC.into()));
        assert!(modes.is_pushed(Group::Console));
        modes.activate(Slot::GameMode, Group::GameModeCutscene);
        assert_eq!(modes.slot(Slot::GameMode), Some(Group::GameModeCutscene.into()));
        assert_eq!(modes.slot(Slot::Interface), Some(Group::TutorialActive.into()));
        assert_eq!(modes.slot(Slot::Cursor), Some(Group::CursorOverFriendlyNPC.into()));
    }

    /// A group in the set is refused (the set's find at 0x00890CE9, JNZ 0x00890D07): the slot keeps the group it held and
    /// the refused one stays in the set.
    #[test]
    fn activate_of_a_group_in_the_set_keeps_the_slots_group() {
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        modes.push(Group::GameModeCutscene);
        modes.activate(Slot::GameMode, Group::GameModeCutscene);
        assert_eq!(modes.slot(Slot::GameMode), Some(Group::GameModeExplore.into()));
        assert!(modes.is_pushed(Group::GameModeCutscene));
        // Out of the set, the same call puts it in the slot.
        modes.pop(Group::GameModeCutscene);
        modes.activate(Slot::GameMode, Group::GameModeCutscene);
        assert_eq!(modes.slot(Slot::GameMode), Some(Group::GameModeCutscene.into()));
    }

    /// `Deactivate` (0x00890DB0) empties a slot holding the group (compare 0x00890DEF, store of 0 at 0x00890DFF): its
    /// rules no longer gate anything.
    #[test]
    fn deactivate_empties_the_slot_holding_the_group() {
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        assert!(modes.allows_text("SaveGameMessage -1 2"));
        modes.deactivate(Slot::GameMode, Group::GameModeExplore);
        assert_eq!(modes.slot(Slot::GameMode), None);
        assert!(!modes.allows_text("SaveGameMessage -1 2"));
    }

    /// A slot holding another group, or none, keeps it (JNZ 0x00890DFD), even when the named group sits in another slot.
    #[test]
    fn deactivate_keeps_a_slot_holding_another_group() {
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeCutscene);
        modes.activate(Slot::Interface, Group::GameModeExplore);
        modes.deactivate(Slot::GameMode, Group::GameModeExplore);
        assert_eq!(modes.slot(Slot::GameMode), Some(Group::GameModeCutscene.into()));
        assert_eq!(modes.slot(Slot::Interface), Some(Group::GameModeExplore.into()));
        modes.deactivate(Slot::Cursor, Group::GameModeExplore);
        assert_eq!(modes.slot(Slot::Cursor), None);
        assert_eq!(modes.slot(Slot::Interface), Some(Group::GameModeExplore.into()));
    }

    /// Only the given slot changes (the store indexes +0xB0 by the slot); the set at +0xBC is never read or written.
    #[test]
    fn deactivate_leaves_the_other_slots_and_the_set() {
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        modes.activate(Slot::Interface, Group::TutorialActive);
        modes.activate(Slot::Cursor, Group::CursorOverFriendlyNPC);
        modes.push(Group::Console);
        modes.deactivate(Slot::Interface, Group::TutorialActive);
        assert_eq!(modes.slot(Slot::Interface), None);
        assert_eq!(modes.slot(Slot::GameMode), Some(Group::GameModeExplore.into()));
        assert_eq!(modes.slot(Slot::Cursor), Some(Group::CursorOverFriendlyNPC.into()));
        assert!(modes.is_pushed(Group::Console));
        // Naming a group in the set leaves it there.
        modes.deactivate(Slot::Interface, Group::Console);
        assert!(modes.is_pushed(Group::Console));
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
        assert_eq!(modes.slot(Slot::Interface), Some(Group::Console.into()));
    }

    #[test]
    fn disable_all_bars_what_the_explore_mode_allows() {
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        assert!(modes.allows_text("SaveGameMessage -1 2"));
        modes.push(Group::DisableAll);
        assert!(!modes.allows_text("SaveGameMessage -1 2"));
    }

    #[test]
    fn a_movies_context_is_made_by_name_and_stacked() {
        let mut modes = InputModes::default();
        assert_eq!(modes.named("GameModeExplore"), Some(Group::GameModeExplore.into()));
        let a = modes.create("InventoryContext");
        assert_eq!(modes.create("InventoryContext"), a);
        modes.allow_text(a, "SelectResponseMessage 3");
        modes.block_game_messages_by_default(a);
        modes.push_context("InventoryContext");
        assert!(modes.allows_text("SelectResponseMessage 3"));
        assert!(!modes.allows_text("SaveGameMessage -1 2"));
        let b = modes.create("PopupContext");
        modes.push_context("PopupContext");
        assert_eq!(modes.slot(Slot::Interface), Some(b));
        modes.pop_context("PopupContext");
        assert_eq!(modes.slot(Slot::Interface), Some(a));
        modes.pop_context("InventoryContext");
        assert_eq!(modes.slot(Slot::Interface), None);
        // A pop takes what is above it too; with nothing left, only the popped name is deactivated (0x0051FA40), so a
        // group pushed above it stays in the slot.
        modes.push_context("InventoryContext");
        modes.push_context("PopupContext");
        modes.pop_context("InventoryContext");
        assert_eq!(modes.slot(Slot::Interface), Some(b));
    }

    #[test]
    fn create_context_makes_a_new_name_a_group_with_default_rules() {
        let mut modes = InputModes::default();
        assert_eq!(modes.named("InventoryContext"), None);
        let a = modes.create("InventoryContext");
        assert_eq!(modes.named("InventoryContext"), Some(a));
        // A new group (0x0088FBF0) bars nothing: beside the explore mode, the mode's text still goes through.
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        modes.push(a);
        assert!(modes.allows_text("SaveGameMessage -1 2"));
        // And it allows nothing: on alone, nothing goes through.
        modes.deactivate(Slot::GameMode, Group::GameModeExplore);
        assert!(!modes.allows_text("SaveGameMessage -1 2"));
        assert!(!modes.allows_input(NumberedInput::MoveCharacterForward));
    }

    #[test]
    fn create_context_keeps_a_named_group_as_it_is() {
        let mut modes = InputModes::default();
        let a = modes.create("InventoryContext");
        modes.allow_text(a, "SelectResponseMessage 3");
        assert_eq!(modes.create("InventoryContext"), a);
        modes.push(a);
        assert!(modes.allows_text("SelectResponseMessage 3"));
        // A built-in group's name keeps its rules too.
        assert_eq!(modes.create("GameModeExplore"), Group::GameModeExplore.into());
        modes.pop(a);
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        assert!(modes.allows_text("SaveGameMessage -1 2"));
    }

    #[test]
    fn create_context_names_the_group_by_its_argument_exactly() {
        let mut modes = InputModes::default();
        let a = modes.create("PopupContext");
        let b = modes.create("PopupContext2");
        let c = modes.create("popupcontext");
        assert_ne!(a, b);
        assert_ne!(a, c);
        assert_ne!(b, c);
        assert_eq!(modes.named("PopupContext"), Some(a));
        assert_eq!(modes.named("popupcontext"), Some(c));
    }

    /// A context that allows its own text alone, so the text says whether it is on.
    fn context(modes: &mut InputModes, name: &str, text: &str) -> GroupId {
        let g = modes.create(name);
        modes.allow_text(g, text);
        g
    }

    /// `VectorIndexOf` (0x0051F550) finds a name's first place from the bottom (0x004C53C0): `PopContext` cuts there, so a
    /// context pushed twice is popped with all above its lower copy, and the slot is emptied.
    #[test]
    fn pop_context_cuts_at_the_lowest_copy_of_the_name() {
        let mut modes = InputModes::default();
        context(&mut modes, "AContext", "AMessage");
        context(&mut modes, "BContext", "BMessage");
        modes.push_context("AContext");
        modes.push_context("BContext");
        modes.push_context("AContext");
        modes.pop_context("AContext");
        assert!(!modes.allows_text("AMessage"));
        assert!(!modes.allows_text("BMessage"));
        // The stack is empty: a push of b alone puts it, and its pop empties the slot.
        modes.push_context("BContext");
        assert!(modes.allows_text("BMessage"));
        modes.pop_context("BContext");
        assert!(!modes.allows_text("BMessage"));
    }

    /// A name not on the stack, the stack empty included, is not found (-1, 0x0051F5A7): `PopContext` changes nothing,
    /// not even a slot holding that group.
    #[test]
    fn pop_context_of_a_name_not_on_the_stack_changes_nothing() {
        let mut modes = InputModes::default();
        let a = context(&mut modes, "AContext", "AMessage");
        context(&mut modes, "BContext", "BMessage");
        modes.activate(Slot::Interface, a);
        modes.pop_context("AContext");
        assert!(modes.allows_text("AMessage"));
        modes.push_context("BContext");
        modes.pop_context("AContext");
        assert!(modes.allows_text("BMessage"));
        modes.push_context("BContext");
        assert!(modes.allows_text("BMessage"));
    }

    /// The name must be equal whole (`std::operator==` in 0x004C53C0): one that is a prefix of the context's is another
    /// group, not found on the stack.
    #[test]
    fn pop_context_finds_only_the_whole_name() {
        let mut modes = InputModes::default();
        let long = context(&mut modes, "PopupContext", "PopupMessage");
        let short = modes.create("Popup");
        assert_ne!(short, long);
        assert_eq!(modes.named("popupcontext"), None);
        modes.push_context("PopupContext");
        modes.pop_context("Popup");
        assert!(modes.allows_text("PopupMessage"));
        modes.pop_context("PopupContext");
        assert!(!modes.allows_text("PopupMessage"));
    }

    /// `EraseVectorRange` (0x0051F910), called by `PopContext` with the count to the end (0x0051FADF), takes the popped
    /// context and every one above it: a context above it is not on the stack after, so its own pop changes nothing.
    #[test]
    fn pop_context_erases_the_context_and_all_above_it() {
        let mut modes = InputModes::default();
        context(&mut modes, "AContext", "AMessage");
        context(&mut modes, "BContext", "BMessage");
        context(&mut modes, "CContext", "CMessage");
        modes.push_context("AContext");
        modes.push_context("BContext");
        modes.push_context("CContext");
        modes.pop_context("BContext");
        assert!(modes.allows_text("AMessage"));
        assert!(!modes.allows_text("BMessage"));
        assert!(!modes.allows_text("CMessage"));
        modes.pop_context("CContext");
        assert!(modes.allows_text("AMessage"));
    }

    /// The contexts under the popped one stay in their order: the one just under it is the top, put in the slot, and the
    /// next pop goes down to the one under that.
    #[test]
    fn pop_context_keeps_the_contexts_below_in_order() {
        let mut modes = InputModes::default();
        for (name, text) in [
            ("AContext", "AMessage"),
            ("BContext", "BMessage"),
            ("CContext", "CMessage"),
            ("DContext", "DMessage"),
        ] {
            context(&mut modes, name, text);
            modes.push_context(name);
        }
        modes.pop_context("CContext");
        assert!(modes.allows_text("BMessage"));
        assert!(!modes.allows_text("AMessage"));
        assert!(!modes.allows_text("DMessage"));
        modes.pop_context("BContext");
        assert!(modes.allows_text("AMessage"));
        assert!(!modes.allows_text("BMessage"));
    }

    /// A pop from the bottom (index 0) empties the stack (0x0051FAE8 erases from it to the end), and with the stack empty
    /// only the popped name's group is taken from the slot (`Deactivate` 0x00890DB0 clears the slot only when it holds
    /// that group): a context pushed above it keeps its group in the slot, though its name is gone, so its own pop
    /// changes nothing. A later push starts alone, and its pop empties the slot.
    #[test]
    fn pop_context_from_the_bottom_empties_the_stack() {
        let mut modes = InputModes::default();
        context(&mut modes, "AContext", "AMessage");
        context(&mut modes, "BContext", "BMessage");
        context(&mut modes, "CContext", "CMessage");
        modes.push_context("AContext");
        modes.push_context("BContext");
        modes.pop_context("AContext");
        assert!(!modes.allows_text("AMessage"));
        assert!(
            modes.allows_text("BMessage"),
            "B's group stays: Deactivate takes only A's"
        );
        modes.pop_context("BContext");
        assert!(
            modes.allows_text("BMessage"),
            "B's name was erased with A's: its pop finds nothing"
        );
        modes.push_context("CContext");
        assert!(modes.allows_text("CMessage"));
        modes.pop_context("CContext");
        assert!(!modes.allows_text("AMessage"));
        assert!(!modes.allows_text("BMessage"));
        assert!(!modes.allows_text("CMessage"));
    }

    /// `PopContext` (0x0051FA40) puts the new top's group in the slot by `Activate` (0x00890CA0), which refuses a group in
    /// the set: then the slot keeps what it held, the popped context's group.
    #[test]
    fn pop_context_puts_the_new_top_in_the_slot_unless_it_is_in_the_set() {
        let mut modes = InputModes::default();
        let a = context(&mut modes, "AContext", "AMessage");
        context(&mut modes, "BContext", "BMessage");
        modes.push_context("AContext");
        modes.push_context("BContext");
        modes.pop_context("BContext");
        assert!(modes.allows_text("AMessage"));
        assert!(!modes.allows_text("BMessage"));
        modes.push_context("BContext");
        modes.push(a);
        modes.pop_context("BContext");
        assert!(modes.allows_text("BMessage"));
    }

    /// The stack empty after the cut, `Deactivate` (0x00890DB0) takes the popped name's group only: a group a name above it
    /// put in the slot stays there, and is off the stack, so its own pop changes nothing.
    #[test]
    fn pop_context_to_empty_takes_only_the_popped_names_group() {
        let mut modes = InputModes::default();
        context(&mut modes, "AContext", "AMessage");
        context(&mut modes, "BContext", "BMessage");
        modes.push_context("AContext");
        modes.push_context("BContext");
        modes.pop_context("AContext");
        assert!(modes.allows_text("BMessage"));
        modes.pop_context("BContext");
        assert!(modes.allows_text("BMessage"));
    }

    /// The stack holds names (`PushContext` 0x005205A0 pushes before any lookup): a name no group has changes no slot, yet
    /// it is on the stack and its pop cuts what is above it.
    #[test]
    fn pop_context_of_a_name_no_group_has_still_cuts_the_stack() {
        let mut modes = InputModes::default();
        context(&mut modes, "AContext", "AMessage");
        context(&mut modes, "BContext", "BMessage");
        modes.push_context("AContext");
        modes.push_context("GhostContext");
        assert!(modes.allows_text("AMessage"));
        modes.push_context("BContext");
        modes.pop_context("GhostContext");
        assert!(modes.allows_text("AMessage"));
        assert!(!modes.allows_text("BMessage"));
        // At the bottom: its pop empties the stack and deactivates nothing, so the group above stays in the slot and is
        // off the stack.
        modes.pop_context("AContext");
        modes.push_context("GhostContext");
        modes.push_context("BContext");
        modes.pop_context("GhostContext");
        assert!(modes.allows_text("BMessage"));
        modes.pop_context("BContext");
        assert!(modes.allows_text("BMessage"));
    }

    /// The group is looked up by name at the pop: a name pushed before its group was made puts that group in the slot
    /// when a pop leaves it on top.
    #[test]
    fn pop_context_looks_the_new_top_up_by_name_at_the_pop() {
        let mut modes = InputModes::default();
        context(&mut modes, "AContext", "AMessage");
        modes.push_context("LateContext");
        modes.push_context("AContext");
        context(&mut modes, "LateContext", "LateMessage");
        modes.pop_context("AContext");
        assert!(modes.allows_text("LateMessage"));
        assert!(!modes.allows_text("AMessage"));
    }

    /// `Pop` (0x0088F8B0) erases the group from the set (0x00826850 at 0x0088F913): it is not pushed after, and its rules
    /// no longer count in the walk.
    #[test]
    fn pop_takes_a_pushed_group_out_of_the_set() {
        let mut modes = InputModes::default();
        let a = context(&mut modes, "AContext", "AMessage");
        modes.push(a);
        assert!(modes.allows_text("AMessage"));
        modes.pop(a);
        assert!(!modes.is_pushed(a));
        assert!(!modes.allows_text("AMessage"));
    }

    /// A group not in the set is not found (0x00512A10 gives the end) and nothing is erased (0x0088F90E): the groups
    /// pushed stay on.
    #[test]
    fn pop_of_a_group_not_in_the_set_changes_nothing() {
        let mut modes = InputModes::default();
        let a = context(&mut modes, "AContext", "AMessage");
        let b = context(&mut modes, "BContext", "BMessage");
        modes.push(a);
        modes.pop(b);
        assert!(modes.is_pushed(a));
        assert!(!modes.is_pushed(b));
        assert!(modes.allows_text("AMessage"));
        // Popped twice: the second finds nothing.
        modes.pop(a);
        modes.pop(a);
        assert!(!modes.is_pushed(a));
    }

    /// `Pop` touches only the set (+0xBC), never a slot: a group the explore mode's slot holds stays on after its pop.
    #[test]
    fn pop_leaves_a_group_in_a_slot_on() {
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        modes.pop(Group::GameModeExplore);
        assert!(modes.allows_text("SaveGameMessage -1 2"));
        let a = context(&mut modes, "AContext", "AMessage");
        modes.activate(Slot::Interface, a);
        modes.pop(a);
        assert!(modes.allows_text("AMessage"));
        // The slot still holds it, so a push is still refused (`Push` 0x00890D40).
        modes.push(a);
        assert!(!modes.is_pushed(a));
    }

    /// Only the group named is erased: the other groups in the set stay pushed and their rules still count.
    #[test]
    fn pop_takes_only_the_named_group() {
        let mut modes = InputModes::default();
        let a = context(&mut modes, "AContext", "AMessage");
        let b = context(&mut modes, "BContext", "BMessage");
        modes.push(a);
        modes.push(b);
        modes.pop(a);
        assert!(!modes.allows_text("AMessage"));
        assert!(modes.is_pushed(b));
        assert!(modes.allows_text("BMessage"));
        modes.push(Group::EffectDisableInput);
        modes.push(Group::EffectDisableMovement);
        modes.pop(Group::EffectDisableInput);
        assert!(!modes.is_pushed(Group::EffectDisableInput));
        assert!(modes.is_pushed(Group::EffectDisableMovement));
    }

    /// A name no group has is not found by `FindName` (0x0088ECA0), and the pop skips the rest (0x0088F8DF): the
    /// movies' `DeactivateContext` of such a name changes nothing and makes no group.
    #[test]
    fn pop_of_a_name_no_group_has_changes_nothing() {
        use crate::input::contexts::{ContextCommand, apply};
        let mut modes = InputModes::default();
        let a = context(&mut modes, "AContext", "AMessage");
        modes.push(a);
        apply(&mut modes, ContextCommand::Deactivate("GhostContext".to_owned()));
        assert_eq!(modes.named("GhostContext"), None);
        assert!(modes.is_pushed(a));
        assert!(modes.allows_text("AMessage"));
        // The name has to be equal whole: a prefix of a group's name is another name.
        apply(&mut modes, ContextCommand::Deactivate("AContex".to_owned()));
        assert!(modes.is_pushed(a));
        apply(&mut modes, ContextCommand::Deactivate("AContext".to_owned()));
        assert!(!modes.is_pushed(a));
    }

    /// `PushContext` (0x005205A0) pushes the name on the stack (0x005205FE) before `Activate` looks it up: the stack
    /// holds it whether or not a group has it, so a later pop of it cuts there and puts back the one under it.
    #[test]
    fn push_context_puts_the_name_on_the_stack_before_any_lookup() {
        let mut modes = InputModes::default();
        context(&mut modes, "AContext", "AMessage");
        modes.push_context("AContext");
        modes.push_context("LateContext");
        context(&mut modes, "BContext", "BMessage");
        modes.push_context("BContext");
        modes.pop_context("LateContext");
        assert!(modes.allows_text("AMessage"));
        assert!(!modes.allows_text("BMessage"));
    }

    /// `PushContext` activates the name in slot 1 (0x0052061B), the interface's: its group replaces the one there, and
    /// leaves the game mode's slot as it is.
    #[test]
    fn push_context_puts_the_names_group_in_the_interface_slot_in_place_of_the_last() {
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        context(&mut modes, "AContext", "AMessage");
        context(&mut modes, "BContext", "BMessage");
        modes.push_context("AContext");
        assert!(modes.allows_text("AMessage"));
        modes.push_context("BContext");
        assert!(modes.allows_text("BMessage"));
        assert!(!modes.allows_text("AMessage"));
        assert!(modes.allows_text("SaveGameMessage -1 2"));
    }

    /// A name no group has: `Activate`'s `FindName` misses (0x00890CCC) and the slot keeps its group.
    #[test]
    fn push_context_of_a_name_no_group_has_keeps_the_slot() {
        let mut modes = InputModes::default();
        context(&mut modes, "AContext", "AMessage");
        modes.push_context("AContext");
        modes.push_context("GhostContext");
        assert!(modes.allows_text("AMessage"));
        assert_eq!(modes.named("GhostContext"), None);
    }

    /// A name whose group is in the set: `Activate` refuses it (0x00890D04), so the slot keeps its group, yet the name is
    /// on the stack, and popping it puts back the one under it.
    #[test]
    fn push_context_of_a_group_in_the_set_keeps_the_slot_but_stacks_the_name() {
        let mut modes = InputModes::default();
        context(&mut modes, "AContext", "AMessage");
        let b = context(&mut modes, "BContext", "BMessage");
        let c = context(&mut modes, "CContext", "CMessage");
        modes.push(b);
        modes.push_context("AContext");
        modes.push_context("BContext");
        modes.pop(b);
        assert!(modes.allows_text("AMessage"));
        assert!(!modes.allows_text("BMessage"));
        modes.push_context("CContext");
        modes.pop_context("BContext");
        assert!(modes.allows_text("AMessage"));
        assert!(!modes.allows_text("CMessage"));
        assert!(!modes.is_pushed(c));
    }

    /// `SetAllowAllText` (0x0088E690) sets byte +0x2C, its one call (0x006DE6DA) on MapInputs with 1: that group on, any
    /// text goes through, one it names nowhere included (`AllowsText` 0x0088F1D0).
    #[test]
    fn set_allow_all_text_lets_every_text_through_the_map_inputs_group() {
        let mut modes = InputModes::default();
        assert!(!modes.allows_text("SomeMessage"));
        modes.activate(Slot::Interface, Group::MapInputs);
        assert!(modes.allows_text("SomeMessage"));
        assert!(modes.allows_text("SaveGameMessage -1 2"));
        assert!(modes.allows_text(""));
    }

    /// Without byte +0x2C, `AllowsText` (0x0088F1D0) finds the text in the group's allowed-text map at +0x30: a node
    /// other than the end returns 1 (0x0088F214).
    #[test]
    fn allows_text_lets_a_text_the_group_allows_through() {
        let mut modes = InputModes::default();
        let group = modes.create("SomeContext");
        modes.allow_text(group, "SomeMessage");
        modes.push(group);
        assert!(modes.allows_text("SomeMessage"));
    }

    /// The end node (the head at +0x34) returns 0 (0x0088F20C): the std::map<wstring> lookup is exact, so a text the
    /// group does not name, one differing only in case, and a prefix or extension of an allowed one are not allowed.
    #[test]
    fn allows_text_matches_the_allowed_text_exactly() {
        let mut modes = InputModes::default();
        let group = modes.create("SomeContext");
        modes.allow_text(group, "SomeMessage");
        modes.push(group);
        assert!(!modes.allows_text("OtherMessage"));
        assert!(!modes.allows_text("somemessage"));
        assert!(!modes.allows_text("Some"));
        assert!(!modes.allows_text("SomeMessage 1"));
        assert!(!modes.allows_text(""));
    }

    /// `Allow` (0x0088F810) writes only the group's allowed map (+0x30): allowing a text the group already bars by name
    /// (+0x5C) leaves it barred, and another group, on alone, does not take the text.
    #[test]
    fn allow_text_after_a_bar_leaves_the_bar_and_other_groups() {
        let mut modes = InputModes::default();
        let group = modes.create("SomeContext");
        let other = modes.create("OtherContext");
        modes.bar_text(group, "SomeMessage");
        modes.allow_text(group, "SomeMessage");
        modes.push(group);
        assert!(!modes.allows_text("SomeMessage"));
        modes.pop(group);
        modes.push(other);
        assert!(!modes.allows_text("SomeMessage"));
    }

    /// `Bar` (0x0088F860) skips the insert for a text already barred (0x0088F892): barring it twice answers as once.
    #[test]
    fn bar_text_twice_leaves_the_same_answers() {
        let build = |times: usize| {
            let mut modes = InputModes::default();
            let open = modes.create("OpenContext");
            modes.allow_text(open, "X");
            modes.allow_text(open, "Y");
            modes.push(open);
            let bar = modes.create("BarContext");
            for _ in 0..times {
                modes.bar_text(bar, "X");
            }
            modes.push(bar);
            modes
        };
        let (once, twice) = (build(1), build(2));
        for text in ["X", "Y", "Z"] {
            assert_eq!(once.allows_text(text), twice.allows_text(text), "{text}");
        }
        assert!(!twice.allows_text("X"));
        assert!(twice.allows_text("Y"));
    }

    /// `Bar` (0x0088F860) writes only the group's barred map (+0x5C): its allowed texts still pass, and with it off
    /// another group lets the barred text through.
    #[test]
    fn bar_text_leaves_the_groups_allowed_texts_and_other_groups() {
        let mut modes = InputModes::default();
        let group = modes.create("SomeContext");
        modes.allow_text(group, "AllowedMessage");
        modes.bar_text(group, "SomeMessage");
        let other = modes.create("OtherContext");
        modes.allow_text(other, "SomeMessage");
        modes.push(group);
        assert!(modes.allows_text("AllowedMessage"));
        modes.pop(group);
        modes.push(other);
        assert!(modes.allows_text("SomeMessage"));
    }

    /// The walk (0x0088F430) asks the three slots (+0xB0, +0xB4, +0xB8; 0x0088F450-0x0088F48E) and then the set (+0xBC;
    /// 0x0088F4C0-0x0088F58B): a group allowing the text lets it through from any of the four places, alone.
    #[test]
    fn allows_text_reads_every_slot_and_the_set() {
        for place in 0..4 {
            let mut modes = InputModes::default();
            let group = modes.create("AllowContext");
            modes.allow_text(group, "SomeMessage");
            match place {
                0 => modes.activate(Slot::GameMode, group),
                1 => modes.activate(Slot::Interface, group),
                2 => modes.activate(Slot::Cursor, group),
                _ => modes.push(group),
            }
            assert!(modes.allows_text("SomeMessage"), "place {place}");
        }
    }

    /// A bar from any group on refuses the text (0x0088F483 in the slots, 0x0088F545 in the set), whether the group
    /// allowing it sits before the barring one in the walk or after it.
    #[test]
    fn allows_text_is_refused_by_a_bar_before_or_after_the_allowing_group() {
        let places = [Slot::GameMode, Slot::Interface, Slot::Cursor];
        let mut cases: Vec<(Option<Slot>, Option<Slot>)> = Vec::new();
        for a in places {
            for b in places {
                if a != b {
                    cases.push((Some(a), Some(b)));
                }
            }
            cases.push((Some(a), None));
            cases.push((None, Some(a)));
        }
        for (allow_at, bar_at) in cases {
            let mut modes = InputModes::default();
            let allow = modes.create("AllowContext");
            modes.allow_text(allow, "SomeMessage");
            let bar = modes.create("BarContext");
            modes.bar_text(bar, "SomeMessage");
            for (group, at) in [(allow, allow_at), (bar, bar_at)] {
                match at {
                    Some(slot) => modes.activate(slot, group),
                    None => modes.push(group),
                }
            }
            assert!(!modes.allows_text("SomeMessage"), "allow {allow_at:?}, bar {bar_at:?}");
        }
    }

    /// A group on that neither allows nor bars the text changes no answer: the allowed text still passes, the one no group
    /// allows still does not.
    #[test]
    fn allows_text_is_unchanged_by_a_group_that_does_not_name_the_text() {
        let mut modes = InputModes::default();
        let allow = modes.create("AllowContext");
        modes.allow_text(allow, "SomeMessage");
        modes.activate(Slot::Interface, allow);
        let other = modes.create("OtherContext");
        modes.allow_text(other, "OtherMessage");
        modes.bar_text(other, "BarredMessage");
        assert!(modes.allows_text("SomeMessage"));
        assert!(!modes.allows_text("NamedNowhere"));
        modes.push(other);
        assert!(modes.allows_text("SomeMessage"));
        assert!(!modes.allows_text("NamedNowhere"));
        modes.pop(other);
        modes.activate(Slot::Cursor, other);
        assert!(modes.allows_text("SomeMessage"));
        assert!(!modes.allows_text("NamedNowhere"));
    }

    /// The byte is for texts: `AllowsInput` (0x0088EC00) answers from the group's allowed-input map at +4 alone
    /// (0x0088EC18), so MapInputs, allowing every text and no input, alone lets no input through.
    #[test]
    fn set_allow_all_text_allows_no_input() {
        let mut modes = InputModes::default();
        modes.activate(Slot::Interface, Group::MapInputs);
        assert!(!modes.allows_input(NumberedInput::MoveCharacterForward));
        assert!(!modes.allows_input(NumberedInput::CursorPosition));
    }

    /// Allowing every text overrides no other group's bar: the walk (0x0088F430) answers no for a text a group on bars,
    /// yes for the rest.
    #[test]
    fn set_allow_all_text_does_not_override_another_groups_bar() {
        let mut modes = InputModes::default();
        let bar = modes.create("BarContext");
        modes.bar_text(bar, "SaveGameMessage -1 2");
        modes.activate(Slot::Interface, Group::MapInputs);
        modes.push(bar);
        assert!(!modes.allows_text("SaveGameMessage -1 2"));
        assert!(modes.allows_text("SomeMessage"));
        // A group barring every text it does not allow bars them all beside MapInputs too.
        modes.block_game_messages_by_default(bar);
        assert!(!modes.allows_text("SomeMessage"));
    }

    /// `InputModeGroup::AllowsInput` (0x0088EC00) answers whether the input is in the group's allowed map (+4, filled by
    /// `Allow` 0x0088F750): the console's one allowed input goes through with it on alone, another does not.
    #[test]
    fn allows_input_is_the_groups_allowed_inputs() {
        let mut modes = InputModes::default();
        modes.push(Group::Console);
        assert!(modes.allows_input(NumberedInput::CursorPosition));
        assert!(!modes.allows_input(NumberedInput::MoveCharacterForward));
    }

    /// Only the allowed map is read: a group that bars inputs, by name (+0x18) or every one it does not allow (+1),
    /// allows none, so on alone it lets nothing through.
    #[test]
    fn allows_input_of_a_group_that_only_bars_is_no() {
        let mut modes = InputModes::default();
        modes.push(Group::EffectDisableMovement);
        assert!(!modes.allows_input(NumberedInput::MoveCharacterForward));
        assert!(!modes.allows_input(NumberedInput::CursorPosition));
        modes.pop(Group::EffectDisableMovement);
        modes.push(Group::DisableAll);
        assert!(!modes.allows_input(NumberedInput::CursorPosition));
        assert!(!modes.allows_input(NumberedInput::MoveCharacterForward));
    }

    /// `BarsInput` (0x0088EC40) asks `AllowsInput` (0x0088EC52) when byte +1 is set: the console's allowed input is not
    /// barred and goes through beside the explore mode, while every other is barred, even one the explore mode allows.
    #[test]
    fn allows_input_exempts_an_allowed_input_from_the_groups_bar_on_the_rest() {
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        assert!(modes.allows_input(NumberedInput::MoveCameraLeft));
        modes.push(Group::Console);
        assert!(modes.allows_input(NumberedInput::CursorPosition));
        assert!(!modes.allows_input(NumberedInput::MoveCameraLeft));
        assert!(!modes.allows_input(NumberedInput::MoveCharacterForward));
    }

    /// The walk (`InputModes::AllowsInput` 0x0088EDE0) takes a group's allow as its yes only when no group on bars the
    /// input: the explore mode's walk is barred by `Effect_DisableMovement`, its camera keys are not.
    #[test]
    fn allows_input_of_one_group_goes_through_unless_another_bars_it() {
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        assert!(modes.allows_input(NumberedInput::MoveCharacterForward));
        modes.push(Group::EffectDisableMovement);
        assert!(!modes.allows_input(NumberedInput::MoveCharacterForward));
        assert!(modes.allows_input(NumberedInput::MoveCameraLeft));
    }

    /// `BarsInput` (0x0088EC40) bars an input in the group's barred map (+0x18, 0x0088EC6A): `Effect_DisableInput` stops
    /// the explore mode's walk though the explore mode allows it.
    #[test]
    fn bars_input_bars_an_input_the_group_names() {
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        assert!(modes.allows_input(NumberedInput::MoveCharacterForward));
        modes.push(Group::EffectDisableInput);
        assert!(!modes.allows_input(NumberedInput::MoveCharacterForward));
        assert!(!modes.allows_input(NumberedInput::MoveCharacterLeft));
    }

    /// Byte +1 clear (0x0088EC4F skips to the map), a group bars only what it names: beside `Effect_DisableInput` the
    /// explore mode's camera keys and cursor still go through.
    #[test]
    fn bars_input_without_the_flag_bars_only_what_it_names() {
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        modes.push(Group::EffectDisableInput);
        assert!(modes.allows_input(NumberedInput::MoveCameraLeft));
        assert!(modes.allows_input(NumberedInput::CursorPosition));
    }

    /// Byte +1 set, an input the group does not allow is barred (0x0088EC59 to 0x0088EC91): DisableAll, allowing none,
    /// stops every input the explore mode allows.
    #[test]
    fn bars_input_with_the_flag_bars_every_input_the_group_does_not_allow() {
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        modes.push(Group::DisableAll);
        assert!(!modes.allows_input(NumberedInput::MoveCharacterForward));
        assert!(!modes.allows_input(NumberedInput::MoveCameraLeft));
        assert!(!modes.allows_input(NumberedInput::CursorPosition));
    }

    /// The walk (`InputModes::AllowsInput` 0x0088EDE0) reads all three slots (+0xB0..+0xB8): a group allowing the input
    /// in any one of them lets it through.
    #[test]
    fn allows_input_reads_every_slot() {
        for slot in [Slot::GameMode, Slot::Interface, Slot::Cursor] {
            let mut modes = InputModes::default();
            modes.activate(slot, Group::Console);
            assert!(modes.allows_input(NumberedInput::CursorPosition), "{slot:?}");
            assert!(!modes.allows_input(NumberedInput::MoveCharacterForward), "{slot:?}");
        }
    }

    /// One bar answers no at once (0x0088EE93), however many groups on allow the input: the explore mode and a focused
    /// text field both allow the cursor, DisableAll beside them bars it.
    #[test]
    fn allows_input_is_refused_by_one_bar_whatever_allows_it() {
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        modes.push(Group::GUITextInput);
        assert!(modes.allows_input(NumberedInput::CursorPosition));
        modes.activate(Slot::Interface, Group::DisableAll);
        assert!(!modes.allows_input(NumberedInput::CursorPosition));
    }

    /// Where the allowing and barring groups sit does not change the answer: a bar in a slot refuses what a set group
    /// allows, and a bar in a slot before or after the allowing slot refuses it too.
    #[test]
    fn allows_input_does_not_depend_on_where_the_groups_sit() {
        let mut modes = InputModes::default();
        modes.push(Group::Console);
        modes.activate(Slot::Cursor, Group::DisableAll);
        assert!(!modes.allows_input(NumberedInput::CursorPosition));

        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        modes.activate(Slot::Interface, Group::DisableAll);
        assert!(!modes.allows_input(NumberedInput::MoveCameraLeft));

        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::DisableAll);
        modes.activate(Slot::Cursor, Group::GameModeExplore);
        assert!(!modes.allows_input(NumberedInput::MoveCameraLeft));
    }

    /// Groups on that neither allow nor bar the input change nothing: the explore mode's camera key goes through beside a
    /// text field and MapInputs, which name no such input.
    #[test]
    fn allows_input_ignores_groups_that_do_not_name_it() {
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        modes.activate(Slot::Interface, Group::MapInputs);
        modes.push(Group::GUITextInput);
        assert!(modes.allows_input(NumberedInput::MoveCameraLeft));
    }

    /// `BlockGameMessagesByDefault` (0x0051C390) sets the group's byte +0 (0x0051C3E9): with the group on, a text it neither
    /// allows nor bars is barred, even one another group on allows (`BarsText` 0x0088F220; the walk 0x0088F430).
    #[test]
    fn block_game_messages_by_default_bars_a_text_the_group_does_not_allow() {
        let mut modes = InputModes::default();
        let open = modes.create("OpenContext");
        modes.allow_text(open, "SaveGameMessage -1 2");
        modes.push(open);
        let popup = modes.create("PopupContext");
        modes.push(popup);
        assert!(modes.allows_text("SaveGameMessage -1 2"));
        modes.block_game_messages_by_default(popup);
        assert!(!modes.allows_text("SaveGameMessage -1 2"));
    }

    /// A text the blocked group allows still passes (`BarsText` 0x0088F220 asks `AllowsText` 0x0088F1D0), but one it both
    /// allows and bars by name stays barred.
    #[test]
    fn block_game_messages_by_default_lets_an_allowed_text_through() {
        let mut modes = InputModes::default();
        let popup = modes.create("PopupContext");
        modes.allow_text(popup, "SelectResponseMessage 3");
        modes.allow_text(popup, "SkipCutsceneMessage");
        modes.bar_text(popup, "SkipCutsceneMessage");
        modes.block_game_messages_by_default(popup);
        modes.push(popup);
        assert!(modes.allows_text("SelectResponseMessage 3"));
        assert!(!modes.allows_text("SkipCutsceneMessage"));
    }

    /// `BarsText` (0x0088F220) bars a text found in the group's barred map (+0x5C, 0x0088F249), with byte +0 clear: the
    /// walk (0x0088F430) refuses it though another group on allows it, and passes that group's other texts.
    #[test]
    fn bars_text_bars_a_text_the_group_names() {
        let mut modes = InputModes::default();
        let open = modes.create("OpenContext");
        modes.allow_text(open, "SkipCutsceneMessage");
        modes.allow_text(open, "SaveGameMessage -1 2");
        modes.push(open);
        let bar = modes.create("BarContext");
        modes.bar_text(bar, "SkipCutsceneMessage");
        modes.push(bar);
        assert!(!modes.allows_text("SkipCutsceneMessage"));
        assert!(modes.allows_text("SaveGameMessage -1 2"));
    }

    /// With byte +0 clear (0x0088F22E skips `AllowsText`), a group bars only what it names, exactly (std::map<wstring>):
    /// a text it neither allows nor bars, a case variant, a prefix and an extension of its barred text all pass the walk
    /// when another group allows them.
    #[test]
    fn bars_text_without_the_flag_bars_only_the_exact_text_it_names() {
        let mut modes = InputModes::default();
        let open = modes.create("OpenContext");
        for text in [
            "OtherMessage",
            "skipcutscenemessage",
            "SkipCutscene",
            "SkipCutsceneMessage 1",
        ] {
            modes.allow_text(open, text);
        }
        modes.push(open);
        let bar = modes.create("BarContext");
        modes.bar_text(bar, "SkipCutsceneMessage");
        modes.push(bar);
        assert!(modes.allows_text("OtherMessage"));
        assert!(modes.allows_text("skipcutscenemessage"));
        assert!(modes.allows_text("SkipCutscene"));
        assert!(modes.allows_text("SkipCutsceneMessage 1"));
    }

    /// Byte +0 asks `AllowsText` (0x0088F231), which with byte +0x2C set allows every text: MapInputs blocking by default
    /// bars nothing, and still bars what it names (0x0088F249).
    #[test]
    fn bars_text_with_the_flag_on_a_group_allowing_every_text_bars_only_what_it_names() {
        let mut modes = InputModes::default();
        let map_inputs = GroupId::from(Group::MapInputs);
        modes.block_game_messages_by_default(map_inputs);
        modes.activate(Slot::Interface, Group::MapInputs);
        assert!(modes.allows_text("SomeMessage"));
        assert!(modes.allows_text(""));
        modes.bar_text(map_inputs, "SomeMessage");
        assert!(!modes.allows_text("SomeMessage"));
        assert!(modes.allows_text("OtherMessage"));
    }

    /// Only the named group's byte is set: another group, on alone, lets its texts through as before.
    #[test]
    fn block_game_messages_by_default_changes_only_the_named_group() {
        let mut modes = InputModes::default();
        let popup = modes.create("PopupContext");
        let other = modes.create("OtherContext");
        modes.allow_text(other, "SaveGameMessage -1 2");
        modes.block_game_messages_by_default(popup);
        modes.push(other);
        assert!(modes.allows_text("SaveGameMessage -1 2"));
        assert!(!modes.allows_text("SkipCutsceneMessage"));
    }

    /// The group is the one of the name (0x00890C60), and setting it puts nothing on: while it is off the answers stay,
    /// and once it is on its rule holds.
    #[test]
    fn block_game_messages_by_default_on_a_group_off_changes_no_answer() {
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        let popup = modes.create("PopupContext");
        let named = modes.named("PopupContext").unwrap();
        assert_eq!(named, popup);
        modes.block_game_messages_by_default(named);
        assert!(modes.allows_text("SaveGameMessage -1 2"));
        modes.push(popup);
        assert!(!modes.allows_text("SaveGameMessage -1 2"));
    }

    /// `Push` (0x00890D40) finds the name first (`FindName` 0x0088ECA0). If no group has it, the end node fails the
    /// compare at 0x00890D6C and the push returns: no group is made and none is turned on.
    #[test]
    fn push_of_a_name_no_group_has_changes_nothing() {
        use crate::input::contexts::{ContextCommand, apply};
        let mut modes = InputModes::default();
        apply(&mut modes, ContextCommand::Activate("GhostContext".into()));
        assert_eq!(modes.named("GhostContext"), None);
        assert!(!modes.allows_text("SaveGameMessage -1 2"));
        assert!(!modes.allows_input(NumberedInput::MoveCharacterForward));
    }

    /// The loop at 0x00890D83..0x00890D90 checks all three slots (+0xB0, +0xB4, +0xB8). A group in any of them is not
    /// pushed, so emptying the slot turns it off.
    #[test]
    fn push_refuses_a_group_held_in_any_slot() {
        for slot in [Slot::GameMode, Slot::Interface, Slot::Cursor] {
            let mut modes = InputModes::default();
            modes.activate(slot, Group::GameModeExplore);
            modes.push(Group::GameModeExplore);
            assert!(!modes.is_pushed(Group::GameModeExplore), "{slot:?}");
            assert_eq!(modes.slot(slot), Some(Group::GameModeExplore.into()));
            modes.deactivate(slot, Group::GameModeExplore);
            assert!(!modes.allows_text("SaveGameMessage -1 2"), "{slot:?}");
        }
    }

    /// Otherwise the group goes into the set (`operator[]` 0x0051FE10 at 0x00890D99, the store at 0x00890D9E), and the
    /// gate counts it as on. Another group in a slot does not block it, and the push leaves the slots as they were.
    #[test]
    fn push_puts_a_group_in_no_slot_into_the_set() {
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeCutscene);
        modes.push(Group::GameModeExplore);
        assert!(modes.is_pushed(Group::GameModeExplore));
        assert_eq!(modes.slot(Slot::GameMode), Some(Group::GameModeCutscene.into()));
        modes.deactivate(Slot::GameMode, Group::GameModeCutscene);
        assert!(modes.allows_text("SaveGameMessage -1 2"));
        assert_eq!(modes.slot(Slot::Interface), None);
        assert_eq!(modes.slot(Slot::Cursor), None);
    }

    /// The set is a map from the name to its group: pushing a group twice overwrites the one entry, so a single `Pop`
    /// (0x0088F8B0) takes it off.
    #[test]
    fn push_twice_keeps_one_entry_and_one_pop_removes_it() {
        let mut modes = InputModes::default();
        modes.push(Group::GameModeExplore);
        modes.push(Group::GameModeExplore);
        modes.pop(Group::GameModeExplore);
        assert!(!modes.is_pushed(Group::GameModeExplore));
        assert!(!modes.allows_text("SaveGameMessage -1 2"));
    }

    /// Through `ActivateContext`, a name a group has is pushed: the movie's group made by `CreateContext` goes on.
    #[test]
    fn push_by_a_movies_name_turns_its_group_on() {
        use crate::input::contexts::{ContextCommand, apply};
        let mut modes = InputModes::default();
        let a = context(&mut modes, "AContext", "AMessage");
        apply(&mut modes, ContextCommand::Activate("AContext".into()));
        assert!(modes.is_pushed(a));
        assert!(modes.allows_text("AMessage"));
    }

    /// `Input::AllowModes` (0x006DC880): the text allowed (0x0088F810) in each group the array names, each found by
    /// its name (0x00890C60); every one of them, alone on, lets it through.
    #[test]
    fn allow_modes_lets_the_text_through_in_every_group_named() {
        let mut modes = InputModes::default();
        let named: Vec<GroupId> = ["A", "B", "C"].iter().map(|n| modes.create(n)).collect();
        for g in &named {
            modes.allow_text(*g, "Text");
        }
        for g in named {
            modes.push(g);
            assert!(modes.allows_text("Text"));
            modes.pop(g);
        }
    }

    /// `Input::AllowModes` (0x006DC880) touches only the groups the array names.
    #[test]
    fn allow_modes_leaves_a_group_not_named_without_the_text() {
        let mut modes = InputModes::default();
        let a = modes.create("A");
        let other = modes.create("Other");
        modes.allow_text(a, "Text");
        modes.push(other);
        assert!(!modes.allows_text("Text"));
        modes.pop(other);
        modes.push(a);
        assert!(modes.allows_text("Text"));
    }

    /// Allowing (0x0088F810) puts the text in a set: the same text allowed twice, and texts allowed in another order,
    /// leave the same answers.
    #[test]
    fn allow_modes_twice_or_in_another_order_leaves_the_same_rules() {
        let mut once = InputModes::default();
        let a = once.create("A");
        once.allow_text(a, "X");
        once.allow_text(a, "Y");
        let mut twice = InputModes::default();
        let b = twice.create("A");
        twice.allow_text(b, "Y");
        twice.allow_text(b, "X");
        twice.allow_text(b, "X");
        once.push(a);
        twice.push(b);
        for text in ["X", "Y", "Z"] {
            assert_eq!(once.allows_text(text), twice.allows_text(text));
        }
        assert!(twice.allows_text("X"));
        assert!(!twice.allows_text("Z"));
    }

    /// `RegisterInputMessages` (0x006DC900) hands `AllowModes` (0x006DC880) its array of groups for
    /// `CursorMovedMessage`: each of them, alone on, lets it through, and a group not in the array does not.
    #[test]
    fn the_engines_cursor_moved_array_lets_it_through_in_each_group() {
        let mut modes = InputModes::default();
        for group in [
            Group::GameModeCombat,
            Group::GameModeCutscene,
            Group::GameModeDead,
            Group::GameModeDialog,
            Group::GameModeExplore,
            Group::GameModeFixed,
            Group::GameModeFlyCam,
            Group::GameModeGUI,
            Group::GameModeMovie,
            Group::GameModePregame,
            Group::GameModeCharGen,
            Group::GameModeCharGenLevelUp,
            Group::GameModePartyPicker,
        ] {
            modes.activate(Slot::GameMode, group);
            assert!(modes.allows_text("CursorMovedMessage"), "{group:?}");
        }
        for group in [Group::GUITextInput, Group::GUIPopup] {
            modes.deactivate(Slot::GameMode, Group::GameModePartyPicker);
            modes.push(group);
            assert!(modes.allows_text("CursorMovedMessage"), "{group:?}");
            modes.pop(group);
        }
        modes.push(Group::Console);
        assert!(!modes.allows_text("CursorMovedMessage"));
    }

    /// The 15 groups `RegisterInputMessages` (0x006DC900) hands `AllowInputModes` (0x006DC8C0) at 0x006DE27C.
    const CURSOR_POSITION_GROUPS: [Group; 15] = [
        Group::GameModeCombat,
        Group::GameModeCutscene,
        Group::GameModeDead,
        Group::GameModeDialog,
        Group::GameModeExplore,
        Group::GameModeFixed,
        Group::GameModeFlyCam,
        Group::GameModeGUI,
        Group::GameModeMovie,
        Group::GameModePregame,
        Group::GameModeCharGen,
        Group::GameModeCharGenLevelUp,
        Group::GameModePartyPicker,
        Group::GUITextInput,
        Group::GUIPopup,
    ];

    /// `AllowInputModes` (0x006DC8C0): each group named gets the input allowed (0x0088F750), so every rule entry the
    /// helper spreads leaves its group, alone on, letting the input through.
    #[test]
    fn allow_input_modes_lets_the_input_through_in_every_group_named() {
        for (group, rule) in GROUP_RULES {
            let Rule::AllowInput(input) = *rule else { continue };
            let mut modes = InputModes::default();
            modes.push(*group);
            let barred = GROUP_RULES.contains(&(*group, Rule::BarInput(input)));
            assert_eq!(modes.allows_input(input), !barred, "{group:?} {input:?}");
        }
    }

    /// `AllowInputModes` (0x006DC8C0) touches only the groups the array names: a group outside it, alone on, does
    /// not gain the input.
    #[test]
    fn allow_input_modes_leaves_a_group_not_named_without_the_input() {
        let mut modes = InputModes::default();
        modes.push(Group::ResGraph);
        assert!(!modes.allows_input(NumberedInput::CursorPosition));
        modes.pop(Group::ResGraph);
        modes.push(Group::GUIPopup);
        assert!(modes.allows_input(NumberedInput::CursorPosition));
    }

    /// The engine's call at 0x006DE27C: input 0x2B, `CursorPosition`, over its 15 groups; each, alone on, lets it
    /// through.
    #[test]
    fn the_engines_cursor_position_array_lets_it_through_in_each_group() {
        assert_eq!(NumberedInput::CursorPosition as u8, 0x2B);
        for group in CURSOR_POSITION_GROUPS {
            assert!(
                GROUP_RULES.contains(&(group, Rule::AllowInput(NumberedInput::CursorPosition))),
                "{group:?}"
            );
            let mut modes = InputModes::default();
            modes.push(group);
            assert!(modes.allows_input(NumberedInput::CursorPosition), "{group:?}");
        }
    }

    /// Allowing (0x0088F750) puts the input in a set: `GUITextInput` is given `CursorPosition` by the helper and again
    /// on its own, `GameModeFlyCam` `FlyCamMoveFast` twice, and each still lets it through once its group is on.
    #[test]
    fn allow_input_modes_twice_leaves_the_input_allowed() {
        for (group, input) in [
            (Group::GUITextInput, NumberedInput::CursorPosition),
            (Group::GameModeFlyCam, NumberedInput::FlyCamMoveFast),
        ] {
            let rule = (group, Rule::AllowInput(input));
            assert!(
                GROUP_RULES.iter().filter(|r| **r == rule).count() >= 2,
                "{group:?} {input:?}"
            );
            let mut modes = InputModes::default();
            modes.push(group);
            assert!(modes.allows_input(input), "{group:?} {input:?}");
        }
    }

    // `Input::RegisterInputMessages` (0x006DC900): the engine's groups and their rules.

    /// The numbered input of an id (`RegisterInputNames` 0x00895F10), as the exe passes it.
    fn input(id: u8) -> NumberedInput {
        NumberedInput::ALL[id as usize]
    }

    /// The engine's groups with these groups, and only these, on.
    fn on(groups: &[Group]) -> InputModes {
        let mut modes = InputModes::default();
        for g in groups {
            modes.push(*g);
        }
        modes
    }

    /// Exactly these inputs, by id, go through while only the group is on.
    fn assert_inputs(group: Group, ids: &[u8]) {
        let modes = on(&[group]);
        for i in NumberedInput::ALL {
            assert_eq!(modes.allows_input(i), ids.contains(&(i as u8)), "{group:?} {i:?}");
        }
    }

    /// Each text goes through while only the group is on.
    fn assert_texts(group: Group, texts: &[&str]) {
        let modes = on(&[group]);
        for t in texts {
            assert!(modes.allows_text(t), "{group:?} {t}");
        }
    }

    /// Every group is made (DefineGroup 0x00890AE0) under the engine's name; one with no rules lets nothing through.
    #[test]
    fn register_input_messages_makes_every_group_by_its_engine_name() {
        let modes = InputModes::default();
        for g in Group::ALL {
            assert_eq!(modes.named(g.name()), Some(g.into()), "{g:?}");
        }
        for (name, g) in [
            ("GameModeCharGen_LevelUp", Group::GameModeCharGenLevelUp),
            ("Effect_DisableInput", Group::EffectDisableInput),
            ("Effect_DisableMovement", Group::EffectDisableMovement),
            ("TutorialActive", Group::TutorialActive),
            ("GUIContextCutscene", Group::GUIContextCutscene),
        ] {
            assert_eq!(modes.named(name), Some(g.into()), "{name}");
        }
        for g in [
            Group::TutorialActive,
            Group::GUIContextCutscene,
            Group::CursorLookMode,
            Group::CursorOverGUI,
        ] {
            assert_inputs(g, &[]);
            let modes = on(&[g]);
            for t in ["SaveGameMessage -1 2", "CursorMovedMessage", "OpenConsoleMessage"] {
                assert!(!modes.allows_text(t), "{g:?} {t}");
            }
        }
    }

    /// DisableAll's bytes +0 and +1 (0x006DC9AA, 0x006DC9E7): pushed, it stops what the explore mode lets through.
    #[test]
    fn disable_all_bars_every_text_and_input() {
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        assert!(modes.allows_text("SaveGameMessage -1 2"));
        assert!(modes.allows_input(NumberedInput::CursorPosition));
        modes.push(Group::DisableAll);
        assert!(!modes.allows_text("SaveGameMessage -1 2"));
        assert!(!modes.allows_input(NumberedInput::CursorPosition));
        assert!(!modes.allows_input(input(0)));
    }

    /// Each game mode's own messages (0x006DCA6B to 0x006DE09C).
    #[test]
    fn each_game_mode_lets_its_own_messages_through() {
        assert_texts(Group::GameModeCutscene, &["SkipCutsceneMessage"]);
        assert_texts(Group::GameModeDead, &["PopGUIScreenMessage"]);
        assert_texts(Group::GameModeDialog, &["SkipDialogMessage"]);
        assert_texts(
            Group::GameModeExplore,
            &["ToggleTacticalCameraMessage", "SaveGameMessage -1 2"],
        );
        assert_texts(
            Group::GameModeGUI,
            &[
                "HideFullScreenGUIMessage",
                "ToggleFullScreenGUIMessage CharacterRecord",
                "ToggleFullScreenGUIMessage Journal",
                "ToggleFullScreenGUIMessage Inventory",
                "ToggleFullScreenGUIMessage Skills",
                "ToggleFullScreenGUIMessage SpellsTalents",
                "ToggleFullScreenGUIMessage Options",
                "ToggleFullScreenGUIMessage Map",
                "ToggleFullScreenGUIMessage WorldMap",
                "ToggleFullScreenGUIMessage Tactics",
                "PopGUIScreenMessage",
                "CycleFullScreenGUIRightMessage",
                "CycleFullScreenGUILeftMessage",
                "ShowAllGuiLabelsMessage 0",
                "ShowAllGuiLabelsMessage 1",
            ],
        );
        assert_texts(Group::GameModeMovie, &["SkipMovieMessage"]);
        assert_texts(Group::GameModePregame, &["PopGUIScreenMessage"]);
        assert_texts(Group::GameModeCharGen, &["CharGenGoBackMessage"]);
        assert_texts(
            Group::GameModeCharGenLevelUp,
            &["CharGenGoBackMessage", "PopGUIScreenMessage"],
        );
        assert_texts(
            Group::GameModePartyPicker,
            &[
                "SelectPartyMemberUnderCursorMessage 0",
                "SelectPartyMemberUnderCursorMessage 1",
            ],
        );
        assert!(on(&[Group::GameModePartyPicker]).allows_input(input(0x4B)));
        let explore = on(&[Group::GameModeExplore]);
        assert!(!explore.allows_text("SkipCutsceneMessage"));
        assert!(!explore.allows_text("SkipDialogMessage"));
        assert!(!on(&[Group::GameModeCutscene]).allows_text("SaveGameMessage -1 2"));
    }

    /// FlyCam's inputs (0x006DCDAE to 0x006DD415): 0x1A to 0x2A but 0x24, and the 15 groups' four.
    #[test]
    fn the_fly_camera_takes_its_inputs_but_0x24() {
        let mut ids: Vec<u8> = (0x1A..=0x2A).filter(|i| *i != 0x24).collect();
        ids.extend([0x2B, 0x36, 0x37, 0x38]);
        assert_inputs(Group::GameModeFlyCam, &ids);
    }

    /// The 15-name arrays (0x006DE0A1 to 0x006DE661): the cursor and GUI cursor texts and inputs 0x2B, 0x36 to 0x38.
    #[test]
    fn the_fifteen_groups_take_the_cursor_texts_and_inputs() {
        let texts = [
            "CursorMovedMessage",
            "TakeScreenshotMessage",
            "OpenConsoleMessage",
            "GUICursorLeftButtonDownMessage",
            "GUICursorLeftButtonUpMessage",
            "GUICursorLeftButtonDblClickMessage",
            "GUICursorMiddleButtonDownMessage",
            "GUICursorMiddleButtonUpMessage",
            "GUICursorMiddleButtonDblClickMessage",
            "GUICursorRightButtonDownMessage",
            "GUICursorRightButtonUpMessage",
            "GUICursorRightButtonDblClickMessage",
            "GUICursorScrollDownMessage",
            "GUICursorScrollUpMessage",
        ];
        for g in CURSOR_POSITION_GROUPS {
            assert_texts(g, &texts);
            let modes = on(&[g]);
            for id in [0x2B, 0x36, 0x37, 0x38] {
                assert!(modes.allows_input(input(id)), "{g:?} {id:#x}");
            }
        }
    }

    /// The explore and combat modes' array (0x006E1C85 to 0x006E2F5C): their texts and exactly their inputs.
    #[test]
    fn explore_and_combat_share_the_play_messages_and_inputs() {
        let mut ids: Vec<u8> = (0..=0x18).collect();
        ids.extend([0x1A, 0x1B, 0x2C, 0x2D, 0x2E, 0x2F, 0x39]);
        ids.extend(0x3D..=0x44);
        ids.extend([0x46, 0x47, 0x48]);
        ids.extend([0x2B, 0x36, 0x37, 0x38]);
        let mut texts = vec![
            "UnpauseMessage".to_string(),
            "ActivateLinearTargetModeMessage".into(),
            "ActivateAnalogTargetModeMessage".into(),
            "DisplayLastFullScreenGUIMessage".into(),
            "SelectNextCharacterMessage".into(),
            "SelectPreviousCharacterMessage".into(),
            "PerformDefaultActionOnTargetMessage".into(),
            "PerformSecondaryActionOnTargetMessage".into(),
            "TeleportPlayerMessage".into(),
            "ToggleFullPartySelectMessage".into(),
            "ToggleHoldPartyMessage".into(),
            "CameraZoomInMessage".into(),
            "CameraZoomOutMessage".into(),
            "UserTogglePauseMessage".into(),
            "ToggleFullScreenGUIMessage MainMenu".into(),
            "ToggleFullScreenGUIMessage Tactics".into(),
            "ToggleMainInterfaceMessage".into(),
            "ToggleRunWalkMessage".into(),
            "EnableObjectGlowMessage".into(),
            "DisableObjectGlowMessage".into(),
            "LoadGameMessage -1 2".into(),
            "InvokeCallbackMessage Quickbar Quickbar.SwitchWeaponSet".into(),
        ];
        for a in 0..4 {
            for b in 0..2 {
                texts.push(format!("SelectPartyMemberIndexMessage {a} {b}"));
            }
        }
        for slot in 0..=10 {
            texts.push(format!(
                "InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot {slot}"
            ));
        }
        let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
        for g in [Group::GameModeExplore, Group::GameModeCombat] {
            assert_inputs(g, &ids);
            assert_texts(g, &texts);
        }
        assert!(!on(&[Group::GameModeCombat]).allows_text("SaveGameMessage -1 2"));
    }

    /// MapInputs' byte +0x2C (0x0088E690 with 1, at 0x006DE6DA): every text, no input.
    #[test]
    fn map_inputs_lets_every_text_through() {
        let modes = on(&[Group::MapInputs]);
        assert!(modes.allows_text("A text no rule names"));
        assert!(modes.allows_text("SaveGameMessage -1 2"));
        assert_inputs(Group::MapInputs, &[]);
    }

    /// The cursor groups (0x006DE6F2 to 0x006E0133): exactly their inputs, and their texts.
    #[test]
    fn the_cursor_groups_take_their_inputs_and_texts() {
        let act = [
            "PerformPrimaryActionOnTargetUnderCursorMessage",
            "PerformSecondaryActionOnTargetUnderCursorMessage",
            "CenterOnMainPartyMemberMessage",
        ];
        let party = [
            "SelectPartyMemberUnderCursorMessage 0",
            "SelectPartyMemberUnderCursorMessage 1",
            "CenterOnObjectUnderCursorMessage",
        ];
        let walk = [
            "PreMoveCharacterToLocationMessage",
            "MoveCharacterToLocationMessage",
            "CenterOnMainPartyMemberMessage",
        ];
        for g in [
            Group::CursorOverFriendlyNPC,
            Group::CursorOverHostileNPC,
            Group::CursorOverPartyMember,
            Group::CursorOverUsableObject,
        ] {
            assert_inputs(g, &[0x30, 0x31, 0x4B, 0x49, 0x32]);
            assert_texts(g, &act);
        }
        assert_texts(Group::CursorOverHostileNPC, &["SelectHostileUnderCursorMessage"]);
        assert_inputs(Group::CursorOverPortrait, &[0x4B, 0x49, 0x32]);
        assert_texts(Group::CursorOverPortrait, &act);
        assert_texts(Group::CursorOverPortrait, &party);
        assert_texts(Group::CursorOverPartyMember, &party);
        for g in [Group::CursorOverStaticGeometry, Group::CursorOverNull] {
            assert_inputs(g, &[0x30, 0x31, 0x4B]);
            assert_texts(g, &walk);
        }
        assert_inputs(Group::DragSelectMode, &[0x30, 0x31, 0x4B]);
        assert!(!on(&[Group::CursorOverFriendlyNPC]).allows_text("SelectHostileUnderCursorMessage"));
        assert!(!on(&[Group::CursorOverNull]).allows_text("PerformPrimaryActionOnTargetUnderCursorMessage"));
    }

    /// The targeting groups (0x006E0146 to 0x006E0612): their inputs and texts, and the main menu's toggle barred
    /// (0x0088F860) over the explore mode's allowing it.
    #[test]
    fn the_targeting_groups_cancel_and_bar_the_main_menu() {
        assert_inputs(Group::TargetingModeOverValidTarget, &[0x4A]);
        assert_texts(
            Group::TargetingModeOverValidTarget,
            &[
                "PerformAbilityOnTargetUnderCursorMessage",
                "PerformAbilityOnSelectedTargetMessage",
                "CancelAbilityTargetingMessage",
            ],
        );
        for g in [
            Group::TargetingModeOverValidTarget,
            Group::TargetingModeOverInvalidTarget,
            Group::TargetingModeOverGUI,
        ] {
            assert_texts(g, &["CancelAbilityTargetingMessage"]);
            let mut modes = InputModes::default();
            modes.activate(Slot::GameMode, Group::GameModeExplore);
            assert!(modes.allows_text("ToggleFullScreenGUIMessage MainMenu"));
            modes.push(g);
            assert!(!modes.allows_text("ToggleFullScreenGUIMessage MainMenu"), "{g:?}");
        }
        assert_inputs(Group::TargetingModeOverInvalidTarget, &[]);
    }

    /// The effects' bars (0x006E0617 to 0x006E1550) beat another group's allowing (AllowsInput 0x0088EDE0).
    #[test]
    fn the_effects_bar_over_what_other_groups_allow() {
        let barred = [
            "DropItemMessage",
            "EquipItemMessage",
            "PerformAbilityMessage",
            "PerformAbilityOnPlayerMessage",
            "PerformAbilityOnSelectedTargetMessage",
            "PerformAbilityOnTargetUnderCursorMessage",
            "PerformDefaultActionOnTargetMessage",
            "PerformSecondaryActionOnTargetMessage",
            "RequestTargetMessage",
            "SelectNextCreatureTargetMessage",
            "SelectNextHostileTargetMessage",
            "SelectNextUsableObjectMessage",
            "SelectPreviousCreatureTargetMessage",
            "SelectPreviousHostileTargetMessage",
            "SelectPreviousUsableObjectMessage",
            "SwitchWeaponSetMessage",
            "SwitchWeaponSetNowMessage",
            "UnequipItemMessage",
        ];
        let input_off = on(&[Group::MapInputs, Group::EffectDisableInput]);
        for t in barred {
            assert!(!input_off.allows_text(t), "{t}");
        }
        assert!(input_off.allows_text("SaveGameMessage -1 2"));
        let movement_off = on(&[Group::MapInputs, Group::EffectDisableMovement]);
        for t in barred {
            assert!(movement_off.allows_text(t), "{t}");
        }
        let allowing = [
            Group::GameModeExplore,
            Group::CursorOverFriendlyNPC,
            Group::TargetingModeOverValidTarget,
        ];
        let without = on(&allowing);
        for id in [0, 1, 2, 3, 4, 5, 6, 0x32, 0x4A] {
            assert!(without.allows_input(input(id)), "{id:#x}");
        }
        for (effect, ids) in [
            (Group::EffectDisableInput, &[0, 1, 2, 3, 4, 5, 6, 0x32, 0x4A][..]),
            (Group::EffectDisableMovement, &[0, 1, 2, 3, 4, 5, 6][..]),
        ] {
            let mut with = allowing.to_vec();
            with.push(effect);
            let modes = on(&with);
            for i in NumberedInput::ALL {
                let expected = without.allows_input(i) && !ids.contains(&(i as u8));
                assert_eq!(modes.allows_input(i), expected, "{effect:?} {i:?}");
            }
        }
    }

    /// The groups that allow the input (0x0088F750), by the rules `RegisterInputMessages` (0x006DC900) gives.
    fn allowing(input: NumberedInput) -> Vec<Group> {
        GROUP_RULES
            .iter()
            .filter(|(_, r)| *r == Rule::AllowInput(input))
            .map(|(g, _)| *g)
            .collect()
    }

    /// `BarInput` (0x0088F7B0) puts the input in the group's barred map (+0x18), which `BarsInput` (0x0088EC40) reads
    /// before any allowing: with the group on, the input is stopped though every group that allows it is on too.
    #[test]
    fn bar_input_0x0088f7b0_stops_the_input_over_every_group_allowing_it() {
        let mut barred = 0;
        for (group, rule) in GROUP_RULES {
            let Rule::BarInput(input) = *rule else { continue };
            barred += 1;
            let allowers = allowing(input);
            assert!(!allowers.is_empty(), "{input:?}");
            let without = on(&allowers);
            assert!(without.allows_input(input), "{group:?} {input:?}");
            let mut with = allowers.clone();
            with.push(*group);
            assert!(!on(&with).allows_input(input), "{group:?} {input:?}");
        }
        assert!(barred > 0);
    }

    /// Barring is membership, not a count: the insert (0x00842950) leaves a key already there as it was. Both effect
    /// groups bar `MoveCharacterForward`; with both on, taking either off leaves it barred, and taking both off lets the
    /// explore mode's allowing through again.
    #[test]
    fn bar_input_0x0088f7b0_barred_once_or_twice_is_barred_the_same() {
        let input = NumberedInput::MoveCharacterForward;
        for g in [Group::EffectDisableInput, Group::EffectDisableMovement] {
            assert_eq!(
                GROUP_RULES.iter().filter(|r| **r == (g, Rule::BarInput(input))).count(),
                1,
                "{g:?}"
            );
        }
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        modes.push(Group::EffectDisableInput);
        modes.push(Group::EffectDisableMovement);
        assert!(!modes.allows_input(input));
        modes.pop(Group::EffectDisableInput);
        assert!(!modes.allows_input(input));
        modes.push(Group::EffectDisableInput);
        modes.pop(Group::EffectDisableMovement);
        assert!(!modes.allows_input(input));
        modes.pop(Group::EffectDisableInput);
        assert!(modes.allows_input(input));
    }

    /// `BarInput` (0x0088F7B0) touches only the barred map: the group's allowed map (+4) and its byte +1 are left as
    /// they were, so with the explore mode on, a barring group without byte +1 changes only the inputs it bars.
    #[test]
    fn bar_input_0x0088f7b0_leaves_the_groups_other_inputs() {
        for group in Group::ALL {
            let bars: Vec<NumberedInput> = GROUP_RULES
                .iter()
                .filter_map(|(g, r)| match r {
                    Rule::BarInput(i) if *g == group => Some(*i),
                    _ => None,
                })
                .collect();
            if bars.is_empty() || GROUP_RULES.contains(&(group, Rule::BarOtherInputs)) {
                continue;
            }
            let without = on(&[Group::GameModeExplore]);
            let with = on(&[Group::GameModeExplore, group]);
            for i in NumberedInput::ALL {
                let expected = !bars.contains(&i) && (without.allows_input(i) || allowing(i).contains(&group));
                assert_eq!(with.allows_input(i), expected, "{group:?} {i:?}");
            }
        }
    }

    /// PostCutsceneInputFilter bars the main menu's toggle (made from a narrow string, 0x006E1598); TrainingTutorialMode
    /// bars the quicksave.
    #[test]
    fn the_post_cutscene_and_training_filters_bar_their_text() {
        for (g, text) in [
            (Group::PostCutsceneInputFilter, "ToggleFullScreenGUIMessage MainMenu"),
            (Group::TrainingTutorialMode, "SaveGameMessage -1 2"),
        ] {
            let mut modes = InputModes::default();
            modes.activate(Slot::GameMode, Group::GameModeExplore);
            assert!(modes.allows_text(text));
            modes.push(g);
            assert!(!modes.allows_text(text), "{g:?}");
            assert!(modes.allows_text("ToggleTacticalCameraMessage"), "{g:?}");
        }
    }

    /// ResGraph's pages; Console's bytes +0 and +1 with input 0x2B alone allowed (0x006E1758 to 0x006E187A).
    #[test]
    fn res_graph_pages_and_the_console_takes_only_the_cursor() {
        assert_texts(Group::ResGraph, &["NextPageMessage", "PrevPageMessage"]);
        assert_inputs(Group::Console, &[0x2B]);
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        modes.push(Group::Console);
        assert!(!modes.allows_text("SaveGameMessage -1 2"));
        assert!(!modes.allows_input(input(0)));
        assert!(modes.allows_input(NumberedInput::CursorPosition));
    }

    /// GUITextInput and GUIPopup set byte +0 only (0x006E1B17, 0x006E1C76): over the explore mode they stop its texts
    /// but not its inputs, and keep the 15-name arrays' rules though defined after them (0x00890B35).
    #[test]
    fn text_input_and_popup_bar_other_texts_but_not_inputs() {
        for g in [Group::GUITextInput, Group::GUIPopup] {
            let mut modes = InputModes::default();
            modes.activate(Slot::GameMode, Group::GameModeExplore);
            modes.push(g);
            assert!(!modes.allows_text("SaveGameMessage -1 2"), "{g:?}");
            assert!(modes.allows_text("CursorMovedMessage"), "{g:?}");
            assert!(modes.allows_text("OpenConsoleMessage"), "{g:?}");
            assert!(modes.allows_input(input(0)), "{g:?}");
            assert!(modes.allows_input(NumberedInput::CursorPosition), "{g:?}");
        }
    }
}
