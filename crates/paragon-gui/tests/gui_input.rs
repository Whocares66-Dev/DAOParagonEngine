//! The contracts of what a movie root keeps of the engine's input, of `SetVariable` and its kept variables, and of the Korean IME
//! handling, through paragon-gui's public API. Each test is named for the exe function whose behaviour it pins and cites the branches it
//! covers by address.

use paragon_gui::ime::{self, Action, Focus, Imm, KOREAN, Message, ResultString};
use paragon_gui::input::{self, EventKind, MovieInput};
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
    assert!(m.admit(EventKind::Key, input::CAPS_BIT | input::NUM_BIT));
    assert!(m.toggled(input::CAPS_LOCK) && m.toggled(input::NUM_LOCK));
    // 0x0094EABB not taken (the flag is set): nothing is reset.
    m.on_focus(true);
    assert!(m.focused() && m.is_down(0x41) && m.toggled(input::CAPS_LOCK));
    // 0x0094EABB taken (the flag is 0): the keys and the toggles are let go, and the flag is kept.
    m.on_focus(false);
    assert!(!m.focused());
    assert_eq!(m.held().count(), 0);
    assert!(
        !m.is_down(0x41)
            && !m.toggled(input::CAPS_LOCK)
            && !m.toggled(input::NUM_LOCK)
            && !m.toggled(input::SCROLL_LOCK)
    );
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
    assert!(!m.admit(EventKind::Key, input::CAPS_BIT));
    assert!(!m.toggled(input::CAPS_LOCK));
}

/// HandleEvent 0x009503F0, the toggle keys: branches 0x00950420 (a keyboard state exists: always, in this engine) and 0x00950428 (the
/// modifier byte is nonzero: NumLock is bit 4, CapsLock bit 3 and ScrollLock bit 5, FUN_009B3CD0 at 0x00950438; a zero byte leaves them).
/// Contract 0x009503F0#2.
#[test]
fn handle_event_0x009503f0_toggles() {
    let mut m = MovieInput::default();
    // 0x00950428 taken: a zero byte changes nothing.
    assert!(m.admit(EventKind::Key, input::CAPS_BIT));
    assert!(m.toggled(input::CAPS_LOCK) && !m.toggled(input::NUM_LOCK) && !m.toggled(input::SCROLL_LOCK));
    assert!(m.admit(EventKind::Mouse, 0));
    assert!(m.toggled(input::CAPS_LOCK));
    // 0x00950428 not taken: all three are set from the bits.
    assert!(m.admit(EventKind::Key, input::NUM_BIT | input::SCROLL_BIT));
    assert!(!m.toggled(input::CAPS_LOCK) && m.toggled(input::NUM_LOCK) && m.toggled(input::SCROLL_LOCK));
    // Shift, Ctrl and Alt (bits 0 to 2) are a nonzero byte: the toggles go to 0.
    assert!(m.admit(EventKind::Key, 1));
    assert!(!m.toggled(input::NUM_LOCK) && !m.toggled(input::SCROLL_LOCK));
    // Only the three toggle codes are toggles (FUN_009B3CD0).
    assert!(!m.toggled(0x41));
    assert_eq!(
        (input::CAPS_LOCK, input::NUM_LOCK, input::SCROLL_LOCK),
        (0x14, 0x90, 0x91)
    );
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
    m.key_down(input::KEY_LIMIT - 1);
    m.key_down(input::KEY_LIMIT);
    assert!(m.is_down(0x41) && m.is_down(input::KEY_LIMIT - 1) && !m.is_down(input::KEY_LIMIT));
    assert_eq!(m.held().collect::<Vec<_>>(), [0x41, input::KEY_LIMIT - 1]);
    m.key_up(0x41);
    m.key_up(input::KEY_LIMIT);
    assert!(!m.is_down(0x41) && m.is_down(input::KEY_LIMIT - 1));
}

/// SetVariable 0x0095A3B0: branches 0x0095A4AA (the set took), 0x0095A4AE (it did not and `setType` is not 0: kept) and 0x0095A4B3
/// (`setType` is 2: kept whether it took or not). 0x0095A3BA (no movie) and 0x0095A3CC (a null path) cannot arise here: a path is a Rust
/// string, and a movie is what the method is called on; the answer and the kept value are 0x0095A3B0#2 (0x0095A4B5); 0x0095A3DF and 0x0095A40D are the log object's lookups for that null path; 0x0095A4CC
/// and 0x0095A4E7 free the value's and the path's strings. Contracts 0x0095A3B0#1 and #2.
#[test]
fn set_variable_0x0095a3b0() {
    let mut store: Sticky<i32> = Sticky::default();
    let mut set = Vec::new();
    // 0x0095A4AA taken, normal: set, nothing kept, answer true.
    let r = sticky::set_variable(
        &mut store,
        "_root.a.x",
        1,
        SetType::Normal,
        |_| true,
        |p, v| set.push((p.to_owned(), *v)),
    );
    assert!(r.took && !r.kept && r.log.is_none());
    assert_eq!(set, [("_root.a.x".to_owned(), 1)]);
    assert!(store.paths().is_empty());
    // 0x0095A4AA not taken, normal (0x0095A4AE not taken): not set, the error logged, nothing kept, answer false.
    set.clear();
    let r = sticky::set_variable(
        &mut store,
        "_root.gone.x",
        2,
        SetType::Normal,
        |_| false,
        |p, v| set.push((p.to_owned(), *v)),
    );
    assert!(!r.took && !r.kept);
    assert_eq!(
        r.log.as_deref(),
        Some("Error: SetVariable failed: can't resolve the path \"_root.gone.x\"")
    );
    assert!(set.is_empty() && store.paths().is_empty());
    // 0x0095A4AE taken, pending: kept, no error logged, answer false.
    let r = sticky::set_variable(
        &mut store,
        "_root.gone.x",
        3,
        SetType::Pending,
        |_| false,
        |_, _| panic!("set"),
    );
    assert!(!r.took && r.kept && r.log.is_none());
    assert_eq!(store.paths(), ["_level0.gone"]);
    // 0x0095A4AA taken, pending (0x0095A4B3 not taken): set, not kept.
    let mut other: Sticky<i32> = Sticky::default();
    let r = sticky::set_variable(&mut other, "_root.a.x", 4, SetType::Pending, |_| true, |_, _| {});
    assert!(r.took && !r.kept && other.paths().is_empty());
    // 0x0095A4B3 taken: permanent is kept though it took.
    let r = sticky::set_variable(&mut other, "_root.a.x", 5, SetType::Permanent, |_| true, |_, _| {});
    assert!(r.took && r.kept);
    assert_eq!(other.paths(), ["_level0.a"]);
    // A plain name needs no clip (FUN_00930D20): it takes without asking.
    let r = sticky::set_variable(
        &mut other,
        "flag",
        6,
        SetType::Normal,
        |_| panic!("resolves"),
        |_, _| {},
    );
    assert!(r.took);
    assert_eq!(SetType::from_code(0), SetType::Normal);
    assert_eq!(SetType::from_code(1), SetType::Pending);
    assert_eq!(SetType::from_code(2), SetType::Permanent);
}

/// The path split of FUN_00933870, used by FUN_00958090: ':' first, else the last '.', else a '/' leaves a path with no name, else none.
#[test]
fn split_path_0x00933870() {
    assert_eq!(sticky::split_path("_root.a.b"), Some(("_root.a".into(), "b".into())));
    assert_eq!(
        sticky::split_path("_root.a:b.c"),
        Some(("_root.a".into(), "b.c".into()))
    );
    // A '/' before the separator is taken off the path (0x0093392A).
    assert_eq!(sticky::split_path("/mc/:v"), Some(("/mc".into(), "v".into())));
    assert_eq!(sticky::split_path(".x"), Some((String::new(), "x".into())));
    assert_eq!(sticky::split_path("a/b"), Some(("a/b".into(), String::new())));
    assert_eq!(sticky::split_path("plain"), None);
}

/// FUN_00958090: branches 0x009580E4 (a split was found) and 0x009580EE (none: the empty name stores nothing), 0x0095812D (a path under 5
/// bytes is not compared with "_root"), 0x00958144 to 0x009581A2 (the 5-byte comparison with "_root", the unrolled byte compare: 0x00958144,
/// 0x00958152, 0x00958156, 0x00958160, 0x0095816A, 0x00958174, 0x0095817E, 0x00958188, 0x00958192, 0x0095819C, 0x009581A2),
/// 0x009581AD (a path starting "_root" becomes "_level0" and the rest), 0x00958244 to 0x009582A2 (the 6-byte comparison with "_level": 0x00958244, 0x00958252, 0x00958256, 0x00958260, 0x0095826A, 0x00958274,
/// 0x0095827E, 0x00958288, 0x00958292, 0x0095829C, 0x009582A2),
/// 0x009582AD (no "_level" at the front puts "_level0." there), and the string releases 0x00958111, 0x009581F5, 0x0095820F, 0x00958226,
/// 0x009582DD, 0x009582F7, 0x00958448 and 0x0095845F (reference counts: a Rust string has none). Contract 0x00958090#1.
#[test]
fn keep_0x00958090_path() {
    // 0x009580E4 not taken, 0x009580EE taken: nothing.
    assert_eq!(sticky::sticky_key("plain"), None);
    // 0x009581AD not taken ("_root" is replaced) then 0x009582AD (the result starts "_level").
    assert_eq!(
        sticky::sticky_key("_root.mc.v"),
        Some(("_level0.mc".into(), "v".into()))
    );
    assert_eq!(sticky::sticky_key("_root.v"), Some(("_level0".into(), "v".into())));
    // A word starting "_root" is replaced as the exe compares only the 5 bytes.
    assert_eq!(sticky::sticky_key("_rootx.v"), Some(("_level0x".into(), "v".into())));
    // 0x009581AD taken, 0x009582AD not taken: "_level" stays.
    assert_eq!(
        sticky::sticky_key("_level3.mc.v"),
        Some(("_level3.mc".into(), "v".into()))
    );
    // 0x009582AD taken: "_level0." in front of any other path.
    assert_eq!(sticky::sticky_key("mc.v"), Some(("_level0.mc".into(), "v".into())));
    // 0x0095812D taken: a path under 5 bytes gets the prefix without the "_root" test; an empty path too.
    assert_eq!(sticky::sticky_key("a.v"), Some(("_level0.a".into(), "v".into())));
    assert_eq!(sticky::sticky_key(".v"), Some(("_level0.".into(), "v".into())));
    // A 5-byte path that is not "_root" (0x00958152, 0x00958156): prefixed.
    assert_eq!(
        sticky::sticky_key("_roo1.v"),
        Some(("_level0._roo1".into(), "v".into()))
    );
    // A '/' path has an empty name, which is kept (0x009580E4 taken).
    assert_eq!(sticky::sticky_key("a/b"), Some(("_level0.a/b".into(), String::new())));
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
    assert_eq!(store.resolve("_level0.mc").len(), 3);
    // No name, nothing kept (0x009580EE).
    store.keep("plain", "x", SetType::Permanent);
    assert_eq!(store.paths(), ["_level0.mc"]);
    assert!(
        sticky::needs_clip("a.b") && sticky::needs_clip("a:b") && sticky::needs_clip("/a") && !sticky::needs_clip("a")
    );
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
    let r = handled(&mut imm, ime::WM_IME_STARTCOMPOSITION, 0, 0, KOREAN, FIELD, text(""));
    assert_eq!((r.answer, r.log, r.actions.is_empty()), (0, Some(0x7E), true));
    // 0x009D64E8 taken: cleared, silent the next time.
    let r = handled(&mut imm, ime::WM_IME_STARTCOMPOSITION, 0, 0, KOREAN, FIELD, text(""));
    assert_eq!((r.answer, r.log), (0, None));
    let mut imm = Imm::present();
    // 0x009D6540: kind 1.
    let r = imm.handle(
        Message {
            kind: 1,
            message: ime::WM_IME_STARTCOMPOSITION,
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
    let r = handled(&mut imm, ime::WM_IME_STARTCOMPOSITION, 0, 0, 0x409, FIELD, text(""));
    assert_eq!((r.answer, r.actions.is_empty()), (0, true));
    // 0x009D680D: WM_IME_CHAR is handled with nothing done; any other message is not.
    let r = handled(&mut imm, ime::WM_IME_CHAR, 0xAC00, 0, KOREAN, FIELD, text(""));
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
    for message in [
        ime::WM_IME_STARTCOMPOSITION,
        ime::WM_IME_ENDCOMPOSITION,
        ime::WM_IME_COMPOSITION,
    ] {
        for focus in [Focus::Nothing, Focus::Other, Focus::Text { editable: false }] {
            let r = handled(&mut imm, message, 0, ime::GCS_RESULTSTR, KOREAN, focus, text("x"));
            assert_eq!((r.answer, r.actions.is_empty()), (2, true), "{message:#x} {focus:?}");
        }
    }
    let r = handled(&mut imm, ime::WM_IME_STARTCOMPOSITION, 0, 0, KOREAN, FIELD, text(""));
    assert_eq!(r.answer, 2);
    assert_eq!(r.actions, [Action::ReplaceSelectionWithEmpty, Action::BeginComposition]);
    let r = handled(&mut imm, ime::WM_IME_ENDCOMPOSITION, 0, 0, KOREAN, FIELD, text(""));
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
    let r = handled(
        &mut imm,
        ime::WM_IME_COMPOSITION,
        0,
        ime::GCS_RESULTSTR,
        KOREAN,
        FIELD,
        text("한"),
    );
    assert_eq!(
        (r.answer, r.actions),
        (2, vec![Action::ClearComposition, Action::Insert("한".into())])
    );
    // 0x009D6726 and 0x009D672B: a failed read leaves the composition (and inserts nothing).
    let r = handled(
        &mut imm,
        ime::WM_IME_COMPOSITION,
        0,
        ime::GCS_RESULTSTR,
        KOREAN,
        FIELD,
        ResultString::Failed,
    );
    assert_eq!(r.actions, [Action::Insert(String::new())]);
    // 0x009D66D6 not taken, 0x009D6773 and 0x009D677B not taken: nothing.
    let r = handled(&mut imm, ime::WM_IME_COMPOSITION, 0xAC00, 0, KOREAN, FIELD, text(""));
    assert_eq!((r.answer, r.actions.is_empty()), (2, true));
    // Each of the two flags alone: nothing (0x009D6773, 0x009D677B).
    for lparam in [ime::CS_INSERTCHAR, ime::CS_NOMOVECARET] {
        let r = handled(
            &mut imm,
            ime::WM_IME_COMPOSITION,
            0xAC00,
            lparam,
            KOREAN,
            FIELD,
            text(""),
        );
        assert!(r.actions.is_empty());
    }
    // Both: wParam's low word is the composition's one character.
    let both = ime::CS_INSERTCHAR | ime::CS_NOMOVECARET;
    let r = handled(
        &mut imm,
        ime::WM_IME_COMPOSITION,
        0x1_AC00,
        both,
        KOREAN,
        FIELD,
        text(""),
    );
    assert_eq!(r.actions, [Action::SetComposition('가')]);
    // The result first, then the composition (the exe's order).
    let r = handled(
        &mut imm,
        ime::WM_IME_COMPOSITION,
        0xAC01,
        both | ime::GCS_RESULTSTR,
        KOREAN,
        FIELD,
        text("가"),
    );
    assert_eq!(
        r.actions,
        [
            Action::ClearComposition,
            Action::Insert("가".into()),
            Action::SetComposition('각')
        ]
    );
}
