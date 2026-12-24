use super::assets::Cursors;
use super::register;
use bevy::prelude::*;
use bevy::window::CustomCursorImage;
use paragon_core::input::cursor::{STANDARD, interface_default, set_cursor};

fn s(v: &str) -> String {
    v.to_owned()
}

// The fixture of core's `input::cursor` tests, for the files written here.
/// A 2 x 2 8-bit cursor file: palette black and white, the top-left pixel masked, hotspot (1, 0).
fn two_by_two_cur() -> Vec<u8> {
    let mut b = vec![0u8, 0, 2, 0, 1, 0];
    // The entry: 2 x 2, 0 colours, hotspot 1, 0, size, offset 22.
    b.extend([2, 2, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 22, 0, 0, 0]);
    // BITMAPINFOHEADER: 40, 2 wide, 4 high (two of colour), 1 plane, 8 bits, no compression, 2 colours used.
    let mut header = vec![0u8; 40];
    header[0] = 40;
    header[4] = 2;
    header[8] = 4;
    header[12] = 1;
    header[14] = 8;
    header[32] = 2;
    b.extend(header);
    b.extend([0, 0, 0, 0, 255, 255, 255, 0]);
    // The colours, bottom row first (white, black), then the top (black, white); rows padded to 4 bytes.
    b.extend([1, 0, 0, 0, 0, 1, 0, 0]);
    // The mask, bottom row first (none), then the top (the first pixel).
    b.extend([0, 0, 0, 0, 0x80, 0, 0, 0]);
    b
}

/// Two loaded cursors, told apart by their hotspots: "standard" (1, 1) and "hand" (2, 2).
fn two_cursors() -> Cursors {
    let mut cursors = Cursors::default();
    for (name, spot) in [(STANDARD, 1), ("hand", 2)] {
        cursors.by_name.insert(
            s(name),
            CustomCursorImage {
                hotspot: (spot, spot),
                ..default()
            },
        );
    }
    cursors
}

/// The hotspot of the cursor `SetCursorByName` sets for `name` in the client area with the cursor free; None for
/// none.
fn set(cursors: &mut Cursors, name: &str) -> Option<(u16, u16)> {
    cursors.set_cursor_by_name(name, true, false).map(|c| c.hotspot)
}

/// 0x00415490: with the pointer outside the client area (+0x9C clear, 0x004154C3), or while the orbit holds the
/// cursor (+0x5E, 0x004154D4), nothing is set and the last cursor stays, so setting it again inside is still passed
/// over.
#[test]
fn set_cursor_by_name_0x00415490_sets_nothing_outside_the_client_area_or_while_the_orbit_holds_the_cursor() {
    for (in_client, held) in [(false, false), (true, true)] {
        let mut cursors = two_cursors();
        assert_eq!(set(&mut cursors, STANDARD), Some((1, 1)));
        assert!(cursors.set_cursor_by_name("hand", in_client, held).is_none());
        assert_eq!(set(&mut cursors, STANDARD), None);
        assert_eq!(set(&mut cursors, "hand"), Some((2, 2)));
    }
}

/// SetCursorByName (0x00415490) folds case and supplies exactly one missing .cur suffix.
#[test]
fn cursor_lookup_accepts_case_and_optional_extension() {
    for (name, expected) in [
        (STANDARD, Some((1, 1))),
        ("hand", Some((2, 2))),
        ("STANDARD", Some((1, 1))),
        ("HaNd", Some((2, 2))),
        ("hand.cur", Some((2, 2))),
        ("Standard.CUR", Some((1, 1))),
        ("hand.cur.cur", None),
    ] {
        assert_eq!(set(&mut two_cursors(), name), expected, "{name}");
    }
}

/// SetCursorByName (0x00415490) leaves the previous handle on a miss and skips redundant sets.
#[test]
fn cursor_changes_only_for_a_different_loaded_handle() {
    for (middle, expected, last) in [
        (["invalid_move", ""], [None, None], "hand"),
        (["hand", "HAND"], [None, None], "Hand.cur"),
        ([STANDARD, "hand"], [Some((1, 1)), Some((2, 2))], "hand"),
    ] {
        let mut cursors = two_cursors();
        assert_eq!(set(&mut cursors, "hand"), Some((2, 2)));
        assert_eq!(middle.map(|name| set(&mut cursors, name)), expected, "{middle:?}");
        assert_eq!(set(&mut cursors, last), None);
    }
}

/// `GUISystem::SetCursor` 0x00523960 into 0x00415490: the empty name is the interface's cursor, set as that name;
/// an interface cursor left empty reaches the set as the empty name, which no cursor has.
#[test]
fn set_cursor_by_name_0x00415490_sets_the_interface_cursor_for_the_empty_name() {
    let mut cursors = two_cursors();
    assert_eq!(set(&mut cursors, set_cursor("", "Hand")), Some((2, 2)));
    assert_eq!(set(&mut cursors, set_cursor("", "")), None);
    assert_eq!(set(&mut cursors, set_cursor("", STANDARD)), Some((1, 1)));
}

/// `GUISystem::SetDefaultCursorName` 0x005239B0 copies the name it is given whole into +0x104, over whatever was
/// there: the next empty name `GUISystem::SetCursor` 0x00523960 is given hands on exactly that name.
#[test]
fn set_default_cursor_name_0x005239b0_replaces_the_interface_cursor_whole() {
    let mut over = crate::ui::hud::PointerOverGui::default();
    for name in ["Hand", "ibeam", " Hand2 ", STANDARD, ""] {
        let kept = std::mem::take(&mut over.cursor);
        over.cursor = interface_default(true, None, Some(s(name)), false, kept);
        assert_eq!(over.cursor, name);
        assert_eq!(set_cursor("", &over.cursor), name);
    }
}

/// `GUISystem`'s constructor makes +0x104 "standard" (0x00524379): before the interface sets one, the empty name
/// sets "standard".
#[test]
fn set_cursor_0x00523960_gives_standard_before_the_interface_sets_its_cursor() {
    let over = crate::ui::hud::PointerOverGui::default();
    assert_eq!(over.cursor, STANDARD);
    assert_eq!(set_cursor("", &over.cursor), "standard");
}

/// A game folder of its own for the test `tag`, its cursors folder made.
fn game_folder(tag: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    let game = std::env::temp_dir().join(format!("paragon-cursor-{tag}-{}", std::process::id()));
    let folder = game.join("packages").join("core").join("data").join("cursors");
    std::fs::create_dir_all(&folder).unwrap();
    (game, folder)
}

/// The cursors' plugin over the game folder `game`, its start-up not yet run.
fn cursor_app(game: &std::path::Path) -> App {
    let mut app = App::new();
    app.init_resource::<Assets<Image>>()
        .insert_resource(crate::world::level::GameDir(game.to_owned()));
    register(&mut app);
    app
}

/// `CreateMainWindow` (0x00416760) loads the cursor set (`LoadCursors` 0x004158C0, at 0x004168B5) as the window is
/// made, at start-up: before any frame's update, the install's cursors are in the map by their lower-case names,
/// and a name whose file is missing is left out.
#[test]
fn the_cursors_are_loaded_at_start_up() {
    let (game, folder) = game_folder("test");
    std::fs::write(folder.join("standard.cur"), two_by_two_cur()).unwrap();
    std::fs::write(folder.join("target_creatureLock.cur"), two_by_two_cur()).unwrap();
    let mut app = cursor_app(&game);
    assert!(app.world().resource::<Cursors>().by_name.is_empty());
    app.world_mut().run_schedule(Startup);
    let cursors = app.world().resource::<Cursors>();
    let _ = std::fs::remove_dir_all(&game);
    let mut names: Vec<&str> = cursors.by_name.keys().map(String::as_str).collect();
    names.sort_unstable();
    assert_eq!(names, ["standard", "target_creaturelock"]);
    assert_eq!(cursors.by_name["standard"].hotspot, (1, 0));
}

/// An app whose game folder holds `files` (name, bytes) in the cursors folder, its start-up run: the cursors
/// loaded.
fn loaded_from(tag: &str, files: &[(&str, Vec<u8>)]) -> App {
    let (game, folder) = game_folder(tag);
    for (name, bytes) in files {
        std::fs::write(folder.join(name), bytes).unwrap();
    }
    let mut app = cursor_app(&game);
    app.world_mut().run_schedule(Startup);
    let _ = std::fs::remove_dir_all(&game);
    app
}

/// 0x00415740 reads the file from the alias `CURSORS:` (0x00AE0224, packages/core/data/cursors): a file of a
/// cursor's name elsewhere in the game folder is not loaded.
#[test]
fn load_cursor_file_0x00415740_reads_from_the_cursors_folder() {
    let (game, folder) = game_folder("folder");
    let data = folder.parent().expect("the data folder");
    std::fs::write(data.join("hand.cur"), two_by_two_cur()).unwrap();
    std::fs::write(game.join("standard.cur"), two_by_two_cur()).unwrap();
    std::fs::write(folder.join("attack.cur"), two_by_two_cur()).unwrap();
    let mut app = cursor_app(&game);
    app.world_mut().run_schedule(Startup);
    let _ = std::fs::remove_dir_all(&game);
    let names: Vec<&str> = app
        .world()
        .resource::<Cursors>()
        .by_name
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(names, ["attack"]);
}

/// 0x00415740 loads with `LoadImageW(.., IMAGE_CURSOR, 0, 0, LR_LOADFROMFILE)` (0x00415827): the cursor is the
/// file's own size, 2 x 2 here, with the file's own hotspot (1, 0).
#[test]
fn load_cursor_file_0x00415740_keeps_the_files_size_and_hotspot() {
    let app = loaded_from("size", &[("standard.cur", two_by_two_cur())]);
    let cursor = &app.world().resource::<Cursors>().by_name[STANDARD];
    assert_eq!(cursor.hotspot, (1, 0));
    let image = app.world().resource::<Assets<Image>>().get(&cursor.handle).unwrap();
    assert_eq!((image.width(), image.height()), (2, 2));
}

/// 0x00415740: a file `LoadImageW` cannot read gives a null handle (0x0041583A), which `SetCursorByName` 0x00415490
/// passes over, keeping the last cursor; the other names still load.
#[test]
fn load_cursor_file_0x00415740_leaves_an_unreadable_file_without_a_cursor() {
    let mut app = loaded_from(
        "bad",
        &[("standard.cur", two_by_two_cur()), ("hand.cur", vec![1, 2, 3, 4])],
    );
    let mut cursors = app.world_mut().remove_resource::<Cursors>().unwrap();
    assert_eq!(set(&mut cursors, STANDARD), Some((1, 0)));
    assert_eq!(set(&mut cursors, "hand"), None);
    assert_eq!(set(&mut cursors, "attack"), None);
    assert_eq!(set(&mut cursors, STANDARD), None);
}

/// File stems passed to LoadCursorFile by PlatformWin32::LoadCursors (GOG 0x004158C0).
const CURSOR_STEMS: [&str; 69] = [
    "area_transition",
    "area_transition_pressed",
    "attack",
    "attack_pressed",
    "chest",
    "chest_pressed",
    "close",
    "close_pressed",
    "converse",
    "converse_pressed",
    "destroy",
    "destroy_pressed",
    "dialog",
    "dialog_pressed",
    "disabled_unlock",
    "disabled_unlock_pressed",
    "disarm",
    "disarm_pressed",
    "door",
    "door_pressed",
    "dragging",
    "examine",
    "examine_pressed",
    "flip_cover",
    "flip_cover_pressed",
    "hand",
    "hand2",
    "ibeam",
    "ibeam_pressed",
    "invalid",
    "invalid_pressed",
    "invalid_move",
    "open",
    "open_inventory",
    "open_inventory_pressed",
    "open_pressed",
    "panning",
    "panning1",
    "panning1_h",
    "panning1_v",
    "panning_h",
    "panning_v",
    "party_member",
    "standard",
    "standard_pressed",
    "standard_targeting",
    "standard_targeting_pressed",
    "target_circle",
    "target_circle_invalid",
    "target_circle_pressed",
    "target_cone",
    "target_cone_invalid",
    "target_cone_pressed",
    "target_creature",
    "target_creatureLock",
    "target_creatureLock_pressed",
    "target_creature_invalid",
    "target_creature_pressed",
    "target_inactive",
    "target_pressed",
    "topple",
    "topple_pressed",
    "trigger_trap",
    "trigger_trap_pressed",
    "unlock",
    "unlock_pressed",
    "use",
    "use_pressed",
    "hidden_cursor",
];

/// Every file of `LoadCursors`' list, readable, plus `extra`.
fn every_cursor_file_and(extra: &[(&str, Vec<u8>)]) -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<(String, Vec<u8>)> = CURSOR_STEMS
        .iter()
        .map(|n| (format!("{n}.cur"), two_by_two_cur()))
        .collect();
    files.extend(extra.iter().map(|(n, b)| (n.to_string(), b.clone())));
    files
}

/// The sorted names of the cursors loaded at start-up from a cursors folder holding `files`.
fn loaded_names(tag: &str, files: &[(String, Vec<u8>)]) -> Vec<String> {
    let files: Vec<(&str, Vec<u8>)> = files.iter().map(|(n, b)| (n.as_str(), b.clone())).collect();
    let app = loaded_from(tag, &files);
    let mut names: Vec<String> = app.world().resource::<Cursors>().by_name.keys().cloned().collect();
    names.sort_unstable();
    names
}

/// 0x004158C0 loads exactly its 69 names (0x00AE0744 down to 0x00AE0238), each through 0x00415740: a `.cur` in the
/// folder that is not on the list is not loaded.
#[test]
fn load_cursors_0x004158c0_loads_exactly_its_list() {
    let files = every_cursor_file_and(&[("extra.cur", two_by_two_cur())]);
    let names = loaded_names("list", &files);
    let mut want: Vec<String> = CURSOR_STEMS.iter().map(|n| n.to_ascii_lowercase()).collect();
    want.sort_unstable();
    assert_eq!(names.len(), 69);
    assert_eq!(names, want);
}

/// 0x004158C0 calls 0x00415740 for each name whatever the last did: a missing file and an unreadable one leave only
/// their own names out.
#[test]
fn load_cursors_0x004158c0_goes_on_past_a_file_that_fails() {
    let mut files = every_cursor_file_and(&[]);
    files.retain(|(n, _)| n != "dragging.cur");
    files[0].1 = vec![1, 2, 3];
    let names = loaded_names("fail", &files);
    assert_eq!(names.len(), 67);
    assert!(!names.iter().any(|n| n == "dragging" || n == "area_transition"));
    assert!(names.iter().any(|n| n == "area_transition_pressed"));
    assert!(names.iter().any(|n| n == "hidden_cursor"));
}

/// 0x004158C0's mixed-case names (target_creatureLock 0x00AE0354, target_creatureLock_pressed 0x00AE0334) go into
/// the map lower-cased by 0x00415740, so `SetCursorByName` 0x00415490 finds them by any case.
#[test]
fn load_cursors_0x004158c0_maps_its_mixed_case_names_lower_cased() {
    let files: Vec<(&str, Vec<u8>)> = vec![
        ("target_creatureLock.cur", two_by_two_cur()),
        ("target_creatureLock_pressed.cur", two_by_two_cur()),
    ];
    let mut app = loaded_from("mixed", &files);
    let mut cursors = app.world_mut().remove_resource::<Cursors>().unwrap();
    let mut names: Vec<&str> = cursors.by_name.keys().map(String::as_str).collect();
    names.sort_unstable();
    assert_eq!(names, ["target_creaturelock", "target_creaturelock_pressed"]);
    assert_eq!(set(&mut cursors, "target_creatureLock_pressed"), Some((1, 0)));
    assert_eq!(set(&mut cursors, "TARGET_CREATURELOCK"), Some((1, 0)));
}

#[test]
fn paused_cut_hides_cursor_on_switch_and_after_motion() {
    use bevy::window::{CursorIcon, CustomCursor, PrimaryWindow};
    use paragon_core::gui::GameMode;
    let mut app = App::new();
    paragon_core::world::World::install(app.world_mut());
    app.add_plugins(crate::modes::ModesPlugin);
    crate::input::bindings::test_bindings(&mut app);
    // The production pick orders shape selection after the current pointer sample.
    crate::input::controls::register(&mut app);
    register(&mut app);
    let mut cursors = two_cursors();
    cursors.by_name.insert(
        "hidden_cursor".into(),
        CustomCursorImage {
            hotspot: (3, 3),
            ..default()
        },
    );
    app.insert_resource(crate::world::level::Install(crate::test_support::empty_install()))
        .insert_resource(cursors)
        .init_resource::<crate::scripting::ScriptCache>()
        .init_resource::<crate::conversation::dialogue::Dialogue>()
        .init_resource::<crate::conversation::dialogue::barks::Barks>()
        .init_resource::<crate::conversation::dialogue::open_conversation::OpenAt>()
        .init_resource::<crate::conversation::cutscene::Cutscenes>()
        .init_resource::<crate::ui::hud::PointerOverGui>()
        .init_resource::<Time>()
        .init_resource::<Time<Virtual>>()
        .init_resource::<Time<crate::frame::Frame>>()
        .init_schedule(Update);
    let world = app.world_mut();
    world.resource_mut::<Time<Virtual>>().pause();
    let window = world.spawn((PrimaryWindow, Window::default())).id();
    // GameMode::Enter reads the last polled cursor. Publish a real switch after the
    // pointer sample, since forcing the controller's state skips the enter entirely.
    world
        .get_mut::<Window>(window)
        .unwrap()
        .set_cursor_position(Some(Vec2::splat(50.0)));
    world.run_schedule(PreUpdate);
    paragon_core::world::World::from_ecs_mut(world).load_cutscene("cut".into(), Vec::new());
    let switch = crate::conversation::mode_host::begin_frame(world, 0.0, 0.0, 0.0)
        .unwrap()
        .switched()
        .unwrap();
    assert_eq!(switch.entered, GameMode::Cutscene);
    crate::modes::publish_switch(world, switch);
    let mut step = |x, ms| {
        world
            .get_mut::<Window>(window)
            .unwrap()
            .set_cursor_position(Some(Vec2::new(x, 50.0)));
        world
            .resource_mut::<Time<crate::frame::Frame>>()
            .advance_by(std::time::Duration::from_millis(ms));
        world.run_schedule(PreUpdate);
        world.run_schedule(Update);
        match world.get::<CursorIcon>(window) {
            Some(CursorIcon::Custom(CustomCursor::Image(image))) => Some(image.hotspot.0),
            _ => None,
        }
    };
    assert_eq!(
        [step(50.0, 20), step(55.0, 20), step(55.0, 3000), step(55.0, 20)],
        [Some(3), Some(1), Some(1), Some(3)]
    );
}

/// Object cursor `_pressed` resolution (0x0070CDA0) reads gated input 0x49 (`Pre_PerformAction`) rather than the raw
/// mouse button state.
#[test]
fn object_cursor_pressed_reads_gated_pre_perform_action_input() {
    use bevy::window::{CursorIcon, CustomCursor, PrimaryWindow};
    use paragon_core::input::tables::NumberedInput;
    use paragon_core::math::Vec3 as CoreVec3;
    use paragon_core::world::state::object::ObjectType;

    let mut app = App::new();
    paragon_core::world::World::install(app.world_mut());
    register(&mut app);
    let mut cursors = two_cursors();
    for (name, spot) in [("attack", 4), ("attack_pressed", 5)] {
        cursors.by_name.insert(
            name.into(),
            CustomCursorImage {
                hotspot: (spot, spot),
                ..default()
            },
        );
    }
    app.insert_resource(crate::world::level::Install(crate::test_support::empty_install()))
        .insert_resource(cursors)
        .init_resource::<crate::input::Inputs>()
        .init_resource::<crate::input::controls::UnderCursor>()
        .init_resource::<crate::ui::hud::PointerOverGui>()
        .init_resource::<Time<crate::frame::Frame>>()
        .init_resource::<ButtonInput<MouseButton>>();

    let world = app.world_mut();
    let rules = paragon_core::world::World::from_ecs_mut(world);
    let hero = rules.hero();
    let area = rules.place(hero).map_or(0, |p| p.area);
    let group = rules.standing(hero).unwrap().allegiance.group;
    paragon_core::world::objects::script_commands::set_health(
        &mut paragon_core::scripting::delivery::functions(rules).game,
        hero,
        10,
    );
    // The installed world's hero joined the empty party, which selected it (`CCParty::Add` 0x006376A3).
    assert_eq!(paragon_core::game::party::selection::selection(rules), [hero]);
    let enemy = rules.add(ObjectType::Creature, "foe", "foe", area, CoreVec3::new(3.0, 0.0, 0.0));
    rules.standing_mut(enemy).unwrap().allegiance.group = group + 1;
    paragon_core::world::objects::script_commands::set_health(
        &mut paragon_core::scripting::delivery::functions(rules).game,
        enemy,
        10,
    );
    rules.set_group_hostility(group, group + 1, 1);
    paragon_core::game::combat::perception::cache_hostility(rules, enemy);

    let window = world.spawn((PrimaryWindow, Window::default())).id();
    world
        .get_mut::<Window>(window)
        .unwrap()
        .set_cursor_position(Some(Vec2::splat(50.0)));
    *world.resource_mut::<crate::input::controls::UnderCursor>() = crate::input::controls::UnderCursor::Object(enemy);

    let hotspot = |world: &World| match world.get::<CursorIcon>(window) {
        Some(CursorIcon::Custom(CustomCursor::Image(image))) => Some(image.hotspot.0),
        _ => None,
    };

    // Raw RMB pressed while PrePerformAction is not in Inputs (barred by context): must stay "attack".
    world
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Right);
    world.run_schedule(PreUpdate);
    assert_eq!(hotspot(world), Some(4));

    // Gated PrePerformAction held in Inputs (without raw RMB): must resolve "attack_pressed".
    world.resource_mut::<ButtonInput<MouseButton>>().clear();
    world
        .resource_mut::<crate::input::Inputs>()
        .hold(NumberedInput::PrePerformAction);
    world.run_schedule(PreUpdate);
    assert_eq!(hotspot(world), Some(5));
}

#[test]
fn cursor_scaling_scales_vanilla_32px_and_avoids_double_scaling_modded_hd_cursors() {
    use super::assets::{build_cursor_image, scale_cursor};
    use paragon_data::cursor_file::CursorImage;

    let mut images = Assets::<Image>::default();
    let vanilla = vec![CursorImage {
        rgba: vec![255u8; 32 * 32 * 4],
        size: (32, 32),
        hotspot: (4, 6),
    }];
    for (scale, expected_size, expected_spot) in [
        (1.0, (32, 32), (4, 6)),
        (1.5, (48, 48), (6, 9)),
        (2.0, (64, 64), (8, 12)),
    ] {
        let cursor = build_cursor_image(&vanilla, scale, &mut images).unwrap();
        let img = images.get(&cursor.handle).unwrap();
        assert_eq!((img.width(), img.height()), expected_size, "scale {scale}");
        assert_eq!(cursor.hotspot, expected_spot, "scale {scale}");
    }

    // Single-entry 64×64 modded cursor: kept at 64×64 at 1×/1.5×/2×, upscaled only above 2×.
    let modded_64 = vec![CursorImage {
        rgba: vec![255u8; 64 * 64 * 4],
        size: (64, 64),
        hotspot: (8, 10),
    }];
    for (scale, expected_size, expected_spot) in [
        (1.0, (64, 64), (8, 10)),
        (1.5, (64, 64), (8, 10)),
        (2.0, (64, 64), (8, 10)),
        (3.0, (96, 96), (12, 15)),
    ] {
        let cursor = build_cursor_image(&modded_64, scale, &mut images).unwrap();
        let img = images.get(&cursor.handle).unwrap();
        assert_eq!((img.width(), img.height()), expected_size, "modded scale {scale}");
        assert_eq!(cursor.hotspot, expected_spot, "modded scale {scale}");
    }

    // Multi-entry [32, 64] picks 32×32 at 1× and native 64×64 at 2×.
    let multi = vec![
        CursorImage {
            rgba: vec![100u8; 32 * 32 * 4],
            size: (32, 32),
            hotspot: (2, 2),
        },
        CursorImage {
            rgba: vec![200u8; 64 * 64 * 4],
            size: (64, 64),
            hotspot: (4, 4),
        },
    ];
    let at_1x = build_cursor_image(&multi, 1.0, &mut images).unwrap();
    let at_2x = build_cursor_image(&multi, 2.0, &mut images).unwrap();
    assert_eq!(images.get(&at_1x.handle).unwrap().size(), UVec2::splat(32));
    assert_eq!(at_1x.hotspot, (2, 2));
    assert_eq!(images.get(&at_2x.handle).unwrap().size(), UVec2::splat(64));
    assert_eq!(at_2x.hotspot, (4, 4));

    // Premultiplied alpha blending: transparent black next to opaque white must stay white (no dark halo).
    let src = [0, 0, 0, 0, 255, 255, 255, 255];
    let (scaled, size, _) = scale_cursor(&src, (2, 1), (0, 0), 2.0);
    assert_eq!(size, (4, 2));
    for px in scaled.as_chunks::<4>().0 {
        if px[3] > 0 {
            assert_eq!(&px[0..3], &[255, 255, 255], "unexpected dark fringe in {px:?}");
        }
    }
}

#[test]
fn rebuild_for_scale_replaces_image_handles_and_resets_active_cursor() {
    let mut app = loaded_from("rescale", &[("standard.cur", two_by_two_cur())]);
    let old_handle = app.world().resource::<Cursors>().by_name[STANDARD].handle.clone();
    assert_eq!(
        app.world_mut()
            .resource_mut::<Cursors>()
            .set_cursor_by_name(STANDARD, true, false)
            .map(|c| c.hotspot),
        Some((1, 0))
    );

    let previous = app.world_mut().resource_scope(|world, mut cursors: Mut<Cursors>| {
        let mut images = world.resource_mut::<Assets<Image>>();
        cursors.rebuild_for_scale(2.0, &mut images)
    });
    assert_eq!(previous, STANDARD);
    let new_cursor = app.world().resource::<Cursors>().by_name[STANDARD].clone();
    assert_ne!(new_cursor.handle.id(), old_handle.id());
    assert_eq!(new_cursor.hotspot, (2, 0));
    let image = app.world().resource::<Assets<Image>>().get(&new_cursor.handle).unwrap();
    assert_eq!((image.width(), image.height()), (4, 4));
    assert!(app.world().resource::<Assets<Image>>().get(&old_handle).is_none());
    // Active cursor was cleared so the next set_cursor_by_name re-applies the new scaled handle.
    assert_eq!(
        app.world_mut()
            .resource_mut::<Cursors>()
            .set_cursor_by_name(STANDARD, true, false)
            .map(|c| c.hotspot),
        Some((2, 0))
    );
}
