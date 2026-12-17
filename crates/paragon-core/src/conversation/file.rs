//! A conversation's file: the `.dlg` as the rules read it, and how one is opened.
//!
//! A `.dlg` (GFF4 `CONV` `V0.1`) is a list of lines by index, each spoken by an NPC (an `NTRY`) or offered to the
//! player as a reply (an `RPLY`), each with a condition and an action and the indices of the lines that may follow it;
//! a starting list, the lines a conversation may open with; the voice bank its lines' voices are in; and the end action
//! run as the conversation goes. The exe reads every field in place, through `ConversationFile`'s getters, each time it
//! asks (`GetLineText` 0x007EF520 and its kin); nothing here is held but what it reads, so the getters are these
//! fields: the children (`ConversationFile::LineChildCount` 0x007EF5B0, `LineChildren` 0x007EF610), ambient
//! (`IsLineAmbient` 0x007EF660), the condition's plot, flag and test (`LineCondPlotGuid` 0x007EF6B0, `LineCondPlotFlag`
//! 0x007EF740, `LineCondPlotTest` 0x007EF7D0) and its script and parameter (0x007EF850, 0x007EF8E0), the action's five
//! (0x007EF970, 0x007EFA00, 0x007EFA90, 0x007EFB10, 0x007EFBA0), the cut (`LineHasCut` 0x007EFC30), Skip (`IsLineSkip`
//! 0x007EFC70), the switches (0x007EFE90, 0x007EFEF0, 0x007EFF80) and the speaker's tag (`GetLineSpeakerTag`
//! 0x007F03D0). The install's parse (DAOLib's `ConversationFile`) fills these types in paragon-data; a test fills them
//! by hand.
//!
//! Opening (`Conversation::Open` 0x007EF310): the name as given, `.dlg` appended where it has none; nothing opens for
//! an empty name, a resource the install lacks, or bytes without the conversation header ([`open`]).

/// A condition or an action of a line, or the conversation's end action: a plot's flag tested or set, and a script run
/// with a parameter (`ConversationLineCond` 12208 and `ConversationLineAction` 12209, each five fields;
/// `ConversationEnd` 12003).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Check {
    /// The plot's GUID; empty for none.
    pub plot: String,
    /// The plot's flag; 0 where the file writes none (`GetLineActionPlotFlag` 0x007EFA00).
    pub flag: i32,
    /// The value the flag is tested against, or set to (non-zero true).
    pub test: u8,
    /// The script; empty for none.
    pub script: String,
    /// The script's parameter, which `GetConversationEntryParameter` reads.
    pub parameter: i32,
}

/// A line of the file, the fields the rules and the host read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileLine {
    /// The player says it (an `RPLY`), else an NPC (an `NTRY`).
    pub player: bool,
    /// Its text's string reference (`u32::MAX` for none).
    pub text: u32,
    /// Its inline text string from the `.dlg` `TlkString`, where embedded (e.g. standalone modules without `.tlk`).
    pub inline_text: Option<String>,
    /// Its speaker's and its listener's tags (12202, 12203), resolved by [`crate::conversation::tags`].
    pub speaker: String,
    pub listener: String,
    /// A reply's icon (12205): its row of `toolset_dlgicons`.
    pub icon: i32,
    pub condition: Check,
    pub action: Check,
    /// The lines that may follow it (12400), in the file's order.
    pub children: Vec<u32>,
    /// A reply put first among those offered (12215).
    pub fast_path: bool,
    /// Never shown: passed over as it is reached (12214).
    pub skip: bool,
    /// Spoken as a bark (12207): a dialogue reaching it becomes one.
    pub ambient: bool,
    /// Played without its voice in the game (12216).
    pub no_vo_in_game: bool,
    /// Its speaker put back in its pause as the line ends (12217).
    pub revert_animation: bool,
    /// How often it may be offered (12206), as the file holds it: see [`Visibility`].
    pub visibility: i32,
    /// A row of the animations table its speaker plays (12213); none for none.
    pub animation: Option<u32>,
    /// The objects it activates or deactivates (12500), each a tag and the file's number for when: see [`Switch`].
    pub switches: Vec<(String, i32)>,
    /// It plays a cutscene of its own (12211, or a `.cut` named by 12210).
    pub cutscene: bool,
}

/// How often a line may be offered (`ConversationLineVisibility` 12206).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility {
    /// The file's 0, or any number it does not use: offered whenever its condition holds.
    Always,
    /// The file's 1: once in a conversation, kept by the conversation by the line's index (+0x60; 0x007F05B0,
    /// 0x007F1640).
    OnceAConversation,
    /// The file's 2: once in a game, kept by the party by the line's text strref (the save's seen lines; 0x007F0C80,
    /// 0x007F1700).
    OnceAGame,
}

impl Visibility {
    /// The file's number read as a visibility.
    pub fn of(file_value: i32) -> Self {
        match file_value {
            1 => Self::OnceAConversation,
            2 => Self::OnceAGame,
            _ => Self::Always,
        }
    }
}

/// A line's switch (`ConversationLineActive` 12500, read by `ApplyLineActiveSwitches` 0x007F0620): an object activated
/// or deactivated as the line is played or as the walk leaves it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Switch {
    /// Activated, else deactivated.
    pub activate: bool,
    /// At the line's play (phase 0), else as the walk leaves it (phase 1).
    pub at_start: bool,
}

impl Switch {
    /// The file's number read as a switch: 1 activate at the start, 2 activate after, 3 deactivate at the start, 4
    /// deactivate after; any other number switches nothing.
    pub fn of(file_value: i32) -> Option<Self> {
        let (activate, at_start) = match file_value {
            1 => (true, true),
            2 => (true, false),
            3 => (false, true),
            4 => (false, false),
            _ => return None,
        };
        Some(Self { activate, at_start })
    }
}

/// A conversation's file: its name, its lines, where it may open, its voice bank and its end action.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConversationFile {
    /// The resource's name without its extension, as a save keeps a bark's.
    pub name: String,
    /// The lines by index (12002); none where the parse found none.
    pub lines: Vec<Option<FileLine>>,
    /// The starting list (12000), in the file's order.
    pub starts: Vec<u32>,
    /// The voice bank (12004): a line's voice is `<bank>/VO/<strref>` ([`crate::conversation::voice`]).
    pub voice_bank: String,
    /// The end action (12003), run as the conversation object is deleted. With no 12003 struct: no script, no plot,
    /// flag 0, the value true, the parameter 0 (`ConversationFile::End*` 0x007EEF90 to 0x007EF290).
    pub end: Check,
}

impl ConversationFile {
    /// The line at an index (`Conversation::GetLine` 0x0068D840): none past the list or where the file holds none.
    pub fn line(&self, i: u32) -> Option<&FileLine> {
        line_at(&self.lines, i)
    }

    /// The text strref of the line at an index, `u32::MAX` for none.
    pub fn text(&self, i: u32) -> u32 {
        self.line(i).map_or(u32::MAX, |l| l.text)
    }

    /// The embedded inline text of the line at an index, if any.
    pub fn inline_text(&self, i: u32) -> Option<&str> {
        self.line(i).and_then(|l| l.inline_text.as_deref())
    }
}

/// The line at an index of a list (`GetLine` 0x0068D840).
pub fn line_at(lines: &[Option<FileLine>], i: u32) -> Option<&FileLine> {
    lines.get(i as usize).and_then(Option::as_ref)
}

/// `Conversation::HasConvHeader` (0x007EF150): a `.dlg`'s bytes are a conversation when they are longer than 0x1C and
/// begin `GFF `, `V4.0`, then (at 12 and 16) `CONV`, `V0.1`.
pub fn has_conv_header(data: &[u8]) -> bool {
    data.len() > 0x1C
        && &data[0..4] == b"GFF "
        && &data[4..8] == b"V4.0"
        && &data[12..16] == b"CONV"
        && &data[16..20] == b"V0.1"
}

/// The resource a conversation opens (`Conversation::Open` 0x007EF310): the name as given, with `.dlg` appended where
/// it holds none (a search for ".dlg" anywhere in it, case-sensitive); none for an empty name.
pub fn dlg_resource_name(name: &str) -> Option<String> {
    if name.is_empty() {
        return None;
    }
    Some(if name.contains(".dlg") {
        name.to_string()
    } else {
        format!("{name}.dlg")
    })
}

/// `Conversation::Open` (0x007EF310): the conversation's bytes, as the engine opens them. The resource is
/// [`dlg_resource_name`]'s, read by `read`, and must pass [`has_conv_header`]. Nothing opens for an empty name
/// (0x007EF33E), a resource not found (0x007EF3B3) or bytes with no conversation header (0x007EF3CF).
pub fn open(name: &str, read: impl FnOnce(&str) -> Option<Vec<u8>>) -> Option<Vec<u8>> {
    let resource = dlg_resource_name(name)?;
    read(&resource).filter(|bytes| has_conv_header(bytes))
}

#[cfg(test)]
mod tests {
    use super::Switch;

    /// A switch's value shall name when and which way its object is switched (`ApplyLineActiveSwitches` 0x007F0620):
    /// 1 to 4 activate or deactivate at the line's start or after it; 0 and any other value switch nothing.
    #[test]
    fn a_switch_value_names_when_and_which_way() {
        let switch = |activate, at_start| Some(Switch { activate, at_start });
        assert_eq!(
            (1..=4).map(Switch::of).collect::<Vec<_>>(),
            [
                switch(true, true),
                switch(true, false),
                switch(false, true),
                switch(false, false)
            ]
        );
        assert_eq!((Switch::of(0), Switch::of(5), Switch::of(-1)), (None, None, None));
    }
}
