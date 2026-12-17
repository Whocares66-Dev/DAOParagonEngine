use super::*;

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
        ("SetCursorMessage hand2", None),
        ("GUI.SetCursor hand2", Some("hand2")),
        ("SetCursor standard", None),
        ("NoSuchReceiver.SetCursorMessage hand2", None),
        ("GUI.SelectedChar.SetCursorMessage hand2", None),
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
        None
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
