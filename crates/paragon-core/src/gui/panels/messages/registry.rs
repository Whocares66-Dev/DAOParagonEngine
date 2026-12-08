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

/// The class a name of the movies' means: with or without its `Message`, and the object's path before the last dot
/// taken off.
pub fn find(name: &str) -> Option<&'static GuiMessage> {
    let name = name.rsplit('.').next().unwrap_or(name);
    let short = name.strip_suffix("Message").unwrap_or(name);
    GUI_MESSAGES
        .iter()
        .chain(&SYSTEM_MESSAGES)
        .find(|m| m.name.strip_suffix("Message") == Some(short))
}

/// Whether a binding's text makes a message a binding may make, of those the GUI files by name: an unknown name is
/// another system's, and the groups' tables say what it may do (input/tables.rs).
pub fn bindable(text: &str) -> bool {
    let name = text.split(' ').next().unwrap_or(text);
    find(name).is_none_or(|m| m.bindable)
}
