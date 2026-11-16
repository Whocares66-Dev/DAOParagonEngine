//! The movies' commands on the gate's groups ([`ContextCommand`], DAOLib dev/GUI.md's fscommand table), the game modes'
//! groups and the tutorial's; the app's input/contexts.rs keeps which are on when (read for #352), and calls these.

use super::modes::{InputModes, Slot};
use super::tables::Group;
use crate::GameMode;

/// A movie's fscommand on the input's groups (DAOLib dev/GUI.md's fscommand table), each with the group's name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContextCommand {
    /// `CreateContext` (0x0051BF70): the group made.
    Create(String),
    /// `PushContext` (0x005205A0).
    Push(String),
    /// `PopContext` (0x0051FA40).
    Pop(String),
    /// `ActivateContext` (0x0051C000): into the set.
    Activate(String),
    /// `DeactivateContext` (0x0051C090): out of the set.
    Deactivate(String),
    /// `EnableGameMessage` (0x0051C1B0): the group and the text it lets through.
    Enable(String, String),
    /// `BlockGameMessage` (0x0051C2A0): the group and the text it stops.
    Block(String, String),
    /// `BlockGameMessagesByDefault` (0x0051C390): the group, made if there is none, stops every text it does not allow.
    BlockByDefault(String),
}

impl ContextCommand {
    /// The fscommand of this name with its argument (`"<context> <message text>"` for the two messages', the text
    /// keeping its spaces), if it is one of these.
    pub fn parse(name: &str, raw: &str) -> Option<Self> {
        let args = raw.trim();
        Some(match name {
            "CreateContext" => Self::Create(args.to_owned()),
            "PushContext" => Self::Push(args.to_owned()),
            "PopContext" => Self::Pop(args.to_owned()),
            "ActivateContext" => Self::Activate(args.to_owned()),
            "DeactivateContext" => Self::Deactivate(args.to_owned()),
            "EnableGameMessage" => {
                let (group, text) = Self::group_and_text(raw);
                Self::Enable(group, text)
            }
            "BlockGameMessage" => {
                let (group, text) = Self::group_and_text(raw);
                Self::Block(group, text)
            }
            "BlockGameMessagesByDefault" => Self::BlockByDefault(args.to_owned()),
            _ => return None,
        })
    }

    /// `EnableGameMessage`'s (0x0051C1B0) and `BlockGameMessage`'s (0x0051C2A0) split of its argument, untrimmed: the
    /// group is what comes before the first space (`wstring::find` 0x0051C1FD, 0x0051C2ED), the text all after it. With no space the find gives npos, so the group is
    /// the whole argument and, npos + 1 wrapping to 0, so is the text.
    fn group_and_text(args: &str) -> (String, String) {
        let (group, text) = args.split_once(' ').unwrap_or((args, args));
        (group.to_owned(), text.to_owned())
    }
}

/// One of the movies' commands applied. A name no group has is dropped by all but `CreateContext`, the three messages',
/// `EnableGameMessage`, `BlockGameMessage` and `BlockGameMessagesByDefault`, which make it, and `PushContext` and
/// `PopContext`, whose stack holds names.
pub fn apply(modes: &mut InputModes, command: ContextCommand) {
    match command {
        ContextCommand::Create(name) => _ = modes.create(&name),
        ContextCommand::Push(name) => modes.push_context(&name),
        ContextCommand::Pop(name) => modes.pop_context(&name),
        ContextCommand::Activate(name) => {
            if let Some(g) = modes.named(&name) {
                modes.push(g);
            }
        }
        ContextCommand::Deactivate(name) => {
            if let Some(g) = modes.named(&name) {
                modes.pop(g);
            }
        }
        // `InputModes::Group` (0x00890C60) reaches the group through `GroupAt` (0x008909D0), the map's `operator[]`:
        // a name no group has is made one.
        ContextCommand::Enable(name, text) => {
            let g = modes.create(&name);
            modes.allow_text(g, &text);
        }
        ContextCommand::Block(name, text) => {
            let g = modes.create(&name);
            modes.bar_text(g, &text);
        }
        // `InputModes::Group` (0x00890C60) ends in the map's `operator[]` (0x008909D0), which makes a name no
        // group has (0x00890A3F to 0x00890A73); the flag is then set on the new group (0x0051C3E9).
        ContextCommand::BlockByDefault(name) => {
            let g = modes.create(&name);
            modes.block_game_messages_by_default(g);
        }
    }
}

/// `GUI::ScaleformManager::SetKeyboardFilter` (0x005110F0)'s input group, for the filter it is given: an empty one (its
/// length +0x14 zero, 0x0051111B) pops `GUITextInput` (`Pop` 0x0088F8B0 at 0x00511143), any other pushes it (`Push`
/// 0x00890D40 at 0x0051116B), by name, as `ActivateContext` and `DeactivateContext` do. The filter is then stored
/// (0x00511188), whichever it was.
pub fn set_keyboard_filter(filter: &str) -> ContextCommand {
    let group = Group::GUITextInput.name().to_owned();
    if filter.is_empty() {
        ContextCommand::Deactivate(group)
    } else {
        ContextCommand::Activate(group)
    }
}

/// `GuiExternal::FilterKeyboardInput` (0x0051C760): with exactly one argument (0x0051C78F) its string is the keyboard
/// filter, given to [`set_keyboard_filter`]; the filter to store and the group's command. Any other count, nothing.
pub fn filter_keyboard_input(arg_count: usize, filter: &str) -> Option<(String, ContextCommand)> {
    (arg_count == 1).then(|| (filter.to_owned(), set_keyboard_filter(filter)))
}

/// A game mode's group (each mode's Enter, 0x00890CA0 with its class's name); none for loading and the invalid mode.
pub fn mode_group(mode: GameMode, level_up: bool) -> Option<Group> {
    Some(match mode {
        GameMode::Explore => Group::GameModeExplore,
        GameMode::Combat => Group::GameModeCombat,
        GameMode::Dead => Group::GameModeDead,
        GameMode::Gui => Group::GameModeGUI,
        GameMode::Dialog => Group::GameModeDialog,
        GameMode::Cutscene => Group::GameModeCutscene,
        GameMode::FlyCam => Group::GameModeFlyCam,
        GameMode::Fixed => Group::GameModeFixed,
        GameMode::Pregame => Group::GameModePregame,
        GameMode::Movie => Group::GameModeMovie,
        GameMode::CharGen if level_up => Group::GameModeCharGenLevelUp,
        GameMode::CharGen => Group::GameModeCharGen,
        GameMode::PartyPicker => Group::GameModePartyPicker,
        GameMode::Loading | GameMode::Invalid => return None,
    })
}

/// The seconds the post-cutscene filter lasts: the float at 0x00B16154, stored to `s_postCutsceneInputFilterTimer` by
/// `GameModeExplore::Enter` (FLD 0x0070E975, FSTP 0x0070E97B).
pub const POST_CUTSCENE_FILTER_SECONDS: f32 = 2.0;

/// Whether `GameModeExplore::Enter` (0x0070E820, the combat mode's enter too) forgets the cursor's look target
/// (`ClearCursorLookTarget` 0x0070BF00, CALL at 0x0070E93E) and clears the pre-move byte `s_movePressed` (0x00C35E77, the store
/// at 0x0070E943): the mode left (the controller's +0x88, 0x0070E927) neither explore (0) nor combat (1), 0x0070E92D to 0x0070E93A.
pub fn explore_enter_clears_cursor(left: GameMode) -> bool {
    !left.is_explore_or_combat()
}

/// What the tutorial's input group does this frame (`Some(true)` push, `Some(false)` pop): `SetTrainingMode` (0x00692E90) pushes
/// `TrainingTutorialMode` when a session begins (`was` 0, `training` not) in explore or combat (the game mode 0 or 1, 0x00692F7B),
/// Explore's Enter (`entered`) pushes it while the mode is set, and a session ending (`training` 0 after one) pops it.
pub fn training_group(entered: bool, mode: GameMode, training: i32, was: i32) -> Option<bool> {
    if training == 0 {
        return (was != 0).then_some(false);
    }
    (mode.is_explore_or_combat() && (entered || was == 0)).then_some(true)
}

/// `GameMode::UpdateInputContext` (0x00694730), the cursor's group in every mode but explore and combat: with the pointer
/// over the interface (its slot 0x11C, the CALL at 0x00694766) `CursorOverGUI` is activated in the cursor's slot
/// (0x0069479B), else deactivated from it (0x006947D0), so a cursor group the explore mode left stays.
pub fn update_input_context(modes: &mut InputModes, over_gui: bool) {
    if over_gui {
        modes.activate(Slot::Cursor, Group::CursorOverGUI);
    } else {
        modes.deactivate(Slot::Cursor, Group::CursorOverGUI);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: a tutorial session's number.
    const SESSION: i32 = 3;

    /// The movies' commands applied to the gate as the app's interface system applies them at a frame's start.
    fn apply(mut modes: InputModes, commands: Vec<ContextCommand>) -> InputModes {
        for command in commands {
            super::apply(&mut modes, command);
        }
        modes
    }

    /// `GameModePartyPicker::Leave` (0x0076BEC0): `InputModes::Deactivate` (0x0076C12D) of the group named
    /// "GameModePartyPicker" (0x00B12F6C), the one its Enter activated (0x0076CF9C): once the mode has switched away, the
    /// group in force is the next mode's, never the picker's.
    #[test]
    fn game_mode_party_picker_leave_0x0076bec0_drops_the_pickers_input_group() {
        assert_eq!(
            mode_group(GameMode::PartyPicker, false),
            Some(Group::GameModePartyPicker)
        );
        assert_eq!(
            mode_group(GameMode::PartyPicker, true),
            Some(Group::GameModePartyPicker)
        );
        for next in [
            GameMode::Explore,
            GameMode::Combat,
            GameMode::Gui,
            GameMode::Dialog,
            GameMode::Cutscene,
        ] {
            let group = mode_group(next, false);
            assert!(group.is_some());
            assert_ne!(group, Some(Group::GameModePartyPicker));
        }
    }

    /// `GameModePregame::Enter` (0x0064CB50): `InputModes::Activate` (0x00890CA0 at 0x0064CBDA) of the group named
    /// "GameModePregame" (0x00B06C18), with or without a level-up byte.
    #[test]
    fn game_mode_pregame_enter_0x0064cb50_activates_the_pregame_group() {
        assert_eq!(mode_group(GameMode::Pregame, false), Some(Group::GameModePregame));
        assert_eq!(mode_group(GameMode::Pregame, true), Some(Group::GameModePregame));
        assert_eq!(Group::GameModePregame.name(), "GameModePregame");
    }

    /// `GameModeDialog::BeginConversation` (0x006913E0): `InputModes::Activate` (0x00691716) of the group named
    /// "GameModeDialog" (0x00B0E600), with or without a level-up under way.
    #[test]
    fn begin_conversation_0x006913e0_activates_the_game_mode_dialog_group() {
        assert_eq!(mode_group(GameMode::Dialog, false), Some(Group::GameModeDialog));
        assert_eq!(mode_group(GameMode::Dialog, true), Some(Group::GameModeDialog));
        assert_eq!(Group::GameModeDialog.name(), "GameModeDialog");
    }

    fn block_by_default(name: &str) -> ContextCommand {
        ContextCommand::parse("BlockGameMessagesByDefault", name).unwrap()
    }

    /// `GameModeGUI::Leave` (0x007188C0): `InputModes::Deactivate` (0x00718916) of the group named "GameModeGUI" (0x00B133C0),
    /// the group the mode's enter activated: the GUI mode's group is GameModeGUI, whether or not a level-up is under way.
    #[test]
    fn gui_leave_0x007188c0_deactivates_the_game_mode_gui_group() {
        assert_eq!(mode_group(GameMode::Gui, false), Some(Group::GameModeGUI));
        assert_eq!(mode_group(GameMode::Gui, true), Some(Group::GameModeGUI));
    }

    /// `GameModeExplore::Enter` (0x0070E92D-0x0070E943): from any mode but explore (0) and combat (1) the look target and
    /// the pre-move byte are cleared.
    #[test]
    fn game_mode_explore_enter_0x0070e820_clears_the_cursor_entered_from_another_mode() {
        for left in [
            GameMode::Gui,
            GameMode::Dialog,
            GameMode::Cutscene,
            GameMode::Loading,
            GameMode::Dead,
            GameMode::Invalid,
        ] {
            assert!(explore_enter_clears_cursor(left), "{left:?}");
        }
    }

    /// 0x0070E935 and 0x0070E93A jump past the clears where the mode left is explore or combat.
    #[test]
    fn game_mode_explore_enter_0x0070e820_keeps_the_cursor_entered_from_explore_or_combat() {
        assert!(!explore_enter_clears_cursor(GameMode::Explore));
        assert!(!explore_enter_clears_cursor(GameMode::Combat));
    }

    /// The enter's push of `TrainingTutorialMode` (0x0070EA6D) where a training is under way, in explore and in combat, even
    /// with the session not new; none without one.
    #[test]
    fn game_mode_explore_enter_0x0070e820_pushes_the_training_group_for_a_session() {
        assert_eq!(training_group(true, GameMode::Explore, SESSION, SESSION), Some(true));
        assert_eq!(training_group(true, GameMode::Combat, SESSION, SESSION), Some(true));
        assert_eq!(training_group(true, GameMode::Explore, 0, 0), None);
    }

    /// `InputModes::Activate("GameModeExplore")` (0x0070E8C8): the explore mode's group.
    #[test]
    fn game_mode_explore_enter_0x0070e820_activates_the_explore_group() {
        assert_eq!(mode_group(GameMode::Explore, false), Some(Group::GameModeExplore));
    }

    /// From the dialogue (4) or a cutscene (5) (0x0070E96B, 0x0070E970) the filter's timer is set to the float at 0x00B16154.
    #[test]
    fn game_mode_explore_enter_0x0070e820_sets_the_filter_timer_after_a_dialogue_or_a_cutscene() {
        assert_eq!(POST_CUTSCENE_FILTER_SECONDS, 2.0);
        assert!(GameMode::Dialog.is_dialog_or_cutscene());
        assert!(GameMode::Cutscene.is_dialog_or_cutscene());
        assert!(!GameMode::Gui.is_dialog_or_cutscene());
        assert!(!GameMode::Loading.is_dialog_or_cutscene());
    }

    /// 0x0051C3E9 sets the named group's byte +0: once it is on, the texts it allows still pass and every other text is
    /// barred, even one another group on allows.
    #[test]
    fn block_game_messages_by_default_bars_every_text_the_group_does_not_allow() {
        let mut modes = InputModes::default();
        let a = modes.create("A");
        let b = modes.create("B");
        modes.allow_text(a, "X");
        modes.allow_text(b, "Y");
        modes.push(a);
        modes.push(b);
        assert!(modes.allows_text("X"));
        assert!(modes.allows_text("Y"));
        let modes = apply(modes, vec![block_by_default("A")]);
        assert!(modes.allows_text("X"));
        assert!(!modes.allows_text("Y"));
    }

    /// `InputModes::Group` (0x00890C60) ends in the map's `operator[]` (0x008909D0, the insert 0x00890A3F to
    /// 0x00890A73): a name no group has is made, empty, with the byte set, so it bars every text once it is on.
    #[test]
    fn block_game_messages_by_default_makes_a_group_no_name_has() {
        let mut modes = InputModes::default();
        assert_eq!(modes.named("New"), None);
        let b = modes.create("B");
        modes.allow_text(b, "Y");
        modes.push(b);
        let mut modes = apply(modes, vec![block_by_default("New")]);
        let new = modes.named("New").expect("the group is made");
        // Made, not put on.
        assert!(modes.allows_text("Y"));
        modes.push(new);
        assert!(!modes.allows_text("Y"));
    }

    /// Only byte +0 is written: the group's allowed and barred texts, the other groups' rules and which groups are on
    /// stay as they were (a group not on still bars nothing).
    #[test]
    fn block_game_messages_by_default_keeps_the_other_rules_and_what_is_on() {
        let mut modes = InputModes::default();
        let a = modes.create("A");
        let b = modes.create("B");
        modes.allow_text(a, "X");
        modes.allow_text(a, "Z");
        modes.bar_text(a, "Z");
        modes.allow_text(b, "Y");
        modes.push(b);
        let mut modes = apply(modes, vec![block_by_default("A")]);
        assert_eq!(modes.named("A"), Some(a));
        // "A" is not on, and "B" bars no more than before.
        assert!(modes.allows_text("Y"));
        assert!(!modes.allows_text("W"));
        modes.pop(b);
        assert!(!modes.allows_text("Y"));
        modes.push(a);
        assert!(modes.allows_text("X"));
        assert!(!modes.allows_text("Z"));
    }

    /// The tutorial's input group follows `SetTrainingMode`: pushed when a session begins in explore or combat and when explore or
    /// combat is entered while it is set, never in another mode, popped when the session ends.
    #[test]
    fn training_tutorial_mode_is_pushed_by_a_session_in_explore_or_combat_and_popped_when_it_ends() {
        assert_eq!(training_group(false, GameMode::Explore, SESSION, 0), Some(true));
        assert_eq!(training_group(false, GameMode::Combat, SESSION, 0), Some(true));
        assert_eq!(training_group(false, GameMode::Dialog, SESSION, 0), None);
        assert_eq!(training_group(true, GameMode::Dialog, SESSION, SESSION), None);
        assert_eq!(training_group(true, GameMode::Explore, SESSION, SESSION), Some(true));
        assert_eq!(training_group(false, GameMode::Explore, SESSION, SESSION), None);
        assert_eq!(training_group(false, GameMode::Explore, 0, SESSION), Some(false));
        assert_eq!(training_group(false, GameMode::Explore, 0, 0), None);
    }

    /// `GameModeCutscene::Leave` (0x00692450) deactivates `"GameModeCutscene"` from the game mode's slot, slot 0
    /// (`InputModes::Deactivate` 0x00890DB0, the CALL at 0x00692685): the cut's skip message is no longer let through.
    #[test]
    fn leave_0x00692450_deactivates_the_cutscenes_group() {
        use super::super::modes::Slot;
        let group = mode_group(GameMode::Cutscene, false).unwrap();
        assert_eq!(group, Group::GameModeCutscene);
        assert_eq!(group.name(), "GameModeCutscene");
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, group);
        assert!(modes.allows_text("SkipCutsceneMessage"));
        modes.deactivate(Slot::GameMode, group);
        assert!(!modes.allows_text("SkipCutsceneMessage"));
    }

    /// `GameModeCutscene::Enter` (0x00692980) activates `"GameModeCutscene"` in the game mode's slot, slot 0
    /// (`InputModes::Activate` 0x00890CA0, the CALL at 0x00692C36), in place of the mode before: the skip message goes
    /// through and explore's save no longer does.
    #[test]
    fn enter_0x00692980_activates_the_cutscenes_group_in_place_of_explores() {
        use super::super::modes::Slot;
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, mode_group(GameMode::Explore, false).unwrap());
        assert!(modes.allows_text("SaveGameMessage -1 2"));
        modes.activate(Slot::GameMode, mode_group(GameMode::Cutscene, false).unwrap());
        assert!(modes.allows_text("SkipCutsceneMessage"));
        assert!(!modes.allows_text("SaveGameMessage -1 2"));
    }

    /// The cursor's slot (slot 2, `PUSH 2` at 0x0069478C and 0x006947C1) as a group.
    fn cursor(modes: &InputModes) -> Option<super::super::modes::GroupId> {
        modes.slot(Slot::Cursor)
    }

    /// 0x00694730 over the interface: `CursorOverGUI` goes into the cursor's slot (Activate, 0x0069479B), in place of
    /// the group the explore mode left there.
    #[test]
    fn update_input_context_0x00694730_over_the_interface_puts_cursor_over_gui() {
        let mut modes = InputModes::default();
        update_input_context(&mut modes, true);
        assert_eq!(cursor(&modes), Some(Group::CursorOverGUI.into()));
        let mut modes = InputModes::default();
        modes.activate(Slot::Cursor, Group::CursorOverHostileNPC);
        update_input_context(&mut modes, true);
        assert_eq!(cursor(&modes), Some(Group::CursorOverGUI.into()));
    }

    /// Activate (0x00890CA0) refuses a group in the set: with `CursorOverGUI` pushed, the cursor's slot keeps its group.
    #[test]
    fn update_input_context_0x00694730_leaves_the_slot_when_cursor_over_gui_is_pushed() {
        let mut modes = InputModes::default();
        modes.activate(Slot::Cursor, Group::CursorOverFriendlyNPC);
        modes.push(Group::CursorOverGUI);
        update_input_context(&mut modes, true);
        assert_eq!(cursor(&modes), Some(Group::CursorOverFriendlyNPC.into()));
        assert!(modes.is_pushed(Group::CursorOverGUI));
    }

    /// 0x00694730 off the interface: `CursorOverGUI` is taken from the cursor's slot (Deactivate, 0x006947D0), leaving
    /// it empty.
    #[test]
    fn update_input_context_0x00694730_off_the_interface_takes_cursor_over_gui() {
        let mut modes = InputModes::default();
        update_input_context(&mut modes, true);
        update_input_context(&mut modes, false);
        assert_eq!(cursor(&modes), None);
    }

    /// Deactivate (0x00890DB0) empties the slot only when it holds the group: the explore mode's cursor group stays
    /// through the other modes when the pointer is off the interface.
    #[test]
    fn update_input_context_0x00694730_off_the_interface_keeps_another_cursor_group() {
        let mut modes = InputModes::default();
        modes.activate(Slot::Cursor, Group::CursorOverHostileNPC);
        update_input_context(&mut modes, false);
        assert_eq!(cursor(&modes), Some(Group::CursorOverHostileNPC.into()));
        let mut empty = InputModes::default();
        update_input_context(&mut empty, false);
        assert_eq!(cursor(&empty), None);
    }

    /// Only the cursor's slot is touched: the game mode's and the interface's slots and the set stay as they were.
    #[test]
    fn update_input_context_0x00694730_touches_only_the_cursor_slot() {
        for over in [true, false] {
            let mut modes = InputModes::default();
            modes.activate(Slot::GameMode, Group::GameModeDialog);
            modes.activate(Slot::Interface, Group::CursorOverGUI);
            modes.push(Group::PostCutsceneInputFilter);
            update_input_context(&mut modes, over);
            assert_eq!(modes.slot(Slot::GameMode), Some(Group::GameModeDialog.into()));
            assert_eq!(modes.slot(Slot::Interface), Some(Group::CursorOverGUI.into()));
            assert!(modes.is_pushed(Group::PostCutsceneInputFilter));
        }
    }

    /// The input's groups after the movies' commands.
    fn run(mut modes: InputModes, commands: &[(&str, &str)]) -> InputModes {
        for (name, args) in commands {
            super::apply(
                &mut modes,
                ContextCommand::parse(name, args).expect("a context command"),
            );
        }
        modes
    }

    #[test]
    fn activate_context_turns_a_made_group_on() {
        let modes = run(
            InputModes::default(),
            &[
                ("CreateContext", "MenuContext"),
                ("EnableGameMessage", "MenuContext OpenMenuMessage"),
                ("ActivateContext", "MenuContext"),
            ],
        );
        assert!(modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn activate_context_on_an_unknown_name_changes_nothing() {
        let modes = run(InputModes::default(), &[("ActivateContext", "MenuContext")]);
        assert_eq!(modes.named("MenuContext"), None);
        assert!(!modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn activate_context_leaves_out_a_group_in_a_slot() {
        // PushContext puts the group in the interface's slot; the activate then does nothing, so once the pop empties
        // the slot the group is off.
        let modes = run(
            InputModes::default(),
            &[
                ("CreateContext", "MenuContext"),
                ("EnableGameMessage", "MenuContext OpenMenuMessage"),
                ("PushContext", "MenuContext"),
                ("ActivateContext", "MenuContext"),
                ("PopContext", "MenuContext"),
            ],
        );
        assert!(!modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn activate_context_twice_is_undone_by_one_deactivate() {
        let modes = run(
            InputModes::default(),
            &[
                ("CreateContext", "MenuContext"),
                ("EnableGameMessage", "MenuContext OpenMenuMessage"),
                ("ActivateContext", "MenuContext"),
                ("ActivateContext", "MenuContext"),
                ("DeactivateContext", "MenuContext"),
            ],
        );
        assert!(!modes.allows_text("OpenMenuMessage"));
    }

    /// A made group with its text, activated into the set.
    const MENU_ON: [(&str, &str); 3] = [
        ("CreateContext", "MenuContext"),
        ("EnableGameMessage", "MenuContext OpenMenuMessage"),
        ("ActivateContext", "MenuContext"),
    ];

    #[test]
    fn deactivate_context_takes_a_group_out_of_the_set() {
        let mut commands = MENU_ON.to_vec();
        commands.push(("DeactivateContext", "MenuContext"));
        let modes = run(InputModes::default(), &commands);
        assert!(!modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn deactivate_context_on_an_unknown_name_changes_nothing() {
        let mut commands = MENU_ON.to_vec();
        commands.push(("DeactivateContext", "PopupContext"));
        let modes = run(InputModes::default(), &commands);
        assert_eq!(modes.named("PopupContext"), None);
        assert!(modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn deactivate_context_on_a_group_not_in_the_set_changes_nothing() {
        let mut commands = MENU_ON.to_vec();
        commands.push(("CreateContext", "PopupContext"));
        commands.push(("EnableGameMessage", "PopupContext ClosePopupMessage"));
        commands.push(("DeactivateContext", "PopupContext"));
        let modes = run(InputModes::default(), &commands);
        assert!(modes.allows_text("OpenMenuMessage"));
        assert!(!modes.allows_text("ClosePopupMessage"));
    }

    #[test]
    fn deactivate_context_leaves_a_group_in_a_slot_on() {
        let modes = run(
            InputModes::default(),
            &[
                ("CreateContext", "MenuContext"),
                ("EnableGameMessage", "MenuContext OpenMenuMessage"),
                ("PushContext", "MenuContext"),
                ("DeactivateContext", "MenuContext"),
            ],
        );
        assert!(modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn enable_game_message_lets_the_text_through_its_group() {
        let modes = run(
            InputModes::default(),
            &[
                ("CreateContext", "MenuContext"),
                ("EnableGameMessage", "MenuContext SelectResponseMessage 3"),
                ("ActivateContext", "MenuContext"),
            ],
        );
        assert!(modes.allows_text("SelectResponseMessage 3"));
        assert!(!modes.allows_text("SelectResponseMessage 4"));
    }

    #[test]
    fn enable_game_message_splits_at_the_first_space_untrimmed() {
        let enable = |args| ContextCommand::parse("EnableGameMessage", args);
        assert_eq!(
            enable("MenuContext SelectResponseMessage 3"),
            Some(ContextCommand::Enable(
                "MenuContext".into(),
                "SelectResponseMessage 3".into()
            ))
        );
        assert_eq!(
            enable("MenuContext  OpenMenuMessage "),
            Some(ContextCommand::Enable("MenuContext".into(), " OpenMenuMessage ".into()))
        );
        assert_eq!(
            enable(" MenuContext OpenMenuMessage"),
            Some(ContextCommand::Enable("".into(), "MenuContext OpenMenuMessage".into()))
        );
    }

    #[test]
    fn enable_game_message_without_a_space_names_group_and_text_alike() {
        assert_eq!(
            ContextCommand::parse("EnableGameMessage", "OpenMenuMessage"),
            Some(ContextCommand::Enable(
                "OpenMenuMessage".into(),
                "OpenMenuMessage".into()
            ))
        );
        let modes = run(
            InputModes::default(),
            &[
                ("EnableGameMessage", "OpenMenuMessage"),
                ("ActivateContext", "OpenMenuMessage"),
            ],
        );
        assert!(modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn enable_game_message_makes_a_group_for_an_unknown_name() {
        let modes = run(
            InputModes::default(),
            &[("EnableGameMessage", "MenuContext OpenMenuMessage")],
        );
        assert!(modes.named("MenuContext").is_some());
        assert!(!modes.allows_text("OpenMenuMessage"));
        let modes = run(modes, &[("ActivateContext", "MenuContext")]);
        assert!(modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn enable_game_message_again_keeps_the_groups_rules() {
        let modes = run(
            InputModes::default(),
            &[
                ("CreateContext", "MenuContext"),
                ("EnableGameMessage", "MenuContext OpenMenuMessage"),
                ("EnableGameMessage", "MenuContext CloseMenuMessage"),
                ("EnableGameMessage", "MenuContext OpenMenuMessage"),
                ("ActivateContext", "MenuContext"),
            ],
        );
        assert!(modes.allows_text("OpenMenuMessage"));
        assert!(modes.allows_text("CloseMenuMessage"));
    }

    #[test]
    fn block_game_message_stops_the_text_another_group_allows() {
        let mut commands = MENU_ON.to_vec();
        commands.push(("CreateContext", "PopupContext"));
        commands.push(("BlockGameMessage", "PopupContext OpenMenuMessage"));
        let modes = run(InputModes::default(), &commands);
        assert!(modes.allows_text("OpenMenuMessage"));
        let mut modes = run(modes, &[("ActivateContext", "PopupContext")]);
        assert!(!modes.allows_text("OpenMenuMessage"));
        modes = run(modes, &[("DeactivateContext", "PopupContext")]);
        assert!(modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn block_game_message_splits_at_the_first_space_untrimmed() {
        let block = |args| ContextCommand::parse("BlockGameMessage", args);
        assert_eq!(
            block("PopupContext SelectResponseMessage 3"),
            Some(ContextCommand::Block(
                "PopupContext".into(),
                "SelectResponseMessage 3".into()
            ))
        );
        assert_eq!(
            block("PopupContext  OpenMenuMessage "),
            Some(ContextCommand::Block("PopupContext".into(), " OpenMenuMessage ".into()))
        );
        assert_eq!(
            block(" PopupContext OpenMenuMessage"),
            Some(ContextCommand::Block("".into(), "PopupContext OpenMenuMessage".into()))
        );
    }

    #[test]
    fn block_game_message_without_a_space_names_group_and_text_alike() {
        assert_eq!(
            ContextCommand::parse("BlockGameMessage", "OpenMenuMessage"),
            Some(ContextCommand::Block(
                "OpenMenuMessage".into(),
                "OpenMenuMessage".into()
            ))
        );
        let mut commands = MENU_ON.to_vec();
        commands.push(("BlockGameMessage", "OpenMenuMessage"));
        commands.push(("ActivateContext", "OpenMenuMessage"));
        let modes = run(InputModes::default(), &commands);
        assert!(!modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn block_game_message_makes_a_group_for_an_unknown_name() {
        let mut commands = MENU_ON.to_vec();
        commands.push(("BlockGameMessage", "PopupContext OpenMenuMessage"));
        let modes = run(InputModes::default(), &commands);
        assert!(modes.named("PopupContext").is_some());
        assert!(modes.allows_text("OpenMenuMessage"));
        let modes = run(modes, &[("ActivateContext", "PopupContext")]);
        assert!(!modes.allows_text("OpenMenuMessage"));
    }

    #[test]
    fn block_game_message_again_keeps_the_texts_the_group_stops() {
        let mut commands = MENU_ON.to_vec();
        commands.push(("EnableGameMessage", "MenuContext CloseMenuMessage"));
        commands.push(("BlockGameMessage", "PopupContext OpenMenuMessage"));
        commands.push(("BlockGameMessage", "PopupContext CloseMenuMessage"));
        commands.push(("BlockGameMessage", "PopupContext OpenMenuMessage"));
        commands.push(("ActivateContext", "PopupContext"));
        let modes = run(InputModes::default(), &commands);
        assert!(!modes.allows_text("OpenMenuMessage"));
        assert!(!modes.allows_text("CloseMenuMessage"));
    }

    /// A text `GUITextInput` allows (tables.rs's rules), so whether the group is on can be read through the gate.
    const TEXT_INPUT_TEXT: &str = "CursorMovedMessage";

    /// `FilterKeyboardInput` with this many arguments and this filter, its command applied to the gate.
    fn filter(modes: InputModes, count: usize, text: &str) -> (Option<String>, InputModes) {
        match filter_keyboard_input(count, text) {
            Some((stored, command)) => (Some(stored), apply(modes, vec![command])),
            None => (None, modes),
        }
    }

    /// 0x0051C78F: one argument, and its string is the filter stored (0x00511188), as given.
    #[test]
    fn filter_keyboard_input_with_one_argument_stores_its_string_as_the_filter() {
        let (stored, _) = filter(InputModes::default(), 1, "<>:\"/\\|?* ");
        assert_eq!(stored.as_deref(), Some("<>:\"/\\|?* "));
    }

    /// JNZ 0x0051C798: no argument or more than one, nothing stored and no group pushed or popped.
    #[test]
    fn filter_keyboard_input_with_other_than_one_argument_changes_nothing() {
        for count in [0, 2, 3] {
            assert_eq!(filter_keyboard_input(count, "abc"), None);
            assert_eq!(filter_keyboard_input(count, ""), None);
        }
        // The group a filter pushed stays on through a call with two arguments and an empty filter.
        let (_, modes) = filter(InputModes::default(), 1, "abc");
        let (stored, modes) = filter(modes, 2, "");
        assert_eq!(stored, None);
        assert!(modes.allows_text(TEXT_INPUT_TEXT));
    }

    /// 0x0051111B, 0x0051116B: a filter with characters pushes `GUITextInput` into the set.
    #[test]
    fn filter_keyboard_input_with_a_filter_pushes_gui_text_input() {
        let modes = InputModes::default();
        assert!(!modes.allows_text(TEXT_INPUT_TEXT));
        let (_, modes) = filter(modes, 1, "abc");
        assert!(modes.allows_text(TEXT_INPUT_TEXT));
        assert_eq!(
            set_keyboard_filter("abc"),
            ContextCommand::Activate(Group::GUITextInput.name().to_owned())
        );
    }

    /// 0x0051111B, 0x00511143: an empty filter pops `GUITextInput` and is stored, so nothing is refused.
    #[test]
    fn filter_keyboard_input_with_an_empty_filter_pops_gui_text_input_and_clears_the_filter() {
        let (_, modes) = filter(InputModes::default(), 1, "abc");
        let (stored, modes) = filter(modes, 1, "");
        assert_eq!(stored.as_deref(), Some(""));
        assert!(!modes.allows_text(TEXT_INPUT_TEXT));
        assert_eq!(
            set_keyboard_filter(""),
            ContextCommand::Deactivate(Group::GUITextInput.name().to_owned())
        );
    }

    /// `Push` 0x00890D40 adds to a set and `Pop` 0x0088F8B0 removes from it: two filters in a row, then one empty, leave
    /// the group off; an empty filter with the group off pops nothing else.
    #[test]
    fn filter_keyboard_input_pushes_once_however_many_filters_and_one_empty_pops_it() {
        let (_, modes) = filter(InputModes::default(), 1, "abc");
        let (_, modes) = filter(modes, 1, "xyz");
        let (_, modes) = filter(modes, 1, "");
        assert!(!modes.allows_text(TEXT_INPUT_TEXT));
        let modes = run(modes, &MENU_ON);
        let (_, after) = filter(modes, 1, "");
        assert!(after.allows_text("OpenMenuMessage"));
        assert!(!after.allows_text(TEXT_INPUT_TEXT));
    }
}
