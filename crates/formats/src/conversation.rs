//! A conversation (`.dlg`): its lines, the NPC's and the player's, each with its text, who speaks it and to whom,
//! what must hold for it to be offered, what it does, how it plays and the lines that may follow it; the lines it may
//! open with; what runs when it ends; and its voice bank.
//!
//! Sources: the game's files (3,925 `.dlg` of the install's readable archives, every one GFF `V4.0` of type `CONV`
//! `V0.1`); DAOLib's reading (`src/dao/core/Conversation.cpp`, `Conversation.h` at daa5266, whose head counts the
//! fields over the campaign's 123,686 lines); and the exe's own readers, which this follows where they differ: the
//! `Conversation` and `ConversationFile` accessors (DAODecomp `src/Conversation/CConversation.cpp`, 0x007EEF90 to
//! 0x007F03D0), named at each field.
//!
//! # The file
//!
//! A GFF4 ([`crate::gff4`]); the exe opens one only where it is `"GFF V4.0"` of type `"CONV"` version `"V0.1"`
//! (`Conversation::HasConvHeader` 0x007EF150), and so does this reader. Its top struct holds:
//!
//! | Label | Name | What |
//! |---|---|---|
//! | 12000 | ConversationStartingList | the lines it may open with, by index, first to last |
//! | 12002 | ConversationLineList | the lines: a generic list, each an `NTRY` (the NPC's) or an `RPLY` (the player's) |
//! | 12003 | ConversationEnd | what runs when it ends: a struct of a plot check's fields |
//! | 12004 | ConversationVOBank | the FMOD project and bank its lines' voice is in |
//!
//! A line's fields, every one on every line of the game's files: ConversationLineText (12201, TlkString),
//! ConversationLineSpeaker and Listener (12202, 12203, String: a tag, `OWNER` or `PLAYER`), ConversationLineIcon
//! (12205, S32), ConversationLineVisibility (12206, S32: 0 always offered, 1 once a conversation, 2 once a game),
//! ConversationLineAmbient (12207, U8), ConversationLineCond and ConversationLineAction (12208, 12209: structs of a
//! plot check), ConversationLineCut (12211, a generic field by reference: a `CUTR` naming a `.cut` by its
//! ConversationLineCutResRef, 12210, or a `CUT`, a cutscene held in the line), ConversationLineAnimation (12213, U32: a
//! row of the Animations table), ConversationLineSkip, FastPath, NoVOIngame and RevertAnim (12214 to 12217, U8),
//! ConversationLineSlideShowTexture (12218, String), ConversationStageName (12100, String),
//! ConversationStageAtCurrentLocation (12104, U8), ConversationLineChildrenList (12400, U32 indices of the lines that
//! may follow) and ConversationLineActive (12500, a list of switches: ConversationKeyTag 12102, a String, and
//! ConversationValueTag 12103, an S32).
//!
//! A plot check's fields: ConversationPlotGuid (12300, String), ConversationPlotFlag (12301, S32),
//! ConversationPlotTest (12302, U8: the value the flag must have, or for the end the value it is set to),
//! ConversationScript (12303, String) and ConversationScriptParameter (12304, S32).
//!
//! # Reading
//!
//! As for plots ([`crate::plot`]), a number is read by its field's slot whatever its type, as the exe's
//! `Gff4::StructReader::ReadDword` and `ReadByte` read it, and a string and a talk-table string by their type. A
//! field the struct lacks is `None`, each field's doc giving what the exe takes for it then. A line is found by its
//! index in the line list, as the exe finds it: an element that is no struct, or a struct of neither line template, is
//! a line of `None`, and the indices of the others stay the file's.

use crate::bytes::ReadError;
use crate::gff4;
use crate::plot::struct_list::StructList;
use crate::plot::{LocalisedString, slot_byte, slot_word};

const STARTING_LIST: u32 = 12000;
const LINE_LIST: u32 = 12002;
const END: u32 = 12003;
const VOICE_BANK: u32 = 12004;
const STAGE_NAME: u32 = 12100;
const SWITCH_TAG: u32 = 12102;
const SWITCH_VALUE: u32 = 12103;
const STAGE_AT_CURRENT_LOCATION: u32 = 12104;
const LINE_TEXT: u32 = 12201;
const LINE_SPEAKER: u32 = 12202;
const LINE_LISTENER: u32 = 12203;
const LINE_ICON: u32 = 12205;
const LINE_VISIBILITY: u32 = 12206;
const LINE_AMBIENT: u32 = 12207;
const LINE_CONDITION: u32 = 12208;
const LINE_ACTION: u32 = 12209;
const LINE_CUT_RES_REF: u32 = 12210;
const LINE_CUT: u32 = 12211;
const LINE_ANIMATION: u32 = 12213;
const LINE_SKIP: u32 = 12214;
const LINE_FAST_PATH: u32 = 12215;
const LINE_NO_VO_IN_GAME: u32 = 12216;
const LINE_REVERT_ANIMATION: u32 = 12217;
const LINE_SLIDE_SHOW_TEXTURE: u32 = 12218;
const PLOT_GUID: u32 = 12300;
const PLOT_FLAG: u32 = 12301;
const PLOT_TEST: u32 = 12302;
const SCRIPT: u32 = 12303;
const SCRIPT_PARAMETER: u32 = 12304;
const LINE_CHILDREN: u32 = 12400;
const LINE_ACTIVE: u32 = 12500;

/// The template of an NPC's line.
const NPC_LINE: &str = "NTRY";
/// The template of a player's line (`Conversation::OfferReplies` 0x007F1A40 tests a child for it, 0x594C5052).
const PLAYER_LINE: &str = "RPLY";
/// The template of a cut named by resource (`Conversation::GetLineCutResRef` 0x007EFD80 tests for it, 0x52545543).
const NAMED_CUT: &str = "CUTR";
/// The template of a cutscene held in the line (`Conversation::GetLineCut` 0x007EFCC0 tests for it, 0x20545543).
const OWN_CUT: &str = "CUT";

/// A plot check or action (a line's condition or action, the conversation's end): a plot's flag tested or set, and a
/// script run with a parameter.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlotCheck {
    /// ConversationPlotGuid: the plot's GUID, 32 hex digits. The exe takes "" (`LineCondPlotGuid` 0x007EF6B0,
    /// `GetLineActionPlotGuid` 0x007EF970, `EndPlotGuid` 0x007EEF90); "" means no plot is tested
    /// (`PlotConditionHolds` 0x007EF090).
    pub plot: Option<String>,
    /// ConversationPlotFlag. The exe takes 0 (`LineCondPlotFlag` 0x007EF740, `GetLineActionPlotFlag` 0x007EFA00,
    /// `EndPlotFlag` 0x007EF190).
    pub flag: Option<i32>,
    /// ConversationPlotTest: the value the flag must have (a condition), is set to (an action, the end), as the file
    /// has it, the exe testing it against 0. The exe takes 1 (`LineCondPlotTest` 0x007EF7D0, `GetLineActionPlotTest`
    /// 0x007EFA90, `EndPlotTest` 0x007EF210), where DAOLib's reading takes 255 for a line's.
    pub test: Option<u8>,
    /// ConversationScript, a script's resource name. The exe takes "" (`GetLineConditionScript` 0x007EF850,
    /// `GetLineActionScript` 0x007EFB10) and a null string for the end's (`EndScript` 0x007EF010).
    pub script: Option<String>,
    /// ConversationScriptParameter. The exe takes 0 (`GetLineConditionScriptParameter` 0x007EF8E0,
    /// `GetLineActionScriptParameter` 0x007EFBA0, `EndScriptParameter` 0x007EF290).
    pub parameter: Option<i32>,
}

/// Who says a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An `NTRY`: the NPC's.
    Npc,
    /// An `RPLY`: the player's, one the player may choose.
    Player,
}

/// A line's cut (ConversationLineCut), as the exe tells them apart by the struct's template.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cut {
    /// A `CUTR`: a `.cut` by its resource name (ConversationLineCutResRef). The exe takes "" for none
    /// (`GetLineCutResRef` 0x007EFD80). DAOLib's head counts 1,505 named for the line's string id, `"390762"`.
    Named(Option<String>),
    /// A `CUT`: a whole cutscene held in the line, of the `.cut` file's fields ([`line_cut`] gives its struct).
    InLine,
    /// A struct of another template: the line has a cut (`LineHasCut` 0x007EFC30 asks only whether the field names
    /// one) that the exe plays as neither.
    Other,
}

/// When a line switches an object and which way (ConversationValueTag), as lib-agent-2 read the engine (DAOLib's
/// `LineSwitch`, 2026-10-18; `Conversation::ApplyLineActiveSwitches` 0x007F0620).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    /// Activated as the line starts.
    ActivateAtStart,
    /// Activated once the line has played.
    ActivateAfter,
    /// Deactivated as the line starts.
    DeactivateAtStart,
    /// Deactivated once the line has played.
    DeactivateAfter,
}

impl Switch {
    /// The switch a value names; none for 0, which leaves the object as it is, and for a value the game does not use.
    pub fn of(value: i32) -> Option<Self> {
        Some(match value {
            1 => Self::ActivateAtStart,
            2 => Self::ActivateAfter,
            3 => Self::DeactivateAtStart,
            4 => Self::DeactivateAfter,
            _ => return None,
        })
    }
}

/// An object a line may switch (an entry of ConversationLineActive). The exe takes "" for a tag the entry lacks
/// (`GetLineActiveKeyTag` 0x007EFEF0) and 0 for a value (`GetLineActiveValueTag` 0x007EFF80).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LineSwitch {
    /// ConversationKeyTag: the object's tag; may be empty.
    pub tag: Option<String>,
    /// ConversationValueTag, as the file has it ([`Switch::of`] names it).
    pub value: Option<i32>,
}

/// A line of the conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub kind: Kind,
    /// ConversationLineText. The exe takes an empty string, id [`gff4::NULL`] (`GetLineText` 0x007EF520).
    pub text: Option<LocalisedString>,
    /// ConversationLineSpeaker: a tag, `OWNER` or `PLAYER`. The exe takes "", the conversation's owner
    /// (`LineSpeaker` 0x007F0210, `GetLineSpeakerTag` 0x007F03D0).
    pub speaker: Option<String>,
    /// ConversationLineListener, as the speaker. The exe takes "" (`LineListener` 0x007F02F0).
    pub listener: Option<String>,
    /// ConversationLineIcon: the reply's icon (persuade, intimidate, ...). The exe takes 0 (`GetLineIcon` 0x007F0120).
    pub icon: Option<i32>,
    /// ConversationLineVisibility: 0 always offered, 1 once a conversation, 2 once a game. The exe takes 0
    /// (`WasLineUsedThisConversation` 0x007F05B0, `IsLineAvailable`).
    pub visibility: Option<i32>,
    /// ConversationLineAmbient: spoken in the world as a bark (255 in the game's files). The exe takes 0 and tests it
    /// against 0 (`IsLineAmbient` 0x007EF660).
    pub ambient: Option<u8>,
    /// ConversationLineCond: offered only if it holds; none where the line has no such struct, which the exe reads
    /// as a check of every field's default.
    pub condition: Option<PlotCheck>,
    /// ConversationLineAction: done as the line is spoken; none as for the condition.
    pub action: Option<PlotCheck>,
    /// ConversationLineCut; none where the field names no struct.
    pub cut: Option<Cut>,
    /// ConversationLineAnimation: a row of the Animations table played with the line. The exe takes 0
    /// (`ConversationLine::GetAnimation` 0x007F0050), where DAOLib's reading takes 0xFFFFFFFF; the game's files write
    /// 0xFFFFFFFF for none.
    pub animation: Option<u32>,
    /// ConversationLineSkip: passed over when played. The exe takes 0 and tests it against 0 (`IsLineSkip`
    /// 0x007EFC70).
    pub skip: Option<u8>,
    /// ConversationLineFastPath: the reply offered first. The exe takes 0 and tests it against 0 (`GameModeDialog`,
    /// the reply loop).
    pub fast_path: Option<u8>,
    /// ConversationLineNoVOIngame: played without its voice in the game. The exe takes 0 and tests it against 0
    /// (`OfferReplies` 0x007F1A40).
    pub no_vo_in_game: Option<u8>,
    /// ConversationLineRevertAnim: the speaker's animation undone at the line's end. The exe takes 0 and tests it
    /// against 0 (`ConversationLine::GetRevertAnim` 0x007F00A0).
    pub revert_animation: Option<u8>,
    /// ConversationLineSlideShowTexture, `"ss_shield.dds"`. The exe takes "" (`GetLineSlideShowTexture` 0x007F01C0).
    pub slide_show_texture: Option<String>,
    /// ConversationStageName: the stage the line's cut is set on, the line's own field. The exe takes ""
    /// (`GetLineStageName` 0x007F0170).
    pub stage_name: Option<String>,
    /// ConversationStageAtCurrentLocation: the stage placed at the speaker. The exe takes 0 and tests it against 0
    /// (`GetLineStageAtCurrentLocation` 0x007EFE40).
    pub stage_at_current_location: Option<u8>,
    /// ConversationLineChildrenList: the lines that may follow, by index; empty where the line has none
    /// (`LineChildCount` 0x007EF5B0).
    pub children: Vec<u32>,
    /// ConversationLineActive: the objects the line switches, in the file's order, a value of 0 among them; empty
    /// where the line has none (`GetLineActiveCount` 0x007EFE90).
    pub switches: Vec<LineSwitch>,
}

/// A conversation file read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Conversation {
    /// ConversationStartingList: the lines it may open with, first to last.
    pub starts: Vec<u32>,
    /// ConversationLineList: the lines by index; none for an element that is no line.
    pub lines: Vec<Option<Line>>,
    /// ConversationEnd: its script run, then its plot flag set to its test value; none where the file has no such
    /// struct, which the exe reads as every field's default (`EndPlotTest` 0x007EF210 takes true).
    pub end: Option<PlotCheck>,
    /// ConversationVOBank: a line's voice is `<bank>/VO/<strref>_m` (or `_f`). The exe takes ""
    /// (`GameModeDialog`'s read of it).
    pub voice_bank: Option<String>,
}

impl Conversation {
    /// The conversation in `bytes`. An error for bytes that are no GFF4 and for one the exe would not open: another
    /// GFF version, type or type version than `V4.0`, `CONV`, `V0.1`.
    pub fn parse(bytes: &[u8]) -> Result<Self, ReadError> {
        let file = gff4::File::parse(bytes)?;
        if file.version() != gff4::Version::V40 || file.file_type() != "CONV" || file.type_version() != "V0.1" {
            return Err(ReadError {
                at: 4,
                what: "not a conversation: the exe opens only GFF V4.0 of type CONV V0.1",
            });
        }
        Ok(Self::of(&file))
    }

    /// The conversation of a GFF4 already parsed, whatever its header says.
    pub fn of(file: &gff4::File<'_>) -> Self {
        let Some(root) = file.root() else {
            return Self::default();
        };
        let bytes = file.bytes();
        Self {
            starts: root.numbers(STARTING_LIST),
            lines: StructList::of(file, &root, LINE_LIST).map_or_else(Vec::new, |list| {
                list.iter()
                    .map(|element| element.and_then(|s| line_of(file, &s)))
                    .collect()
            }),
            end: root.child(END).map(|s| check_of(bytes, &s)),
            voice_bank: root.string(VOICE_BANK),
        }
    }
}

/// The cutscene a line holds in the file ([`Cut::InLine`]): the `CUT` struct, for a reader of the `.cut` file's
/// fields. None for a line past the last, one that is no struct, and one whose cut is no `CUT`.
pub fn line_cut<'f>(file: &'f gff4::File<'f>, line: usize) -> Option<gff4::Struct<'f>> {
    let s = StructList::of(file, &file.root()?, LINE_LIST)?.get(line)?;
    s.child(LINE_CUT).filter(|cut| cut.label() == OWN_CUT)
}

fn check_of(bytes: &[u8], s: &gff4::Struct<'_>) -> PlotCheck {
    PlotCheck {
        plot: s.string(PLOT_GUID),
        flag: slot_word(bytes, s, PLOT_FLAG).map(|w| w as i32),
        test: slot_byte(bytes, s, PLOT_TEST),
        script: s.string(SCRIPT),
        parameter: slot_word(bytes, s, SCRIPT_PARAMETER).map(|w| w as i32),
    }
}

fn line_of(file: &gff4::File<'_>, s: &gff4::Struct<'_>) -> Option<Line> {
    let kind = match s.label() {
        NPC_LINE => Kind::Npc,
        PLAYER_LINE => Kind::Player,
        _ => return None,
    };
    let bytes = file.bytes();
    let word = |label| slot_word(bytes, s, label);
    let byte = |label| slot_byte(bytes, s, label);
    Some(Line {
        kind,
        text: LocalisedString::of(s, LINE_TEXT),
        speaker: s.string(LINE_SPEAKER),
        listener: s.string(LINE_LISTENER),
        icon: word(LINE_ICON).map(|w| w as i32),
        visibility: word(LINE_VISIBILITY).map(|w| w as i32),
        ambient: byte(LINE_AMBIENT),
        condition: s.child(LINE_CONDITION).map(|c| check_of(bytes, &c)),
        action: s.child(LINE_ACTION).map(|c| check_of(bytes, &c)),
        cut: s.child(LINE_CUT).map(|cut| match cut.label() {
            NAMED_CUT => Cut::Named(cut.string(LINE_CUT_RES_REF)),
            OWN_CUT => Cut::InLine,
            _ => Cut::Other,
        }),
        animation: word(LINE_ANIMATION),
        skip: byte(LINE_SKIP),
        fast_path: byte(LINE_FAST_PATH),
        no_vo_in_game: byte(LINE_NO_VO_IN_GAME),
        revert_animation: byte(LINE_REVERT_ANIMATION),
        slide_show_texture: s.string(LINE_SLIDE_SHOW_TEXTURE),
        stage_name: s.string(STAGE_NAME),
        stage_at_current_location: byte(STAGE_AT_CURRENT_LOCATION),
        children: s.numbers(LINE_CHILDREN),
        switches: StructList::of(file, s, LINE_ACTIVE).map_or_else(Vec::new, |list| {
            list.iter()
                .map(|element| {
                    element.map_or_else(LineSwitch::default, |e| LineSwitch {
                        tag: e.string(SWITCH_TAG),
                        value: slot_word(bytes, &e, SWITCH_VALUE).map(|w| w as i32),
                    })
                })
                .collect()
        }),
    })
}

#[cfg(test)]
mod tests;
