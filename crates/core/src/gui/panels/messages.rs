//! The GUI's message names: the classes a movie's `SendMessage` or a key binding can make by name, and a movie's values
//! as the text a message's handler takes. Moved from the app's ui/messages.rs (#392), whose head says what was taken
//! from where.

/// A value a movie hands over, as far as a message's fields read it (the app's side turns Ruffle's into this).
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    String(String),
    Bool(bool),
    Number(f64),
    /// Undefined, null, an object or a list: no field reads them.
    Other,
}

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

/// The first word of a message's text: `<path>.<name>`.
pub fn name_of(message: &str) -> &str {
    message.split_whitespace().next().unwrap_or("")
}

/// What `CVTTSD2SI` gives for a number with no `i32` cut toward zero (NaN, an infinity, or out of range): the integer
/// indefinite, 0x80000000 (`_ftol2_sse` 0x008E34F0, at 0x008E3505).
pub const INT_INDEFINITE: i32 = i32::MIN;

/// A number as an int field reads it (`Messages::GFxValueDataStream::ReadInt32` 0x005271E0): the value's double cut
/// toward zero by `_ftol2_sse` 0x008E34F0 (`CVTTSD2SI`), [`INT_INDEFINITE`] where the cut is no `i32`.
pub fn int(v: f64) -> i32 {
    // The cut fits exactly when the double is above i32::MIN - 1 and below -i32::MIN (2^31); NaN fails both.
    let low = f64::from(i32::MIN);
    if v > low - 1.0 && v < -low {
        v as i32
    } else {
        INT_INDEFINITE
    }
}

/// What `FISTP qword` stores for a number with no `i64` cut toward zero (NaN, an infinity, or out of range): the
/// integer indefinite, 0x8000000000000000 (`ReadUInt32` 0x00527210, at 0x0052723F; the invalid operation masked).
pub const QWORD_INDEFINITE: i64 = i64::MIN;

/// A number as an unsigned field reads it (`Messages::GFxValueDataStream::ReadUInt32` 0x00527210): the value's double
/// cut toward zero into 64 bits (`FISTP qword` under round-toward-zero, 0x00527232-0x0052723F), [`QWORD_INDEFINITE`]
/// where the cut is no `i64`, and the low word of those kept (0x00527243): so -1 is 0xFFFFFFFF, and 2^32 is 0.
pub fn unsigned(v: f64) -> u32 {
    // The cut fits exactly from i64::MIN (-2^63, a double) up to below 2^63 (no double lies between -2^63 - 1 and
    // -2^63); NaN is in neither.
    let low = i64::MIN as f64;
    let whole = if (low..-low).contains(&v) {
        v as i64
    } else {
        QWORD_INDEFINITE
    };
    whole as u32
}

fn write_field(field: Field, value: &Value, out: &mut String) {
    use std::fmt::Write;
    match (field, value) {
        (Field::Text, Value::String(s)) => out.push_str(s),
        (Field::Bool, Value::Bool(b)) => out.push(if *b { '1' } else { '0' }),
        // `ReadBool` (0x005270F0) copies the byte at the value's payload (+8) whatever the value is: a number's is the
        // low byte of its 64 bits. A string's payload is a pointer and a number's is read as a pointer by
        // `ReadWString`: addresses, which are not reproducible; they read as 0 and empty.
        (Field::Bool, Value::Number(n)) => {
            let _ = write!(out, "{}", n.to_bits() as u8);
        }
        (Field::Bool, _) => out.push('0'),
        (Field::Int, Value::Number(n)) => {
            let _ = write!(out, "{}", int(*n));
        }
        (Field::Unsigned, Value::Number(n)) => {
            let _ = write!(out, "{}", unsigned(*n));
        }
        (Field::Float, Value::Number(n)) => {
            let _ = write!(out, "{}", *n as f32);
        }
        (Field::Text, _) => {}
        (Field::Int | Field::Unsigned | Field::Float, _) => out.push('0'),
    }
}

/// The field's text from a movie's value.
#[cfg(test)]
fn field_text(field: Field, value: &Value) -> String {
    let mut out = String::new();
    write_field(field, value, &mut out);
    out
}

/// A value of a message whose fields Paragon does not list (another system's, read by its own handler as text): as the
/// fscommand's route would write it.
fn write_plain(value: &Value, out: &mut String) {
    use std::fmt::Write;
    match value {
        Value::String(s) => out.push_str(s),
        Value::Bool(b) => out.push(if *b { '1' } else { '0' }),
        Value::Number(n) => {
            let _ = write!(out, "{n}");
        }
        _ => {}
    }
}

/// `ExternalInterface.call("SendMessage", "<path>.<name>", values...)` (0x0051C83B: the count not 0 and the first value
/// a string, else nothing) as the text the handlers take. The handlers take no value past a message's fields.
pub fn from_values(values: &[Value]) -> Option<String> {
    let (Value::String(name), rest) = values.split_first()? else {
        return None;
    };
    let fields = find(name).and_then(|m| m.fields);
    let mut out = name.clone();
    match fields {
        Some(fields) => {
            for (field, value) in fields.iter().zip(rest) {
                out.push(' ');
                write_field(*field, value, &mut out);
            }
        }
        None => {
            for value in rest {
                out.push(' ');
                write_plain(value, &mut out);
            }
        }
    }
    Some(out)
}

/// A `SetCursorMessage` as the movies' text has it, its cursor name (`GUISystem::HandleMessage_SetCursorMessage`
/// 0x00523940 hands the message's string, +4, to `GUISystem::SetCursor` 0x00523960): empty when the message carries
/// none, which is the interface's own cursor. None for any other message.
pub fn set_cursor_name(message: &str) -> Option<String> {
    let (head, rest) = message.split_once(char::is_whitespace).unwrap_or((message, ""));
    (find(head)?.name == "SetCursorMessage").then(|| rest.trim().to_owned())
}

/// The start menu's movie (the wide string at 0x00AF5964, which `GUIStartMenu`'s constructor 0x0072E910 gives its scene
/// as the movie, at 0x0072E93F): the sender `GuiFSCommand::LoadModule` asks the add-in of (0x0051B95F).
pub const START_MENU_MOVIE: &str = "startmenu2";

/// The base campaign's module (the wide string at 0x00AF5948, which the modules' listing 0x005DCD00 skips, at
/// 0x005DCE38): the module `GuiFSCommand::LoadModule` asks the add-in of (0x0051B97D).
pub const SINGLE_PLAYER_MODULE: &str = "single player";

/// The add-in whose being enabled sends the start menu's New Game to the campaigns' screen (the wide string at
/// 0x00AF592C, asked of `AddInsManager::IsEnabled` at 0x0051B9BA).
pub const CAMPAIGN_ADD_IN: &str = "DAO_PRC_EP_1";

/// The screen pushed in place of the load (the wide string at 0x00AF591C, the `PushGUIScreenMessage`'s name at
/// 0x0051B9EC).
pub const NEW_GAME_SCREEN: &str = "NewGame";

/// What a movie's `LoadModule` command comes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadModuleStep {
    /// A `PushGUIScreenMessage` of this name is sent (0x0051BA27) and no module is loaded.
    PushGuiScreen(&'static str),
    /// The module of this name is loaded (`CClientExoApp::LoadModule` 0x005D95C0, at 0x0051BB15).
    Load(String),
}

/// `GuiFSCommand::LoadModule` (0x0051B8D0), a movie's `LoadModule <module>`: `movie` is the command's first argument
/// and `module` its second. The start menu's movie ([`START_MENU_MOVIE`], without case, 0x0051B970) asking for the base
/// campaign ([`SINGLE_PLAYER_MODULE`], without case, 0x0051B989) while [`CAMPAIGN_ADD_IN`] is enabled (`enabled`:
/// `AddInsManager::IsEnabled` 0x005EF260, asked only then, 0x0051B9BA) pushes [`NEW_GAME_SCREEN`] and loads nothing
/// (the jump at 0x0051BA78 passes the load). Every other command loads the module as it was named (0x0051BAFE).
///
/// The first argument is what the command's movie view answers from its virtual at +0xAC
/// (`ScaleformManager::DispatchFSCommand` 0x00510980, the call at 0x0051098F), handed on unchanged to the command's
/// function (`GuiCommands::DispatchFSCommand` 0x0051F5F0, the call at 0x0051F637), which copies it as a wide string
/// (0x0051B95A) and compares it with the movie's name the start menu's scene is made with: the movie's name.
///
/// Not kept: the online telemetry ('GAME' 0x47414D45, 'POCM' 0x4D434F50 and the module, `ForScript_SendOnlineTelemetry`
/// 0x0047D4D0 at 0x0051BAC0), sent before the load for the start menu's movie and for the movie named at 0x00AF5904
/// (0x0051BA86), which goes to the online service and leaves nothing in the game. The cases of a null argument or no
/// game (0x0051B922 to 0x0051B937), which go straight to the load, are not a movie's command's: it always has both.
pub fn load_module(movie: &str, module: &str, enabled: impl FnOnce(&str) -> bool) -> LoadModuleStep {
    if movie.eq_ignore_ascii_case(START_MENU_MOVIE)
        && module.eq_ignore_ascii_case(SINGLE_PLAYER_MODULE)
        && enabled(CAMPAIGN_ADD_IN)
    {
        LoadModuleStep::PushGuiScreen(NEW_GAME_SCREEN)
    } else {
        LoadModuleStep::Load(module.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(text: &str) -> Value {
        Value::String(text.into())
    }

    fn n(v: f64) -> Value {
        Value::Number(v)
    }

    fn b(v: bool) -> Value {
        Value::Bool(v)
    }

    /// `from_values` of a message's name and the values a movie sends after it.
    fn sent(name: &str, values: &[Value]) -> Option<String> {
        let mut all = vec![s(name)];
        all.extend_from_slice(values);
        from_values(&all)
    }

    /// Each row, the message's name, the values after it, and the text the handlers take.
    fn check(rows: &[(&str, Vec<Value>, &str)]) {
        for (name, values, expected) in rows {
            assert_eq!(sent(name, values).as_deref(), Some(*expected), "{name} {values:?}");
        }
    }

    /// The two floats of a `StartDragging` message's text.
    fn floats(message: &str) -> (f32, f32) {
        let mut words = message.split_whitespace().skip(1);
        let mut next = || words.next().unwrap().parse::<f32>().unwrap();
        (next(), next())
    }

    /// The class a name finds, with every form of the name the movies send: the object's path, with or without
    /// `Message`.
    fn assert_forms_find(class: &str, short: &str) {
        for form in [
            format!("GUI.{class}"),
            class.to_owned(),
            format!("GUI.{short}"),
            short.to_owned(),
            format!("A.B.{short}"),
        ] {
            assert_eq!(find(&form).map(|m| m.name), Some(class), "{form}");
        }
    }

    /// `load_module` with the add-in's answer fixed, and the names it was asked about.
    fn load(movie: &str, module: &str, enabled: bool) -> (LoadModuleStep, Vec<String>) {
        let mut asked = Vec::new();
        let step = load_module(movie, module, |name| {
            asked.push(name.to_owned());
            enabled
        });
        (step, asked)
    }

    /// `GuiFSCommand::LoadModule` 0x0051B8D0, a row each of (movie, module, add-in enabled, step, whether the add-in is
    /// asked).
    #[test]
    fn load_module_0x0051b8d0() {
        let push = LoadModuleStep::PushGuiScreen(NEW_GAME_SCREEN);
        let loads = |module: &str| LoadModuleStep::Load(module.to_owned());
        let mut rows = vec![
            // The start menu's movie asking for the base campaign while the add-in is enabled sends the push of the
            // NewGame screen (0x0051BA27) and loads nothing (0x0051BA78).
            (START_MENU_MOVIE, SINGLE_PLAYER_MODULE, true, push.clone(), true),
            // With the add-in not enabled (0x0051B9C1 to 0x0051B9C7) the base campaign is loaded as named.
            (
                START_MENU_MOVIE,
                SINGLE_PLAYER_MODULE,
                false,
                loads(SINGLE_PLAYER_MODULE),
                true,
            ),
            // Both names are compared without case (`EqualsNoCase` 0x0051B970 and 0x0051B989), and a module that is
            // loaded keeps the case it was named with.
            ("StartMenu2", "Single Player", true, push, true),
            ("STARTMENU2", "SINGLE PLAYER", false, loads("SINGLE PLAYER"), true),
        ];
        // The start menu's movie asking for another module loads it as named, the add-in not asked about (0x0051B990
        // passes the call at 0x0051B9BA).
        for module in ["my module", "single player 2", "single", ""] {
            rows.push((START_MENU_MOVIE, module, true, loads(module), false));
        }
        // Another movie's command loads the module as named, the base campaign included, the add-in not asked about
        // (0x0051B977 to 0x0051BA7D).
        for movie in ["newgame", "startmenu", "startmenu22", "chargen", ""] {
            rows.push((movie, SINGLE_PLAYER_MODULE, true, loads(SINGLE_PLAYER_MODULE), false));
        }
        for (movie, module, enabled, step, asks) in rows {
            let (got, asked) = load(movie, module, enabled);
            assert_eq!(got, step, "{movie} {module}");
            let expected: Vec<&str> = if asks { vec![CAMPAIGN_ADD_IN] } else { vec![] };
            assert_eq!(asked, expected, "{movie} {module}");
        }
        assert_eq!(NEW_GAME_SCREEN, "NewGame");
        assert_eq!(START_MENU_MOVIE, "startmenu2");
        assert_eq!(SINGLE_PLAYER_MODULE, "single player");
        assert_eq!(CAMPAIGN_ADD_IN, "DAO_PRC_EP_1");
    }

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

    /// `GUI::RegisterMessageFactories` 0x00526430 files the GUI system's seven classes by name (0x00526454-0x0052658F),
    /// in this order, through `RegisterText` (0x00525EF0-0x00526370), which stores in the text registry only: no key
    /// binding may make one of them. A message naming one makes it, as the movies name it (the object's path before the
    /// last dot, with or without `Message`); no more are filed: a name near one of them, or one of no class filed, is
    /// not a GUI message.
    #[test]
    fn register_message_factories_0x00526430_files_the_seven_in_order() {
        const REGISTERED: [&str; 7] = [
            "PrintToConsoleMessage",
            "PrintToLogMessage",
            "PrintToLogWindowMessage",
            "RunConsoleCommandMessage",
            "RunClientScriptMessage",
            "RunScriptMessage",
            "SetCursorMessage",
        ];
        let names: Vec<&str> = SYSTEM_MESSAGES.iter().map(|m| m.name).collect();
        assert_eq!(names, REGISTERED);
        for name in REGISTERED {
            assert_forms_find(name, name.strip_suffix("Message").unwrap());
            assert!(!find(name).unwrap().bindable, "{name}");
            assert!(!bindable(&format!("GUI.{name} x")), "{name}");
        }
        for name in [
            "SetCursorMessageX",
            "PrintToConsole2",
            "RunScripts",
            "SetCursorMsg",
            "Message",
            "",
        ] {
            assert!(find(name).is_none(), "{name}");
        }
        assert_eq!(GUI_MESSAGES.len() + SYSTEM_MESSAGES.len(), 47);
    }

    /// The table of `DragonAgeGUISystem`'s 40 holds each name once, and one a binding may make:
    /// `GetBindingTextRegistry` 0x00613A30 returns the one static registry (0x00C337FC, 0x00613A8D), built empty once
    /// (0x00613A7B, the guard at 0x00613A56) apart from the text registry, so of the GUI's classes only the one
    /// `RegisterBindingText` files, InvokeCallbackMessage, is in it, found by any form of the name (`FromBindingText`
    /// 0x007957D0); every other is in the text registry only. The entry is written into the one slot `operator[]`
    /// 0x00488AC0 gives for the key and keeps the name it was filed under (0x004C2510, assigned at 0x004C2AB0): a class
    /// is filed once, and every form of its name is the same entry (`StartDraggingMessage::InitType` 0x0060A140 and
    /// `GetName` 0x0060A160, `StopDraggingMessage::InitType` 0x0060A270 and `GetName` 0x0060A290 run once and give one
    /// class and one name).
    #[test]
    fn the_table_holds_forty_names_and_one_a_binding_may_make() {
        let mut names: Vec<&str> = GUI_MESSAGES.iter().map(|m| m.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 40);
        let bound: Vec<&str> = GUI_MESSAGES
            .iter()
            .chain(&SYSTEM_MESSAGES)
            .filter(|m| m.bindable)
            .map(|m| m.name)
            .collect();
        assert_eq!(bound, ["InvokeCallbackMessage"]);
        for m in GUI_MESSAGES.iter().chain(&SYSTEM_MESSAGES) {
            assert_eq!(find(m.name).unwrap().name, m.name);
            if !m.bindable {
                assert!(!bindable(&format!("GUI.{} 1", m.name)), "{}", m.name);
            }
        }
        let filed = find("InvokeCallbackMessage").unwrap();
        for form in [
            "GUI.InvokeCallbackMessage a b c",
            "InvokeCallback x",
            "GUI.InvokeCallback",
        ] {
            assert!(std::ptr::eq(find(name_of(form)).unwrap(), filed), "{form}");
            assert!(bindable(form), "{form}");
        }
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
    fn a_name_is_found_with_or_without_its_message_and_its_path() {
        assert_eq!(find("GUI.GoToQuest").unwrap().name, "GoToQuestMessage");
        assert_eq!(
            find("GUI.GoToGuiWithFollowerMessage").unwrap().name,
            "GoToGuiWithFollowerMessage"
        );
        assert_eq!(find("RepairItem").unwrap().name, "RepairItemMessage");
        assert!(find("GUI.NoSuchThing").is_none());
    }

    /// `SetCursorMessage`'s handler `HandleMessage_SetCursorMessage` 0x00523940 hands the message's string (+4,
    /// 0x0052394C) to `SetCursor` as it is: the name a movie sent reaches the cursor's set unchanged, its case
    /// included, an empty one stays empty, and it returns true whatever `SetCursor` did (`MOV AL, 1` at 0x00523952), so
    /// every `SetCursorMessage` is taken, one naming no cursor included. `RegisterHandler_SetCursorMessage` 0x00523D50
    /// registers it (0x00523940, stored at 0x00523D6F) for the `SetCursorMessage` class (0x00523DBD): that class, named
    /// with or without its path or its `Message`, is the GUI system's to handle, with its cursor name; a message of any
    /// other class is not. The constructor 0x00525440 and `CreateDefault` 0x005257C0 (the constructor at 0x005257FD)
    /// build the name (+4) empty: a movie that sends the message with no value, or with a non-string one, asks for the
    /// empty name, the interface's own cursor. The copy constructor 0x005254A0 (0x005254E8) and `Clone` 0x00525E60
    /// (0x00525EA1) copy the name and the class unchanged, which a text's `clone` is.
    #[test]
    fn handle_message_set_cursor_message_0x00523940_hands_the_name_unchanged() {
        for (text, expected) in [
            ("GUI.SetCursorMessage hand2", Some("hand2")),
            ("SetCursorMessage hand2", Some("hand2")),
            ("GUI.SetCursor hand2", Some("hand2")),
            ("SetCursor standard", Some("standard")),
            ("GUI.SetCursorMessage   pickup  ", Some("pickup")),
            ("GUI.SetCursorMessage", Some("")),
            ("GUI.SetCursorMessageX hand2", None),
            ("GUI.StartDragging hand2", None),
            ("GUI.StartDragging 1 2", None),
            ("GUI.InvokeCallbackMessage SetCursorMessage", None),
        ] {
            assert_eq!(set_cursor_name(text).as_deref(), expected, "{text}");
        }
        for (values, expected) in [
            (vec![s("Hand2")], "Hand2"),
            (vec![s("pickup_pressed")], "pickup_pressed"),
            (vec![s("no_such_cursor")], "no_such_cursor"),
            (vec![s("")], ""),
            (vec![], ""),
            (vec![n(3.0)], ""),
        ] {
            let text = sent("GUI.SetCursorMessage", &values).unwrap();
            let cloned = text.clone();
            assert_eq!(set_cursor_name(&text).as_deref(), Some(expected), "{values:?}");
            assert_eq!(set_cursor_name(&cloned).as_deref(), Some(expected), "{values:?}");
        }
        assert_eq!(
            set_cursor_name(&from_values(&[s("SetCursorMessage")]).unwrap()).as_deref(),
            Some("")
        );
        assert_eq!(
            set_cursor_name(&from_values(&[s("GUI.SetCursor")]).unwrap()).as_deref(),
            Some("")
        );
    }

    /// 0x005254A0 only reads its source (0x005254C9, 0x005254D3): the original keeps its name after being copied.
    #[test]
    fn copying_a_set_cursor_message_leaves_the_original() {
        let sent = from_values(&[s("GUI.SetCursorMessage"), s("hand2")]).unwrap();
        let before = sent.clone();
        let _copy = sent.clone();
        assert_eq!(sent, before);
        assert_eq!(set_cursor_name(&sent).as_deref(), Some("hand2"));
    }

    /// 0x00525E60 only hands itself to the copy constructor as the source (0x00525E9E): the cloned message keeps its
    /// name.
    #[test]
    fn cloning_a_set_cursor_message_leaves_it_as_it_was() {
        let named = from_values(&[s("GUI.SetCursorMessage"), s("hand2")]).unwrap();
        let _clone = named.clone();
        assert_eq!(named, from_values(&[s("GUI.SetCursorMessage"), s("hand2")]).unwrap());
        assert_eq!(set_cursor_name(&named).as_deref(), Some("hand2"));
    }

    /// 0x00525E60 allocates a new object each call (0x00525E86): two clones are equal, and changing one leaves the
    /// other and the original.
    #[test]
    fn each_set_cursor_message_clone_is_its_own() {
        let named = from_values(&[s("GUI.SetCursorMessage"), s("hand2")]).unwrap();
        let first = named.clone();
        let mut second = named.clone();
        assert_eq!(first, second);
        second.push('x');
        assert_eq!(set_cursor_name(&second).as_deref(), Some("hand2x"));
        assert_eq!(set_cursor_name(&first).as_deref(), Some("hand2"));
        assert_eq!(set_cursor_name(&named).as_deref(), Some("hand2"));
    }

    /// 0x005257C0 allocates a fresh message each call (0x005257E3): two made by name are equal, and changing one leaves
    /// the other.
    #[test]
    fn each_default_made_set_cursor_message_is_its_own() {
        let first = from_values(&[s("GUI.SetCursorMessage")]).unwrap();
        let mut second = from_values(&[s("GUI.SetCursorMessage")]).unwrap();
        assert_eq!(first, second);
        second.push_str(" hand2");
        assert_eq!(set_cursor_name(&second).as_deref(), Some("hand2"));
        assert_eq!(set_cursor_name(&first).as_deref(), Some(""));
    }

    /// `SetCursorMessage::GetType` 0x00525E30 returns SetCursorMessage's own class record (0x00525E4D, 0xBF6FA0) for
    /// every SetCursorMessage, never another class's; `InitType` 0x00525ED0 files it under `Messages::Message`
    /// (0x00525EE3, and 0x00525E43 stores 0xBF0C2C at +4): it is one of `GUISystem`'s own messages, with one text
    /// field, found by its name with or without its `Message` and its path.
    #[test]
    fn every_set_cursor_message_is_of_the_set_cursor_class() {
        assert!(SYSTEM_MESSAGES.iter().any(|m| m.name == "SetCursorMessage"));
        assert_forms_find("SetCursorMessage", "SetCursor");
        for values in [vec![], vec![s("hand2")]] {
            let made = sent("GUI.SetCursorMessage", &values).unwrap();
            let class = find(name_of(&made)).unwrap();
            assert_eq!(class.name, "SetCursorMessage");
            assert_eq!(class.fields, Some(&[Field::Text][..]));
        }
        let other = from_values(&[s("GUI.RunScriptMessage")]).unwrap();
        assert_ne!(find(name_of(&other)).unwrap().name, "SetCursorMessage");
    }

    /// `StartDraggingMessage` is its own class, a kind of `Message` (`InitType` 0x0060A140 stores 0xBF0C2C at
    /// 0x00BFB5A0, once, 0x0060A14B; `GetType` 0x0060A0A0; `GetName` 0x0060A160 the wide string at 0xB0297C, the
    /// class's name with its `Message`, built once at 0xC3359C), one of the GUI's messages with its two floats,
    /// whatever name of it a movie sends, and not its neighbour `StopDraggingMessage`, which has the one bool
    /// (`GetType` 0x0060A1D0, 0xBFB5A4, 0x0060A1ED; `InitType` 0x0060A270 and 0x0060A1E3 store 0xBF0C2C at 0x00BFB5A8;
    /// `Clone` 0x0060A200 copies the class and its one Bool at +4). `CreateDefault` 0x00607EA0 makes the first with its
    /// two floats at 0.0 (0x00607EE3-0x00607EEE), 0x00607F10 the second with its bool false (0x00607F5B): made from the
    /// bare name each is the same class, and values that are not numbers or bools read as those zeros. The stop's
    /// handler (0x0060F5E0) ends the drag whatever the message holds.
    #[test]
    fn start_and_stop_dragging_messages_are_their_own_classes() {
        let start = find("GUI.StartDragging").unwrap();
        let stop = find("GUI.StopDragging").unwrap();
        assert!(!std::ptr::eq(start, stop));
        for (class, short, fields) in [
            (start, "StartDragging", &[Field::Float, Field::Float][..]),
            (stop, "StopDragging", &[Field::Bool][..]),
        ] {
            let name = format!("{short}Message");
            assert_eq!(class.name, name);
            assert_eq!(class.fields, Some(fields));
            assert!(!class.bindable);
            assert!(GUI_MESSAGES.iter().any(|m| m.name == name));
            assert!(!SYSTEM_MESSAGES.iter().any(|m| m.name == name));
            assert_forms_find(&name, short);
            let made = sent(&format!("GUI.{name}"), &[]).unwrap();
            assert_eq!(made, format!("GUI.{name}"));
            assert_eq!(set_cursor_name(&made), None);
        }
        check(&[
            (
                "GUI.StartDragging",
                vec![Value::Other, Value::Other],
                "GUI.StartDragging 0 0",
            ),
            ("GUI.StopDragging", vec![Value::Other], "GUI.StopDragging 0"),
        ]);
        for flag in [true, false] {
            let original = sent("GUI.StopDragging", &[b(flag)]).unwrap();
            assert_eq!(original, format!("GUI.StopDragging {}", u8::from(flag)));
            // `Clone` 0x0060A200: the copy is a StopDraggingMessage (vtable 0xB02218) with the original's bool.
            let copy = original.clone();
            assert_eq!(copy, original);
            let class = find(name_of(&copy)).unwrap();
            assert_eq!(class.name, "StopDraggingMessage");
            assert_eq!(class.fields, Some(&[Field::Bool][..]));
        }

        let mut drag = crate::gui::views::ExternalDrag::default();
        drag.start((0.0, 0.0));
        drag.stop(false);
        assert!(!drag.active);
        assert!(drag.ending);
        assert!(!drag.beginning);
    }

    /// `StartDraggingMessage::Clone` 0x0060A0D0 (the vtable 0xB021F8 set at 0x0060A117) copies the first float (+4,
    /// 0x0060A11D) and the second (+8, 0x0060A125) unchanged, a value a float holds only to its width included, and not
    /// swapped.
    #[test]
    fn start_dragging_message_clone_keeps_both_floats() {
        for (x, y) in [(0.1, 7.0), (-123.456, 0.0), (7.0, 0.3), (0.0, 1e-7)] {
            let message = sent("GUI.StartDragging", &[n(x), n(y)]).unwrap();
            let cloned = message.clone();
            assert_eq!(floats(&message), (x as f32, y as f32));
            assert_eq!(floats(&cloned), (x as f32, y as f32));
        }
    }

    /// `StartDraggingMessage::Clone` 0x0060A0D0: the copy is a StartDraggingMessage (vtable 0xB021F8 set over
    /// `Message`'s at 0x0060A117), a kind of `Message`.
    #[test]
    fn start_dragging_message_clone_is_the_same_class() {
        let message = sent("GUI.StartDragging", &[n(1.5), n(2.0)]).unwrap();
        let clone = message.clone();
        let class = find(name_of(&clone)).unwrap();
        assert_eq!(class.name, "StartDraggingMessage");
        assert!(std::ptr::eq(class, find(name_of(&message)).unwrap()));
        assert!(!std::ptr::eq(class, find("GUI.StopDragging").unwrap()));
    }

    /// `InvokeCallbackMessage` is filed by `RegisterText<GUI.InvokeCallbackMessage>` 0x00611960 in the text registry,
    /// and `ForceInventoryRefreshMessage` by 0x00613760: a message named for either, with its path or without its
    /// `Message`, is that class. The key is `Crc32Wide` 0x004CA9A0 of the whole UTF-16 name (0x0061199E, 0x0061379E),
    /// case kept: another case, a prefix or a longer name is not the class. The first's factory is
    /// `GUI::InvokeCallbackMessage::Create` 0x0060C380 (0x006119AF, stored at 0x006119DC): the name makes that class's
    /// fields, three strings, and no other class's (a number in a string field reads empty, not as its text), a fourth
    /// value read by none. The second's is `CreateDefault` 0x00607FF0 (0x006137AF), a bare 4-byte `Message`: no fields,
    /// reading none of a movie's values, and no `RegisterBindingText` 0x00611A20 filed it: a key binding may not make
    /// it.
    #[test]
    fn register_text_files_the_invoke_callback_and_force_inventory_refresh_classes() {
        assert_forms_find("InvokeCallbackMessage", "InvokeCallback");
        assert_forms_find("ForceInventoryRefreshMessage", "ForceInventoryRefresh");
        for name in [
            "GUI.invokecallbackmessage",
            "GUI.INVOKECALLBACK",
            "GUI.InvokeCallbackmessage",
            "GUI.InvokeCall",
            "GUI.InvokeCallbackMessageX",
            "GUI.XInvokeCallback",
            "GUI.forceinventoryrefreshmessage",
            "GUI.FORCEINVENTORYREFRESH",
            "GUI.ForceInventoryRefreshmessage",
            "GUI.ForceInventory",
            "GUI.ForceInventoryRefreshMessageX",
            "GUI.XForceInventoryRefresh",
        ] {
            assert!(find(name).is_none(), "{name}");
        }
        assert_eq!(
            find("GUI.InvokeCallbackMessage").and_then(|m| m.fields),
            Some(&[Field::Text, Field::Text, Field::Text][..])
        );
        assert_eq!(find("GUI.ForceInventoryRefresh").and_then(|m| m.fields), Some(&[][..]));
        check(&[
            (
                "GUI.InvokeCallbackMessage",
                vec![s("a"), s("b"), s("c"), s("d")],
                "GUI.InvokeCallbackMessage a b c",
            ),
            (
                "GUI.InvokeCallback",
                vec![n(2.5), b(true), s("x")],
                "GUI.InvokeCallback   x",
            ),
            (
                "GUI.ForceInventoryRefreshMessage",
                vec![s("a"), n(2.0), b(true)],
                "GUI.ForceInventoryRefreshMessage",
            ),
        ]);
        assert!(!find("GUI.ForceInventoryRefreshMessage").unwrap().bindable);
        assert!(!bindable("GUI.ForceInventoryRefreshMessage"));
        assert!(!bindable("GUI.ForceInventoryRefresh 1"));
    }
}
