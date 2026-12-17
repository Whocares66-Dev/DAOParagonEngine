//! The contracts of what a movie root keeps of the engine's input, of `SetVariable` and its kept variables, and of the Korean IME
//! handling, through paragon-gui's public API. Each test is named for the exe function whose behaviour it pins and cites the branches it
//! covers by address.

use paragon_gui::ime::{self, Action, Focus, Imm, Message, ResultString};
use paragon_gui::input::{EventKind, MovieInput};
use paragon_gui::sticky::{self, SetType, Sticky};

/// OnFocus 0x0094EAB0: branch 0x0094EABB (the flag is 0: the keyboard state is reset, 0x009B3C00; the flag is kept, 0x0094EAC3) and
/// 0x0094EADE (the IME manager of id 0x1A, none ever made in this engine: nothing to tell). Contract 0x0094EAB0#1: the flag is kept;
/// #2 (0x0094EAC3): a loss of focus lets go of every key and toggle; #3 (0x0094EACB): the flag gates the events
/// (`handle_event_0x009503f0_gate`). Contract 0x009503F0#3 (0x009506A2): KillFocus, type 9, is `OnFocus(0)` and SetFocus, type 8, `OnFocus(1)`.
#[test]
fn on_focus_0x0094eab0() {
    let mut m = MovieInput::default();
    assert!(m.focused());
    m.key_down(0x41);
    m.key_down(0x10);
    assert!(m.admit(EventKind::Key, 0x08 | 0x10));
    assert!(m.toggled(0x14) && m.toggled(0x90));
    // 0x0094EABB not taken (the flag is set): nothing is reset.
    m.on_focus(true);
    assert!(m.focused() && m.is_down(0x41) && m.toggled(0x14));
    // 0x0094EABB taken (the flag is 0): the keys and the toggles are let go, and the flag is kept.
    m.on_focus(false);
    assert!(!m.focused());
    assert!(!m.is_down(0x10));
    assert!(!m.is_down(0x41) && !m.toggled(0x14) && !m.toggled(0x90) && !m.toggled(0x91));
    // The flag set again does not bring the keys back.
    m.on_focus(true);
    assert!(m.focused() && !m.is_down(0x41));
    // 0x0094EADE: the state bag holds no handler for id 0x1A, so no notification exists to observe.
}

/// HandleEvent 0x009503F0, the gate: branches 0x00950407 (the focus flag set: the event goes on) and 0x0095040C (unfocused: only type 8,
/// SetFocus, goes on; every other type answers 0). Contract 0x0094EAB0#3 (0x0094EACB: the flag, written by 0x0094EAB0, gates input).
#[test]
fn handle_event_0x009503f0_gate() {
    let mut m = MovieInput::default();
    // 0x00950407 taken.
    for kind in [
        EventKind::Mouse,
        EventKind::Key,
        EventKind::Char,
        EventKind::Ime,
        EventKind::KillFocus,
    ] {
        assert!(m.admit(kind, 0));
    }
    m.on_focus(false);
    // 0x0095040C not taken: dropped.
    for kind in [
        EventKind::Mouse,
        EventKind::Key,
        EventKind::Char,
        EventKind::Ime,
        EventKind::KillFocus,
    ] {
        assert!(!m.admit(kind, 0), "{kind:?} reaches an unfocused movie");
    }
    // 0x0095040C taken: SetFocus is always handled (0x0095047B).
    assert!(m.admit(EventKind::SetFocus, 0));
    m.on_focus(true);
    assert!(m.admit(EventKind::Mouse, 0));
    // A dropped event does not touch the toggles either: the gate comes first.
    m.on_focus(false);
    assert!(!m.admit(EventKind::Key, 0x08));
    assert!(!m.toggled(0x14));
}

/// HandleEvent 0x009503F0, the toggle keys: branches 0x00950420 (a keyboard state exists: always, in this engine) and 0x00950428 (the
/// modifier byte is nonzero: NumLock is bit 4, CapsLock bit 3 and ScrollLock bit 5, FUN_009B3CD0 at 0x00950438; a zero byte leaves them).
/// Contract 0x009503F0#2.
#[test]
fn handle_event_0x009503f0_toggles() {
    let mut m = MovieInput::default();
    // Key.isToggled reads Caps, Num and Scroll by virtual key code.
    for (kind, modifiers, expected) in [
        (EventKind::Key, 0x08, [true, false, false]),
        (EventKind::Mouse, 0, [true, false, false]),
        (EventKind::Key, 0x10 | 0x20, [false, true, true]),
        (EventKind::Key, 1, [false; 3]),
        (EventKind::Key, 0x10, [false, true, false]),
        (EventKind::Key, 0x20, [false, false, true]),
    ] {
        assert!(m.admit(kind, modifiers));
        assert_eq!([0x14, 0x90, 0x91].map(|key| m.toggled(key)), expected, "{modifiers:#x}");
        assert!(!m.toggled(0x41));
    }
}

/// HandleEvent 0x009503F0, the keys: branches 0x009505A1 and 0x009505FD (the keyboard state's bit set on a down, FUN_009B3D10, cleared on an
/// up, FUN_009B3D60; a code of 0xE5 or more is not kept). The characters a key makes (0x009505D8 under 0x20, 0x009505DD the DEL), the
/// type switch (0x009504D6, 0x009504DC) and the mouse count (0x009504EC, 0x0095051A, 0x00950530, 0x0095056B) belong to the event queue
/// (Ruffle's: `Gui::key` and `Gui::text_input` send what Ruffle takes; the host's one mouse has index 0, below any count). The
/// type-14 branch 0x00950669 (no IME manager) is `ime_0x009d64c0_*`: the fallback is always the one taken (contract 0x009503F0#4,
/// 0x00950690: an IME event is the Korean handler's). Contract 0x009503F0#1 (0x009505CD): every key code below 0xE5 is kept, not five.
#[test]
fn handle_event_0x009503f0_keys() {
    let mut m = MovieInput::default();
    m.key_down(0x41);
    m.key_down(0xE4);
    m.key_down(0xE5);
    assert!(m.is_down(0x41) && m.is_down(0xE4) && !m.is_down(0xE5));
    m.key_up(0x41);
    m.key_up(0xE5);
    assert!(!m.is_down(0x41) && m.is_down(0xE4));
}

/// GFxMovieRoot::SetVariable (0x0095A3B0) adds a sticky value for a failed pending set
/// and for every permanent set. Gui::set_variable_typed uses this decision.
#[test]
fn set_variable_0x0095a3b0_keeps_values_for_later_clips() {
    for (mode, on_failure, on_success) in [
        (SetType::Normal, false, false),
        (SetType::Pending, true, false),
        (SetType::Permanent, true, true),
    ] {
        assert_eq!(sticky::keeps(false, mode), on_failure, "{mode:?} missing clip");
        assert_eq!(sticky::keeps(true, mode), on_success, "{mode:?} present clip");
    }
}

/// AddStickyVariable (0x00958090) uses ParsePath (0x00933870). The first colon takes
/// precedence over the last dot and a trailing slash on the clip is stripped.
/// The _root and _level comparisons use just the first five and six bytes respectively.
#[test]
fn keep_0x00958090_path() {
    assert_eq!(sticky::sticky_key("plain"), None);
    for (full, clip, variable) in [
        ("_root.a.b", "_level0.a", "b"),
        ("_root.a:b.c", "_level0.a", "b.c"),
        ("/mc/:v", "_level0./mc", "v"),
        (".x", "_level0.", "x"),
        ("a/b", "_level0.a/b", ""),
        ("_root.mc.v", "_level0.mc", "v"),
        ("_root.v", "_level0", "v"),
        ("_rootx.v", "_level0x", "v"),
        ("_level3.mc.v", "_level3.mc", "v"),
        ("mc.v", "_level0.mc", "v"),
        ("a.v", "_level0.a", "v"),
        (".v", "_level0.", "v"),
        ("_roo1.v", "_level0._roo1", "v"),
    ] {
        assert_eq!(sticky::sticky_key(full), Some((clip.into(), variable.into())), "{full}");
    }
}

/// FUN_00958090 and FUN_00958480: branches 0x00958318 (no table yet), 0x00958337, 0x00958346 and 0x00958351 (no entry for the path: a
/// new one), 0x00958363 (the name is kept: its value is replaced, 0x009583CC the permanent flag only ever raised), 0x0095836E (the
/// list's end: a new node linked right after the head, 0x0095839F, 0x00958379 and 0x009583E6 the allocations). The order of a list
/// is the first node, then the newest to the oldest; a clip made takes them in it, drops those not permanent and keeps the rest.
/// Contract 0x00958090#1 (0x00958433: the node store).
#[test]
fn keep_0x00958090_nodes() {
    let mut store: Sticky<&str> = Sticky::default();
    // 0x00958318 taken, 0x00958351 taken: the first node of a path.
    store.keep("_root.mc.a", "a1", SetType::Pending);
    // 0x0095836E not taken: later nodes go after the head.
    store.keep("_root.mc.b", "b1", SetType::Permanent);
    store.keep("_root.mc.c", "c1", SetType::Pending);
    // 0x00958363 taken: a name kept takes the new value in its place; 0x009583CC taken keeps a raised flag, not taken sets it.
    store.keep("_root.mc.b", "b2", SetType::Pending);
    store.keep("_root.mc.a", "a2", SetType::Permanent);
    store.keep("_root.mc.c", "c2", SetType::Pending);
    // Another path is its own list.
    store.keep("_root.other.z", "z", SetType::Pending);
    let mut paths = store.paths();
    paths.sort();
    assert_eq!(paths, ["_level0.mc", "_level0.other"]);
    // The clip is made: the head, then the newest to the oldest (a, c, b).
    assert_eq!(
        store.resolve("_level0.mc"),
        [("a".to_owned(), "a2"), ("c".to_owned(), "c2"), ("b".to_owned(), "b2")]
    );
    // The permanent ones stay, in order (a was raised by its second set, b by its first); c is gone.
    assert_eq!(
        store.resolve("_level0.mc"),
        [("a".to_owned(), "a2"), ("b".to_owned(), "b2")]
    );
    // A path with nothing permanent left is forgotten (FUN_00953720).
    assert_eq!(store.resolve("_level0.other"), [("z".to_owned(), "z")]);
    assert_eq!(store.resolve("_level0.other"), []);
    assert_eq!(store.paths(), ["_level0.mc"]);
    // A name is compared exactly, case included.
    store.keep("_root.mc.A", "A", SetType::Pending);
    assert_eq!(
        store.resolve("_level0.mc"),
        [("a".to_owned(), "a2"), ("A".to_owned(), "A"), ("b".to_owned(), "b2")]
    );
    // No name, nothing kept (0x009580EE).
    store.keep("plain", "x", SetType::Permanent);
    assert_eq!(store.paths(), ["_level0.mc"]);
}

fn handled(
    imm: &mut Imm,
    message: u32,
    wparam: u32,
    lparam: u32,
    layout: u16,
    focus: Focus,
    result: ResultString,
) -> ime::Outcome {
    imm.handle(
        Message {
            kind: 0,
            message,
            wparam,
            lparam,
        },
        layout,
        focus,
        result,
    )
}

// The Win32 message numbers and layout received by HandleKoreanIME (0x009D64C0).
const KOREAN: u16 = 0x0412;
const START: u32 = 0x010D;
const END: u32 = 0x010E;
const COMPOSITION: u32 = 0x010F;
const RESULT: u32 = 0x0800;
const FIELD: Focus = Focus::Text { editable: true };

fn text(s: &str) -> ResultString {
    ResultString::Text(s.to_owned())
}

/// FUN_009D64C0, the gates: branches 0x009D64DE (IMM32 not loaded: 0, and the load's error logged once, 0x009D64E8 none pending: silent,
/// 0x009D64FB the log object), 0x009D6540 (event kind 1: not handled), 0x009D655F (a layout that is not Korean, 0x412), 0x009D656D and
/// 0x009D6573 and 0x009D657E and 0x009D6583 (which message), 0x009D680D (WM_IME_CHAR answers 2, any other message 0). Contract 0x009D64C0#1.
#[test]
fn ime_0x009d64c0_gates() {
    let mut imm = Imm {
        loaded: false,
        error: 0x7E,
    };
    // 0x009D64DE not taken: the error is logged once.
    let r = handled(&mut imm, START, 0, 0, KOREAN, FIELD, text(""));
    assert_eq!((r.answer, r.log, r.actions.is_empty()), (0, Some(0x7E), true));
    // 0x009D64E8 taken: cleared, silent the next time.
    let r = handled(&mut imm, START, 0, 0, KOREAN, FIELD, text(""));
    assert_eq!((r.answer, r.log), (0, None));
    let mut imm = Imm::present();
    // 0x009D6540: kind 1.
    let r = imm.handle(
        Message {
            kind: 1,
            message: START,
            wparam: 0,
            lparam: 0,
        },
        KOREAN,
        FIELD,
        text(""),
    );
    assert_eq!(r.answer, 0);
    assert!(r.actions.is_empty());
    // 0x009D655F: another layout (the low word of the handle is the language).
    let r = handled(&mut imm, START, 0, 0, 0x409, FIELD, text(""));
    assert_eq!((r.answer, r.actions.is_empty()), (0, true));
    // 0x009D680D: WM_IME_CHAR is handled with nothing done; any other message is not.
    let r = handled(&mut imm, 0x0286, 0xAC00, 0, KOREAN, FIELD, text(""));
    assert_eq!((r.answer, r.actions.is_empty()), (2, true));
    let r = handled(&mut imm, 0x0100, 0, 0, KOREAN, FIELD, text(""));
    assert_eq!((r.answer, r.actions.is_empty()), (0, true));
}

/// FUN_009D64C0, the field: branches 0x009D659B, 0x009D6604 and 0x009D668A (no focused character), 0x009D65B0, 0x009D6619 and 0x009D669F
/// (it is not a text field), 0x009D65CD, 0x009D6636 and 0x009D66BC (it is not editable): each answers 2 and does nothing; and the three
/// messages' work: start (0x009D6636 not taken: the selection replaced with nothing, a composition begun), end (0x009D65CD not taken:
/// the composition cleared and ended).
#[test]
fn ime_0x009d64c0_field() {
    let mut imm = Imm::present();
    for message in [START, END, COMPOSITION] {
        for focus in [Focus::Nothing, Focus::Other, Focus::Text { editable: false }] {
            let r = handled(&mut imm, message, 0, RESULT, KOREAN, focus, text("x"));
            assert_eq!((r.answer, r.actions.is_empty()), (2, true), "{message:#x} {focus:?}");
        }
    }
    let r = handled(&mut imm, START, 0, 0, KOREAN, FIELD, text(""));
    assert_eq!(r.answer, 2);
    assert_eq!(r.actions, [Action::ReplaceSelectionWithEmpty, Action::BeginComposition]);
    let r = handled(&mut imm, END, 0, 0, KOREAN, FIELD, text(""));
    assert_eq!(r.answer, 2);
    assert_eq!(r.actions, [Action::ClearComposition, Action::EndComposition]);
}

/// FUN_009D64C0, WM_IME_COMPOSITION: branches 0x009D66D6 (GCS_RESULTSTR in lParam: the result string is read, 0x009D66E4 and 0x009D66F7 and
/// 0x009D6713 the IMM32 functions present, 0x009D6726 and 0x009D672B a failed read: the composition is not cleared, 0x009D674C the context
/// released), then 0x009D6773 and 0x009D677B (both 0x2000 and 0x4000: the character of wParam becomes the composition). Contract 0x009D64C0#1.
#[test]
fn ime_0x009d64c0_composition() {
    let mut imm = Imm::present();
    // 0x009D66D6 taken: the result is inserted after the composition is cleared.
    let r = handled(&mut imm, COMPOSITION, 0, RESULT, KOREAN, FIELD, text("한"));
    assert_eq!(
        (r.answer, r.actions),
        (2, vec![Action::ClearComposition, Action::Insert("한".into())])
    );
    // 0x009D6726 and 0x009D672B leave the composition intact but still commit the buffer.
    // Paragon passes an empty string to Ruffle when IMM left that buffer uninitialised.
    let r = handled(&mut imm, COMPOSITION, 0, RESULT, KOREAN, FIELD, ResultString::Failed);
    assert_eq!(r.actions, [Action::Insert(String::new())]);
    // 0x009D66D6 not taken, 0x009D6773 and 0x009D677B not taken: nothing.
    let r = handled(&mut imm, COMPOSITION, 0xAC00, 0, KOREAN, FIELD, text(""));
    assert_eq!((r.answer, r.actions.is_empty()), (2, true));
    // Each of the two flags alone: nothing (0x009D6773, 0x009D677B).
    for lparam in [0x2000, 0x4000] {
        let r = handled(&mut imm, COMPOSITION, 0xAC00, lparam, KOREAN, FIELD, text(""));
        assert!(r.actions.is_empty());
    }
    // Both: wParam's low word is the composition's one character.
    let both = 0x2000 | 0x4000;
    let r = handled(&mut imm, COMPOSITION, 0x1_AC00, both, KOREAN, FIELD, text(""));
    assert_eq!(r.actions, [Action::SetComposition('가')]);
    // The result first, then the composition (the exe's order).
    let r = handled(&mut imm, COMPOSITION, 0xAC01, both | RESULT, KOREAN, FIELD, text("가"));
    assert_eq!(
        r.actions,
        [
            Action::ClearComposition,
            Action::Insert("가".into()),
            Action::SetComposition('각')
        ]
    );
}
