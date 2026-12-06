//! The movie root's Korean IME handling (`FUN_009D64C0`, called by `HandleEvent` 0x009503F0 for a type 14 event when no
//! IME manager is set, which is every time in this engine: the chain's 0x00950673 read no `GFxState` of id 0x1A being
//! made), with no player behind it.
//!
//! The exe gets a Win32 IME message {event kind (+8), message (+0xC), wParam (+0x10), lParam (+0x14), window (+0x18)}
//! and, only under a Korean keyboard layout (the language of `GetKeyboardLayout(0)` is 0x412), does for the focused
//! character, when it is an editable text field (character slot 0x94 answers 4, slot 0x140 answers true):
//! - WM_IME_STARTCOMPOSITION (0x10D): replaces the selection with an empty string and begins a composition;
//! - WM_IME_ENDCOMPOSITION (0x10E): clears the composition and ends it;
//! - WM_IME_COMPOSITION (0x10F): with GCS_RESULTSTR (0x800) in lParam, takes the result string, clears the composition
//!   and inserts the string; with 0x2000 and 0x4000 both in lParam, sets a composition of the one character in wParam's
//!   low word at the caret;
//!
//! The handler answers 2 (handled) for every IME message it knows, even with no such character; 0 for anything else,
//! for event kind 1, for another layout, and while IMM32.DLL is not loaded (that case logs, once, the load's error
//! code: 0x009D64FB).
//!
//! The text field's own slots (0x130 .. 0x164: selection, composition string and position, highlight) are Ruffle's
//! `EditText` in this host, which takes an `ImeEvent::Preedit` (a composition set or cleared) and `Commit` (text
//! inserted over the selection): the actions below name what the exe asks of the field and the player maps each to
//! those.

/// WM_IME_STARTCOMPOSITION.
pub const WM_IME_STARTCOMPOSITION: u32 = 0x10D;
/// WM_IME_ENDCOMPOSITION.
pub const WM_IME_ENDCOMPOSITION: u32 = 0x10E;
/// WM_IME_COMPOSITION.
pub const WM_IME_COMPOSITION: u32 = 0x10F;
/// WM_IME_CHAR.
pub const WM_IME_CHAR: u32 = 0x286;
/// lParam: the composition carries a result string.
pub const GCS_RESULTSTR: u32 = 0x800;
/// lParam: a character to insert as a composition (0x2000 with 0x4000, 0x009D6773 and 0x009D677B).
pub const CS_INSERTCHAR: u32 = 0x2000;
/// lParam: the caret is not moved (0x4000).
pub const CS_NOMOVECARET: u32 = 0x4000;
/// The Korean keyboard layout's language (0x009D655F).
pub const KOREAN: u16 = 0x412;
/// The answer of a message the handler takes: 2 (`MOV EAX, 0x2` at 0x009D67F1 in 0x009D64C0).
pub const HANDLED: u32 = 2;

/// A Win32 IME message as the exe's event holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Message {
    /// Event kind (+8): 1 is not handled (0x009D6540).
    pub kind: u32,
    /// The message (+0xC).
    pub message: u32,
    /// wParam (+0x10): for a composition character, its UTF-16 unit in the low word.
    pub wparam: u32,
    /// lParam (+0x14): the composition's flags.
    pub lparam: u32,
}

/// The focused character, as the handler sees it (`FUN_009AE9F0`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    /// None (0x009D668A and the others).
    Nothing,
    /// A character that is not a text field (slot 0x94 is not 4).
    Other,
    /// A text field; `editable` is slot 0x140.
    Text { editable: bool },
}

/// The result string `ImmGetCompositionStringW` gave for GCS_RESULTSTR.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResultString {
    /// The text (empty when the IMM function is not there).
    Text(String),
    /// The call failed (-1 or -2, 0x009D6726, 0x009D672B): the composition is not cleared.
    Failed,
}

/// What the handler asks of the text field, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// The selection replaced with an empty string (slots 0x130, 0x12C, 0x13C).
    ReplaceSelectionWithEmpty,
    /// A composition begun (slot 0x144).
    BeginComposition,
    /// The composition cleared (slot 0x138 with 0).
    ClearComposition,
    /// The composition ended (slot 0x148).
    EndComposition,
    /// The string inserted (slot 0x150).
    Insert(String),
    /// A one-character composition set at the caret (slots 0x138 with 1, 0x154, 0x158 and the highlight 0x164 with 0).
    SetComposition(char),
}

/// What the handler answered and did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// The event's answer: 2 handled, 0 not.
    pub answer: u32,
    /// What it asked of the field.
    pub actions: Vec<Action>,
    /// The IMM32 load's error to log, once (0x009D64FB).
    pub log: Option<u32>,
}

impl Outcome {
    fn answer(answer: u32) -> Self {
        Self {
            answer,
            actions: Vec::new(),
            log: None,
        }
    }
}

/// The movie root's IMM32 block: whether the module loaded (+0xB0C) and the error code its load left (+0xB10).
#[derive(Clone, Copy, Debug, Default)]
pub struct Imm {
    /// IMM32.DLL is loaded.
    pub loaded: bool,
    /// GetLastError of a failed load, or 0.
    pub error: u32,
}

impl Imm {
    /// A host with its IMM32 in place (Windows' always is).
    pub fn present() -> Self {
        Self { loaded: true, error: 0 }
    }

    /// `FUN_009D64C0`: the IME message `m`, under the keyboard layout language `layout`, for the focused character
    /// `focus`, with the result string `result` that GCS_RESULTSTR reads.
    pub fn handle(&mut self, m: Message, layout: u16, focus: Focus, result: ResultString) -> Outcome {
        // 0x009D64DE: no IMM32: the error is logged once and cleared (0x009D64E8 with none pending answers 0 silently).
        if !self.loaded {
            let log = (self.error != 0).then_some(self.error);
            self.error = 0;
            return Outcome {
                answer: 0,
                actions: Vec::new(),
                log,
            };
        }
        // 0x009D6540, 0x009D655F.
        if m.kind == 1 || layout != KOREAN {
            return Outcome::answer(0);
        }
        match m.message {
            WM_IME_COMPOSITION | WM_IME_STARTCOMPOSITION | WM_IME_ENDCOMPOSITION => {}
            // 0x009D680D, 0x009D67F1: WM_IME_CHAR is answered as handled with nothing done.
            WM_IME_CHAR => return Outcome::answer(HANDLED),
            _ => return Outcome::answer(0),
        }
        // 0x009D659B, 0x009D65B0, 0x009D65CD (and their twins at 0x009D6604, 0x009D6619, 0x009D6636, 0x009D668A,
        // 0x009D669F, 0x009D66BC): no field to edit is still handled.
        if !matches!(focus, Focus::Text { editable: true }) {
            return Outcome::answer(HANDLED);
        }
        let mut actions = Vec::new();
        match m.message {
            WM_IME_STARTCOMPOSITION => {
                actions.push(Action::ReplaceSelectionWithEmpty);
                actions.push(Action::BeginComposition);
            }
            WM_IME_ENDCOMPOSITION => {
                actions.push(Action::ClearComposition);
                actions.push(Action::EndComposition);
            }
            _ => {
                // 0x009D66D6: a result string is taken, the composition cleared (unless the read failed) and the string
                // inserted.
                if m.lparam & GCS_RESULTSTR != 0 {
                    match result {
                        ResultString::Text(text) => {
                            actions.push(Action::ClearComposition);
                            actions.push(Action::Insert(text));
                        }
                        // The failed read's buffer is not initialised in the exe (0x009D6726); nothing is inserted
                        // here.
                        ResultString::Failed => actions.push(Action::Insert(String::new())),
                    }
                }
                // 0x009D6773, 0x009D677B: both flags set a composition of wParam's character.
                if m.lparam & CS_INSERTCHAR != 0
                    && m.lparam & CS_NOMOVECARET != 0
                    && let Some(c) = char::decode_utf16([(m.wparam & 0xFFFF) as u16])
                        .next()
                        .and_then(Result::ok)
                {
                    actions.push(Action::SetComposition(c));
                }
            }
        }
        Outcome {
            answer: HANDLED,
            actions,
            log: None,
        }
    }
}
