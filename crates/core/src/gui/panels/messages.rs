//! The GUI's message names: the classes a movie's `SendMessage` or a key binding can make by name, and a movie's values as the
//! text a message's handler takes. Moved from the app's ui/messages.rs (#392), whose head says what was taken from where.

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

/// What `CVTTSD2SI` gives for a number with no `i32` cut toward zero (NaN, an infinity, or out of range): the integer
/// indefinite, 0x80000000 (`_ftol2_sse` 0x008E34F0, at 0x008E3505).
pub const INT_INDEFINITE: i32 = i32::MIN;

/// A number as an int field reads it (`Messages::GFxValueDataStream::ReadInt32` 0x005271E0): the value's double cut toward
/// zero by `_ftol2_sse` 0x008E34F0 (`CVTTSD2SI`), [`INT_INDEFINITE`] where the cut is no `i32`.
pub fn int(v: f64) -> i32 {
    // The cut fits exactly when the double is above i32::MIN - 1 and below -i32::MIN (2^31); NaN fails both.
    let low = f64::from(i32::MIN);
    if v > low - 1.0 && v < -low {
        v as i32
    } else {
        INT_INDEFINITE
    }
}

/// What `FISTP qword` stores for a number with no `i64` cut toward zero (NaN, an infinity, or out of range): the integer
/// indefinite, 0x8000000000000000 (`ReadUInt32` 0x00527210, at 0x0052723F; the invalid operation masked).
pub const QWORD_INDEFINITE: i64 = i64::MIN;

/// A number as an unsigned field reads it (`Messages::GFxValueDataStream::ReadUInt32` 0x00527210): the value's double cut
/// toward zero into 64 bits (`FISTP qword` under round-toward-zero, 0x00527232-0x0052723F), [`QWORD_INDEFINITE`] where the
/// cut is no `i64`, and the low word of those kept (0x00527243): so -1 is 0xFFFFFFFF, and 2^32 is 0.
pub fn unsigned(v: f64) -> u32 {
    // The cut fits exactly from i64::MIN (-2^63, a double) up to below 2^63 (no double lies between -2^63 - 1 and -2^63);
    // NaN is in neither.
    let low = i64::MIN as f64;
    let whole = if (low..-low).contains(&v) {
        v as i64
    } else {
        QWORD_INDEFINITE
    };
    whole as u32
}

/// The field's text from a movie's value.
fn field_text(field: Field, value: &Value) -> String {
    match (field, value) {
        (Field::Text, Value::String(s)) => s.clone(),
        (Field::Bool, Value::Bool(b)) => u8::from(*b).to_string(),
        // `ReadBool` (0x005270F0) copies the byte at the value's payload (+8) whatever the value is: a number's is the low byte of
        // its 64 bits. A string's payload is a pointer and a number's is read as a pointer by `ReadWString`: addresses, which
        // are not reproducible; they read as 0 and empty.
        (Field::Bool, Value::Number(n)) => (n.to_bits() as u8).to_string(),
        (Field::Bool, _) => "0".into(),
        (Field::Int, Value::Number(n)) => int(*n).to_string(),
        (Field::Unsigned, Value::Number(n)) => unsigned(*n).to_string(),
        (Field::Float, Value::Number(n)) => (*n as f32).to_string(),
        (Field::Text, _) => String::new(),
        (Field::Int | Field::Unsigned | Field::Float, _) => "0".into(),
    }
}

/// A value of a message whose fields Paragon does not list (another system's, read by its own handler as text): as the
/// fscommand's route would write it.
fn plain_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Bool(b) => u8::from(*b).to_string(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// `ExternalInterface.call("SendMessage", "<path>.<name>", values...)` (0x0051C83B: the count not 0 and the first value a
/// string, else nothing) as the text the handlers take. Values past a message's fields are not read.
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

/// A `SetCursorMessage` as the movies' text has it, its cursor name (`GUISystem::HandleMessage_SetCursorMessage` 0x00523940 hands the
/// message's string, +4, to `GUISystem::SetCursor` 0x00523960): empty when the message carries none, which is the interface's own
/// cursor. None for any other message.
pub fn set_cursor_name(message: &str) -> Option<String> {
    let (head, rest) = message.split_once(char::is_whitespace).unwrap_or((message, ""));
    (find(head)?.name == "SetCursorMessage").then(|| rest.trim().to_owned())
}

/// The start menu's movie (the wide string at 0x00AF5964, which `GUIStartMenu`'s constructor 0x0072E910 gives its scene as
/// the movie, at 0x0072E93F): the sender `GuiFSCommand::LoadModule` asks the add-in of (0x0051B95F).
pub const START_MENU_MOVIE: &str = "startmenu2";

/// The base campaign's module (the wide string at 0x00AF5948, which the modules' listing 0x005DCD00 skips, at 0x005DCE38):
/// the module `GuiFSCommand::LoadModule` asks the add-in of (0x0051B97D).
pub const SINGLE_PLAYER_MODULE: &str = "single player";

/// The add-in whose being enabled sends the start menu's New Game to the campaigns' screen (the wide string at 0x00AF592C,
/// asked of `AddInsManager::IsEnabled` at 0x0051B9BA).
pub const CAMPAIGN_ADD_IN: &str = "DAO_PRC_EP_1";

/// The screen pushed in place of the load (the wide string at 0x00AF591C, the `PushGUIScreenMessage`'s name at 0x0051B9EC).
pub const NEW_GAME_SCREEN: &str = "NewGame";

/// What a movie's `LoadModule` command comes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadModuleStep {
    /// A `PushGUIScreenMessage` of this name is sent (0x0051BA27) and no module is loaded.
    PushGuiScreen(&'static str),
    /// The module of this name is loaded (`CClientExoApp::LoadModule` 0x005D95C0, at 0x0051BB15).
    Load(String),
}

/// `GuiFSCommand::LoadModule` (0x0051B8D0), a movie's `LoadModule <module>`: `movie` is the command's first argument and
/// `module` its second. The start menu's movie ([`START_MENU_MOVIE`], without case, 0x0051B970) asking for the base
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

    /// `load_module` with the add-in's answer fixed, and the names it was asked about.
    fn load(movie: &str, module: &str, enabled: bool) -> (LoadModuleStep, Vec<String>) {
        let mut asked = Vec::new();
        let step = load_module(movie, module, |name| {
            asked.push(name.to_owned());
            enabled
        });
        (step, asked)
    }

    /// `GuiFSCommand::LoadModule` 0x0051B8D0: the start menu's movie asking for the base campaign while the add-in is enabled
    /// sends the push of the NewGame screen (0x0051BA27) and loads nothing (0x0051BA78).
    #[test]
    fn load_module_0x0051b8d0_pushes_the_new_game_screen_for_an_enabled_add_in() {
        let (step, _) = load(START_MENU_MOVIE, SINGLE_PLAYER_MODULE, true);
        assert_eq!(step, LoadModuleStep::PushGuiScreen(NEW_GAME_SCREEN));
        assert_eq!(NEW_GAME_SCREEN, "NewGame");
        assert_eq!(START_MENU_MOVIE, "startmenu2");
        assert_eq!(SINGLE_PLAYER_MODULE, "single player");
    }

    /// 0x0051B8D0: with the add-in not enabled (0x0051B9C1 to 0x0051B9C7) the start menu's base campaign is loaded as named.
    #[test]
    fn load_module_0x0051b8d0_loads_the_campaign_where_the_add_in_is_not_enabled() {
        let (step, asked) = load(START_MENU_MOVIE, SINGLE_PLAYER_MODULE, false);
        assert_eq!(step, LoadModuleStep::Load(SINGLE_PLAYER_MODULE.to_owned()));
        assert_eq!(asked, [CAMPAIGN_ADD_IN]);
    }

    /// 0x0051B8D0: the start menu's movie asking for another module loads it as named, the add-in not asked about
    /// (0x0051B990 passes the call at 0x0051B9BA).
    #[test]
    fn load_module_0x0051b8d0_loads_another_module_without_asking_the_add_in() {
        for module in ["my module", "single player 2", "single", ""] {
            let (step, asked) = load(START_MENU_MOVIE, module, true);
            assert_eq!(step, LoadModuleStep::Load(module.to_owned()), "{module}");
            assert!(asked.is_empty(), "{module}");
        }
    }

    /// 0x0051B8D0: another movie's command loads the module as named, the base campaign with the add-in enabled included,
    /// the add-in not asked about (0x0051B977 to 0x0051BA7D).
    #[test]
    fn load_module_0x0051b8d0_loads_for_any_other_movie_without_asking_the_add_in() {
        for movie in ["newgame", "startmenu", "startmenu22", "chargen", ""] {
            let (step, asked) = load(movie, SINGLE_PLAYER_MODULE, true);
            assert_eq!(step, LoadModuleStep::Load(SINGLE_PLAYER_MODULE.to_owned()), "{movie}");
            assert!(asked.is_empty(), "{movie}");
        }
    }

    /// 0x0051B8D0: both names are compared without case (`EqualsNoCase` at 0x0051B970 and 0x0051B989), the add-in is asked
    /// about as DAO_PRC_EP_1 (0x0051B992), and a module that is loaded keeps the case it was named with.
    #[test]
    fn load_module_0x0051b8d0_compares_the_names_without_case() {
        let (step, asked) = load("StartMenu2", "Single Player", true);
        assert_eq!(step, LoadModuleStep::PushGuiScreen(NEW_GAME_SCREEN));
        assert_eq!(asked, ["DAO_PRC_EP_1"]);
        assert_eq!(CAMPAIGN_ADD_IN, "DAO_PRC_EP_1");
        let (step, asked) = load("STARTMENU2", "SINGLE PLAYER", false);
        assert_eq!(step, LoadModuleStep::Load("SINGLE PLAYER".to_owned()));
        assert_eq!(asked, ["DAO_PRC_EP_1"]);
    }

    /// The message a movie sends to change the cursor carries the cursor's name and nothing else makes one.
    #[test]
    fn a_set_cursor_message_gives_its_name() {
        assert_eq!(set_cursor_name("GUI.SetCursorMessage hand2").as_deref(), Some("hand2"));
        assert_eq!(set_cursor_name("SetCursor standard").as_deref(), Some("standard"));
        assert_eq!(set_cursor_name("GUI.SetCursorMessage").as_deref(), Some(""));
        assert_eq!(set_cursor_name("GUI.StartDragging 1 2"), None);
    }

    fn go_to_item(v: f64) -> String {
        from_values(&[Value::String("GUI.GoToItem".into()), Value::Number(v)]).unwrap()
    }

    /// `Messages::GFxValueDataStream::ReadUInt32` 0x00527210 cuts the value's double toward zero (the control word's rounding
    /// set to truncate, 0x00527232).
    #[test]
    fn read_uint32_0x00527210_cuts_toward_zero() {
        assert_eq!(unsigned(12.9), 12);
        assert_eq!(unsigned(0.99), 0);
        assert_eq!(unsigned(-0.99), 0);
        assert_eq!(unsigned(4294967295.5), 0xFFFF_FFFF);
        assert_eq!(go_to_item(7.9), "GUI.GoToItem 7");
    }

    /// `Messages::GFxValueDataStream::ReadUInt32` 0x00527210 cuts into 64 bits and keeps the low word (0x0052723F, 0x00527243):
    /// a negative number wraps, and so does one of 2^32 or more.
    #[test]
    fn read_uint32_0x00527210_keeps_the_low_word_of_64_bits() {
        assert_eq!(unsigned(-1.0), 0xFFFF_FFFF);
        assert_eq!(unsigned(-2.5), 0xFFFF_FFFE);
        assert_eq!(unsigned(4294967296.0), 0);
        assert_eq!(unsigned(4294967301.0), 5);
        assert_eq!(unsigned(-4294967296.0), 0);
        assert_eq!(unsigned(1e18), (1_000_000_000_000_000_000_i64) as u32);
        assert_eq!(go_to_item(-1.0), "GUI.GoToItem 4294967295");
    }

    /// `Messages::GFxValueDataStream::ReadUInt32` 0x00527210: a number with no `i64` cut stores `FISTP`'s indefinite,
    /// 0x8000000000000000, whose low word is 0 (not a saturated 0xFFFFFFFF).
    #[test]
    fn read_uint32_0x00527210_reads_0_where_the_cut_is_no_i64() {
        for v in [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            9223372036854775808.0,
            1e19,
            -1e19,
        ] {
            assert_eq!(unsigned(v), QWORD_INDEFINITE as u32, "{v}");
            assert_eq!(unsigned(v), 0, "{v}");
        }
        // -2^63 is itself an i64: its low word is 0 as well, the largest double below 2^63 keeps its own.
        assert_eq!(unsigned(-9223372036854775808.0), 0);
        assert_eq!(unsigned(9223372036854774784.0), 9223372036854774784_i64 as u32);
        assert_eq!(go_to_item(f64::INFINITY), "GUI.GoToItem 0");
    }

    /// `Messages::GFxValueDataStream::ReadUInt32` 0x00527210 past the last value (JNC 0x00527251) writes nothing: the field
    /// keeps its default, so the message's text carries no value for it.
    #[test]
    fn read_uint32_0x00527210_past_the_last_value_leaves_the_field() {
        let sent = from_values(&[Value::String("GUI.GoToItem".into())]).unwrap();
        assert_eq!(sent, "GUI.GoToItem");
    }

    /// `Messages::GFxValueDataStream::ReadUInt32` 0x00527210 consumes one value a read (0x00527249): the unsigned field takes
    /// the value at its place among the message's fields; the message reads one value a field, so a value past them is left
    /// in the stream and the message's text carries it nowhere.
    #[test]
    fn read_uint32_0x00527210_takes_one_value_a_field_in_order() {
        let n = Value::Number;
        let sent = from_values(&[
            Value::String("GUI.ShowInventoryGUI".into()),
            Value::Bool(true),
            n(42.7),
            Value::Bool(false),
        ])
        .unwrap();
        assert_eq!(sent, "GUI.ShowInventoryGUI 1 42 0");
        let sent = from_values(&[Value::String("GUI.GoToItem".into()), n(3.0), n(4.0)]).unwrap();
        assert_eq!(sent, "GUI.GoToItem 3");
    }

    /// `Messages::GFxValueDataStream::ReadInt32` 0x005271E0 cuts the value's double toward zero (`CVTTSD2SI`, 0x008E3505),
    /// the `i32` limits kept.
    #[test]
    fn read_int32_0x005271e0_cuts_toward_zero() {
        assert_eq!(int(2.9), 2);
        assert_eq!(int(-2.9), -2);
        assert_eq!(int(-0.5), 0);
        assert_eq!(int(0.0), 0);
        assert_eq!(int(2147483647.9), i32::MAX);
        assert_eq!(int(-2147483648.9), i32::MIN);
        let sent = from_values(&[Value::String("GUI.ShowCharGenGUIMessage".into()), Value::Number(-7.75)]).unwrap();
        assert_eq!(sent, "GUI.ShowCharGenGUIMessage -7");
    }

    /// `Messages::GFxValueDataStream::ReadInt32` 0x005271E0: a number with no `i32` cut gives `CVTTSD2SI`'s integer
    /// indefinite, 0x80000000, not the nearest limit.
    #[test]
    fn read_int32_0x005271e0_gives_the_indefinite_out_of_range() {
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
        let sent = from_values(&[Value::String("GUI.ShowCharGenGUIMessage".into()), Value::Number(5e9)]).unwrap();
        assert_eq!(sent, "GUI.ShowCharGenGUIMessage -2147483648");
    }

    /// `Messages::GFxValueDataStream::ReadInt32` 0x005271E0 past the last value (JNC 0x00527204) writes nothing: the field
    /// keeps its default, so the message's text carries no value for it.
    #[test]
    fn read_int32_0x005271e0_past_the_last_value_leaves_the_field() {
        let sent = from_values(&[Value::String("GUI.ShowCharGenGUIMessage".into())]).unwrap();
        assert_eq!(sent, "GUI.ShowCharGenGUIMessage");
        let sent = from_values(&[
            Value::String("GUI.UpdateFloatyLayerStageSize".into()),
            Value::Number(640.0),
        ])
        .unwrap();
        assert_eq!(sent, "GUI.UpdateFloatyLayerStageSize 640");
    }

    /// `Messages::GFxValueDataStream::ReadInt32` 0x005271E0 consumes one value a read (0x00527200): two int fields take the
    /// first two values in order (the index advanced once each), and a third is left in the stream, in no field.
    #[test]
    fn read_int32_0x005271e0_takes_one_value_a_field_in_order() {
        let n = Value::Number;
        let sent = from_values(&[
            Value::String("GUI.UpdateFloatyLayerStageSize".into()),
            n(1280.4),
            n(720.6),
            n(9.0),
        ])
        .unwrap();
        assert_eq!(sent, "GUI.UpdateFloatyLayerStageSize 1280 720");
    }

    /// The seven names `GUI::RegisterMessageFactories` 0x00526430 files (0x00526454-0x0052658F), in its order.
    const REGISTERED: [&str; 7] = [
        "PrintToConsoleMessage",
        "PrintToLogMessage",
        "PrintToLogWindowMessage",
        "RunConsoleCommandMessage",
        "RunClientScriptMessage",
        "RunScriptMessage",
        "SetCursorMessage",
    ];

    /// `GUI::RegisterMessageFactories` 0x00526430 files the GUI system's seven classes by name, in this order: a message
    /// naming any of them makes it.
    #[test]
    fn register_message_factories_0x00526430_files_the_seven_in_order() {
        let names: Vec<&str> = SYSTEM_MESSAGES.iter().map(|m| m.name).collect();
        assert_eq!(names, REGISTERED);
        for name in REGISTERED {
            assert_eq!(find(name).map(|m| m.name), Some(name));
        }
    }

    /// `GUI::RegisterMessageFactories` 0x00526430 files each of the seven through `RegisterText` (0x00525EF0-0x00526370),
    /// which stores in the text registry only: no key binding may make one of them.
    #[test]
    fn register_message_factories_0x00526430_files_none_for_the_bindings() {
        for name in REGISTERED {
            assert!(!find(name).unwrap().bindable, "{name}");
            assert!(!bindable(&format!("GUI.{name} x")), "{name}");
        }
    }

    /// A class `GUI::RegisterMessageFactories` 0x00526430 files is found as the movies name it: with the object's path before
    /// the last dot, and with or without its `Message`.
    #[test]
    fn register_message_factories_0x00526430_classes_are_found_in_the_movies_forms() {
        for name in REGISTERED {
            let short = name.strip_suffix("Message").unwrap();
            for form in [
                format!("GUI.{name}"),
                format!("GUI.{short}"),
                short.to_owned(),
                format!("A.B.{short}"),
            ] {
                assert_eq!(find(&form).map(|m| m.name), Some(name), "{form}");
            }
        }
    }

    /// `GUI::RegisterMessageFactories` 0x00526430 files these seven and no more: a name near one of them, or one of no class
    /// filed, is not a GUI message.
    #[test]
    fn register_message_factories_0x00526430_files_no_other_name() {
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

    /// `GUISystem::HandleMessage_SetCursorMessage` 0x00523940 hands the message's string (+4, 0x0052394C) to `SetCursor` as it
    /// is: the name a movie sent reaches the cursor's set unchanged, its case included, and an empty one stays empty.
    #[test]
    fn handle_message_set_cursor_message_0x00523940_hands_the_name_unchanged() {
        let sent = from_values(&[
            Value::String("GUI.SetCursorMessage".into()),
            Value::String("Hand2".into()),
        ])
        .unwrap();
        assert_eq!(set_cursor_name(&sent).as_deref(), Some("Hand2"));
        let sent = from_values(&[
            Value::String("GUI.SetCursorMessage".into()),
            Value::String("pickup_pressed".into()),
        ])
        .unwrap();
        assert_eq!(set_cursor_name(&sent).as_deref(), Some("pickup_pressed"));
        let sent = from_values(&[
            Value::String("GUI.SetCursorMessage".into()),
            Value::String(String::new()),
        ])
        .unwrap();
        assert_eq!(set_cursor_name(&sent).as_deref(), Some(""));
    }

    /// `GUISystem::HandleMessage_SetCursorMessage` 0x00523940 returns true whatever `SetCursor` did (`MOV AL, 1` at 0x00523952):
    /// every `SetCursorMessage` is taken, one naming no cursor there is included, and no other handler gets it.
    #[test]
    fn handle_message_set_cursor_message_0x00523940_always_takes_the_message() {
        for name in ["", "standard", "no_such_cursor", "x"] {
            let sent =
                from_values(&[Value::String("GUI.SetCursorMessage".into()), Value::String(name.into())]).unwrap();
            assert!(set_cursor_name(&sent).is_some(), "{sent}");
        }
    }

    /// `SetCursorMessage::SetCursorMessage` 0x00525440 builds its name (+4) as an empty string: a movie that sends the message
    /// with no value, or with a non-string one, asks for the empty name, the interface's own cursor.
    #[test]
    fn a_set_cursor_message_made_without_a_name_carries_the_empty_one() {
        let sent = from_values(&[Value::String("GUI.SetCursorMessage".into())]).unwrap();
        assert_eq!(set_cursor_name(&sent).as_deref(), Some(""));
        let sent = from_values(&[Value::String("GUI.SetCursorMessage".into()), Value::Number(3.0)]).unwrap();
        assert_eq!(set_cursor_name(&sent).as_deref(), Some(""));
    }

    /// `SetCursorMessage::SetCursorMessage(const&)` 0x005254A0 copies the source's name (+4) into the copy's (0x005254E8): the
    /// copy sets the same cursor as the original, an empty name included.
    #[test]
    fn a_copied_set_cursor_message_carries_the_originals_name() {
        let sent = from_values(&[
            Value::String("GUI.SetCursorMessage".into()),
            Value::String("hand2".into()),
        ])
        .unwrap();
        let copy = sent.clone();
        assert_eq!(set_cursor_name(&copy).as_deref(), Some("hand2"));
        assert_eq!(set_cursor_name(&copy), set_cursor_name(&sent));
        let empty = from_values(&[Value::String("GUI.SetCursorMessage".into())]).unwrap();
        assert_eq!(set_cursor_name(&empty.clone()).as_deref(), Some(""));
    }

    /// 0x005254A0 stores SetCursorMessage's vtable (0x005254E2) over the base's: the copy is still a SetCursorMessage, handled
    /// as one, not a plain message.
    #[test]
    fn a_copied_set_cursor_message_is_still_a_set_cursor_message() {
        let sent = from_values(&[
            Value::String("GUI.SetCursorMessage".into()),
            Value::String("hand2".into()),
        ])
        .unwrap();
        let copy = sent.clone();
        assert_eq!(find(name_of(&copy)).unwrap().name, "SetCursorMessage");
        assert!(set_cursor_name(&copy).is_some());
    }

    /// 0x005254A0 only reads its source (0x005254C9, 0x005254D3): the original keeps its name after being copied.
    #[test]
    fn copying_a_set_cursor_message_leaves_the_original() {
        let sent = from_values(&[
            Value::String("GUI.SetCursorMessage".into()),
            Value::String("hand2".into()),
        ])
        .unwrap();
        let before = sent.clone();
        let _copy = sent.clone();
        assert_eq!(sent, before);
        assert_eq!(set_cursor_name(&sent).as_deref(), Some("hand2"));
    }

    /// `SetCursorMessage::Clone` 0x00525E60 runs the copy constructor (0x00525EA1) on its new object with itself as the source:
    /// the clone sets the same cursor, an empty name included.
    #[test]
    fn a_cloned_set_cursor_message_carries_the_same_name() {
        let named = from_values(&[
            Value::String("GUI.SetCursorMessage".into()),
            Value::String("hand2".into()),
        ])
        .unwrap();
        assert_eq!(set_cursor_name(&named.clone()).as_deref(), Some("hand2"));
        let empty = from_values(&[Value::String("GUI.SetCursorMessage".into())]).unwrap();
        assert_eq!(set_cursor_name(&empty.clone()).as_deref(), Some(""));
    }

    /// 0x00525E60's clone is made by SetCursorMessage's own copy constructor (0x00525EA1), which stores its vtable: the clone
    /// is a SetCursorMessage, handled as one.
    #[test]
    fn a_cloned_set_cursor_message_is_a_set_cursor_message() {
        let named = from_values(&[
            Value::String("GUI.SetCursorMessage".into()),
            Value::String("hand2".into()),
        ])
        .unwrap();
        let clone = named.clone();
        assert_eq!(find(name_of(&clone)).unwrap().name, "SetCursorMessage");
        assert!(set_cursor_name(&clone).is_some());
    }

    /// 0x00525E60 only hands itself to the copy constructor as the source (0x00525E9E): the cloned message keeps its name.
    #[test]
    fn cloning_a_set_cursor_message_leaves_it_as_it_was() {
        let named = from_values(&[
            Value::String("GUI.SetCursorMessage".into()),
            Value::String("hand2".into()),
        ])
        .unwrap();
        let _clone = named.clone();
        assert_eq!(
            named,
            from_values(&[
                Value::String("GUI.SetCursorMessage".into()),
                Value::String("hand2".into()),
            ])
            .unwrap()
        );
        assert_eq!(set_cursor_name(&named).as_deref(), Some("hand2"));
    }

    /// 0x00525E60 allocates a new object each call (0x00525E86): two clones are equal, and changing one leaves the other and
    /// the original.
    #[test]
    fn each_set_cursor_message_clone_is_its_own() {
        let named = from_values(&[
            Value::String("GUI.SetCursorMessage".into()),
            Value::String("hand2".into()),
        ])
        .unwrap();
        let first = named.clone();
        let mut second = named.clone();
        assert_eq!(first, second);
        second.push('x');
        assert_eq!(set_cursor_name(&second).as_deref(), Some("hand2x"));
        assert_eq!(set_cursor_name(&first).as_deref(), Some("hand2"));
        assert_eq!(set_cursor_name(&named).as_deref(), Some("hand2"));
    }

    /// `SetCursorMessage::CreateDefault` 0x005257C0, the factory the registry makes the class by name with, runs the default
    /// constructor (0x005257FD): a SetCursorMessage made from its name alone carries the empty name, the interface's own cursor.
    #[test]
    fn a_default_made_set_cursor_message_carries_the_empty_name() {
        let made = from_values(&[Value::String("SetCursorMessage".into())]).unwrap();
        assert_eq!(set_cursor_name(&made).as_deref(), Some(""));
        let made = from_values(&[Value::String("GUI.SetCursor".into())]).unwrap();
        assert_eq!(set_cursor_name(&made).as_deref(), Some(""));
    }

    /// 0x005257C0's constructor stores SetCursorMessage's vtable: the default-made message is a SetCursorMessage, handled as one.
    #[test]
    fn a_default_made_set_cursor_message_is_a_set_cursor_message() {
        let made = from_values(&[Value::String("GUI.SetCursorMessage".into())]).unwrap();
        assert_eq!(find(name_of(&made)).unwrap().name, "SetCursorMessage");
        assert!(set_cursor_name(&made).is_some());
    }

    /// 0x005257C0 allocates a fresh message each call (0x005257E3): two made by name are equal, and changing one leaves the other.
    #[test]
    fn each_default_made_set_cursor_message_is_its_own() {
        let first = from_values(&[Value::String("GUI.SetCursorMessage".into())]).unwrap();
        let mut second = from_values(&[Value::String("GUI.SetCursorMessage".into())]).unwrap();
        assert_eq!(first, second);
        second.push_str(" hand2");
        assert_eq!(set_cursor_name(&second).as_deref(), Some("hand2"));
        assert_eq!(set_cursor_name(&first).as_deref(), Some(""));
    }

    /// `SetCursorMessage::GetType` 0x00525E30 returns SetCursorMessage's own class record (0x00525E4D, 0xBF6FA0) for every
    /// SetCursorMessage, whether it was made by default, copied, or sent with a name: never another class's record.
    #[test]
    fn every_set_cursor_message_is_of_the_set_cursor_class() {
        let made = from_values(&[Value::String("GUI.SetCursorMessage".into())]).unwrap();
        let named = from_values(&[
            Value::String("GUI.SetCursorMessage".into()),
            Value::String("hand2".into()),
        ])
        .unwrap();
        let copy = named.clone();
        for message in [&made, &named, &copy] {
            let class = find(name_of(message)).unwrap();
            assert_eq!(class.name, "SetCursorMessage");
            assert_eq!(class.fields, Some(&[Field::Text][..]));
        }
        let other = from_values(&[Value::String("GUI.RunScriptMessage".into())]).unwrap();
        assert_ne!(find(name_of(&other)).unwrap().name, "SetCursorMessage");
    }

    /// 0x00525E30 makes Messages::Message the parent of the class it returns (0x00525E43 stores 0xBF0C2C at +4): a
    /// SetCursorMessage is one of the message classes the GUI files by name, among `GUISystem`'s own.
    #[test]
    fn the_set_cursor_class_is_a_message_class() {
        let made = from_values(&[Value::String("GUI.SetCursorMessage".into())]).unwrap();
        let class = find(name_of(&made)).unwrap();
        assert!(SYSTEM_MESSAGES.iter().any(|m| m.name == class.name));
        assert!(class.name.ends_with("Message"));
    }

    /// `GUISystem::RegisterHandler_SetCursorMessage` 0x00523D50 registers the GUI system's handler (0x00523940, stored at
    /// 0x00523D6F) for the `SetCursorMessage` class (0x00523DBD): that class, named with or without its path or its
    /// `Message`, is the GUI system's to handle, with its cursor name; a message of any other class is not.
    #[test]
    fn register_handler_set_cursor_message_0x00523d50_takes_the_class_and_no_other() {
        assert_eq!(set_cursor_name("GUI.SetCursorMessage hand2").as_deref(), Some("hand2"));
        assert_eq!(set_cursor_name("SetCursorMessage hand2").as_deref(), Some("hand2"));
        assert_eq!(set_cursor_name("GUI.SetCursor hand2").as_deref(), Some("hand2"));
        assert_eq!(
            set_cursor_name("GUI.SetCursorMessage   pickup  ").as_deref(),
            Some("pickup")
        );
        assert_eq!(set_cursor_name("GUI.SetCursorMessage").as_deref(), Some(""));
        assert_eq!(set_cursor_name("GUI.SetCursorMessageX hand2"), None);
        assert_eq!(set_cursor_name("GUI.StartDragging hand2"), None);
        assert_eq!(set_cursor_name("GUI.InvokeCallbackMessage SetCursorMessage"), None);
    }

    /// `GFxValueDataStream::ReadBool` 0x005270F0 copies the payload's first byte: a number sent for a bool field is its bits' low byte.
    #[test]
    fn a_bool_field_takes_the_first_payload_byte_of_a_number() {
        assert_eq!(field_text(Field::Bool, &Value::Number(1.0)), "0");
        assert_eq!(
            field_text(Field::Bool, &Value::Number(f64::from_bits(u64::MAX))),
            u8::MAX.to_string()
        );
        assert_eq!(field_text(Field::Bool, &Value::Bool(true)), "1");
    }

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

    /// `GUI::SetCursorMessage::InitType` 0x00525ED0 files SetCursorMessage's class under `Messages::Message` (0x00525EE3): it is
    /// one of the GUI system's own messages, found by its name with or without its `Message` and its path.
    #[test]
    fn set_cursor_message_is_one_of_the_guis_messages() {
        assert!(SYSTEM_MESSAGES.iter().any(|m| m.name == "SetCursorMessage"));
        for name in ["SetCursorMessage", "SetCursor", "GUI.SetCursorMessage", "GUI.SetCursor"] {
            assert_eq!(find(name).unwrap().name, "SetCursorMessage", "{name}");
        }
    }

    /// `GUI::StartDraggingMessage::CreateDefault` 0x00607EA0 makes the message with its two floats at 0.0 (0x00607EE3-0x00607EEE):
    /// made from its bare name it is still a StartDragging message, its fields the two floats, and values that are not numbers
    /// read as those zeros.
    #[test]
    fn a_start_dragging_message_made_without_values_holds_zeros() {
        let made = from_values(&[Value::String("GUI.StartDraggingMessage".into())]).unwrap();
        assert_eq!(made, "GUI.StartDraggingMessage");
        let class = find(name_of(&made)).unwrap();
        assert_eq!(class.name, "StartDraggingMessage");
        assert_eq!(class.fields, Some(&[Field::Float, Field::Float][..]));
        assert_eq!(
            from_values(&[Value::String("GUI.StartDragging".into()), Value::Other, Value::Other]).as_deref(),
            Some("GUI.StartDragging 0 0")
        );
        assert_eq!(set_cursor_name(&made), None);
    }

    /// `GUI::StopDraggingMessage::CreateDefault` 0x00607F10 makes the message with its one bool false (0x00607F5B): made from its
    /// bare name it is still a StopDragging message, its field the one bool, and a value that is not a bool or number reads as
    /// that 0. Its handler (0x0060F5E0) ends the drag whatever the message holds, and hands the bool on to `StopExternalDrag`.
    #[test]
    fn a_stop_dragging_message_made_without_values_holds_false() {
        let made = from_values(&[Value::String("GUI.StopDraggingMessage".into())]).unwrap();
        assert_eq!(made, "GUI.StopDraggingMessage");
        let class = find(name_of(&made)).unwrap();
        assert_eq!(class.name, "StopDraggingMessage");
        assert_eq!(class.fields, Some(&[Field::Bool][..]));
        assert_eq!(
            from_values(&[Value::String("GUI.StopDragging".into()), Value::Other]).as_deref(),
            Some("GUI.StopDragging 0")
        );
        assert_eq!(set_cursor_name(&made), None);

        let mut drag = crate::gui::views::ExternalDrag::default();
        drag.start((0.0, 0.0));
        drag.stop(false);
        assert!(!drag.active);
        assert!(drag.ending);
        assert!(!drag.beginning);
    }

    /// A StartDragging message's text from the values a movie sends after its name.
    fn start_dragging(values: &[Value]) -> String {
        let mut all = vec![Value::String("GUI.StartDragging".into())];
        all.extend_from_slice(values);
        from_values(&all).unwrap()
    }

    /// `Messages::GFxValueDataStream::ReadFloat` 0x00527260 narrows the value's double (FLD qword, 0x0052726E) to a float by
    /// FSTP dword (0x00527276), rounding to nearest: 0.1 reads as 0.1f32, not the float below it a cut toward zero gives.
    #[test]
    fn read_float_0x00527260_narrows_the_double_to_nearest() {
        let sent = start_dragging(&[Value::Number(0.1), Value::Number(-123.456)]);
        assert_eq!(floats(&sent), (0.1_f32, -123.456_f32));
        let below = f32::from_bits(0.1_f32.to_bits() - 1);
        assert!(f64::from(below) < 0.1 && 0.1 < f64::from(0.1_f32));
        assert_ne!(floats(&sent).0, below);
        let sent = start_dragging(&[Value::Number(2.0 / 3.0), Value::Number(1.0)]);
        assert_eq!(floats(&sent).0, (2.0_f64 / 3.0) as f32);
    }

    /// `Messages::GFxValueDataStream::ReadFloat` 0x00527260: FSTP dword (0x00527276) with the exceptions masked gives an
    /// infinity of the sign for a double past a float's range, and keeps a NaN.
    #[test]
    fn read_float_0x00527260_overflows_to_infinity_and_keeps_nan() {
        let sent = start_dragging(&[Value::Number(1e300), Value::Number(-1e300)]);
        assert_eq!(floats(&sent), (f32::INFINITY, f32::NEG_INFINITY));
        let sent = start_dragging(&[Value::Number(f64::NAN), Value::Number(0.0)]);
        assert!(floats(&sent).0.is_nan());
    }

    /// `Messages::GFxValueDataStream::ReadFloat` 0x00527260 consumes one value a read (0x00527278): the two float fields take
    /// the first value and the second, in order.
    #[test]
    fn read_float_0x00527260_takes_one_value_a_field_in_order() {
        let sent = start_dragging(&[Value::Number(1.5), Value::Number(2.5), Value::Number(9.0)]);
        assert_eq!(sent, "GUI.StartDragging 1.5 2.5");
        assert_eq!(floats(&sent), (1.5, 2.5));
    }

    /// `Messages::GFxValueDataStream::ReadFloat` 0x00527260 past the last value (JNC 0x0052727C) writes nothing: the field
    /// keeps its default and is not sent.
    #[test]
    fn read_float_0x00527260_past_the_last_value_leaves_the_field() {
        assert_eq!(start_dragging(&[Value::Number(1.5)]), "GUI.StartDragging 1.5");
        assert_eq!(start_dragging(&[]), "GUI.StartDragging");
    }

    /// `Messages::GFxValueDataStream::ReadFloat` 0x00527260 reads at the stream's index whatever read before it: in
    /// PrintToConsoleMessage the float follows a string and an int, and takes the third value.
    #[test]
    fn read_float_0x00527260_reads_after_the_other_fields_reads() {
        let sent = from_values(&[
            Value::String("GUI.PrintToConsole".into()),
            Value::String("hi".into()),
            Value::Number(3.9),
            Value::Number(0.1),
        ])
        .unwrap();
        assert_eq!(sent, format!("GUI.PrintToConsole hi 3 {}", 0.1_f32));
    }

    /// A StartDragging message as a movie sends it, and its copy.
    fn start_dragging_and_its_clone(x: f64, y: f64) -> (String, String) {
        let message = from_values(&[
            Value::String("GUI.StartDragging".into()),
            Value::Number(x),
            Value::Number(y),
        ])
        .unwrap();
        let clone = message.clone();
        (message, clone)
    }

    /// The message's two floats, as its fields read them.
    fn floats(message: &str) -> (f32, f32) {
        let mut words = message.split_whitespace().skip(1);
        let mut next = || words.next().unwrap().parse::<f32>().unwrap();
        (next(), next())
    }

    /// `StartDraggingMessage::Clone` 0x0060A0D0: the copy is a StartDraggingMessage (vtable 0xB021F8 set over `Message`'s at
    /// 0x0060A117), a kind of `Message`.
    #[test]
    fn start_dragging_message_clone_is_the_same_class() {
        let (message, clone) = start_dragging_and_its_clone(1.5, 2.0);
        let class = find(name_of(&clone)).unwrap();
        assert_eq!(class.name, "StartDraggingMessage");
        assert!(std::ptr::eq(class, find(name_of(&message)).unwrap()));
        assert!(!std::ptr::eq(class, find("GUI.StopDragging").unwrap()));
    }

    /// `StartDraggingMessage::Clone` 0x0060A0D0: the first float (+4) is copied unchanged (0x0060A11D), a value a float holds
    /// only to its width included.
    #[test]
    fn start_dragging_message_clone_keeps_the_first_float() {
        let (message, clone) = start_dragging_and_its_clone(0.1, 7.0);
        assert_eq!(floats(&clone).0, floats(&message).0);
        assert_eq!(floats(&clone).0, 0.1_f32);
        let (message, clone) = start_dragging_and_its_clone(-123.456, 0.0);
        assert_eq!(floats(&clone).0, floats(&message).0);
        assert_eq!(floats(&clone).0, -123.456_f32);
    }

    /// `StartDraggingMessage::Clone` 0x0060A0D0: the second float (+8) is copied unchanged (0x0060A125), and not swapped with
    /// the first.
    #[test]
    fn start_dragging_message_clone_keeps_the_second_float() {
        let (message, clone) = start_dragging_and_its_clone(7.0, 0.3);
        assert_eq!(floats(&clone).1, floats(&message).1);
        assert_eq!(floats(&clone), (7.0, 0.3_f32));
        let (message, clone) = start_dragging_and_its_clone(0.0, 1e-7);
        assert_eq!(floats(&clone).1, floats(&message).1);
        assert_eq!(floats(&clone), (0.0, 1e-7_f32));
    }

    /// `StartDraggingMessage::InitType` 0x0060A140: the class's parent is `Message` (0x0060A153 stores 0xBF0C2C at
    /// 0x00BFB5A0): one of the GUI's messages, with its two floats.
    #[test]
    fn start_dragging_message_init_type_parent_is_message() {
        let class = find("StartDraggingMessage").unwrap();
        assert_eq!(class.name, "StartDraggingMessage");
        assert_eq!(class.fields, Some(&[Field::Float, Field::Float][..]));
        assert!(GUI_MESSAGES.iter().any(|m| m.name == class.name));
        assert!(!SYSTEM_MESSAGES.iter().any(|m| m.name == class.name));
    }

    /// `StartDraggingMessage::InitType` 0x0060A140: a second run skips the store (0x0060A14B): the class is the same single
    /// entry each time it is looked up.
    #[test]
    fn start_dragging_message_init_type_runs_once() {
        let first = find("GUI.StartDragging").unwrap();
        let second = find("GUI.StartDragging").unwrap();
        assert!(std::ptr::eq(first, second));
        assert_eq!(
            GUI_MESSAGES.iter().filter(|m| m.name == "StartDraggingMessage").count(),
            1
        );
    }

    /// `StartDraggingMessage::GetName` 0x0060A160: the name is the wide string at 0xB0297C, "StartDraggingMessage", the
    /// class's name with its `Message`, not the movie's `GUI.StartDragging`, and not its neighbour's.
    #[test]
    fn start_dragging_message_get_name_is_the_class_name() {
        let class = find("GUI.StartDragging").unwrap();
        assert_eq!(class.name, "StartDraggingMessage");
        assert_ne!(class.name, "GUI.StartDragging");
        assert_ne!(class.name, "StartDragging");
        assert_ne!(class.name, find("GUI.StopDragging").unwrap().name);
    }

    /// `StartDraggingMessage::GetName` 0x0060A160: every call returns the one static at 0xC3359C (0x0060A1B7), built once,
    /// and it names the class back: looking the name up finds the same entry.
    #[test]
    fn start_dragging_message_get_name_is_one_name() {
        let first = find("GUI.StartDragging").unwrap().name;
        let second = find("StartDraggingMessage").unwrap().name;
        assert!(std::ptr::eq(first, second));
        assert!(std::ptr::eq(find(first).unwrap(), find("GUI.StartDragging").unwrap()));
        assert_eq!(GUI_MESSAGES.iter().filter(|m| m.name == first).count(), 1);
    }

    /// `StopDraggingMessage::GetType` 0x0060A1D0: every call returns the one class (0xBFB5A4, 0x0060A1ED), whatever name of
    /// it a movie sends, and not its neighbour `StartDraggingMessage`'s.
    #[test]
    fn stop_dragging_message_get_type() {
        let class = find("GUI.StopDragging").unwrap();
        assert_eq!(class.name, "StopDraggingMessage");
        assert_eq!(class.fields, Some(&[Field::Bool][..]));
        assert!(std::ptr::eq(class, find("StopDraggingMessage").unwrap()));
        assert!(std::ptr::eq(class, find("GUI.StopDraggingMessage").unwrap()));
        assert!(std::ptr::eq(class, find("GUI.StopDragging").unwrap()));
        assert!(!std::ptr::eq(class, find("GUI.StartDragging").unwrap()));
        assert_eq!(
            GUI_MESSAGES.iter().filter(|m| m.name == "StopDraggingMessage").count(),
            1
        );
    }

    /// `StopDraggingMessage::GetType` 0x0060A1D0: the class's parent is `Message` (0x0060A1E3 stores 0xBF0C2C at
    /// 0x00BFB5A8): one of the GUI's messages, not another system's.
    #[test]
    fn stop_dragging_message_get_type_parent_is_message() {
        let class = find("StopDraggingMessage").unwrap();
        assert!(GUI_MESSAGES.iter().any(|m| m.name == class.name));
        assert!(!SYSTEM_MESSAGES.iter().any(|m| m.name == class.name));
    }

    /// `StartDraggingMessage::GetType` 0x0060A0A0: the message is its own class, a kind of `Message`, whatever name of it a
    /// movie sends, and not its neighbour `StopDraggingMessage`.
    #[test]
    fn start_dragging_message_get_type() {
        let class = find("GUI.StartDragging").unwrap();
        assert_eq!(class.name, "StartDraggingMessage");
        assert_eq!(class.fields, Some(&[Field::Float, Field::Float][..]));
        assert!(std::ptr::eq(class, find("StartDraggingMessage").unwrap()));
        assert!(std::ptr::eq(class, find("GUI.StartDraggingMessage").unwrap()));
        assert!(!std::ptr::eq(class, find("GUI.StopDragging").unwrap()));
        assert!(GUI_MESSAGES.iter().any(|m| m.name == class.name));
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
        let s = |t: &str| Value::String(t.into());
        let n = Value::Number;
        // An unsigned is cut toward zero, a bool only from a Boolean.
        assert_eq!(
            from_values(&[s("GUI.GoToLevelUp"), n(12.9), Value::Bool(true)]).as_deref(),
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

    /// `StopDraggingMessage::Clone` (0x0060A200): the copy is a `StopDraggingMessage` (vtable 0xB02218) carrying the
    /// original's one Bool (the byte at +4), whichever it is.
    #[test]
    fn a_stop_dragging_messages_copy_keeps_its_class_and_its_bool() {
        for flag in [true, false] {
            let original = from_values(&[Value::String("GUI.StopDragging".into()), Value::Bool(flag)]).unwrap();
            let copy = original.clone();
            assert_eq!(copy, original);
            assert_eq!(copy, format!("GUI.StopDragging {}", u8::from(flag)));
            let class = find(name_of(&copy)).unwrap();
            assert_eq!(class.name, "StopDraggingMessage");
            assert_eq!(class.fields, Some(&[Field::Bool][..]));
        }
    }

    /// `StopDraggingMessage::InitType` (0x0060A270) makes the class a `Messages::Message` (its parent at 0x00BFB5A8 set to
    /// 0xBF0C2C): it is one of the GUI's own messages, found by its name and read with its fields like the rest.
    #[test]
    fn a_stop_dragging_message_is_one_of_the_guis_messages() {
        assert!(GUI_MESSAGES.iter().any(|m| m.name == "StopDraggingMessage"));
        let class = find("GUI.StopDraggingMessage").unwrap();
        assert_eq!(class.name, "StopDraggingMessage");
        assert!(std::ptr::eq(class, find("StopDragging").unwrap()));
        assert!(!class.bindable);
        assert_eq!(
            from_values(&[Value::String("GUI.StopDragging".into()), Value::Bool(true)]).as_deref(),
            Some("GUI.StopDragging 1")
        );
    }

    /// `StopDraggingMessage::InitType` (0x0060A270) sets the parent only the first time (guard bit 1 of 0x00C335BC): asking for
    /// the class again gives the same class, unchanged.
    #[test]
    fn a_stop_dragging_messages_class_is_the_same_each_time() {
        let first = find("GUI.StopDragging").unwrap();
        let again = find("GUI.StopDragging").unwrap();
        assert!(std::ptr::eq(first, again));
        assert_eq!(again.name, "StopDraggingMessage");
        assert_eq!(again.fields, Some(&[Field::Bool][..]));
    }

    /// `StopDraggingMessage::GetName` (0x0060A290) returns the class's name, "StopDraggingMessage" (the string at 0x00B029A8),
    /// its `Message` kept: the name the class is found by, with or without the suffix and the object's path.
    #[test]
    fn a_stop_dragging_messages_name_is_stop_dragging_message() {
        for asked in [
            "GUI.StopDragging",
            "GUI.StopDraggingMessage",
            "StopDragging",
            "StopDraggingMessage",
        ] {
            assert_eq!(find(asked).unwrap().name, "StopDraggingMessage");
        }
    }

    /// `StopDraggingMessage::GetName` (0x0060A290) builds its name once (guard bit 1 of 0x00C335DC) and returns the same string
    /// (0x00C335C0) on every call after.
    #[test]
    fn a_stop_dragging_messages_name_is_the_same_each_time() {
        let first = find("GUI.StopDragging").unwrap().name;
        let again = find("GUI.StopDragging").unwrap().name;
        assert!(std::ptr::eq(first, again));
        assert_eq!(again, "StopDraggingMessage");
    }

    /// `Messages::FromGFxValues` 0x00524D40 puts `Message` on a name without it (`EnsureMessageSuffix` 0x004D1FC0 at
    /// 0x00524D9E): `GoToItem` makes GoToItemMessage, whose unsigned field reads the value.
    #[test]
    fn from_gfx_values_0x00524d40_puts_message_on_a_bare_name() {
        assert_eq!(find("GUI.GoToItem").unwrap().name, "GoToItemMessage");
        assert_eq!(
            from_values(&[Value::String("GUI.GoToItem".into()), Value::Number(4.9)]).as_deref(),
            Some("GUI.GoToItem 4")
        );
    }

    /// 0x004D1FC0 appends `Message` only when the name's last seven characters differ from it (0x004C0E80): a name with it
    /// makes the same class as the bare name, and one with it twice is no class.
    #[test]
    fn from_gfx_values_0x00524d40_does_not_double_the_suffix() {
        let with = find("GUI.GoToQuestMessage").unwrap();
        assert!(std::ptr::eq(with, find("GUI.GoToQuest").unwrap()));
        assert_eq!(with.name, "GoToQuestMessage");
        assert!(find("GUI.GoToQuestMessageMessage").is_none());
        assert_eq!(
            from_values(&[
                Value::String("GUI.GoToQuestMessage".into()),
                Value::String("q".into()),
                Value::Bool(true)
            ])
            .as_deref(),
            Some("GUI.GoToQuestMessage q 1")
        );
    }

    /// The suffix test (`std::wstring::compare` via 0x004C0E80) and the hash (`Crc32Wide` 0x004CA9A0 over the UTF-16 bytes)
    /// fold no case: a name in another case hashes to no class, so `CreateByHash` returns 0 and the slot +0x14 read is
    /// skipped (JZ 0x00524DEB); the values go on as plain text, none cut to that class's field kinds.
    #[test]
    fn from_gfx_values_0x00524d40_is_case_sensitive() {
        for name in ["GUI.gotoitemmessage", "GUI.GoToItemmessage", "GUI.GOTOITEM", "goToItem"] {
            assert!(find(name).is_none(), "{name}");
        }
        // GoToItemMessage's unsigned field would cut 3.5 to 3; no class reads it.
        assert_eq!(
            from_values(&[Value::String("GUI.gotoitemmessage".into()), Value::Number(3.5)]).as_deref(),
            Some("GUI.gotoitemmessage 3.5")
        );
    }

    /// The class is the one filed under the whole suffixed name's CRC-32 (0x00524DC7, `CreateByHash` 0x004D22B0 at
    /// 0x00524DD2): a prefix of a class's name or a longer name is not that class.
    #[test]
    fn from_gfx_values_0x00524d40_matches_the_whole_name() {
        for name in [
            "GUI.GoToIte",
            "GUI.GoToItemX",
            "GUI.GoToItemMessageX",
            "GUI.XGoToItem",
            "GUI.Message",
            "GUI.",
        ] {
            assert!(find(name).is_none(), "{name}");
        }
        assert_eq!(find("GUI.GoToItem").unwrap().name, "GoToItemMessage");
    }

    /// The made message reads the stream (its slot +0x14 at 0x00524DE9) from index 0 (0x005270D0, 0x0052708E): the first
    /// value fills the first field, the second the second, each read as its field's kind.
    #[test]
    fn from_gfx_values_0x00524d40_reads_the_values_in_order_from_the_first() {
        assert_eq!(
            from_values(&[
                Value::String("GUI.GoToGuiWithFollower".into()),
                Value::String("char".into()),
                Value::Number(2.9),
            ])
            .as_deref(),
            Some("GUI.GoToGuiWithFollower char 2")
        );
        assert_eq!(
            from_values(&[
                Value::String("GUI.PrintToConsole".into()),
                Value::String("hi".into()),
                Value::Number(-1.5),
                Value::Number(0.25),
            ])
            .as_deref(),
            Some("GUI.PrintToConsole hi -1 0.25")
        );
    }

    /// The stream holds exactly the count given (0x00527080 stores it at +8): fields past the last value are left at their
    /// defaults (nothing written), and a message's read stops at its last field, so values past it stay in the stream.
    #[test]
    fn from_gfx_values_0x00524d40_reads_only_the_values_given() {
        assert_eq!(
            from_values(&[Value::String("GUI.ShowContainerGUI".into()), Value::Number(7.0)]).as_deref(),
            Some("GUI.ShowContainerGUI 7")
        );
        assert_eq!(
            from_values(&[Value::String("GUI.ShowContainerGUI".into())]).as_deref(),
            Some("GUI.ShowContainerGUI")
        );
        assert_eq!(
            from_values(&[
                Value::String("GUI.GoToItem".into()),
                Value::Number(1.0),
                Value::Number(2.0),
                Value::String("x".into()),
            ])
            .as_deref(),
            Some("GUI.GoToItem 1")
        );
        assert_eq!(
            from_values(&[Value::String("GUI.HideJournalGUI".into()), Value::Number(5.0)]).as_deref(),
            Some("GUI.HideJournalGUI")
        );
    }

    /// With no class under the name `CreateByHash` returns 0 (0x004D2309) and no message reads the values (JZ 0x00524DEB):
    /// no GUI class is found, and none of its fields' reads is applied.
    #[test]
    fn from_gfx_values_0x00524d40_reads_nothing_without_a_class() {
        assert!(find("GUI.NoSuchThing").is_none());
        assert!(find("GUI.NoSuchThingMessage").is_none());
        assert_eq!(
            from_values(&[
                Value::String("GUI.NoSuchThing".into()),
                Value::Number(2.5),
                Value::Bool(true)
            ])
            .as_deref(),
            Some("GUI.NoSuchThing 2.5 1")
        );
    }

    /// `RegisterText<GUI.InvokeCallbackMessage>` 0x00611960 files the class in the text registry: a message named for it,
    /// with its path or without its `Message`, is that class, and its values are read as its three strings.
    #[test]
    fn register_text_invoke_callback_message_0x00611960_files_the_class() {
        for form in [
            "GUI.InvokeCallbackMessage",
            "InvokeCallbackMessage",
            "GUI.InvokeCallback",
            "A.B.InvokeCallback",
        ] {
            assert_eq!(find(form).map(|m| m.name), Some("InvokeCallbackMessage"), "{form}");
        }
        assert_eq!(
            find("GUI.InvokeCallbackMessage").and_then(|m| m.fields),
            Some(&[Field::Text, Field::Text, Field::Text][..])
        );
        assert_eq!(
            from_values(&[
                Value::String("GUI.InvokeCallbackMessage".into()),
                Value::String("a".into()),
                Value::String("b".into()),
                Value::String("c".into()),
                Value::String("d".into()),
            ])
            .as_deref(),
            Some("GUI.InvokeCallbackMessage a b c")
        );
    }

    /// The key is `Crc32Wide` 0x004CA9A0 of the whole UTF-16 name (0x0061199E), case kept: another case, a prefix or a
    /// longer name is not the class.
    #[test]
    fn register_text_invoke_callback_message_0x00611960_keys_the_whole_name_case_kept() {
        for name in [
            "GUI.invokecallbackmessage",
            "GUI.INVOKECALLBACK",
            "GUI.InvokeCallbackmessage",
            "GUI.InvokeCall",
            "GUI.InvokeCallbackMessageX",
            "GUI.XInvokeCallback",
        ] {
            assert!(find(name).is_none(), "{name}");
        }
    }

    /// The entry's factory is `GUI::InvokeCallbackMessage::Create` 0x0060C380 (0x006119AF, stored at 0x006119DC): the name
    /// makes that class's fields, strings, and no other class's (a number in a string field reads empty, not as its text).
    #[test]
    fn register_text_invoke_callback_message_0x00611960_makes_that_class() {
        assert_eq!(
            from_values(&[
                Value::String("GUI.InvokeCallback".into()),
                Value::Number(2.5),
                Value::Bool(true),
                Value::String("x".into()),
            ])
            .as_deref(),
            Some("GUI.InvokeCallback   x")
        );
    }

    /// The entry keeps the name it was filed under (0x004C2510, assigned at 0x004C2AB0): the class found gives back
    /// `InvokeCallbackMessage`.
    #[test]
    fn register_text_invoke_callback_message_0x00611960_keeps_the_name() {
        assert_eq!(find("GUI.InvokeCallback").unwrap().name, "InvokeCallbackMessage");
        assert_eq!(GUI_MESSAGES[0].name, "InvokeCallbackMessage");
    }

    /// The entry is written into the one slot `operator[]` 0x00488AC0 gives for the key: the name is filed once, and every
    /// form of it is the same class.
    #[test]
    fn register_text_invoke_callback_message_0x00611960_files_one_slot() {
        let filed = GUI_MESSAGES
            .iter()
            .chain(&SYSTEM_MESSAGES)
            .filter(|m| m.name == "InvokeCallbackMessage")
            .count();
        assert_eq!(filed, 1);
        let a = find("GUI.InvokeCallbackMessage").unwrap();
        assert!(std::ptr::eq(a, find("InvokeCallback").unwrap()));
    }

    /// `RegisterText<GUI.ForceInventoryRefreshMessage>` 0x00613760 files the class in the text registry: a message named
    /// for it, with its path or without its `Message`, is that class.
    #[test]
    fn register_text_force_inventory_refresh_message_0x00613760_files_the_class() {
        for form in [
            "GUI.ForceInventoryRefreshMessage",
            "ForceInventoryRefreshMessage",
            "GUI.ForceInventoryRefresh",
            "A.B.ForceInventoryRefresh",
        ] {
            assert_eq!(
                find(form).map(|m| m.name),
                Some("ForceInventoryRefreshMessage"),
                "{form}"
            );
        }
    }

    /// The key is `Crc32Wide` 0x004CA9A0 of the whole UTF-16 name (0x0061379E), case kept: another case, a prefix or a
    /// longer name is not the class.
    #[test]
    fn register_text_force_inventory_refresh_message_0x00613760_keys_the_whole_name_case_kept() {
        for name in [
            "GUI.forceinventoryrefreshmessage",
            "GUI.FORCEINVENTORYREFRESH",
            "GUI.ForceInventoryRefreshmessage",
            "GUI.ForceInventory",
            "GUI.ForceInventoryRefreshMessageX",
            "GUI.XForceInventoryRefresh",
        ] {
            assert!(find(name).is_none(), "{name}");
        }
    }

    /// The entry's factory is `GUI::ForceInventoryRefreshMessage::CreateDefault` 0x00607FF0 (0x006137AF), a bare 4-byte
    /// `Message`: the class has no fields, and its name reads none of a movie's values.
    #[test]
    fn register_text_force_inventory_refresh_message_0x00613760_makes_a_class_without_fields() {
        assert_eq!(find("GUI.ForceInventoryRefresh").and_then(|m| m.fields), Some(&[][..]));
        assert_eq!(
            from_values(&[
                Value::String("GUI.ForceInventoryRefreshMessage".into()),
                Value::String("a".into()),
                Value::Number(2.0),
                Value::Bool(true),
            ])
            .as_deref(),
            Some("GUI.ForceInventoryRefreshMessage")
        );
    }

    /// The entry keeps the name it was filed under (0x004C2510, assigned at 0x004C2AB0): the class found gives back
    /// `ForceInventoryRefreshMessage`.
    #[test]
    fn register_text_force_inventory_refresh_message_0x00613760_keeps_the_name() {
        assert_eq!(
            find("ForceInventoryRefresh").unwrap().name,
            "ForceInventoryRefreshMessage"
        );
    }

    /// The entry is written into the one slot `operator[]` 0x00488AC0 gives for the key: the name is filed once, and every
    /// form of it is the same class.
    #[test]
    fn register_text_force_inventory_refresh_message_0x00613760_files_one_slot() {
        let filed = GUI_MESSAGES
            .iter()
            .chain(&SYSTEM_MESSAGES)
            .filter(|m| m.name == "ForceInventoryRefreshMessage")
            .count();
        assert_eq!(filed, 1);
        let a = find("GUI.ForceInventoryRefreshMessage").unwrap();
        assert!(std::ptr::eq(a, find("ForceInventoryRefresh").unwrap()));
    }

    /// It files nothing in the binding registry (no `RegisterBindingText` 0x00611A20): a key binding may not make it.
    #[test]
    fn register_text_force_inventory_refresh_message_0x00613760_is_not_bindable() {
        assert!(!find("GUI.ForceInventoryRefreshMessage").unwrap().bindable);
        assert!(!bindable("GUI.ForceInventoryRefreshMessage"));
        assert!(!bindable("GUI.ForceInventoryRefresh 1"));
    }

    /// `GuiExternal::SendMessage` (0x0051C800) builds nothing for a call with no values (the count tested at 0x0051C829).
    #[test]
    fn send_message_0x0051c800_sends_nothing_without_values() {
        assert_eq!(from_values(&[]), None);
    }

    /// `GuiExternal::SendMessage` (0x0051C800) builds nothing unless the first value is a string (type 4, 0x0051C82F): a
    /// number, a bool, undefined or null in its place sends nothing, even when a string follows.
    #[test]
    fn send_message_0x0051c800_sends_nothing_unless_the_first_value_is_a_string() {
        for first in [Value::Number(3.0), Value::Bool(true), Value::Other] {
            assert_eq!(from_values(std::slice::from_ref(&first)), None);
            assert_eq!(from_values(&[first, Value::String("GUI.GoToItem".into())]), None);
        }
    }

    /// With a string first, `GuiExternal::SendMessage` (0x0051C800) hands all the values to `BuildSendMessage` (0x0051C83B)
    /// and sends what it builds (0x0051C85D): the message the text route names, its fields read from the values after.
    #[test]
    fn send_message_0x0051c800_sends_the_named_message_with_the_values_after() {
        assert_eq!(
            from_values(&[Value::String("GUI.GoToItem".into()), Value::Number(3.0)]).as_deref(),
            Some("GUI.GoToItem 3")
        );
        assert_eq!(
            from_values(&[
                Value::String("GUI.SetCursorMessage".into()),
                Value::String("Hand2".into())
            ])
            .as_deref(),
            Some("GUI.SetCursorMessage Hand2")
        );
    }

    /// `GuiExternal::SendMessage` (0x0051C800) tests only the first value's type: the values after it may be of any kind,
    /// and each is read by its field as `BuildSendMessage` (0x00524E30) has it.
    #[test]
    fn send_message_0x0051c800_tests_only_the_first_values_type() {
        let sent = from_values(&[Value::String("GUI.GoToItem".into()), Value::Other]).unwrap();
        assert_eq!(sent, "GUI.GoToItem 0");
        let sent = from_values(&[Value::String("GUI.SetCursorMessage".into()), Value::Number(3.0)]).unwrap();
        assert_eq!(set_cursor_name(&sent).as_deref(), Some(""));
    }

    /// `GuiExternal::BuildSendMessage` 0x00524E30 builds nothing without values (the count tested at 0x00524E7E, jump to
    /// 0x00524F89, where both halves of the result are set to 0).
    #[test]
    fn build_send_message_0x00524e30_builds_nothing_without_values() {
        assert_eq!(from_values(&[]), None);
    }

    /// 0x00524E30 names the message by the text after the last '.' (the last dot found at 0x00524EAA, substr from it + 1 at
    /// 0x00524ED8): earlier dots stay in the path, and a class's name before the last dot is not the name.
    #[test]
    fn build_send_message_0x00524e30_names_the_message_after_the_last_dot() {
        assert_eq!(find("A.B.GoToItem").unwrap().name, "GoToItemMessage");
        assert_eq!(
            from_values(&[Value::String("A.B.GoToItem".into()), Value::Number(4.5)]).as_deref(),
            Some("A.B.GoToItem 4")
        );
        assert!(find("GUI.GoToItem.X").is_none());
        assert!(find("GoToItem.").is_none());
    }

    /// 0x00524E30 with no dot in the text: the not-found position plus 1 wraps to 0 (0x00524EC3), so the whole text is the
    /// name.
    #[test]
    fn build_send_message_0x00524e30_takes_a_text_without_a_dot_as_the_name() {
        assert_eq!(find("GoToItem").unwrap().name, "GoToItemMessage");
        assert_eq!(
            from_values(&[Value::String("GoToItem".into()), Value::Number(2.5)]).as_deref(),
            Some("GoToItem 2")
        );
    }

    /// 0x00524E30 hands `FromGFxValues` the values after the first, count - 1 of them (0x00524F11, 0x00524F15): the fields
    /// read them in order from the second value, and the first value (the name) fills no field.
    #[test]
    fn build_send_message_0x00524e30_reads_the_values_after_the_name() {
        assert_eq!(
            from_values(&[
                Value::String("GUI.GoToQuest".into()),
                Value::String("q".into()),
                Value::Bool(true)
            ])
            .as_deref(),
            Some("GUI.GoToQuest q 1")
        );
        // The name alone: GoToCodexMessage's string field is not filled with it.
        assert_eq!(
            from_values(&[Value::String("GUI.GoToCodex".into())]).as_deref(),
            Some("GUI.GoToCodex")
        );
    }

    /// Only the first value is split at its dots (0x00524E8B): a later value with a dot is a field's value as it is, and
    /// does not rename the message.
    #[test]
    fn build_send_message_0x00524e30_splits_only_the_first_value() {
        assert_eq!(
            from_values(&[
                Value::String("GUI.GoToCodex".into()),
                Value::String("a.SetCursor".into())
            ])
            .as_deref(),
            Some("GUI.GoToCodex a.SetCursor")
        );
    }

    /// 0x00524E30 returns the message it made (out + 4, 0x00524F30), and the caller sends it (0x0051C85D): the text carries
    /// the name it was called with, then its fields, and is a message of that class.
    #[test]
    fn build_send_message_0x00524e30_gives_the_message_it_made() {
        let sent = from_values(&[
            Value::String("GUI.SetCursorMessage".into()),
            Value::String("hand2".into()),
        ])
        .unwrap();
        assert_eq!(sent, "GUI.SetCursorMessage hand2");
        assert_eq!(find(name_of(&sent)).unwrap().name, "SetCursorMessage");
        assert_eq!(set_cursor_name(&sent).as_deref(), Some("hand2"));
    }

    fn stop_dragging(values: &[Value]) -> String {
        let mut all = vec![Value::String("GUI.StopDragging".into())];
        all.extend_from_slice(values);
        from_values(&all).unwrap()
    }

    /// `Messages::GFxValueDataStream::ReadBool` 0x005270F0 gives a Boolean's own byte (0x005270FE, 0x00527106): true reads 1,
    /// false 0.
    #[test]
    fn read_bool_0x005270f0_reads_a_booleans_byte() {
        assert_eq!(stop_dragging(&[Value::Bool(true)]), "GUI.StopDragging 1");
        assert_eq!(stop_dragging(&[Value::Bool(false)]), "GUI.StopDragging 0");
    }

    /// 0x005270F0 tests no type: a number gives its payload's first byte (+8, 0x005270FE), the low byte of the double's bits,
    /// not its truth.
    #[test]
    fn read_bool_0x005270f0_takes_a_numbers_low_byte() {
        // 1.0 is 0x3FF0000000000000: its low byte is 0.
        assert_eq!(stop_dragging(&[Value::Number(1.0)]), "GUI.StopDragging 0");
        assert_eq!(stop_dragging(&[Value::Number(f64::from_bits(1))]), "GUI.StopDragging 1");
        assert_eq!(
            stop_dragging(&[Value::Number(f64::from_bits(0x1FF))]),
            "GUI.StopDragging 255"
        );
        assert_eq!(stop_dragging(&[Value::Number(0.0)]), "GUI.StopDragging 0");
    }

    /// 0x005270F0 consumes one value a read (0x00527108): two bool fields with an unsigned between take the first, second and
    /// third values in order, and a value past them is read by none.
    #[test]
    fn read_bool_0x005270f0_takes_one_value_a_field_in_order() {
        let sent = from_values(&[
            Value::String("GUI.ShowInventoryGUI".into()),
            Value::Bool(false),
            Value::Number(5.0),
            Value::Bool(true),
            Value::Bool(false),
        ])
        .unwrap();
        assert_eq!(sent, "GUI.ShowInventoryGUI 0 5 1");
        let sent = from_values(&[
            Value::String("GUI.ShowContainerGUI".into()),
            Value::Number(3.0),
            Value::Bool(true),
        ])
        .unwrap();
        assert_eq!(sent, "GUI.ShowContainerGUI 3 1");
    }

    /// 0x005270F0 past the last value (JNC 0x005270F6) writes nothing and moves nothing: the field keeps its default and the
    /// text carries no value for it.
    #[test]
    fn read_bool_0x005270f0_past_the_last_value_leaves_the_field() {
        assert_eq!(stop_dragging(&[]), "GUI.StopDragging");
        let sent = from_values(&[Value::String("GUI.ShowInventoryGUI".into()), Value::Bool(true)]).unwrap();
        assert_eq!(sent, "GUI.ShowInventoryGUI 1");
    }

    fn invoke_callback(values: &[Value]) -> String {
        let mut all = vec![Value::String("GUI.InvokeCallback".into())];
        all.extend_from_slice(values);
        from_values(&all).unwrap()
    }

    /// `Messages::GFxValueDataStream::ReadWString` 0x005270A0, with a value left (0x005270A6), assigns the value's string
    /// (payload +8, 0x005270B1-0x005270BA) to the field.
    #[test]
    fn read_wstring_0x005270a0_reads_a_values_string() {
        assert_eq!(
            invoke_callback(&[Value::String("menu".into())]),
            "GUI.InvokeCallback menu"
        );
        let sent = from_values(&[
            Value::String("GUI.GoToQuest".into()),
            Value::String("q1".into()),
            Value::Bool(true),
        ])
        .unwrap();
        assert_eq!(sent, "GUI.GoToQuest q1 1");
    }

    /// 0x005270A0 uses up one value a read (0x005270BF): three string fields take the first, second and third values in
    /// order, and a value past them is read by none.
    #[test]
    fn read_wstring_0x005270a0_takes_one_value_a_field_in_order() {
        let sent = invoke_callback(&[
            Value::String("a".into()),
            Value::String("b".into()),
            Value::String("c".into()),
            Value::String("d".into()),
        ]);
        assert_eq!(sent, "GUI.InvokeCallback a b c");
        // A string field then an unsigned: the unsigned reads the value after the string's.
        let sent = from_values(&[
            Value::String("GUI.GoToGuiWithFollower".into()),
            Value::String("inv".into()),
            Value::Number(2.0),
        ])
        .unwrap();
        assert_eq!(sent, "GUI.GoToGuiWithFollower inv 2");
    }

    /// 0x005270A0 past the last value (JNC 0x005270C3) writes nothing and moves nothing: the field and those after it keep
    /// their defaults and the text carries no value for them.
    #[test]
    fn read_wstring_0x005270a0_past_the_last_value_leaves_the_field() {
        assert_eq!(invoke_callback(&[]), "GUI.InvokeCallback");
        assert_eq!(invoke_callback(&[Value::String("a".into())]), "GUI.InvokeCallback a");
        assert_eq!(
            invoke_callback(&[Value::String("a".into()), Value::String("b".into())]),
            "GUI.InvokeCallback a b"
        );
    }

    /// `Messages::GetBindingTextRegistry` 0x00613A30 returns the one static registry (0x00C337FC, 0x00613A8D): what the GUI
    /// files in it is what the binding lookup (`FromBindingText` 0x007957D0) finds, by any form of the name.
    #[test]
    fn get_binding_text_registry_0x00613a30_is_one_registry() {
        // `GUI_MESSAGES` is a const (each use a fresh copy): the one entry is the one `find` gives.
        let filed = find("InvokeCallbackMessage").unwrap();
        assert_eq!(filed.name, GUI_MESSAGES[0].name);
        assert_eq!(filed.name, "InvokeCallbackMessage");
        assert!(filed.bindable);
        for form in [
            "GUI.InvokeCallbackMessage a b c",
            "InvokeCallback x",
            "GUI.InvokeCallback",
        ] {
            assert!(std::ptr::eq(find(name_of(form)).unwrap(), filed), "{form}");
            assert!(bindable(form), "{form}");
        }
    }

    /// 0x00613A30 builds the registry empty (0x00613A7B), apart from the text registry: of the GUI's classes only the one
    /// `RegisterBindingText` files, InvokeCallbackMessage, is in it; every other is in the text registry only.
    #[test]
    fn get_binding_text_registry_0x00613a30_holds_only_what_was_filed() {
        let bound: Vec<&str> = GUI_MESSAGES
            .iter()
            .chain(&SYSTEM_MESSAGES)
            .filter(|m| m.bindable)
            .map(|m| m.name)
            .collect();
        assert_eq!(bound, ["InvokeCallbackMessage"]);
        for m in GUI_MESSAGES.iter().chain(&SYSTEM_MESSAGES).filter(|m| !m.bindable) {
            assert!(find(m.name).is_some(), "{}", m.name);
            assert!(!bindable(&format!("GUI.{} 1", m.name)), "{}", m.name);
        }
    }

    /// 0x00613A30 builds the registry once (the guard at 0x00613A56): asking again leaves what was filed.
    #[test]
    fn get_binding_text_registry_0x00613a30_is_built_once() {
        for _ in 0..3 {
            assert!(bindable("GUI.InvokeCallbackMessage a b c"));
            assert!(!bindable("GUI.GoToItem 3"));
        }
    }
}
