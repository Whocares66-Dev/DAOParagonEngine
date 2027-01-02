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
    assert!(t.set_attribute("GUI.TestString", "1"));
    t.front_end = 2;
    gui_fs_command_quit_game(&mut t);
    assert!(t.quit);
    assert_eq!(t.get("GUI.TestString").as_deref(), Some("1"));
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
        tags: Arc::from([]),
        lend: Lend::default(),
        time_scale: Arc::new(Mutex::new(1.0)),
        scaleform: None,
        gamepad: Default::default(),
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
    let hook = Hook {
        install: crate::test_support::empty_install(),
        talks: Talks::default(),
        tree: SharedTree::default(),
        calls: Arc::default(),
        messages: Arc::default(),
        sounds: Default::default(),
        contexts: Default::default(),
        movie: "characterrecord".into(),
        tags: Arc::from([]),
        lend: Lend::default(),
        time_scale: Arc::new(Mutex::new(1.0)),
        scaleform: None,
        gamepad: Default::default(),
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
            cache.converted(&install, &file).ok()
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

/// GuiFSCommand::GetValue 0x0051D3B0 sets fsc_retval to the resolved token's text, writes VT_Null for missing
/// non-empty paths (`&SmartData::g_nullAttribute`, 0x004072F0), and leaves fsc_retval untouched only for empty paths.
/// ScaleformManager 0x00517790 registers Platform with the value PC and no IsMac.
#[test]
fn proof_bridge_fscommand_get_value_reads_the_same_platform() {
    let (_, mut hook, _, _) = party_movie();
    let path = "Scaleform.Platform";
    let pc = ExternalValue::String("PC".into());
    assert_eq!(hook.external("GetValue", &[ExternalValue::String(path.into())]), pc);
    assert_eq!(hook.fscommand("GetValue", path).map(|r| r.0), Some(pc));
    assert_eq!(
        hook.fscommand("GetValue", "Scaleform.IsMac").map(|r| r.0),
        Some(ExternalValue::Null)
    );
    assert_eq!(
        hook.fscommand("GetValue", "NoSuchRoot.NoSuchMember").map(|r| r.0),
        Some(ExternalValue::Null)
    );
    assert_eq!(hook.fscommand("GetValue", "").map(|r| r.0), None);
    assert_eq!(hook.fscommand("GetValue", "...").map(|r| r.0), None);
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

#[test]
fn is_shapeshifted_reports_polymorph_state_for_character_record_level_up() {
    let (mut app, mut hook, hero, _) = party_movie();
    {
        let world = rules::rules_mut(app.world_mut());
        world.model_state_mut(hero).unwrap().appearance = 10;
        world.creature_mut(hero).unwrap().original_appearance = None;
    }
    let lend = hook.lend.clone();
    {
        let mut spare = None;
        let _loan = Lending::new(&lend, app.world_mut(), &mut spare);
        assert_eq!(
            hook.external("IsShapeshifted", &[ExternalValue::Number(f64::from(hero))]),
            ExternalValue::Bool(false)
        );
    }
    {
        let world = rules::rules_mut(app.world_mut());
        world.creature_mut(hero).unwrap().original_appearance = Some(10);
        world.model_state_mut(hero).unwrap().appearance = 42;
    }
    {
        let mut spare = None;
        let _loan = Lending::new(&lend, app.world_mut(), &mut spare);
        assert_eq!(
            hook.external("IsShapeshifted", &[ExternalValue::Number(f64::from(hero))]),
            ExternalValue::Bool(true)
        );
    }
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

/// GuiFSCommand::GetGameStateValue_Float (0x00521A40) resolves a numbered input name via
/// InputNameTable::GetId (0x005206A0, defaulting to id 0 on unknown names) and returns Input::FloatValue.
#[test]
fn get_game_state_value_float_returns_numbered_input_value_or_zero() {
    let (mut app, mut hook, _, _) = party_movie();
    app.init_resource::<crate::input::Inputs>();
    let lend = hook.lend.clone();
    let mut spare = None;
    let _loan = Lending::new(&lend, app.world_mut(), &mut spare);
    assert_eq!(
        hook.fscommand("GetGameStateValue_Float", "AnalogScrollValue")
            .map(|r| r.0),
        Some(ExternalValue::Number(0.0))
    );
    assert_eq!(
        hook.fscommand("GetGameStateValue_Float", "UnknownInputName")
            .map(|r| r.0),
        Some(ExternalValue::Number(0.0))
    );
}

/// GuiFSCommand::GetM2DAValue (0x00520AD0) and GetM2DAValueByIndex (0x00520870) preserve Bool cells as
/// Flash booleans, index CellColumn::Place directly, and return type-zero defaults when a secondary M2DA
/// part omits a column.
#[test]
fn get_m2da_value_preserves_bool_place_index_and_secondary_part_zero_defaults() {
    use paragon_formats::gda::hash;
    use paragon_formats::gff4::{LIST, Type};
    use paragon_formats::gff4_writer::{FieldSpec, Writer};

    fn make_g2da(columns: &[(&str, u8, Type)], rows: &[Vec<(Type, i64)>]) -> Vec<u8> {
        let mut table = Writer::new("G2DA", "V0.2");
        let col_tpl = table.add_template(
            "colm",
            &[FieldSpec::scalar(10001, Type::U32), FieldSpec::scalar(10999, Type::U8)],
        );
        let fields: Vec<_> = columns
            .iter()
            .enumerate()
            .map(|(i, (_, _, ty))| FieldSpec::scalar(10005 + i as u32, *ty))
            .collect();
        let row_tpl = table.add_template("rows", &fields);
        let root = table.root(
            "gtop",
            &[
                FieldSpec::of_struct(10002, col_tpl, LIST),
                FieldSpec::of_struct(10003, row_tpl, LIST),
            ],
        );
        for (i, col) in table.structs(root, 10002, columns.len()).into_iter().enumerate() {
            table.u32(col, 10001, hash(columns[i].0));
            table.u8(col, 10999, columns[i].1);
        }
        for (r_idx, r) in table.structs(root, 10003, rows.len()).into_iter().enumerate() {
            for (c_idx, &(ty, val)) in rows[r_idx].iter().enumerate() {
                let label = 10005 + c_idx as u32;
                match ty {
                    Type::S32 => table.i32(r, label, val as i32),
                    Type::U8 => table.u8(r, label, val as u8),
                    Type::F32 => table.f32(r, label, val as f32),
                    _ => unreachable!(),
                }
            }
        }
        table.save()
    }

    let dir = std::env::temp_dir().join(format!("paragon-hook-m2da-bool-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let install = Arc::new(paragon_assets::Index::build(&dir, None, None).unwrap());
    install.add_virtual_file(
        "test",
        "m2da_base.gda",
        crate::scripting::install_data::test_table(
            &["ID", "Worksheet"],
            &[&[
                paragon_formats::gda::Cell::Int(500),
                paragon_formats::gda::Cell::Text("flags_test".into()),
            ]],
        ),
    );
    // Virtual files are listed newest first, and the worksheet's first listed part is the one its columns are found
    // in (`M2DA::FindColumn` 0x004EC0E0): the secondary part is registered before the primary.
    // Secondary part adds row ID 30 with only 2 columns (omits Extra).
    install.add_virtual_file(
        "test",
        "flags_test_ext.gda",
        make_g2da(
            &[("ID", 1, Type::S32), ("Flag", 3, Type::U8)],
            &[vec![(Type::S32, 30), (Type::U8, 1)]],
        ),
    );
    // Primary part: ID (int), Flag (bool = type 3), Extra (int = type 1).
    install.add_virtual_file(
        "test",
        "flags_test.gda",
        make_g2da(
            &[("ID", 1, Type::S32), ("Flag", 3, Type::U8), ("Extra", 1, Type::S32)],
            &[
                vec![(Type::S32, 10), (Type::U8, 1), (Type::S32, 99)],
                vec![(Type::S32, 20), (Type::U8, 0), (Type::S32, 7)],
            ],
        ),
    );

    let (_, mut hook, _, _) = party_movie();
    hook.install = install;
    // `GetM2DAValue` reads its column as an unsigned hash (`input.stream >> columnHash`, 0x00520B8A), not a name.
    let by_hash = |row: i32, column: &str| format!("500 {row} {}", hash(column));

    // Typed M2DA returns Flash Bool, not Number.
    assert_eq!(
        hook.fscommand("GetM2DAValue", &by_hash(10, "Flag")).map(|r| r.0),
        Some(ExternalValue::Bool(true))
    );
    assert_eq!(
        hook.fscommand("GetM2DAValue", &by_hash(20, "Flag")).map(|r| r.0),
        Some(ExternalValue::Bool(false))
    );
    // ByIndex indexes column place directly (place 1 = Flag, place 2 = Extra).
    assert_eq!(
        hook.fscommand("GetM2DAValueByIndex", "500 0 1").map(|r| r.0),
        Some(ExternalValue::Bool(true))
    );
    assert_eq!(
        hook.fscommand("GetM2DAValueByIndex", "500 1 1").map(|r| r.0),
        Some(ExternalValue::Bool(false))
    );
    // Missing Extra field in secondary part (row ID 30, index 2) returns type-zero Int(0), not Null.
    assert_eq!(
        hook.fscommand("GetM2DAValue", &by_hash(30, "Extra")).map(|r| r.0),
        Some(ExternalValue::Number(0.0))
    );
    assert_eq!(
        hook.fscommand("GetM2DAValueByIndex", "500 2 2").map(|r| r.0),
        Some(ExternalValue::Number(0.0))
    );
    // Untyped 2DA path still formats Bool as "1"/"0".
    assert_eq!(
        hook.fscommand("Get2DAValueByColumnName", "500 10 Flag").map(|r| r.0),
        Some(ExternalValue::String("1".into()))
    );
    assert_eq!(
        hook.fscommand("Get2DAValueByColumnName", "500 20 Flag").map(|r| r.0),
        Some(ExternalValue::String("0".into()))
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// GuiFSCommand::HideGuiScene (0x0051B840) resolves all 61 scenes via SceneIdByName (0x00523ED0),
/// not just full-screen stack entries.
#[test]
fn hide_gui_scene_closes_non_stack_scenes_and_ignores_unknown_names() {
    let (_, mut hook, _, _) = party_movie();
    {
        let mut t = hook.tree.lock();
        t.bookback.back_up = true;
        t.bookback.front_up = true;
    }
    hook.fscommand("HideGuiScene", "Loading");
    assert!(hook.tree.lock().loading_closed);
    hook.fscommand("HideGuiScene", "Saving");
    assert!(hook.tree.lock().saving_closed);
    hook.fscommand("HideGuiScene", "BookBack");
    assert!(!hook.tree.lock().bookback.back_up);
    hook.fscommand("HideGuiScene", "BookFront");
    assert!(!hook.tree.lock().bookback.front_up);
    hook.fscommand("HideGuiScene", "Quickbar");
    assert_eq!(
        hook.tree.lock().invokes.last(),
        Some(&paragon_core::gui::tree::Invoke::new(
            "quickbar",
            "_root",
            "FinishSceneFromGame"
        ))
    );
    let before = hook.tree.lock().invokes.len();
    hook.fscommand("HideGuiScene", "NoSuchScene");
    assert_eq!(hook.tree.lock().invokes.len(), before);
}

/// GuiExternal::GetAbilityAttributes (0x00714570) resolves Party.Members, SelectedChar, QuickSlots,
/// and PartyBackpackView AbilityInstance paths in addition to CharGenCreature/GUI.SelectedChar chains.
#[test]
fn get_ability_attributes_resolves_party_member_quickslot_and_backpack_paths() {
    use paragon_core::gui::views::{ChainView, Slot};

    let (_, mut hook, _, _) = party_movie();
    {
        let mut t = hook.tree.lock();
        let mut chain = ChainView::default();
        chain.entry.id = 101;
        chain.entry.use_type = 2;
        chain.entry.icon = "ico_spell".into();
        chain.entry.gui_type = 5;
        chain.entry.prereq = 100;
        chain.entry.state = 1;
        t.chains.insert(2, vec![chain]);

        let mut slot = Slot {
            ability: 202,
            icon: "ico_quick".into(),
            error: 3,
            ..Slot::default()
        };
        slot.columns.insert("UseType", 1.0);
        slot.columns.insert("GUIType", 4.0);
        slot.columns.insert("PrereqAbility", 200.0);
        // The fixture's refresh sized the bar's list to `QUICKSLOTS` empty slots: both lists are replaced whole.
        t.slots = vec![slot.clone(), Slot::default()]; // empty slot -> Undefined
        t.backpack_instances = vec![Some(slot)];
    }

    assert_eq!(
        hook.external(
            "GetAbilityAttributes",
            &[ExternalValue::String("Party.Members.0.Stats.SpellChains.0".into())]
        ),
        ExternalValue::List(vec![
            ExternalValue::Number(101.0),
            ExternalValue::Number(2.0),
            ExternalValue::String("ico_spell".into()),
            ExternalValue::Number(5.0),
            ExternalValue::Number(100.0),
            ExternalValue::Number(1.0),
        ])
    );

    let expected_slot = ExternalValue::List(vec![
        ExternalValue::Number(202.0),
        ExternalValue::Number(1.0),
        ExternalValue::String("ico_quick".into()),
        ExternalValue::Number(4.0),
        ExternalValue::Number(200.0),
        ExternalValue::Number(3.0),
    ]);
    for path in [
        "GUI.SelectedChar.Stats.QuickSlots.0",
        "SelectedChar.Stats.QuickSlots.0",
        "Party.Members.0.Stats.QuickSlots.0",
        "GUIInventory.PartyBackpackView.0.AbilityInstance",
    ] {
        assert_eq!(
            hook.external("GetAbilityAttributes", &[ExternalValue::String(path.into())]),
            expected_slot,
            "{path}"
        );
    }
    assert_eq!(
        hook.external(
            "GetAbilityAttributes",
            &[ExternalValue::String("GUI.SelectedChar.Stats.QuickSlots.1".into())]
        ),
        ExternalValue::Undefined
    );
}

/// GuiFSCommand::HasAchievement (0x007163D0) tokenizes the first whitespace-delimited word and always
/// returns a Bool (false when no world is lent).
#[test]
fn has_achievement_trims_token_and_always_returns_bool() {
    let (_, mut hook, _, _) = party_movie();
    assert_eq!(
        hook.fscommand("HasAchievement", "  ACH_TEST  ignored_trailing  ")
            .map(|r| r.0),
        Some(ExternalValue::Bool(false))
    );
}

/// `Party.AutoLevelDefault` (`CCParty::CCParty` 0x0063A3C0, +0x84) refreshes from `PartyData` and writes back through
/// `SetValue` + message dispatch.
#[test]
fn party_auto_level_default_round_trips_between_world_and_tree() {
    let (mut app, mut hook, _, _) = party_movie();
    assert_eq!(
        hook.fscommand("GetValue", "Party.AutoLevelDefault").map(|r| r.0),
        Some(ExternalValue::String("0".into()))
    );

    rules::rules_mut(app.world_mut()).party_state_mut().auto_level_default = true;
    app.update();
    assert_eq!(
        hook.fscommand("GetValue", "Party.AutoLevelDefault").map(|r| r.0),
        Some(ExternalValue::String("1".into()))
    );

    let lend = hook.lend.clone();
    {
        let mut spare = None;
        let _loan = Lending::new(&lend, app.world_mut(), &mut spare);
        hook.fscommand("SetValue", "Party.AutoLevelDefault 0");
    }
    assert_eq!(hook.tree.lock().get("Party.AutoLevelDefault").as_deref(), Some("0"));
    assert!(hook.messages.lock().unwrap().is_empty());
    assert!(!rules::rules(app.world()).party_state().auto_level_default);
    app.update();
    assert_eq!(
        hook.fscommand("GetValue", "Party.AutoLevelDefault").map(|r| r.0),
        Some(ExternalValue::String("0".into()))
    );
}

/// `HideAbilityHeaderMessage` (0x006B75B0) and `ShowAbilityHeaderMessage` (0x006B0980) dispatched through `SendMessage`
/// update the creature's `MinimizedSkillHeaders` / `MinimizedTalentHeaders` synchronously and survive `refresh_tree`.
#[test]
fn minimized_ability_headers_round_trip_through_hook_and_tree_refresh() {
    let (mut app, mut hook, hero, _) = party_movie();
    assert_eq!(
        hook.fscommand("GetNumMembers", "GUI.SelectedChar.MinimizedSkillHeaders")
            .map(|r| r.0),
        Some(ExternalValue::Number(0.0))
    );
    assert_eq!(
        hook.fscommand("GetValue", "GUI.SelectedChar.MinimizedSkillHeaders.0")
            .map(|r| r.0),
        Some(ExternalValue::Null)
    );

    let lend = hook.lend.clone();
    {
        let mut spare = None;
        let _loan = Lending::new(&lend, app.world_mut(), &mut spare);
        hook.fscommand("SendMessage", "GUI.SelectedChar.HideAbilityHeader 6 3");
        hook.fscommand("SendMessage", "GUI.SelectedChar.HideAbilityHeaderMessage 9 1");
        // Immediately readable on the next ActionScript line before the next frame's refresh_tree.
        assert_eq!(
            hook.fscommand("GetNumMembers", "GUI.SelectedChar.MinimizedSkillHeaders")
                .map(|r| r.0),
            Some(ExternalValue::Number(1.0))
        );
        assert_eq!(
            hook.fscommand("GetValue", "GUI.SelectedChar.MinimizedSkillHeaders.0")
                .map(|r| r.0),
            Some(ExternalValue::String("6".into()))
        );
        assert_eq!(
            hook.fscommand("GetNumMembers", "GUI.SelectedChar.MinimizedTalentHeaders")
                .map(|r| r.0),
            Some(ExternalValue::Number(1.0))
        );
        assert_eq!(
            hook.fscommand("GetValue", "GUI.SelectedChar.MinimizedTalentHeaders.0")
                .map(|r| r.0),
            Some(ExternalValue::String("9".into()))
        );
    }

    // Persists in world state and survives party tree refresh.
    app.update();
    assert_eq!(
        rules::rules(app.world())
            .minimized_headers(hero)
            .map(|h| (&h.skills[..], &h.talents[..])),
        Some((&[6][..], &[9][..]))
    );
    assert_eq!(
        hook.fscommand("GetValue", "GUI.SelectedChar.MinimizedSkillHeaders.0")
            .map(|r| r.0),
        Some(ExternalValue::String("6".into()))
    );

    {
        let mut spare = None;
        let _loan = Lending::new(&lend, app.world_mut(), &mut spare);
        hook.fscommand("SendMessage", "GUI.SelectedChar.ShowAbilityHeader 6 3");
    }
    app.update();
    assert_eq!(
        hook.fscommand("GetNumMembers", "GUI.SelectedChar.MinimizedSkillHeaders")
            .map(|r| r.0),
        Some(ExternalValue::Number(0.0))
    );
    assert_eq!(
        hook.fscommand("GetValue", "GUI.SelectedChar.MinimizedSkillHeaders.0")
            .map(|r| r.0),
        Some(ExternalValue::Null)
    );
    assert_eq!(
        hook.fscommand("GetNumMembers", "GUI.SelectedChar.MinimizedTalentHeaders")
            .map(|r| r.0),
        Some(ExternalValue::Number(1.0))
    );
}

#[test]
fn native_gamepad_external_callbacks_and_console_messages_work_through_hook() {
    let (mut app, mut hook, _, _) = party_movie();
    let lend = hook.lend.clone();
    let bridge = hook.gamepad.clone();

    // Native `_global.Gamepad` ExternalInterface callbacks.
    hook.handle_external("EnableGamepadEvents", &[]);
    assert!(bridge.has_listener("characterrecord"));

    hook.handle_external("LockGamepadInput", &[]);
    assert!(bridge.take_locked());
    assert!(!bridge.take_locked());

    hook.handle_external(
        "ForwardGamepadInput",
        &[ExternalValue::Number(11.0), ExternalValue::Bool(true)],
    );
    assert!(bridge.take_forward());
    assert!(!bridge.take_forward());

    hook.handle_external("DisableGamepadEvents", &[]);
    assert!(!bridge.has_listener("characterrecord"));

    // Console `GUI.PopGUIScreen` closes `Screen::Map` cleanly (B / Circle on `gp_map.gfx`).
    hook.tree.lock().full_screens.show_only(Screen::Map);
    assert!(hook.tree.lock().up(Screen::Map));
    {
        let mut spare = None;
        let _loan = Lending::new(&lend, app.world_mut(), &mut spare);
        hook.fscommand("SendMessage", "GUI.PopGUIScreen");
    }
    assert!(!hook.tree.lock().up(Screen::Map));

    // Console `GameModeController.HideGUIScreen RadialQuickbar` clears `radial_open`.
    hook.tree.lock().controller.radial_open = true;
    {
        let mut spare = None;
        let _loan = Lending::new(&lend, app.world_mut(), &mut spare);
        hook.fscommand("SendMessage", "GameModeController.HideGUIScreen RadialQuickbar");
    }
    assert!(!hook.tree.lock().controller.radial_open);

    // Zero-argument `ForwardGamepadInput` (unpatched console `.gfx`) sets the same forward flag.
    hook.handle_external("ForwardGamepadInput", &[]);
    assert!(bridge.take_forward());
    assert!(!bridge.take_forward());

    // Console `GUIPopupLayer.ClearExamine` closes generic talent/item examine popups cleanly.
    assert!(
        hook.tree
            .lock()
            .set_attribute("GUIPopupLayer.ExamineHeader", "Pommel Strike")
    );
    assert!(
        hook.tree
            .lock()
            .set_attribute("GUIPopupLayer.ExamineText", "Stuns the target.")
    );
    assert_eq!(
        hook.tree.lock().get("GUIPopupLayer.ExamineWindowOpen").as_deref(),
        Some("1")
    );
    {
        let mut spare = None;
        let _loan = Lending::new(&lend, app.world_mut(), &mut spare);
        hook.fscommand("SendMessage", "GUIPopupLayer.ClearExamine");
    }
    assert_eq!(
        hook.tree.lock().get("GUIPopupLayer.ExamineWindowOpen").as_deref(),
        Some("0")
    );
    assert_eq!(hook.tree.lock().get("GUIPopupLayer.ExamineText").as_deref(), Some(""));

    // Console radial/battle-menu/junk SendMessages.
    {
        let mut spare = None;
        let _loan = Lending::new(&lend, app.world_mut(), &mut spare);
        hook.fscommand("SendMessage", "GUI.NextRadialPageMessage");
        hook.fscommand("SendMessage", "GUI.SelectedChar.JunkItem 555");
        assert_eq!(
            hook.handle_external("DAOGP_Get", &[ExternalValue::String("GPJunk.Ids".into())]),
            ExternalValue::String(",555,".into())
        );
        hook.fscommand("SendMessage", "GUI.SelectedChar.UnJunkItem 555");
        assert_eq!(
            hook.handle_external("DAOGP_Get", &[ExternalValue::String("GPJunk.Ids".into())]),
            ExternalValue::String(",".into())
        );
        hook.fscommand("SendMessage", "Party.ToggleHoldPartyMessage");
    }
    let tree = hook.tree.lock();
    assert_eq!(tree.controller.radial_page, 1);
    assert_eq!(tree.controller.quickslot_for_button(0), 3);
    assert!(tree.hold);
}

/// Store screen `ComparePicker.SetGUISelectedMember` calls `ExternalCommands.SetValue("GUI.SelectedChar", id)`
/// followed immediately by `RefreshTooltips()` reading `GUI.SelectedChar.Name` and `GUI.SelectedChar.Equipment.<slot>`.
/// Switching between the controlled hero, an active party companion, and an inactive `Party.PoolMembers` companion must
/// update both immediate reads and persisted selection across subsequent frames (issue #695).
#[test]
fn store_compare_picker_set_value_switches_selected_char_and_equipment() {
    use paragon_core::game::party::membership;
    use paragon_core::gui::tree::observer::TokenObserver;
    use paragon_core::world::state::object::ObjectType;

    let (mut app, mut hook, hero, camp_follower) = party_movie();
    hook.movie = "store".into();
    let (active_follower, hero_sword, active_sword, camp_sword) = {
        let w = rules::rules_mut(app.world_mut());
        let area = w.place(hero).unwrap().area;
        let active_follower = w.add(
            ObjectType::Creature,
            "alistair",
            "alistair",
            area,
            paragon_core::math::Vec3::ZERO,
        );
        membership::set_follower_state(w, active_follower, membership::ACTIVE);
        w.get_mut(hero).unwrap().name.text = Some("Warden".into());
        w.get_mut(active_follower).unwrap().name.text = Some("Alistair".into());
        w.get_mut(camp_follower).unwrap().name.text = Some("Sten".into());
        let mut equip = |owner, tag, name: &str| {
            let item = w.add(ObjectType::Item, tag, tag, area, paragon_core::math::Vec3::ZERO);
            w.insert_part(item, paragon_core::game::items::ItemData::of(&default()));
            w.get_mut(item).unwrap().name.text = Some(name.into());
            w.holdings_mut(owner).unwrap().equipped.insert(0, item);
            item
        };
        let hero_sword = equip(hero, "hero_swd", "Warden Blade");
        let active_sword = equip(active_follower, "ali_swd", "Alistair Blade");
        let camp_sword = equip(camp_follower, "sten_swd", "Asala");
        (active_follower, hero_sword, active_sword, camp_sword)
    };
    hook.tree.lock().full_screens.show_only(Screen::Store);
    app.update();
    hook.tree.lock().file_lists();

    let mut obs = TokenObserver::new("GUI.SelectedChar.Name", 0.0);
    assert!(obs.update(hook.tree.lock().walk("GUI.SelectedChar.Name"), 0.0));
    assert_eq!(obs.told(), Some("Warden"));
    assert_eq!(
        hook.tree.lock().get("GUI.SelectedChar.Equipment.0.ID"),
        Some(hero_sword.to_string())
    );

    for (target, expected_name, expected_item) in [
        (active_follower, "Alistair", active_sword),
        (camp_follower, "Sten", camp_sword),
        (hero, "Warden", hero_sword),
    ] {
        hook.fscommand("SetValue", &format!("GUI.SelectedChar {target}"));
        // Immediate reads inside the same frame (as `CompareEntry` -> `RefreshTooltips()` does).
        {
            let tree = hook.tree.lock();
            assert_eq!(tree.get("GUI.SelectedChar"), Some(target.to_string()));
            assert_eq!(tree.get("GUI.SelectedChar.Name").as_deref(), Some(expected_name));
            assert_eq!(
                tree.get("GUI.SelectedChar.Equipment.0.ID"),
                Some(expected_item.to_string())
            );
            assert!(obs.update(tree.walk("GUI.SelectedChar.Name"), 0.0));
            assert_eq!(obs.told(), Some(expected_name));
        }
        // Selection and equipment persist after the next frame's refresh.
        app.update();
        let tree = hook.tree.lock();
        assert_eq!(tree.screens_creature(), Some(target));
        assert_eq!(tree.get("GUI.SelectedChar.Name").as_deref(), Some(expected_name));
        assert_eq!(
            tree.get("GUI.SelectedChar.Equipment.0.ID"),
            Some(expected_item.to_string())
        );
    }
}

/// With a lent world (`Lending`), `SetValue` updates `ClientOptions`, `Journal`, `WorldMap`, and `Party` synchronously
/// with zero queued messages and zero `Tree::written` shadowing, while unknown paths are rejected (issue #697).
#[test]
fn set_value_with_lent_world_applies_synchronously_and_rejects_unknown_paths() {
    use paragon_core::world::plots::journal::JournalEntry;
    use paragon_core::world::worldmap::maps::{MapDef, PinDef};

    let (mut app, mut hook, _, _) = party_movie();
    {
        let w = rules::rules_mut(app.world_mut());
        w.plots_mut().journal.in_progress.push(JournalEntry {
            resref: "q_main".into(),
            updated: true,
            ..Default::default()
        });
        let make_pin = |tag: &str, area: &str| PinDef {
            tag: tag.into(),
            name: 0,
            tooltip: 0,
            area: area.into(),
            waypoint: String::new(),
            terrain: 0,
            icon: 0,
            state: 1,
            x: 0,
            y: 0,
        };
        w.add_world_maps(vec![MapDef {
            name: "world_map.map".into(),
            tag: "wm".into(),
            kind: 1,
            pins: vec![make_pin("a", "a_ar"), make_pin("b", "b_ar")],
            ..Default::default()
        }]);
        let wm_id = w.by_tag("wm", 0).expect("world map registered");
        w.set_world_map_primary(wm_id);
    }
    let lend = hook.lend.clone();
    {
        let mut spare = None;
        let _loan = Lending::new(&lend, app.world_mut(), &mut spare);
        hook.fscommand("SetValue", "ClientOptions.GameOptions.ShowTutorials 0");
        hook.fscommand("SetValue", "Journal.PlotList.0.Updated false");
        hook.fscommand("SetValue", "WorldMap.LastClickedPinIndex 1");
        hook.fscommand("SetValue", "WorldMap.PrimaryMap.Locations.0.RecentlyActivated 1");
        hook.fscommand("SetValue", "Party.HoldPositions 1");
        hook.fscommand("SetValue", "GUI.UnknownFakeAttribute 42");
    }
    assert!(hook.messages.lock().unwrap().is_empty());
    let w = rules::rules(app.world());
    assert!(!w.interface().tutorials.show);
    assert!(!w.plots().journal.in_progress[0].updated);
    assert_eq!(w.world_map().last_clicked_pin(), 1);
    let (wm_id, _) = w.world_map().primary().expect("primary map");
    assert!(w.world_map().pins_of(wm_id).next().unwrap().1.recently_activated());
    assert!(w.party_state().hold);
    let tree = hook.tree.lock();
    assert_eq!(tree.get("GUI.UnknownFakeAttribute"), None);
    assert!(tree.missing.contains("SetValue:GUI.UnknownFakeAttribute"));
}

/// During Character Creation (`front_end == 1`), `dispatch` must route `GUI.HideFullScreenGUI`,
/// `GameModeController.ExitToStartMenu`, and `GUICharGen.CharGenUpdateBeard` to `chargen_messages` instead of letting
/// `screen_messages` shadow them (issue #697).
#[test]
fn chargen_hide_exit_and_update_beard_are_not_shadowed_by_screen_messages() {
    use paragon_core::gui::panels::appearance::Slider;

    let (mut app, mut hook, _, _) = party_movie();
    hook.movie = "chargen".into();
    {
        let mut tree = hook.tree.lock();
        tree.front_end = 1;
        tree.appearance.sliders.push(Slider {
            id: 0x2A, // BEARD_SLIDER
            name: "Beard".into(),
            group: 2,
            value: 0.0,
            edited: None,
            stored: 0.0,
            min: 0.0,
            max: 1.0,
            integral: false,
        });
    }
    let lend = hook.lend.clone();
    {
        let mut spare = None;
        let _loan = Lending::new(&lend, app.world_mut(), &mut spare);
        // Move Beard slider > 1e-6 and dispatch `CharGenUpdateBeard`.
        hook.fscommand("SetValue", "GUICharGen.AppearanceSliders.0.Value 0.5");
        hook.send_message("GUICharGen.CharGenUpdateBeard");
        assert!(hook.tree.lock().appearance.beard);

        // Reset Beard slider to 0 and dispatch `CharGenUpdateBeard`.
        hook.fscommand("SetValue", "GUICharGen.AppearanceSliders.0.Value 0");
        hook.send_message("GUICharGen.CharGenUpdateBeard");
        assert!(!hook.tree.lock().appearance.beard);

        // `GUI.HideFullScreenGUI` in `front_end == 1` must invoke `FinishSceneFromGame` on `chargen`.
        hook.send_message("GUI.HideFullScreenGUI");
        assert!(
            hook.tree
                .lock()
                .invokes
                .iter()
                .any(|inv| inv.movie == "chargen" && inv.method == "FinishSceneFromGame"),
            "chargen HideFullScreenGUI must not be shadowed by screen_messages"
        );

        // `GameModeController.ExitToStartMenu` in `front_end == 1` must route to chargen handler and set `to_start_menu`.
        hook.send_message("GameModeController.ExitToStartMenu");
        assert!(hook.tree.lock().to_start_menu);
    }
}
