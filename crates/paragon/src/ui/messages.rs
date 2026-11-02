//! The GUI's message names: the classes a movie's `SendMessage` or a key binding can make by name.
//!
//! What was taken from where (#351's gui-05, gui-08, gui-09, gui-13 and gui-14, reconciled):
//! - `GUI::DragonAgeGUISystem::DragonAgeGUISystem` (0x00613B40) files 40 names in the text registry (the CRC-32 of the
//!   UTF-16 name, 0x004CA9A0), through `Messages::RegisterText<…>` 0x00611960-0x00613760, in this order. Only
//!   InvokeCallbackMessage goes in the binding registry too (`RegisterBindingText` 0x00611A20,
//!   `GetBindingTextRegistry` 0x00613A30): of these, it alone may be made by a key binding.
//! - `GUISystem`'s own seven (0x00526430): the console's and the log's, the scripts' and SetCursorMessage.
//! - The movies name a class with or without its `Message` (`GUI.GoToQuest`, `GUI.GoToGuiWithFollowerMessage`).
//! - `GuiExternal::SendMessage` (0x0051C83B) takes the object path and the name at the last dot (`BuildSendMessage`
//!   0x00524E30) and has the new message read the remaining values in order (0x00524D40). A value's reader does nothing
//!   past the last value, so a field left over keeps its default, 0, false or empty. Numbers are cut toward zero (an int by
//!   `_ftol`, 0x005271E0; an unsigned by FISTP under round-toward-zero, keeping the low word, 0x00527210), a float is the
//!   double narrowed (0x00527260), a string reads a value's string (0x005270A0), and a bool copies the value's first payload
//!   byte (0x005270F0).
//!
//! Paragon's message handlers take text, as the fscommand's route gives it (`ExternalCommands.SendMessageArgs`), so the
//! typed route (`ExternalCommands.SendMessageValues`, which no shipped movie calls) is turned into the same text here.
//!
//! INFERRED (#169): a value of the wrong kind for a string or bool field is read as empty or false (the readers take the
//! payload as they find it: a string's pointer read as a bool, a number's bits as a string, neither of which a shipped movie
//! sends); the fields of the messages marked `None` are not read.

use paragon_gui::player::ExternalValue;

/// The kind of a message's field, as its `Serialize` reads it (slots +0x14, +0x34, +0x20, +0x24, +0x1C of the stream).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Text,
    Bool,
    Unsigned,
    Int,
    Float,
}

/// One message class the GUI files by name.
#[derive(Clone, Copy, Debug)]
pub struct GuiMessage {
    /// The class's name, with its `Message`.
    pub name: &'static str,
    /// Its fields in the order its `Serialize` reads them; `None` where that is not read.
    pub fields: Option<&'static [Field]>,
    /// Whether a key binding may make it (the binding registry, 0x00613A30).
    pub bindable: bool,
}

const fn text(name: &'static str, fields: Option<&'static [Field]>) -> GuiMessage {
    GuiMessage {
        name,
        fields,
        bindable: false,
    }
}

use Field::{Bool, Float, Int, Text, Unsigned};

/// `DragonAgeGUISystem`'s 40 (0x00613D82-0x006146F3), in its order.
pub const GUI_MESSAGES: [GuiMessage; 40] = [
    GuiMessage {
        name: "InvokeCallbackMessage",
        fields: Some(&[Text, Text, Text]),
        bindable: true,
    },
    text("ShowInventoryGUIMessage", Some(&[Bool, Unsigned, Bool])),
    text("HideInventoryGUIMessage", Some(&[])),
    text("ShowJournalGUIMessage", Some(&[])),
    text("HideJournalGUIMessage", Some(&[])),
    text("ShowConversationGUIMessage", Some(&[])),
    text("HideConversationGUIMessage", Some(&[])),
    text("ShowCharGenGUIMessage", Some(&[Int])),
    text("HideCharGenGUIMessage", Some(&[])),
    text("ShowCraftingGUIMessage", None),
    text("HideCraftingGUIMessage", Some(&[])),
    text("ShowContainerGUIMessage", Some(&[Unsigned, Bool])),
    text("HideContainerGUIMessage", Some(&[])),
    text("UpdateFloatyLayerStageSizeMessage", Some(&[Int, Int])),
    text("GoToQuestMessage", Some(&[Text, Bool])),
    text("GoToCodexMessage", Some(&[Text])),
    text("GoToJournalPRCTabMessage", Some(&[Text])),
    text("GoToItemMessage", Some(&[Unsigned])),
    text("GoToLevelUpMessage", Some(&[Unsigned, Bool])),
    text("GoToGuiWithFollowerMessage", Some(&[Text, Unsigned])),
    text("GoToStoreMessage", Some(&[])),
    text("GoToForumsMessage", Some(&[])),
    text("GoToOnlineProfileMessage", Some(&[])),
    text("GoToForgotPasswordMessage", Some(&[])),
    text("ShowDialogBoxMessage", Some(&[])),
    text("ShowItemSplitDialogMessage", Some(&[])),
    text("RotatePaperdollLeftMessage", None),
    text("RotatePaperdollRightMessage", None),
    text("RotatePaperdollCameraMessage", None),
    text("UpdatePortraitMessage", None),
    text("RepairItemMessage", None),
    text("AttachRuneToItemMessage", None),
    text("DetachRuneFromItemMessage", None),
    text("SetSoundSetMessage", None),
    text("TestSoundSetMessage", Some(&[Unsigned])),
    text("PlaySoundSetEntryMessage", None),
    text("StartDraggingMessage", Some(&[Float, Float])),
    text("StopDraggingMessage", Some(&[Bool])),
    text("DialogBoxClosedMessage", Some(&[])),
    text("ForceInventoryRefreshMessage", Some(&[])),
];

/// `GUISystem`'s own seven (0x00526430).
pub const SYSTEM_MESSAGES: [GuiMessage; 7] = [
    text("PrintToConsoleMessage", Some(&[Text, Int, Float])),
    text("PrintToLogMessage", None),
    text("PrintToLogWindowMessage", None),
    text("RunConsoleCommandMessage", Some(&[Text])),
    text("RunClientScriptMessage", Some(&[Text])),
    text("RunScriptMessage", Some(&[Text])),
    text("SetCursorMessage", Some(&[Text])),
];

/// The class a name of the movies' means: with or without its `Message`, and the object's path before the last dot taken off.
pub fn find(name: &str) -> Option<&'static GuiMessage> {
    let name = name.rsplit('.').next().unwrap_or(name);
    let short = name.strip_suffix("Message").unwrap_or(name);
    GUI_MESSAGES
        .iter()
        .chain(&SYSTEM_MESSAGES)
        .find(|m| m.name.strip_suffix("Message") == Some(short))
}

/// Whether a binding's text makes a message a binding may make, of those the GUI files by name: an unknown name is another
/// system's, and the groups' tables say what it may do (input/tables.rs).
pub fn bindable(text: &str) -> bool {
    let name = text.split(' ').next().unwrap_or(text);
    find(name).is_none_or(|m| m.bindable)
}

/// The first word of a message's text: `<path>.<name>`.
pub fn name_of(message: &str) -> &str {
    message.split_whitespace().next().unwrap_or("")
}

/// A number as an int field reads it: cut toward zero (`_ftol`, 0x005271E0). Rust's cast saturates where the x87's would give
/// the indefinite value, which nothing sends.
fn int(v: f64) -> i32 {
    v as i32
}

/// A number as an unsigned field reads it: cut toward zero, the low word of the 64 bits (0x00527210), so -1 is 0xFFFFFFFF.
fn unsigned(v: f64) -> u32 {
    v as i64 as u32
}

/// The field's text from a movie's value.
fn field_text(field: Field, value: &ExternalValue) -> String {
    match (field, value) {
        (Field::Text, ExternalValue::String(s)) => s.clone(),
        (Field::Bool, ExternalValue::Bool(b)) => u8::from(*b).to_string(),
        (Field::Bool, _) => "0".into(),
        (Field::Int, ExternalValue::Number(n)) => int(*n).to_string(),
        (Field::Unsigned, ExternalValue::Number(n)) => unsigned(*n).to_string(),
        (Field::Float, ExternalValue::Number(n)) => (*n as f32).to_string(),
        (Field::Text, _) => String::new(),
        (Field::Int | Field::Unsigned | Field::Float, _) => "0".into(),
    }
}

/// A value of a message whose fields Paragon does not list (another system's, read by its own handler as text): as the
/// fscommand's route would write it.
fn plain_text(value: &ExternalValue) -> String {
    match value {
        ExternalValue::String(s) => s.clone(),
        ExternalValue::Bool(b) => u8::from(*b).to_string(),
        ExternalValue::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// `ExternalInterface.call("SendMessage", "<path>.<name>", values...)` (0x0051C83B: the count not 0 and the first value a
/// string, else nothing) as the text the handlers take. Values past a message's fields are not read.
pub fn from_values(values: &[ExternalValue]) -> Option<String> {
    let (ExternalValue::String(name), rest) = values.split_first()? else {
        return None;
    };
    let fields = find(name).and_then(|m| m.fields);
    let mut out = name.clone();
    match fields {
        Some(fields) => {
            for (field, value) in fields.iter().zip(rest) {
                out.push(' ');
                out += &field_text(*field, value);
            }
        }
        None => {
            for value in rest {
                out.push(' ');
                out += &plain_text(value);
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_holds_forty_names_and_one_a_binding_may_make() {
        let mut names: Vec<&str> = GUI_MESSAGES.iter().map(|m| m.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 40);
        let bindable: Vec<&str> = GUI_MESSAGES.iter().filter(|m| m.bindable).map(|m| m.name).collect();
        assert_eq!(bindable, ["InvokeCallbackMessage"]);
    }

    #[test]
    fn a_name_is_found_with_or_without_its_message_and_its_path() {
        assert_eq!(find("GUI.GoToQuest").unwrap().name, "GoToQuestMessage");
        assert_eq!(
            find("GUI.GoToGuiWithFollowerMessage").unwrap().name,
            "GoToGuiWithFollowerMessage"
        );
        assert_eq!(find("RepairItem").unwrap().name, "RepairItemMessage");
        assert_eq!(find("SetCursorMessage").unwrap().name, "SetCursorMessage");
        assert!(find("GUI.NoSuchThing").is_none());
    }

    #[test]
    fn a_binding_makes_only_the_callback_of_the_guis_own() {
        assert!(bindable("InvokeCallbackMessage Quickbar Quickbar.SwitchWeaponSet"));
        assert!(!bindable("GoToLevelUpMessage 1 0"));
        assert!(!bindable("ShowDialogBoxMessage"));
        // Another system's: the groups' tables decide.
        assert!(bindable("ToggleFullScreenGUIMessage Inventory"));
    }

    #[test]
    fn a_movies_values_are_read_as_the_fields_read_them() {
        let s = |t: &str| ExternalValue::String(t.into());
        let n = ExternalValue::Number;
        // An unsigned is cut toward zero, a bool only from a Boolean.
        assert_eq!(
            from_values(&[s("GUI.GoToLevelUp"), n(12.9), ExternalValue::Bool(true)]).as_deref(),
            Some("GUI.GoToLevelUp 12 1")
        );
        assert_eq!(
            from_values(&[s("GUI.GoToLevelUp"), n(12.0), n(1.0)]).as_deref(),
            Some("GUI.GoToLevelUp 12 0")
        );
        assert_eq!(unsigned(-1.0), u32::MAX);
        assert_eq!(int(-1.9), -1);
        // A float keeps its fraction.
        assert_eq!(
            from_values(&[s("GUI.StartDragging"), n(1.5), n(2.0)]).as_deref(),
            Some("GUI.StartDragging 1.5 2")
        );
        // A trailing value left out keeps the field's default; one too many is not read.
        assert_eq!(from_values(&[s("GUI.GoToCodex")]).as_deref(), Some("GUI.GoToCodex"));
        assert_eq!(
            from_values(&[s("GUI.GoToCodex"), s("a"), s("b")]).as_deref(),
            Some("GUI.GoToCodex a")
        );
        // The first value must be a string, and there must be one (0x0051C83B).
        assert_eq!(from_values(&[n(1.0)]), None);
        assert_eq!(from_values(&[]), None);
        // Another system's message keeps its values as text.
        assert_eq!(
            from_values(&[s("Party.HideAlert"), n(3.0)]).as_deref(),
            Some("Party.HideAlert 3")
        );
    }
}
