use super::*;
use crate::gui::panels::messages::values::field_text;

/// `Messages::GFxValueDataStream::ReadUInt32` 0x00527210: the value's double is cut toward zero (the control word's
/// rounding set to truncate, 0x00527232), into 64 bits, and the low word kept (0x0052723F, 0x00527243): a negative
/// number wraps, and so does one of 2^32 or more; a number with no `i64` cut stores `FISTP`'s indefinite,
/// 0x8000000000000000, whose low word is 0 (not a saturated 0xFFFFFFFF).
#[test]
fn read_uint32_0x00527210_cuts_toward_zero_into_64_bits_and_keeps_the_low_word() {
    for (v, expected) in [
        (12.9, 12),
        (0.99, 0),
        (-0.99, 0),
        (4294967295.5, 0xFFFF_FFFF),
        (-1.0, 0xFFFF_FFFF),
        (-2.5, 0xFFFF_FFFE),
        (4294967296.0, 0),
        (4294967301.0, 5),
        (-4294967296.0, 0),
        (1e18, 1_000_000_000_000_000_000_i64 as u32),
        // -2^63 is itself an i64: its low word is 0 as well, the largest double below 2^63 keeps its own.
        (-9223372036854775808.0, 0),
        (9223372036854774784.0, 9223372036854774784_i64 as u32),
        (f64::NAN, QWORD_INDEFINITE as u32),
        (f64::INFINITY, 0),
        (f64::NEG_INFINITY, 0),
        (9223372036854775808.0, 0),
        (1e19, 0),
        (-1e19, 0),
    ] {
        assert_eq!(unsigned(v), expected, "{v}");
    }
    check(&[
        ("GUI.GoToItem", vec![n(7.9)], "GUI.GoToItem 7"),
        ("GUI.GoToItem", vec![n(-1.0)], "GUI.GoToItem 4294967295"),
        ("GUI.GoToItem", vec![n(f64::INFINITY)], "GUI.GoToItem 0"),
        // Past the last value (JNC 0x00527251) it writes nothing: the field keeps its default, so the text carries
        // no value for it.
        ("GUI.GoToItem", vec![], "GUI.GoToItem"),
        // It consumes one value a read (0x00527249): the unsigned field takes the value at its place among the
        // message's fields, and a value past the fields is left in the stream, the text carrying it nowhere.
        (
            "GUI.ShowInventoryGUI",
            vec![b(true), n(42.7), b(false)],
            "GUI.ShowInventoryGUI 1 42 0",
        ),
        ("GUI.GoToItem", vec![n(3.0), n(4.0)], "GUI.GoToItem 3"),
    ]);
}

/// `Messages::GFxValueDataStream::ReadInt32` 0x005271E0: the value's double is cut toward zero (`CVTTSD2SI`,
/// 0x008E3505), the `i32` limits kept; a number with no `i32` cut gives the integer indefinite, 0x80000000, not the
/// nearest limit.
#[test]
fn read_int32_0x005271e0_cuts_toward_zero_and_gives_the_indefinite_out_of_range() {
    for (v, expected) in [
        (2.9, 2),
        (-2.9, -2),
        (-0.5, 0),
        (0.0, 0),
        (-1.9, -1),
        (2147483647.9, i32::MAX),
        (-2147483648.9, i32::MIN),
    ] {
        assert_eq!(int(v), expected, "{v}");
    }
    for v in [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        2147483648.0,
        3e9,
        -2147483649.0,
        -1e12,
    ] {
        assert_eq!(int(v), INT_INDEFINITE, "{v}");
    }
    assert_eq!(INT_INDEFINITE as u32, 0x8000_0000);
    check(&[
        (
            "GUI.ShowCharGenGUIMessage",
            vec![n(-7.75)],
            "GUI.ShowCharGenGUIMessage -7",
        ),
        (
            "GUI.ShowCharGenGUIMessage",
            vec![n(5e9)],
            "GUI.ShowCharGenGUIMessage -2147483648",
        ),
        // Past the last value (JNC 0x00527204) it writes nothing: the field keeps its default, so the text carries
        // no value for it.
        ("GUI.ShowCharGenGUIMessage", vec![], "GUI.ShowCharGenGUIMessage"),
        (
            "GUI.UpdateFloatyLayerStageSize",
            vec![n(640.0)],
            "GUI.UpdateFloatyLayerStageSize 640",
        ),
        // It consumes one value a read (0x00527200): two int fields take the first two values in order (the index
        // advanced once each), and a third is left in the stream, in no field.
        (
            "GUI.UpdateFloatyLayerStageSize",
            vec![n(1280.4), n(720.6), n(9.0)],
            "GUI.UpdateFloatyLayerStageSize 1280 720",
        ),
    ]);
}

/// `Messages::GFxValueDataStream::ReadFloat` 0x00527260: the value's double (FLD qword, 0x0052726E) narrows to a
/// float by FSTP dword (0x00527276), rounding to nearest (0.1 reads as 0.1f32, not the float below it a cut toward
/// zero gives), with the exceptions masked: an infinity of the sign for a double past a float's range, and a NaN
/// kept.
#[test]
fn read_float_0x00527260_narrows_the_double_to_nearest() {
    let start = |a: f64, b: f64| sent("GUI.StartDragging", &[n(a), n(b)]).unwrap();
    let text = start(0.1, -123.456);
    assert_eq!(floats(&text), (0.1_f32, -123.456_f32));
    let below = f32::from_bits(0.1_f32.to_bits() - 1);
    assert!(f64::from(below) < 0.1 && 0.1 < f64::from(0.1_f32));
    assert_ne!(floats(&text).0, below);
    assert_eq!(floats(&start(2.0 / 3.0, 1.0)).0, (2.0_f64 / 3.0) as f32);
    assert_eq!(floats(&start(1e300, -1e300)), (f32::INFINITY, f32::NEG_INFINITY));
    assert!(floats(&start(f64::NAN, 0.0)).0.is_nan());
}

/// `Messages::GFxValueDataStream::ReadFloat` 0x00527260 consumes one value a read (0x00527278): the two float
/// fields take the first value and the second, in order; past the last value (JNC 0x0052727C) it writes nothing,
/// the field keeps its default and is not sent; it reads at the stream's index whatever read before it (in
/// PrintToConsoleMessage the float follows a string and an int, and takes the third value).
#[test]
fn read_float_0x00527260_takes_one_value_a_field_in_order() {
    check(&[
        (
            "GUI.StartDragging",
            vec![n(1.5), n(2.5), n(9.0)],
            "GUI.StartDragging 1.5 2.5",
        ),
        ("GUI.StartDragging", vec![n(1.5)], "GUI.StartDragging 1.5"),
        ("GUI.StartDragging", vec![], "GUI.StartDragging"),
        (
            "GUI.PrintToConsole",
            vec![s("hi"), n(3.9), n(0.1)],
            "GUI.PrintToConsole hi 3 0.1",
        ),
        (
            "GUI.PrintToConsole",
            vec![s("hi"), n(-1.5), n(0.25)],
            "GUI.PrintToConsole hi -1 0.25",
        ),
    ]);
}

/// `Messages::GFxValueDataStream::ReadBool` 0x005270F0 gives a Boolean's own byte (0x005270FE, 0x00527106): true
/// reads 1, false 0. It tests no type: a number gives its payload's first byte (+8), the low byte of the double's
/// bits, not its truth (1.0 is 0x3FF0000000000000, whose low byte is 0). It consumes one value a read (0x00527108):
/// two bool fields with an unsigned between take the first, second and third values in order, a value past them
/// read by none; past the last value (JNC 0x005270F6) it writes nothing and moves nothing.
#[test]
fn read_bool_0x005270f0_reads_the_payloads_first_byte() {
    check(&[
        ("GUI.StopDragging", vec![b(true)], "GUI.StopDragging 1"),
        ("GUI.StopDragging", vec![b(false)], "GUI.StopDragging 0"),
        ("GUI.StopDragging", vec![n(1.0)], "GUI.StopDragging 0"),
        ("GUI.StopDragging", vec![n(f64::from_bits(1))], "GUI.StopDragging 1"),
        (
            "GUI.StopDragging",
            vec![n(f64::from_bits(0x1FF))],
            "GUI.StopDragging 255",
        ),
        ("GUI.StopDragging", vec![n(0.0)], "GUI.StopDragging 0"),
        ("GUI.StopDragging", vec![], "GUI.StopDragging"),
        (
            "GUI.ShowInventoryGUI",
            vec![b(false), n(5.0), b(true), b(false)],
            "GUI.ShowInventoryGUI 0 5 1",
        ),
        ("GUI.ShowInventoryGUI", vec![b(true)], "GUI.ShowInventoryGUI 1"),
        (
            "GUI.ShowContainerGUI",
            vec![n(3.0), b(true)],
            "GUI.ShowContainerGUI 3 1",
        ),
    ]);
    assert_eq!(
        field_text(Field::Bool, &n(f64::from_bits(u64::MAX))),
        u8::MAX.to_string()
    );
}

/// `Messages::GFxValueDataStream::ReadWString` 0x005270A0, with a value left (0x005270A6), assigns the value's
/// string (payload +8, 0x005270B1-0x005270BA) to the field; it uses up one value a read (0x005270BF): three string
/// fields take the first, second and third values in order, a value past them read by none, and an unsigned after a
/// string reads the value after the string's; past the last value (JNC 0x005270C3) it writes nothing and moves
/// nothing: the field and those after it keep their defaults and the text carries no value for them.
#[test]
fn read_wstring_0x005270a0_takes_one_value_a_field_in_order() {
    check(&[
        ("GUI.InvokeCallback", vec![s("menu")], "GUI.InvokeCallback menu"),
        ("GUI.GoToQuest", vec![s("q1"), b(true)], "GUI.GoToQuest q1 1"),
        (
            "GUI.InvokeCallback",
            vec![s("a"), s("b"), s("c"), s("d")],
            "GUI.InvokeCallback a b c",
        ),
        (
            "GUI.GoToGuiWithFollower",
            vec![s("inv"), n(2.0)],
            "GUI.GoToGuiWithFollower inv 2",
        ),
        ("GUI.InvokeCallback", vec![], "GUI.InvokeCallback"),
        ("GUI.InvokeCallback", vec![s("a")], "GUI.InvokeCallback a"),
        ("GUI.InvokeCallback", vec![s("a"), s("b")], "GUI.InvokeCallback a b"),
    ]);
}

/// `GuiExternal::SendMessage` (0x0051C800) builds nothing for a call with no values (the count tested at
/// 0x0051C829), and nothing unless the first value is a string (type 4, 0x0051C82F): a number, a bool, undefined or
/// null in its place sends nothing, even when a string follows. With a string first it hands all the values to
/// `BuildSendMessage` (0x0051C83B, 0x00524E30) and sends what it builds (0x0051C85D), testing only the first
/// value's type: the values after it may be of any kind, each read by its field.
#[test]
fn send_message_0x0051c800_sends_nothing_unless_a_string_names_the_message() {
    assert_eq!(from_values(&[]), None);
    for first in [n(3.0), b(true), Value::Other] {
        assert_eq!(from_values(std::slice::from_ref(&first)), None);
        assert_eq!(from_values(&[first, s("GUI.GoToItem")]), None);
    }
    check(&[
        ("GUI.GoToItem", vec![n(3.0)], "GUI.GoToItem 3"),
        ("GUI.SetCursorMessage", vec![s("Hand2")], "GUI.SetCursorMessage Hand2"),
        ("GUI.GoToItem", vec![Value::Other], "GUI.GoToItem 0"),
    ]);
}

/// `GuiExternal::BuildSendMessage` 0x00524E30 names the message by the text after the last '.' (the last dot found
/// at 0x00524EAA, substr from it + 1 at 0x00524ED8: earlier dots stay in the path, and a class's name before the
/// last dot is not the name; with no dot the not-found position plus 1 wraps to 0, 0x00524EC3, so the whole text is
/// the name). It hands `FromGFxValues` the values after the first, count - 1 of them (0x00524F11, 0x00524F15): the
/// fields read them in order from the second value, the first (the name) fills no field, and only the first is
/// split at its dots (0x00524E8B): a later value with a dot is a field's value as it is. It returns the message it
/// made (out + 4, 0x00524F30), and the caller sends it: the text carries the name it was called with, then its
/// fields.
#[test]
fn build_send_message_0x00524e30_names_the_message_after_the_last_dot() {
    assert_eq!(find("A.B.GoToItem").unwrap().name, "GoToItemMessage");
    assert!(find("GUI.GoToItem.X").is_none());
    assert!(find("GoToItem.").is_none());
    check(&[
        ("A.B.GoToItem", vec![n(4.5)], "A.B.GoToItem 4"),
        ("GoToItem", vec![n(2.5)], "GoToItem 2"),
        ("GUI.GoToQuest", vec![s("q"), b(true)], "GUI.GoToQuest q 1"),
        // The name alone: GoToCodexMessage's string field is not filled with it.
        ("GUI.GoToCodex", vec![], "GUI.GoToCodex"),
        ("GUI.GoToCodex", vec![s("a.SetCursor")], "GUI.GoToCodex a.SetCursor"),
        ("GUI.SetCursorMessage", vec![s("hand2")], "GUI.SetCursorMessage hand2"),
    ]);
}

/// `Messages::FromGFxValues` 0x00524D40 puts `Message` on a name without it (`EnsureMessageSuffix` 0x004D1FC0 at
/// 0x00524D9E), only when the name's last seven characters differ from it (0x004C0E80). The class is the one filed
/// under the whole suffixed name's CRC-32 (`Crc32Wide` 0x004CA9A0 over the UTF-16 bytes, 0x00524DC7; `CreateByHash`
/// 0x004D22B0 at 0x00524DD2): no case is folded, and a prefix of a class's name or a longer name is not that class.
#[test]
fn from_gfx_values_0x00524d40_finds_the_class_by_its_whole_name_case_kept() {
    assert_eq!(find("GUI.GoToItem").unwrap().name, "GoToItemMessage");
    let with = find("GUI.GoToQuestMessage").unwrap();
    assert!(std::ptr::eq(with, find("GUI.GoToQuest").unwrap()));
    assert_eq!(with.name, "GoToQuestMessage");
    assert_eq!(
        from_values(&[s("GUI.GoToQuestMessage"), s("q"), b(true)]).as_deref(),
        Some("GUI.GoToQuestMessage q 1")
    );
    for name in [
        "GUI.GoToQuestMessageMessage",
        "GUI.gotoitemmessage",
        "GUI.GoToItemmessage",
        "GUI.GOTOITEM",
        "goToItem",
        "GUI.GoToIte",
        "GUI.GoToItemX",
        "GUI.GoToItemMessageX",
        "GUI.XGoToItem",
        "GUI.Message",
        "GUI.",
        "GUI.NoSuchThing",
        "GUI.NoSuchThingMessage",
    ] {
        assert!(find(name).is_none(), "{name}");
    }
}

/// The made message reads the stream (its slot +0x14 at 0x00524DE9) from index 0 (0x005270D0, 0x0052708E), the
/// first value filling the first field, each read as its field's kind. The stream holds exactly the count given
/// (0x00527080 stores it at +8): fields past the last value are left at their defaults, and a message's read stops
/// at its last field, so values past it stay in the stream. With no class under the name, `CreateByHash` returns 0
/// (0x004D2309) and no message reads the values (JZ 0x00524DEB): they go on as plain text, none cut to a class's
/// field kinds (so a name in another case, no class, keeps 3.5).
#[test]
fn from_gfx_values_0x00524d40_reads_the_values_in_order_from_the_first() {
    check(&[
        (
            "GUI.GoToGuiWithFollower",
            vec![s("char"), n(2.9)],
            "GUI.GoToGuiWithFollower char 2",
        ),
        (
            "GUI.PrintToConsole",
            vec![s("hi"), n(-1.5), n(0.25)],
            "GUI.PrintToConsole hi -1 0.25",
        ),
        ("GUI.ShowContainerGUI", vec![n(7.0)], "GUI.ShowContainerGUI 7"),
        ("GUI.ShowContainerGUI", vec![], "GUI.ShowContainerGUI"),
        ("GUI.GoToItem", vec![n(1.0), n(2.0), s("x")], "GUI.GoToItem 1"),
        ("GUI.HideJournalGUI", vec![n(5.0)], "GUI.HideJournalGUI"),
        ("GUI.NoSuchThing", vec![n(2.5), b(true)], "GUI.NoSuchThing 2.5 1"),
        ("GUI.gotoitemmessage", vec![n(3.5)], "GUI.gotoitemmessage 3.5"),
        // An unsigned is cut toward zero, a bool only from a Boolean; a float keeps its fraction.
        ("GUI.GoToLevelUp", vec![n(12.9), b(true)], "GUI.GoToLevelUp 12 1"),
        ("GUI.GoToLevelUp", vec![n(12.0), n(1.0)], "GUI.GoToLevelUp 12 0"),
        ("GUI.StartDragging", vec![n(1.5), n(2.0)], "GUI.StartDragging 1.5 2"),
        ("GUI.GoToCodex", vec![s("a"), s("b")], "GUI.GoToCodex a"),
        // Another system's message keeps its values as text.
        ("Party.HideAlert", vec![n(3.0)], "Party.HideAlert 3"),
    ]);
    assert_eq!(from_values(&[n(1.0)]), None);
}

/// If a movie sends a message whose handler cuts its text at spaces, its string values shall be written as they are,
/// an empty one as nothing and one with spaces unquoted: the option's value is the rest of the line after its name,
/// as `SetClientOptionMessage::Read` (0x007757A0) takes its second string whole from the call's values
/// (`GFxValueDataStream::ReadString` 0x005270A0). A quote written here would be part of the value.
#[test]
fn a_message_read_by_splitting_keeps_its_strings_unquoted() {
    let option = "ClientOptions.SetClientOptionMessage";
    check(&[
        (
            option,
            vec![s("PlayerName"), s("Ser Bob")],
            "ClientOptions.SetClientOptionMessage PlayerName Ser Bob",
        ),
        (
            option,
            vec![s("PlayerName"), s("")],
            "ClientOptions.SetClientOptionMessage PlayerName ",
        ),
        (option, vec![s(""), s("")], "ClientOptions.SetClientOptionMessage  "),
        ("GUI.NoSuchThing", vec![s("a\tb")], "GUI.NoSuchThing a\tb"),
        // A GUI message whose fields are not listed is written the same way.
        ("GUI.SetSoundSet", vec![s("ss one"), n(2.0)], "GUI.SetSoundSet ss one 2"),
        // A name that only ends like a stream-read class's is not that class.
        ("GUI.XSetQuickslot", vec![s("")], "GUI.XSetQuickslot "),
        ("GUI.SetQuickslot.X", vec![s("a b")], "GUI.SetQuickslot.X a b"),
    ]);
    // The handler's own cut (`args.split_once(' ')`) gives each value back as it was sent.
    for value in ["Ser Bob", ""] {
        let text = sent(option, &[s("PlayerName"), s(value)]).unwrap();
        let args = text.strip_prefix(option).and_then(|t| t.strip_prefix(' ')).unwrap();
        assert_eq!(args.split_once(' '), Some(("PlayerName", value)), "{text:?}");
    }
}

/// While a movie sends `ShowItemExamine`, whose handler reads its text by `InputStringStream`, an empty or spaced item
/// token shall be written between quotes, with or without the class's `Message`, so the handler reads the token whole
/// and the two flags after it in their places. [`ShowItemExamineMessage::Read` 0x0071FF60: `ReadString`, `ReadBool`,
/// `ReadBool`; `InputStringDataStream::ReadString` 0x004EAB70]
#[test]
fn show_item_examine_round_trips_an_empty_or_spaced_token() {
    use crate::gui::tree::Tree;

    for name in [
        "GUIItemExamine.ShowItemExamine",
        "GUIItemExamine.ShowItemExamineMessage",
    ] {
        for (token, written) in [("", "\"\""), ("an item", "\"an item\""), ("item_7", "item_7")] {
            let text = sent(name, &[s(token), b(true), b(false)]).unwrap();
            assert_eq!(text, format!("{name} {written} 1 0"));
            let mut tree = Tree::default();
            let args = text.strip_prefix(name).unwrap();
            crate::gui::panels::examine::show(&mut tree, args);
            let read = |member: &str| tree.written.get(&format!("GUIItemExamine.{member}")).cloned();
            assert_eq!(read("ItemToken").as_deref(), Some(token), "{text:?}");
            assert_eq!(read("RightSide").as_deref(), Some("1"), "{text:?}");
            assert_eq!(read("CheckRequirements").as_deref(), Some("0"), "{text:?}");
        }
    }
}

/// `GUI.SelectedChar.SetQuickslot` serializes empty and whitespace-containing string values with double quotes so
/// `InputStringStream` (`InputStringDataStream::ReadString` 0x004EAB70) preserves positional `itemTag` and `template`.
#[test]
fn set_quickslot_round_trips_empty_and_spaced_tags_through_input_string_stream() {
    use crate::gui::panels::messages::{InputStringStream, parse_set_quickslot_args};

    let empty_tag = from_values(&[
        s("GUI.SelectedChar.SetQuickslot"),
        n(42.0),
        n(0.0),
        n(200_010.0),
        s(""),
        s("gen_im_potion_01"),
    ])
    .unwrap();
    assert_eq!(
        empty_tag,
        "GUI.SelectedChar.SetQuickslot 42 0 200010 \"\" gen_im_potion_01"
    );
    let args = empty_tag.strip_prefix("GUI.SelectedChar.SetQuickslot ").unwrap();
    assert_eq!(
        parse_set_quickslot_args(args),
        Some((42, 0, 200_010, "", "gen_im_potion_01"))
    );

    let spaced = from_values(&[
        s("GUI.SelectedChar.SetQuickslot"),
        n(7.0),
        n(3.0),
        n(200_010.0),
        s("my potion"),
        s("my template"),
    ])
    .unwrap();
    let args = spaced.strip_prefix("GUI.SelectedChar.SetQuickslot ").unwrap();
    assert_eq!(
        parse_set_quickslot_args(args),
        Some((7, 3, 200_010, "my potion", "my template"))
    );

    // Optional trailing arguments default to empty strings; failed reads poison subsequent stream reads.
    assert_eq!(parse_set_quickslot_args("9 1 10001"), Some((9, 1, 10_001, "", "")));
    let mut stream = InputStringStream::new("foo false 1");
    assert_eq!(stream.read_string(), Some("foo"));
    assert_eq!(stream.read_bool(), None);
    assert!(stream.is_failed());
    assert_eq!(stream.read_bool(), None);
}
