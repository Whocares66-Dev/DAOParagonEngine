use crate::ui::gui::scene_host::quit_asked;
use crate::ui::gui::{MovieCache, Shared, movies};
use paragon_gui::player::{Device, Gui};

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
    use paragon_formats::addins::AddInRecord;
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

use crate::scripting::rules;
use crate::ui::gui::lend::Lending;
use paragon_core::ai::tactics::party_tactics::PartyTactics;
use paragon_core::gui::full_screen::Screen;

fn party_movie() -> (App, Hook, u32, u32) {
    use crate::ui::gui::tree_refresh::{refresh_tree, selection_changed};
    use paragon_core::game::party::{membership, selection};
    use paragon_core::world::state::object::ObjectType;
    let mut w = paragon_core::world::World::default();
    let hero = w.hero();
    let area = w.place(hero).unwrap().area;
    let follower = w.add(ObjectType::Creature, "f", "f", area, paragon_core::math::Vec3::ZERO);
    membership::set_follower_state(&mut w, hero, membership::ACTIVE);
    membership::set_follower_state(&mut w, follower, membership::AVAILABLE);
    selection::set_selection(&mut w, hero, false);
    PartyTactics::ensure(&mut w, follower).unwrap().set_row_count(1);
    for id in [hero, follower] {
        PartyTactics::ensure(&mut w, id).unwrap().set_party_ai(true);
        w.interface_mut().quickbars.entry(id).or_default();
        w.interface_mut().auto_level_up.insert(id, 0);
    }
    let empty = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("test-empty-install");
    let hook = Hook {
        install: Arc::new(paragon_assets::Index::build(&empty, None, None).unwrap()),
        talks: Talks::default(),
        tree: SharedTree::default(),
        calls: Arc::default(),
        messages: Arc::default(),
        sounds: Default::default(),
        contexts: Default::default(),
        movie: "characterrecord".into(),
        tags: Vec::new(),
        lend: Lend::default(),
        time_scale: Arc::new(Mutex::new(1.0)),
        advances: Arc::default(),
        scaleform: None,
    };
    let mut app = App::new();
    rules::rules_into(app.world_mut(), w);
    app.insert_resource(hook.tree.clone())
        .insert_resource(crate::world::level::Install(hook.install.clone()))
        .insert_resource(hook.talks.clone())
        .init_resource::<crate::scripting::ScriptCache>()
        .init_resource::<crate::ui::saves::SaveJob>()
        .init_resource::<crate::ui::gui::chargen_messages::CharGenState>()
        .init_resource::<crate::ui::portrait::PortraitNames>()
        .init_resource::<crate::conversation::dialogue::open_conversation::Dialogue>()
        .init_resource::<crate::conversation::dialogue::open_conversation::RepliesHeld>()
        .init_resource::<crate::conversation::cutscene::Cutscenes>()
        .init_resource::<crate::ui::loadscreen::LoadScreen>()
        .init_resource::<Time>()
        .add_systems(Update, (selection_changed, refresh_tree.map(drop)).chain());
    app.update();
    (app, hook, hero, follower)
}

#[test]
fn only_the_loot_panels_close_message_marks_an_empty_bag_noninteractive() {
    use crate::ui::scenes::{SceneChange, hooks};
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::world::state::object::ObjectType;

    for explicit_close in [false, true] {
        let (mut app, mut hook, hero, _) = party_movie();
        hook.movie = Screen::Inventory.movie().into();
        app.add_message::<SceneChange>();
        let world = app.world_mut();
        let w = rules::rules_mut(world);
        let area = w.place(hero).unwrap().area;
        let bag = w.add(ObjectType::Placeable, "bag", "", area, default());
        w.placeable_mut(bag).unwrap().container.cannot_add_items = true;
        w.standing_mut(bag).unwrap().interaction.interactive = true;
        w.interface_mut().open_container = Some(bag);
        hook.tree.lock().full_screens.show_and_push(Screen::Inventory);
        world.run_system_once(hooks).unwrap();
        let lend = hook.lend.clone();
        let mut spare = None;
        {
            let _loan = Lending::new(&lend, world, &mut spare);
            if explicit_close {
                hook.fscommand("SendMessage", "Container.InventoryClosedMessage");
                assert!(hook.tree.lock().up(Screen::Inventory));
            }
            hook.fscommand("SendMessage", "GUI.HideFullScreenGUI");
            assert!(!hook.tree.lock().up(Screen::Inventory));
        }
        world.run_system_once(hooks).unwrap();
        let w = rules::rules(world);
        assert_eq!(w.interface().open_container, None);
        assert_eq!(w.standing(bag).unwrap().interaction.interactive, !explicit_close);
    }
}

/// GUIChanters uses the generic scene close. Chanters.FinishScene sends the journal's
/// ClearChanterBoardMessage (0x006F3BC0) through the movie's SendMessage fscommand.
#[test]
fn chanters_close_releases_only_the_view_until_finish_scene_sends_clear() {
    use crate::ui::scenes::{SceneChange, hooks};
    use bevy::ecs::system::RunSystemOnce;

    let (mut app, mut hook, _, _) = party_movie();
    hook.movie = Screen::Chanters.movie().into();
    app.add_message::<SceneChange>();
    let world = app.world_mut();
    *rules::rules_mut(world).chanter_board_mut() = Some(Default::default());
    hook.tree.lock().full_screens.show_and_push(Screen::Chanters);
    world.run_system_once(hooks).unwrap();
    assert!(hook.tree.lock().chanters.is_some());

    hook.tree.lock().full_screens.pop();
    world.run_system_once(hooks).unwrap();
    assert!(hook.tree.lock().chanters.is_none());
    assert!(rules::rules(world).chanter_board().is_some());
    assert_eq!(hook.tree.lock().full_screens.take_closed(), [Screen::Chanters]);

    let lend = hook.lend.clone();
    let mut spare = None;
    {
        let _loan = Lending::new(&lend, world, &mut spare);
        hook.fscommand("SendMessage", "Journal.ClearChanterBoard");
        assert!(lend.with(|lent| lent.world.chanter_board().is_none()).unwrap());
    }
    assert!(hook.messages.lock().unwrap().is_empty());
    assert!(rules::rules(world).chanter_board().is_none());
}

/// `CCParty::OnSelectionChanged` (0x00637220) ends with `SetSelectedChar(GetControlledCreatureId())` (0x0063743A)
/// inside the message that changed the selection, so the screens' creature is the controlled one before the movie's
/// next message: the portraits' select-all (0x00636E40) drops the follower the arrows had picked, and the next arrow
/// (`SelectAdjacentCharacter` 0x0060EE60) steps on from the controlled hero to the first follower, who stays the
/// screens' creature through the frames after. The reset ran a frame late: the arrow stepped from the dropped follower,
/// and the late reset then threw its pick away.
#[test]
fn a_selection_change_resets_the_screens_creature_before_the_next_message() {
    use paragon_core::game::party::membership;
    use paragon_core::world::state::object::ObjectType;
    let (mut app, hook, hero, _) = party_movie();
    let [a, b] = {
        let w = rules::rules_mut(app.world_mut());
        let area = w.place(hero).unwrap().area;
        ["a", "b"].map(|tag| {
            let o = w.add(ObjectType::Creature, tag, tag, area, paragon_core::math::Vec3::ZERO);
            membership::set_follower_state(w, o, membership::ACTIVE);
            o
        })
    };
    app.update();
    hook.tree.lock().set_selected_char(Some(b));
    let lend = hook.lend.clone();
    {
        let mut spare = None;
        let _loan = Lending::new(&lend, app.world_mut(), &mut spare);
        hook.send_message("Party.ToggleFullPartySelectMessage");
        hook.send_message("SelectNextCharacter");
    }
    assert_eq!(hook.tree.lock().selected_char, Some(a));
    for _ in 0..2 {
        app.update();
        assert_eq!(hook.tree.lock().selected_char, Some(a));
    }
}

#[test]
fn auto_level_set_value_updates_only_the_screens_creature_and_save() {
    use paragon_core::gui::quickbar::save_quickbars_state;
    let (mut app, mut hook, hero, follower) = party_movie();
    let path = "GUI.SelectedChar.Stats.AutoLevelUp";
    assert_eq!(hook.tree.lock().screens_creature(), Some(hero));
    for setting in [1, 0] {
        let lend = hook.lend.clone();
        {
            let mut spare = None;
            let _loan = Lending::new(&lend, app.world_mut(), &mut spare);
            hook.fscommand("SetValue", &format!("{path} {setting}"));
            assert_eq!(hook.tree.lock().get(path), Some(setting.to_string()));
        }
        let w = rules::rules(app.world());
        assert_eq!(w.interface().auto_level_up_of(hero), setting);
        assert_eq!(save_quickbars_state(w, hero).unwrap().auto_level_up, setting);
        hook.tree.lock().set_selected_char(Some(follower));
        app.update();
        assert_eq!(hook.tree.lock().get(path).as_deref(), Some("0"));
        hook.tree.lock().set_selected_char(Some(hero));
        app.update();
        assert_eq!(hook.tree.lock().get(path), Some(setting.to_string()));
    }
    rules::rules_mut(app.world_mut())
        .interface_mut()
        .auto_level_up
        .insert(hero, 2);
    app.update();
    assert_eq!(hook.tree.lock().get(path).as_deref(), Some("2"));
}

#[test]
fn closed_picker_status_tracks_script_changes_before_movie_presentation() {
    use paragon_core::gui::tree::observer::TokenObserver;
    let (mut app, hook, _, _) = party_movie();
    let path = "Party.PartyPickerGUIStatus";
    let mut observer = TokenObserver::new(path, 0.0);
    assert!(observer.update(hook.tree.lock().walk(path), 0.0));
    for status in [2, 1, 0] {
        rules::rules_mut(app.world_mut()).interface_mut().party_picker = status;
        app.update();
        assert!(hook.tree.lock().picker.is_none());
        assert_eq!(hook.tree.lock().get(path), Some(status.to_string()));
        assert!(observer.update(hook.tree.lock().walk(path), 0.0));
        app.update();
        assert!(!observer.update(hook.tree.lock().walk(path), 0.0));
    }
}

#[test]
fn camp_outsider_tactics_count_write_and_messages_share_the_selected_creature() {
    let (mut app, mut hook, hero, follower) = party_movie();
    hook.movie = "tactics".into();
    let next =
        paragon_core::gui::adjacent_character::select_adjacent_character(rules::rules(app.world()), true, hero, true);
    assert_eq!(next, Some(follower));
    hook.tree.lock().full_screens.show_only(Screen::Tactics);
    hook.tree.lock().set_selected_char(next);
    app.update();
    let path = "GUI.SelectedChar.Tactics.Enabled";
    assert_eq!(hook.tree.lock().screens_creature(), Some(follower));
    assert_eq!(hook.tree.lock().count("GUI.SelectedChar.Tactics.TacticsList"), 1);
    let lend = hook.lend.clone();
    {
        let mut spare = None;
        let _loan = Lending::new(&lend, app.world_mut(), &mut spare);
        hook.fscommand("SetValue", &format!("{path} 0"));
        hook.send_message("GUI.SelectedChar.Tactics.DirtyPreset");
        assert_eq!(hook.tree.lock().get(path).as_deref(), Some("0"));
        assert_eq!(
            hook.tree.lock().get("GUI.SelectedChar.Tactics.Dirty").as_deref(),
            Some("1")
        );
    }
    let w = rules::rules(app.world());
    let tactics = PartyTactics::of(w, follower).unwrap();
    assert!(!tactics.party_ai() && tactics.edited());
    assert!(PartyTactics::of(w, hero).unwrap().party_ai());
    hook.tree.lock().set_selected_char(Some(hero));
    app.update();
    assert_eq!(hook.tree.lock().get(path).as_deref(), Some("1"));
}

// GuiMovie::Step (0x0051ADA0) collects observers after advancing. Without this step the
// default icon stays attached to every slot, including empty ones.
fn tick_movie(gui: &mut Gui, tree: &SharedTree) {
    gui.tick(16.7);
    gui.process_observer_batches();
    gui.pump_tokens(0.0167, || tree.lock(), |t, path| t.walk(path));
}

fn start_installed_movie(app: &mut App, hook: Hook, device: Device, shared: &Shared) -> Gui {
    let install = hook.install.clone();
    let tree = hook.tree.clone();
    let cache = MovieCache::default();
    let swf = cache.converted(&install, &format!("{}.gfx", hook.movie)).unwrap();
    let size = (1280, 720);
    let init = {
        let mut t = tree.lock();
        t.front_end = 2;
        t.resolution = size;
        movies::gui_movie(&mut t, &hook.movie, paragon_gui::gfx::stage_size(&swf).unwrap())
    };
    app.update();
    tree.lock().file_lists();
    let mut gui = Gui::on_device(
        device,
        &swf,
        &format!("{}.swf", hook.movie),
        size,
        Box::new(move |url| {
            let file = url.rsplit('/').next()?.replace(".swf", ".gfx");
            cache.converted(&install, &file).ok().map(|swf| swf.as_ref().clone())
        }),
        Some(Box::new(hook)),
        &init,
        (shared.0.layers.clone(), 0),
    )
    .unwrap();
    for _ in 0..20 {
        gui.tick(16.7);
        if gui.is_ready() {
            break;
        }
    }
    assert!(gui.is_ready());
    gui.invoke("_root", "StartSceneFromGame", &[]);
    gui.invoke("MovieUtils", "UpdateAllLayouts", &[]);
    for _ in 0..12 {
        tick_movie(&mut gui, &tree);
    }
    gui
}

/// The quartermaster's flasks have a cost of 100 and a markup of 115. StoreItemEntry.GetCost
/// and the split dialog both floor the unit price before multiplying by the quantity.
#[test]
fn installed_store_quotes_the_quartermasters_flasks() {
    use paragon_core::game::store::{charges, load};
    use paragon_core::world::state::object::ObjectType;

    const SHOP: &str = "pre100sr_quartermaster";
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let Some(device) = crate::ui::gui::frame::tests::movie_device() else {
        return;
    };
    let (mut app, mut hook, _, _) = party_movie();
    hook.movie = Screen::Store.movie().into();
    hook.install = install.clone();
    hook.talks.reload(install.clone());
    app.insert_resource(crate::world::level::Install(install));
    let (shop, flask) = rules::with_game(app.world_mut(), |f| {
        let mut template = f.game.tables.store_template(SHOP).unwrap();
        // Keep the flask in the first visible row regardless of language or sort order.
        template.items.retain(|entry| entry.resref == "gen_im_cft_reg_flask");
        let w = &mut f.game.world;
        let shop = w.add(ObjectType::Store, SHOP, SHOP, w.module(), default());
        assert!(load::load(
            &mut f.game,
            shop,
            Some(&template),
            load::Source::Area(&default())
        ));
        f.game.world.interface_mut().store = Some(shop);
        (shop, f.game.world.backpack(shop)[0])
    })
    .unwrap();

    hook.tree.lock().full_screens.show_only(Screen::Store);
    let mut gui = start_installed_movie(&mut app, hook, device, &Shared::default());
    let row = "Store.mcStoreItemList.m_aVisibleEntries.0";
    assert_eq!(gui.get_variable("Store.m_nMarkUp"), ExternalValue::Number(115.0));
    assert_eq!(gui.get_variable(&format!("{row}.Cost")), ExternalValue::Number(100.0));
    let ExternalValue::Number(quote) = gui.invoke(row, "GetCost", &[]) else {
        panic!("missing flask price");
    };
    assert_eq!(quote, 114.0);
    assert_eq!(
        f64::from(charges(rules::rules(app.world()), shop, flask, 10)),
        quote * 10.0
    );
}

/// Store.BuyItem is sent even at capacity. Inventory::Add (0x00740950)
/// learns a recipe immediately, without inserting it in the backpack.
#[test]
fn installed_quartermaster_recipe_needs_no_backpack_slot() {
    use paragon_core::game::items::inventory::create_items;
    use paragon_core::game::store::{charges, load};
    use paragon_core::world::state::object::ObjectType;

    const SHOP: &str = "pre100sr_quartermaster";
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let (mut app, mut hook, hero, _) = party_movie();
    hook.movie = Screen::Store.movie().into();
    hook.install = install.clone();
    app.insert_resource(crate::world::level::Install(install));
    let (recipe, flask, price) = rules::with_game(app.world_mut(), |f| {
        let mut template = f.game.tables.store_template(SHOP).unwrap();
        template.items.retain(|entry| entry.resref == "gen_im_cft_hrb_202");
        let w = &mut f.game.world;
        let shop = w.add(ObjectType::Store, SHOP, SHOP, w.module(), default());
        assert!(load::load(
            &mut f.game,
            shop,
            Some(&template),
            load::Source::Area(&default())
        ));
        let flask = create_items(&mut f.game, "gen_im_cft_reg_flask", hero, 1, "", true);
        let w = &mut f.game.world;
        w.set_max_slots(w.party(), 1);
        w.set_money(w.party(), 20_000);
        assert_eq!(w.backpack_entries(hero), 1);
        assert!(!w.party_recipes().contains(&7));
        w.interface_mut().store = Some(shop);
        let recipe = w.backpack(shop)[0];
        (recipe, flask, charges(w, shop, recipe, 1))
    })
    .unwrap();
    assert!(price > 0 && price <= 20_000);
    hook.tree.lock().full_screens.show_only(Screen::Store);
    app.update();
    {
        let mut spare = None;
        let _loan = Lending::new(&hook.lend, app.world_mut(), &mut spare);
        hook.send_message(&format!("Store.BuyItem {hero} {recipe} 1"));
    }
    let w = rules::rules(app.world());
    assert!(w.party_recipes().contains(&7), "the full pack blocked the recipe");
    assert_eq!(w.backpack(hero), &[flask]);
    assert_eq!(w.money(hero), 20_000 - price);
}

// Input can deliver two double clicks before the next observer pass. For single items
// StoreItemEntry.onPressHitArea sends the cached ObjectID immediately, without a split dialog.
fn repeat_store_trade(buying: bool) {
    use paragon_core::game::items::{ItemData, ItemTemplate};
    use paragon_core::game::store::StoreMark;
    use paragon_core::world::state::object::ObjectType;

    let (mut app, mut hook, hero, _) = party_movie();
    hook.movie = Screen::Store.movie().into();
    let world = rules::rules_mut(app.world_mut());
    let party = world.party();
    let store = world.add(ObjectType::Store, "shop", "", world.module(), default());
    world.set_money(party, 500);
    world.set_max_slots(party, 10);
    world.set_max_slots(store, -1);
    let shop = world.store_mut(store).unwrap();
    shop.set_money(500);
    shop.set_markup(150);
    shop.set_markdown(25);
    let (source, destination, view, action, mark, delta) = if buying {
        (store, party, "StoreView", "BuyItem", StoreMark::Bought, -150)
    } else {
        (party, store, "PartyBackpackView", "SellItem", StoreMark::Sold, 25)
    };
    let money = 500 + delta;
    let item = world.add(ObjectType::Item, "gem", "", source, default());
    let mut data = ItemData::of(&ItemTemplate {
        cost: 100,
        stack: 1,
        ..default()
    });
    data.owner = source;
    world.insert_part(item, data);
    world.holdings_mut(source).unwrap().inventory.push(item);
    world.interface_mut().store = Some(store);
    hook.tree.lock().full_screens.show_only(Screen::Store);
    app.update();

    let row = format!("GUIStore.{view}.0.Item.ID");
    assert_eq!(hook.tree.lock().get(&row), Some(item.to_string()));
    let message = format!("Store.{action} {hero} {item} 1");
    {
        let mut spare = None;
        let _loan = Lending::new(&hook.lend, app.world_mut(), &mut spare);
        hook.send_message(&message);
        assert_eq!(hook.tree.lock().money, 500 + delta, "first trade");
        hook.send_message(&message);
        assert_eq!(hook.tree.lock().money, money, "second request");
    }
    assert!(hook.messages.lock().unwrap().is_empty());
    let world = rules::rules(app.world());
    assert_eq!(world.money(hero), money);
    assert_eq!(world.store(store).unwrap().money(), 1000 - money);
    assert!(world.backpack(source).is_empty());
    assert_eq!(world.backpack(destination), &[item]);
    assert_eq!(world.item(item).unwrap().store_mark, mark);
}

#[test]
fn a_stale_row_cannot_charge_or_pay_twice() {
    repeat_store_trade(true);
    repeat_store_trade(false);
}

#[test]
fn numeric_movie_messages_skip_bad_words_and_defer_paperdoll_in_order() {
    use paragon_core::gui::tree::ItemView;
    use paragon_core::world::state::object::ObjectType;
    let (mut app, hook, hero, _) = party_movie();
    let world = rules::rules_mut(app.world_mut());
    let store = world.add(ObjectType::Store, "shop", "", world.module(), default());
    let item = world.add(ObjectType::Item, "stack", "", store, default());
    let rune = world.add(ObjectType::Item, "rune", "", world.party(), default());
    let mut data = paragon_core::game::items::ItemData::of(&default());
    data.owner = store;
    data.stack = 3;
    data.runes = vec![rune];
    world.insert_part(item, data);
    world.insert_part(rune, paragon_core::game::items::ItemData::of(&default()));
    world.holdings_mut(store).unwrap().inventory.push(item);
    world.set_max_slots(world.party(), 10);
    world.interface_mut().store = Some(store);
    hook.tree
        .lock()
        .upgrade
        .get_or_insert_default()
        .backpack
        .push(ItemView {
            id: item,
            runes: vec![Some(ItemView { id: rune, ..default() })],
            ..default()
        });
    {
        let mut spare = None;
        let _loan = Lending::new(&hook.lend, app.world_mut(), &mut spare);
        hook.send_message("Paperdoll.Rotate 1");
        hook.send_message("GUIStore.SetSort bad 9223372036854775808 2");
        assert_eq!(hook.tree.lock().sort, 2);
        hook.send_message("GUICrafting.CraftItem missing 5");
        hook.send_message("Party.Backpack.0.DetachRuneFromItem -1");
        hook.send_message("Party.Backpack.0.DetachRuneFromItem missing");
        hook.send_message(&format!("Store.BuyItem {hero} bad {item}"));
        hook.send_message("Paperdoll.Rotate -1");
    }
    assert_eq!(
        *hook.messages.lock().unwrap(),
        ["Paperdoll.Rotate 1", "Paperdoll.Rotate -1"]
    );
    let world = rules::rules(app.world());
    // A missing count is zero, so the whole stack moves.
    assert!(world.backpack(hero).contains(&item));
    assert_eq!(world.item(item).unwrap().stack, 3);
    assert_eq!(world.item(item).unwrap().runes, [rune]);
}

/// GetItemRequirements (0x00715440) calls MeetsItemPropertyCondition (0x006ACF60)
/// each time, even twice in one movie advance with no screen or tree refresh.
#[test]
fn learn_poison_changes_the_next_item_requirements_answer() {
    use paragon_core::game::abilities::giving::{Acquisition, add_ability};
    use paragon_core::game::items::inventory::create_items;

    let Some(install) = crate::test_support::install() else {
        return;
    };
    let (mut app, mut hook, hero, _) = party_movie();
    hook.install = install.clone();
    hook.talks = Talks::new(install.clone());
    let requirement = hook.talks.string(380556).unwrap();
    assert!(!requirement.is_empty());
    let lend = hook.lend.clone();
    let mut spare = None;
    let _loan = Lending::new(&lend, app.world_mut(), &mut spare);
    // QuickBarAbilityIcon.UpdateTooltip passes the coating's SourceItem ID with Inventory closed.
    let item = lend
        .with(|lent| {
            crate::scripting::with_world_functions(&mut lent.world, &install, &lent.cache, None, |f| {
                create_items(&mut f.game, "gen_im_qck_coating_101", hero, 1, "", true)
            })
        })
        .unwrap();
    assert!(hook.tree.lock().backpack_items.is_empty());
    let ask = |hook: &mut Hook| {
        let reply = hook
            .fscommand("GetItemRequirements", &format!("{item} {hero}"))
            .unwrap();
        let ExternalValue::String(text) = reply.0 else {
            panic!("expected requirements text")
        };
        text
    };
    assert_eq!(ask(&mut hook), format!("0;{requirement};"));
    lend.with(|lent| {
        crate::scripting::with_world_functions(&mut lent.world, &install, &lent.cache, None, |f| {
            assert!(add_ability(&mut f.game, hero, 100071, None, Acquisition::Live));
        });
    })
    .unwrap();
    assert_eq!(ask(&mut hook), format!("1;{requirement};"));
}

/// GuiFSCommand::SetValueUnicode 0x0051F6E0 passes the decoded text to the string
/// attribute that SaveLoadProxy::HandleMessage 0x006D1C60 uses for a manual save.
#[test]
fn proof_bridge_manual_save_name_is_text_even_when_it_spells_nan() {
    let (_, mut hook, _, _) = party_movie();
    hook.movie = "saveload".into();
    hook.fscommand("SetValueUnicode", "SaveLoad.SaveName NaN");
    assert_eq!(hook.tree.lock().get(Tree::SAVE_NAME).as_deref(), Some("NaN"));
}

/// GuiFSCommand::SetValue 0x0051BD40 ignores an unresolved path. ScaleformManager
/// 0x00517790 registers only EnableDebugMovie and Platform on this object.
#[test]
fn proof_bridge_set_value_cannot_create_a_missing_platform_attribute() {
    let (_, mut hook, _, _) = party_movie();
    let args = [ExternalValue::String("Scaleform.IsMac".into())];
    assert_eq!(hook.external("GetValue", &args), ExternalValue::Null);
    hook.fscommand("SetValue", "Scaleform.IsMac 1");
    assert_eq!(hook.external("GetValue", &args), ExternalValue::Null);
}

/// GuiFSCommand::GetValue 0x0051D3B0 sets fsc_retval to the resolved token's text.
/// ScaleformManager 0x00517790 registers Platform with the value PC.
#[test]
fn proof_bridge_fscommand_get_value_reads_the_same_platform() {
    let (_, mut hook, _, _) = party_movie();
    let path = "Scaleform.Platform";
    let pc = ExternalValue::String("PC".into());
    assert_eq!(hook.external("GetValue", &[ExternalValue::String(path.into())]), pc);
    assert_eq!(hook.fscommand("GetValue", path).map(|r| r.0), Some(pc));
}

/// GuiFSCommand::ListMemberNames 0x00520340 enumerates the members registered
/// on Scaleform by ScaleformManager 0x00517790.
#[test]
fn proof_bridge_list_member_names_exposes_the_scaleform_object() {
    let (_, mut hook, _, _) = party_movie();
    let answer = hook.fscommand("ListMemberNames", "Scaleform").map(|r| r.0);
    let mut names = Vec::new();
    if let Some(ExternalValue::List(values)) = answer {
        for value in values {
            if let ExternalValue::String(name) = value {
                names.push(name);
            }
        }
    }
    names.sort();
    assert_eq!(names, ["EnableDebugMovie", "Platform"]);
}

/// GuiFSCommand::GetNumMembers 0x0051BE40 asks the resolved attribute for its
/// member count. ScaleformManager 0x00517790 registers two members.
#[test]
fn proof_bridge_get_num_members_counts_named_members() {
    let (_, mut hook, _, _) = party_movie();
    let count = hook.fscommand("GetNumMembers", "Scaleform").map(|r| r.0);
    assert_eq!(count, Some(ExternalValue::Number(2.0)));
}

/// GuiFSCommand::GetTlkString 0x0051EAE0 answers the talk table's text unchanged to every movie; the options screen's
/// online options are marked as doing nothing, which pins A43 (the dead online services, their functionality off).
#[test]
fn proof_bridge_get_tlk_string_marks_only_the_options_screens_online_labels() {
    use paragon_formats::{talk_tables, tlk};
    let (_, mut hook, _, _) = party_movie();
    let mut tables = talk_tables::TalkTables::new();
    tables.push(talk_tables::Entry {
        name: "core_en-us.tlk".into(),
        file: "core_en-us.tlk".into(),
        female: false,
        table: Arc::new(tlk::Table::parse(tlk::encode(&[(376834, Some("Telemetry"))])).unwrap()),
    });
    hook.talks = Talks::from_tables(tables);
    let label = |hook: &mut Hook| hook.fscommand("GetTlkString", "376834").map(|r| r.0);
    assert_eq!(
        label(&mut hook),
        Some(ExternalValue::String("Telemetry".into())),
        "another movie"
    );
    hook.movie = "optionsmenu".into();
    assert_eq!(
        label(&mut hook),
        Some(ExternalValue::String("Telemetry *".into())),
        "the options screen"
    );
}

/// GuiExternal::GetGender 0x007140C0 calls CCCreature::GetGender 0x006A3650
/// on the creature found by object id, including a creature outside the party.
#[test]
fn proof_bridge_get_gender_reads_the_lent_world_for_an_npc() {
    use paragon_core::world::state::object::ObjectType;
    let (mut app, mut hook, hero, _) = party_movie();
    let world = rules::rules_mut(app.world_mut());
    let area = world.place(hero).unwrap().area;
    let npc = world.add(ObjectType::Creature, "npc", "", area, default());
    world.creature_mut(npc).unwrap().identity.gender = 2;
    app.update();
    assert!(hook.tree.lock().creature(npc).is_none());
    let lend = hook.lend.clone();
    let mut spare = None;
    let _loan = Lending::new(&lend, app.world_mut(), &mut spare);
    let gender = hook.external("GetGender", &[ExternalValue::Number(f64::from(npc))]);
    assert_eq!(gender, ExternalValue::Number(2.0));
}

/// GuiExternal::CanLevelUpFromCharacterSheet 0x00713FE0 answers for any live creature.
/// CCCreature::CanLevelUp 0x006ACBC0 returns false without any unspent points.
#[test]
fn proof_bridge_level_up_answers_for_an_npc_without_points() {
    use paragon_core::world::state::object::ObjectType;
    let (mut app, mut hook, hero, _) = party_movie();
    let world = rules::rules_mut(app.world_mut());
    let area = world.place(hero).unwrap().area;
    let npc = world.add(ObjectType::Creature, "npc", "", area, default());
    app.update();
    assert!(hook.tree.lock().creature(npc).is_none());
    let lend = hook.lend.clone();
    let mut spare = None;
    let _loan = Lending::new(&lend, app.world_mut(), &mut spare);
    let answer = hook.external("CanLevelUpFromCharacterSheet", &[ExternalValue::Number(f64::from(npc))]);
    assert_eq!(answer, ExternalValue::Bool(false));
}

/// GuiExternal::IgnoreItemRequirements 0x00713F00 finds an item by id even outside the inventory.
/// CCItem::IgnoresRequirements 0x00755E50 returns false on an empty property list.
#[test]
fn proof_bridge_requirements_answer_for_an_item_in_a_closed_store() {
    use paragon_core::world::state::object::ObjectType;
    let (mut app, mut hook, _, _) = party_movie();
    let world = rules::rules_mut(app.world_mut());
    let store = world.add(ObjectType::Store, "shop", "", world.module(), default());
    let item = world.add(ObjectType::Item, "item", "", store, default());
    let mut data = paragon_core::game::items::ItemData::of(&default());
    data.owner = store;
    assert!(data.props.properties.is_empty());
    world.insert_part(item, data);
    world.holdings_mut(store).unwrap().inventory.push(item);
    app.update();
    assert!(hook.tree.lock().item(item).is_none());
    let lend = hook.lend.clone();
    let mut spare = None;
    let _loan = Lending::new(&lend, app.world_mut(), &mut spare);
    let answer = hook.external("IgnoreItemRequirements", &[ExternalValue::Number(f64::from(item))]);
    assert_eq!(answer, ExternalValue::Bool(false));
}

/// GuiExternal::GetAbilityAttributes 0x00714570 only writes a resolved instance.
/// CCCreatureStats::RegisterCreatureAbilitiesAttributes 0x0071AB10 registers no MissingChains.
#[test]
fn proof_bridge_unknown_ability_list_does_not_return_a_skill() {
    let (_, mut hook, _, _) = party_movie();
    let mut skill = paragon_core::gui::views::ChainView::default();
    skill.entry.id = 42;
    hook.tree.lock().chains.insert(3, vec![skill]);
    let path = ExternalValue::String("GUI.SelectedChar.Stats.MissingChains.0".into());
    assert_eq!(hook.external("GetAbilityAttributes", &[path]), ExternalValue::Undefined);
}

/// GuiFSCommand::SendMessage 0x0051B5E0 and GuiExternal::SendMessage 0x0051C800
/// require a receiver from FromCallbackText 0x00524BE0 or BuildSendMessage 0x00524E30.
#[test]
fn proof_bridge_send_message_needs_a_receiver_for_set_cursor() {
    let (mut app, mut hook, _, _) = party_movie();
    let lend = hook.lend.clone();
    let mut spare = None;
    let _loan = Lending::new(&lend, app.world_mut(), &mut spare);
    hook.fscommand("SendMessage", "NoSuchReceiver.SetCursorMessage Hand");
    hook.external(
        "SendMessage",
        &[
            ExternalValue::String("NoSuchReceiver.SetCursorMessage".into()),
            ExternalValue::String("ibeam".into()),
        ],
    );
    assert_eq!(hook.tree.lock().cursor_asks, Vec::<String>::new());
}

/// GuiFSCommand::HideGuiScene 0x0051B840 calls GUISystem::CloseScreen 0x00523FF0
/// for the named scene. The movie driver consumes these requests via take_closed.
#[test]
fn proof_bridge_hide_gui_scene_requests_the_named_movie_close() {
    use paragon_core::gui::full_screen::Screen;
    let (mut app, mut hook, _, _) = party_movie();
    hook.tree.lock().full_screens.show_and_push(Screen::Inventory);
    hook.tree.lock().full_screens.take_closed();
    let lend = hook.lend.clone();
    let mut spare = None;
    let _loan = Lending::new(&lend, app.world_mut(), &mut spare);
    hook.fscommand("HideGuiScene", "Inventory");
    assert_eq!(hook.tree.lock().full_screens.take_closed(), [Screen::Inventory]);
}

/// `GuiFSCommand::AdvanceFrame` 0x0051CCC0 steps the movie while its count is under 2, and `GuiMovie::Step`
/// 0x0051ADA0 sets the count to 0 after each advance: a third ask waits for the next step, and is taken after it.
#[test]
fn advance_frame_allows_two_a_step() {
    let (_, mut hook, _, _) = party_movie();
    for _ in 0..3 {
        hook.fscommand("AdvanceFrame", "");
    }
    assert_eq!(hook.advances.lock().unwrap().len(), 2);
    // The movie's step takes the advances asked (drive_movies), which resets the count.
    hook.advances.lock().unwrap().clear();
    hook.fscommand("AdvanceFrame", "");
    assert_eq!(hook.advances.lock().unwrap().len(), 1);
}

/// 0x0060ED40 invokes the movie during input dispatch. Capture the actual ActionScript send as
/// well as the resulting aim so the no-movie fallback cannot make this test pass.
#[test]
fn installed_quickbar_dispatches_the_pressed_characters_ability_before_selection() {
    const TOME: i32 = 200260;
    use crate::input::KeyMessage;
    use crate::ui::gui::{Messages, MovieNames};
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::game::{
        combat::HEALTH,
        party::{membership, selection},
    };
    use paragon_core::gui::{
        GameMode,
        explore_targeting::{Order, PerformAbility, handle_message_perform_ability_message},
        quickbar::QuickSlot,
    };
    use paragon_core::world::properties::PropertyValue;
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let Some(device) = crate::ui::gui::frame::tests::movie_device() else {
        return;
    };
    let (mut app, mut hook, hero, follower) = party_movie();
    hook.install = install.clone();
    hook.talks.reload(install.clone());
    hook.movie = "quickbar".into();
    let shared = Shared::default();
    app.insert_resource(crate::world::level::Install(install))
        .insert_resource(crate::ui::hud::RealHud)
        .insert_resource(shared.clone())
        .insert_resource(Messages(hook.messages.clone()))
        .init_resource::<Assets<Image>>()
        .init_resource::<crate::input::Inputs>()
        .init_non_send::<Lend>()
        .init_non_send::<movies::Movies>()
        .insert_resource(MovieNames(vec![hook.movie.clone()]))
        .add_message::<KeyMessage>()
        .add_systems(PreUpdate, crate::input::clicks::handle);
    app.world_mut().run_system_once(movies::spawn_nodes).unwrap();
    hook.lend = app.world().non_send::<Lend>().clone();
    let w = rules::rules_mut(app.world_mut());
    w.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
    w.interface_mut().target_required = false;
    membership::set_follower_state(w, follower, membership::ACTIVE);
    for id in [hero, follower] {
        let gear = &mut w.creature_mut(id).unwrap().gear;
        gear.can_change_equipment = true;
        gear.active_weapon_set = 0;
        w.store_property(id, HEALTH, PropertyValue::Current, 5.0);
    }
    let abilities = rules::with_game(app.world_mut(), |f| {
        let tables = f.game.tables;
        paragon_core::tables::abi_base::ordered_ids(tables)
            .filter(|&id| {
                matches!(
                    handle_message_perform_ability_message(&mut f.game, id, hero, u32::MAX, false, None),
                    PerformAbility::Allowed {
                        order: Order::Begin,
                        ..
                    }
                )
            })
            .take(2)
            .collect::<Vec<_>>()
    })
    .unwrap();
    assert_eq!(abilities.len(), 2);
    for (id, &ability) in [hero, follower].into_iter().zip(&abilities) {
        let bar = rules::rules_mut(app.world_mut())
            .interface_mut()
            .quickbars
            .entry(id)
            .or_default();
        bar.slots.insert((bar.current, 0), QuickSlot::ability(ability));
        if id == follower {
            bar.slots.insert((bar.current, 1), QuickSlot::ability(ability));
        }
    }

    let sent = Arc::new(Mutex::new(Vec::new()));
    let log = sent.clone();
    let scaleform = ModScaleform::default();
    scaleform.add_fscommand_handler(
        "quickbar test",
        0,
        Arc::new(move |_, command, args| {
            if command == "SendMessage"
                && let Some(order) = args.strip_prefix("GameModeController.PerformAbility ")
            {
                log.lock().unwrap().push(order.to_owned());
            }
            None
        }),
    );
    hook.scaleform = Some(scaleform);
    let mut gui = start_installed_movie(&mut app, hook, device, &shared);
    // Check that the slots are ready before testing dispatch. Outside a world loan orders
    // only reach the queue, so discard the warm-up messages before binding the movie.
    gui.invoke("Quickbar", "ActivateQuickslot", &[ExternalValue::String("2".into())]);
    {
        let orders = sent.lock().unwrap();
        assert!(orders.is_empty(), "empty hero slot sent {orders:?}");
    }
    gui.invoke("Quickbar", "ActivateQuickslot", &[ExternalValue::String("1".into())]);
    {
        let orders = sent.lock().unwrap();
        assert_eq!(orders.len(), 1, "direct movie invocation sent {orders:?}");
        assert!(
            orders[0].starts_with(&format!("{} {hero} ", abilities[0])),
            "{orders:?}"
        );
    }
    app.world().resource::<Messages>().0.lock().unwrap().clear();
    {
        let mut movies = app.world_mut().non_send_mut::<movies::Movies>();
        movies.list[0].gui = Some(gui);
        movies.list[0].started = true;
    }

    // GUISystem::Update (0x00523BE6) delivers the movie's observer changes after input.
    app.add_systems(
        PostUpdate,
        |tree: Res<SharedTree>, mut movies: NonSendMut<movies::Movies>| {
            tree.lock().file_lists();
            tick_movie(movies.list[0].gui.as_mut().unwrap(), &tree);
        },
    );

    let press = KeyMessage::ActivateQuickslot(1);
    let second = KeyMessage::ActivateQuickslot(2);
    let select = KeyMessage::SelectPartyMember {
        index: 1,
        inclusive: false,
    };
    // InputMapper::Dispatch (0x0087D690) sends the collected messages in order.
    // InvokeCallbackMessage (0x0060ED40) calls Quickbar.SwitchWeaponSet immediately.
    // The selected creature at that point receives SwitchWeaponSet (0x006AB380).
    let swap = KeyMessage::SwitchWeaponSet;
    for (keys, expected) in [([swap, select], [1, 0]), ([select, swap], [1, 1])] {
        selection::set_selection(rules::rules_mut(app.world_mut()), hero, false);
        app.update();
        for key in keys {
            app.world_mut().write_message(key);
        }
        app.update();
        let w = rules::rules(app.world());
        assert_eq!(selection::controlled(w.party_state()), follower);
        let sets = [hero, follower].map(|id| w.creature(id).unwrap().gear.active_weapon_set);
        assert_eq!(sets, expected, "active weapon sets after {keys:?}");
    }

    let remove_hero = KeyMessage::SelectPartyMember {
        index: 0,
        inclusive: true,
    };
    for (keys, caster, ability) in [
        ([press, select], hero, abilities[0]),
        ([select, press], follower, abilities[1]),
        ([select, second], follower, abilities[1]),
        ([remove_hero, press], follower, abilities[1]),
    ] {
        let w = rules::rules_mut(app.world_mut());
        w.input_mut().aim.end();
        selection::set_selection(w, hero, false);
        if keys[0] == remove_hero {
            // Shift-F1 removes the hero (0x00639EE0). The remaining summon takes control,
            // even though RebuildBar (0x00635B60) gives it a summon portrait and no F-key.
            w.creature_mut(hero).unwrap().summon_link.summoned_creature = Some(follower);
            w.creature_mut(follower).unwrap().summon_link.is_summoned = true;
            selection::select_all(w);
            assert_eq!(selection::selection(w), [hero, follower]);
        }
        app.update();
        sent.lock().unwrap().clear();
        for key in keys {
            app.world_mut().write_message(key);
        }
        app.update();
        if keys[1] == second {
            // The hero's empty slot has no button until the movie receives the new slot token.
            let orders = sent.lock().unwrap();
            assert!(orders.is_empty(), "same-poll second slot sent {orders:?}");
            drop(orders);
            assert!(rules::rules(app.world()).input().aim.aim().is_none());
            app.world_mut().write_message(second);
            app.update();
        }
        let w = rules::rules(app.world());
        assert_eq!(selection::controlled(w.party_state()), follower);
        let orders = sent.lock().unwrap();
        assert_eq!(orders.len(), 1, "{keys:?} sent {orders:?}");
        assert!(
            orders[0].starts_with(&format!("{ability} {caster} ")),
            "{keys:?} sent {orders:?}"
        );
        let aim = w.input().aim.aim().expect("aim during input dispatch");
        assert_eq!((aim.caster, aim.ability), (caster, ability));
    }

    // The follower's first button is still enabled when F1 and 1 arrive together. Both
    // tomes grant the same ability, but the hero's first slot has no source item left.
    let item = rules::with_game(app.world_mut(), |f| {
        use paragon_core::game::items::inventory::create_items;
        use paragon_core::gui::quickbar::{handle_message_set_quickslot_message, quickslot_usable};
        let game = &mut f.game;
        game.world.input_mut().aim.end();
        let spent = "gen_im_qck_book_attribute";
        let live = "gen_im_qck_book_attribute2";
        let item = create_items(game, live, hero, 1, "", true);
        handle_message_set_quickslot_message(game, hero, 0, TOME, spent, spent);
        handle_message_set_quickslot_message(game, hero, 1, TOME, live, live);
        assert_eq!(quickslot_usable(game, hero, 0), Err(Some(244342)));
        assert_eq!(quickslot_usable(game, hero, 1), Ok(()));
        item
    })
    .unwrap();
    sent.lock().unwrap().clear();
    app.world_mut().write_message(KeyMessage::SelectPartyMember {
        index: 0,
        inclusive: false,
    });
    app.world_mut().write_message(press);
    app.update();
    let w = rules::rules(app.world());
    assert_eq!(selection::controlled(w.party_state()), hero);
    assert!(
        w.orders(hero).unwrap().commands.is_empty(),
        "spent slot queued an order after {:?}",
        sent.lock().unwrap()
    );
    app.world_mut().write_message(second);
    app.update();
    let order = rules::rules(app.world()).orders(hero).unwrap().commands.back().unwrap();
    assert_eq!((order.int(0), order.object(1)), (TOME, item));
}
