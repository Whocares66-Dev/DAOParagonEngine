use crate::ui::gui::scene_host::quit_asked;

use super::*;

/// `GuiExternal::SendMessage` 0x0051C800 sends the message it builds inside the call (`Messages::Send` 0x004D20C0
/// at 0x0051C85D, before the RET): the send has run, once, with the message's text, when the call answers.
#[test]
fn gui_external_send_message_0x0051c800_sends_the_built_message_once_before_it_returns() {
    let mut sent = Vec::new();
    let args = [
        ExternalValue::String("GUI.GoToCodex".into()),
        ExternalValue::String("a".into()),
    ];
    gui_external_send_message(&args, |m| sent.push(m.to_owned()));
    assert_eq!(sent, ["GUI.GoToCodex a"]);
}

/// With no message built (no values, 0x0051C829; a first value not a string, 0x0051C832) `Messages::Send` is not
/// called (the JZs at 0x0051C855 and 0x0051C859).
#[test]
fn gui_external_send_message_0x0051c800_sends_nothing_where_no_message_is_built() {
    let mut sent = 0;
    gui_external_send_message(&[], |_| sent += 1);
    gui_external_send_message(&[ExternalValue::Number(1.0)], |_| sent += 1);
    gui_external_send_message(
        &[ExternalValue::Bool(true), ExternalValue::String("GUI.GoToCodex".into())],
        |_| sent += 1,
    );
    assert_eq!(sent, 0);
}

/// `GuiExternal::SendMessage` 0x0051C800 is void (nothing answered up to the RET at 0x0051C88D), whether it sends
/// or not.
#[test]
fn gui_external_send_message_0x0051c800_answers_nothing() {
    let answer = gui_external_send_message(&[ExternalValue::String("GUI.GoToCodex".into())], |_| {});
    assert!(matches!(answer, ExternalValue::Undefined));
    let answer = gui_external_send_message(&[], |_| {});
    assert!(matches!(answer, ExternalValue::Undefined));
    let answer = gui_external_send_message(&[ExternalValue::Number(1.0)], |_| {});
    assert!(matches!(answer, ExternalValue::Undefined));
}

/// The app with the frame's quit check alone, over `tree`.
fn quit_app(tree: &SharedTree) -> App {
    let mut app = App::new();
    app.add_message::<AppExit>()
        .insert_resource(tree.clone())
        .add_systems(Update, quit_asked);
    app
}

/// `GuiFSCommand::QuitGame` 0x0051BB50 → `EclipseGame::Shutdown` 0x004031F0: the command asks the game to exit
/// (`RequestExit` 0x00401BD0 at 0x00403207), and the frame's check sends a successful exit, `s_exitCode`'s 0.
#[test]
fn quit_game_0x0051bb50_asks_the_application_to_exit_successfully() {
    let tree = SharedTree::default();
    gui_fs_command_quit_game(&mut tree.lock());
    assert!(tree.lock().quit);
    let mut app = quit_app(&tree);
    app.update();
    assert_eq!(app.should_exit(), Some(AppExit::Success));
}

/// Without QuitGame no exit is asked for: the frame's check leaves the game running.
#[test]
fn quit_game_0x0051bb50_no_exit_without_the_command() {
    let tree = SharedTree::default();
    let mut app = quit_app(&tree);
    app.update();
    assert_eq!(app.should_exit(), None);
}

/// QuitGame takes nothing from the rest of the tree: what the movies wrote stays as it was when the exit is asked
/// for (0x0051BB50 reads no argument and calls only Shutdown).
#[test]
fn quit_game_0x0051bb50_touches_nothing_else() {
    let mut t = Tree::default();
    t.written.insert("GUI.X".into(), "1".into());
    t.front_end = 2;
    gui_fs_command_quit_game(&mut t);
    assert!(t.quit);
    assert_eq!(t.written.get("GUI.X").map(String::as_str), Some("1"));
    assert_eq!(t.front_end, 2);
}

/// `GuiFSCommand::SetCursor` 0x0051C420 stores the whole argument as the movie's cursor (+0xE4): its case, spaces
/// and ".cur" kept, nothing trimmed.
#[test]
fn gui_fs_command_set_cursor_0x0051c420_keeps_the_argument_as_given() {
    let mut tree = Tree::default();
    for name in ["Hand", " ibeam ", "hand2.CUR", "a b"] {
        gui_fs_command_set_cursor(&mut tree, "quickbar", name);
        assert_eq!(tree.cursors["quickbar"], name);
    }
}

/// 0x0051C420 assigns (0x0051C474): each call replaces the last, and the empty argument leaves the cursor empty,
/// not "standard".
#[test]
fn gui_fs_command_set_cursor_0x0051c420_replaces_the_last_and_keeps_an_empty_one() {
    let mut tree = Tree::default();
    gui_fs_command_set_cursor(&mut tree, "quickbar", "Hand");
    gui_fs_command_set_cursor(&mut tree, "quickbar", "ibeam");
    assert_eq!(tree.cursors["quickbar"], "ibeam");
    gui_fs_command_set_cursor(&mut tree, "quickbar", "");
    assert_eq!(tree.cursors["quickbar"], "");
    assert_eq!(tree.cursors.len(), 1);
}

/// 0x0051C420 writes the calling movie's cursor alone (ESI the movie, 0x0051C453).
#[test]
fn gui_fs_command_set_cursor_0x0051c420_writes_only_the_calling_movies_cursor() {
    let mut tree = Tree::default();
    gui_fs_command_set_cursor(&mut tree, "quickbar", "Hand");
    gui_fs_command_set_cursor(&mut tree, "inventory", "ibeam");
    assert_eq!(tree.cursors["quickbar"], "Hand");
    assert_eq!(tree.cursors["inventory"], "ibeam");
}

/// 0x0051C420 writes nothing but the movie's cursor and answers nothing: no value, invoke or message follows.
#[test]
fn gui_fs_command_set_cursor_0x0051c420_touches_nothing_else() {
    let mut tree = Tree::default();
    let () = gui_fs_command_set_cursor(&mut tree, "quickbar", "Hand");
    assert!(tree.written.is_empty());
    assert!(tree.invokes.is_empty());
    assert_eq!(tree.cursors.len(), 1);
}

/// The movie's cursor as 0x0051C420 left it is what `ScaleformManager::Update` (0x00516760) makes the interface's
/// default from: an empty one stays empty there, and so reaches `GUISystem::SetCursor` (0x00523960) as the empty
/// name.
#[test]
fn gui_fs_command_set_cursor_0x0051c420_reaches_the_interfaces_cursor_as_it_is() {
    use paragon_core::input::cursor::interface_default;
    use paragon_core::input::cursor::{STANDARD, set_cursor};
    let mut tree = Tree::default();
    gui_fs_command_set_cursor(&mut tree, "quickbar", "Hand");
    let asked = Some(tree.cursors["quickbar"].clone());
    assert_eq!(interface_default(true, None, asked, false, STANDARD.to_owned()), "Hand");
    gui_fs_command_set_cursor(&mut tree, "quickbar", "");
    let asked = Some(tree.cursors["quickbar"].clone());
    let interface = interface_default(true, None, asked, false, STANDARD.to_owned());
    assert_eq!(set_cursor("", &interface), "");
}

#[test]
fn gui_external_get_main_module_name_0x0051ef50_returns_origins_and_awakening_titles() {
    use paragon_core::app::add_ins::AddInRecord;
    use paragon_formats::{talk_tables, tlk};

    let dir = std::env::temp_dir().join(format!("paragon-hook-mainmod-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let install = Arc::new(paragon_assets::Index::build(&dir, None, None).unwrap());
    let table = tlk::Table::parse(tlk::encode(&[(0x63788, Some("Dragon Age: Origins"))])).unwrap();
    let mut tables = talk_tables::TalkTables::new();
    tables.push(talk_tables::Entry {
        name: "core_en-us.tlk".into(),
        file: "core_en-us.tlk".into(),
        female: false,
        table: Arc::new(table),
    });
    let talks = Talks::from_tables(tables);
    let tree = SharedTree::default();
    tree.lock().content.refresh_offline(
        &[AddInRecord {
            uid: "DAO_PRC_EP_1".into(),
            title: "Dragon Age: Awakening".into(),
            kind: 2,
            enabled: true,
            authorized: true,
            ..AddInRecord::default()
        }],
        &[],
    );
    let hook = Hook {
        install,
        talks,
        tree: tree.clone(),
        calls: Arc::default(),
        messages: Arc::default(),
        sounds: crate::audio::gamesound::InterfaceSounds::default(),
        contexts: crate::input::contexts::ContextCommands::default(),
        movie: "newgame".into(),
        tags: Vec::new(),
        lend: Lend::default(),
        time_scale: Arc::new(Mutex::new(1.0)),
        advanced: 0,
        advances: Arc::default(),
        scaleform: None,
    };

    assert!(matches!(
        hook.handle_external("GetMainModuleName", &[ExternalValue::Number(0.0)]),
        ExternalValue::String(ref s) if s == "Dragon Age: Origins"
    ));
    assert!(matches!(
        hook.handle_external("GetMainModuleName", &[ExternalValue::Number(1.0)]),
        ExternalValue::String(ref s) if s == "Dragon Age: Awakening"
    ));
    assert!(matches!(
        hook.handle_external("GetMainModuleName", &[ExternalValue::Number(2.0)]),
        ExternalValue::String(ref s) if s.is_empty()
    ));

    // Disabling Awakening makes GetMainModuleName(1) return "".
    tree.lock().content.set_add_in_enabled(0, false);
    assert!(matches!(
        hook.handle_external("GetMainModuleName", &[ExternalValue::Number(1.0)]),
        ExternalValue::String(ref s) if s.is_empty()
    ));

    let _ = std::fs::remove_dir_all(&dir);
}
