//! `CClientExoApp`'s two conversation globals.

/// The client app's two conversation globals (`CClientExoApp` +0x210 and +0x214). Outside any conversation they hold
/// whatever the last action or condition left (DAOLib dev/script_commands/dialog.md, DialogIsAmbient).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ConversationGlobals {
    /// +0x210: the action's or condition's ScriptParameter (GetConversationEntryParameter).
    pub parameter: i32,
    /// +0x214: an action's conversation's ambient flag (+0x35), a condition's line's ConversationLineAmbient (12207)
    /// (DialogIsAmbient).
    pub ambient: bool,
}
