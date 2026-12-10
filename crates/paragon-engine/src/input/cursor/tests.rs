use super::CursorPlugin;
use super::assets::{CUR, CursorWrite, Cursors, NAMES};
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

/// The hotspot of the custom cursor `SetCursorByName` sets for `name` in the client area with the cursor free; None
/// for none or a system bounce.
fn set(cursors: &mut Cursors, name: &str) -> Option<(u16, u16)> {
    match cursors.set_cursor_by_name(name, true, false) {
        Some(CursorWrite::Custom(c)) => Some(c.hotspot),
        Some(CursorWrite::BounceSystem) | None => None,
    }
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

/// 0x00415490 lower-cases the name (0x004C3970) before its lookup.
#[test]
fn set_cursor_by_name_0x00415490_matches_the_name_in_any_case() {
    let mut cursors = two_cursors();
    assert_eq!(set(&mut cursors, "STANDARD"), Some((1, 1)));
    assert_eq!(set(&mut cursors, "HaNd"), Some((2, 2)));
}

/// 0x00415490 puts ".cur" (0x00AE0218) on only a name whose last four characters differ from it (0x004C0E80), so a
/// name given with it, in any case, finds the same cursor.
#[test]
fn set_cursor_by_name_0x00415490_takes_a_name_ending_in_cur_as_it_is() {
    let mut cursors = two_cursors();
    assert_eq!(set(&mut cursors, &format!("hand{CUR}")), Some((2, 2)));
    assert_eq!(set(&mut cursors, "Standard.CUR"), Some((1, 1)));
    assert_eq!(set(&mut cursors, &format!("hand{CUR}{CUR}")), None);
}

/// 0x00415490: a name not loaded finds the map's null default (0x006003E0, +0x28 zeroed at 0x00416964): nothing
/// set, the last cursor kept.
#[test]
fn set_cursor_by_name_0x00415490_passes_over_a_name_with_no_cursor() {
    let mut cursors = two_cursors();
    assert_eq!(set(&mut cursors, "hand"), Some((2, 2)));
    assert_eq!(set(&mut cursors, "invalid_move"), None);
    assert_eq!(set(&mut cursors, ""), None);
    assert_eq!(set(&mut cursors, "hand"), None);
}

/// 0x00415490 compares the cursor found with the last set (+0x90, 0x00415546), not the names: the same cursor
/// written otherwise is passed over.
#[test]
fn set_cursor_by_name_0x00415490_passes_over_the_cursor_last_set() {
    let mut cursors = two_cursors();
    assert_eq!(set(&mut cursors, "hand"), Some((2, 2)));
    assert_eq!(set(&mut cursors, "hand"), None);
    assert_eq!(set(&mut cursors, "HAND"), None);
    assert_eq!(set(&mut cursors, "Hand.cur"), None);
}

/// 0x00415490 sets a loaded cursor differing from the last (0x0041554F) and remembers it (0x00415555).
#[test]
fn set_cursor_by_name_0x00415490_sets_and_remembers_a_different_cursor() {
    let mut cursors = two_cursors();
    assert_eq!(set(&mut cursors, "hand"), Some((2, 2)));
    assert_eq!(set(&mut cursors, STANDARD), Some((1, 1)));
    assert_eq!(set(&mut cursors, "hand"), Some((2, 2)));
    assert_eq!(set(&mut cursors, "hand"), None);
}

/// No cursor is set at first (+0x90 zeroed at 0x00416969): the first set of any loaded cursor applies.
#[test]
fn set_cursor_by_name_0x00415490_applies_the_first_cursor() {
    assert_eq!(set(&mut two_cursors(), STANDARD), Some((1, 1)));
    assert_eq!(set(&mut two_cursors(), "hand"), Some((2, 2)));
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
    for name in ["Hand", "ibeam", " Hand2 ", STANDARD] {
        let kept = std::mem::take(&mut over.cursor);
        over.cursor = interface_default(true, None, Some(s(name)), false, kept);
        assert_eq!(set_cursor("", &over.cursor), name);
    }
}

/// `GUISystem::SetDefaultCursorName` 0x005239B0 stores an empty name as it is, with no fall back to "standard": the
/// empty name `GUISystem::SetCursor` 0x00523960 is given then hands on the empty name.
#[test]
fn set_default_cursor_name_0x005239b0_stores_an_empty_name_as_empty() {
    let mut over = crate::ui::hud::PointerOverGui::default();
    let kept = std::mem::take(&mut over.cursor);
    over.cursor = interface_default(true, None, Some(s("")), false, kept);
    assert_eq!(over.cursor, "");
    assert_eq!(set_cursor("", &over.cursor), "");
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
        .insert_resource(crate::world::level::GameDir(game.to_owned()))
        .add_plugins(CursorPlugin);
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

/// 0x00415740 puts the cursor in the map under the name lower-cased (0x004C3970 at 0x0041584D, insert at
/// 0x00415863), so `SetCursorByName` 0x00415490 finds it by the name in any case.
#[test]
fn load_cursor_file_0x00415740_maps_the_cursor_by_its_lower_case_name() {
    let mut app = loaded_from("case", &[("target_creatureLock.cur", two_by_two_cur())]);
    let mut cursors = app.world_mut().remove_resource::<Cursors>().unwrap();
    assert!(cursors.by_name.contains_key("target_creaturelock"));
    assert_eq!(set(&mut cursors, "TARGET_CREATURELOCK"), Some((1, 0)));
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

/// Every file of `LoadCursors`' list, readable, plus `extra`.
fn every_cursor_file_and(extra: &[(&str, Vec<u8>)]) -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<(String, Vec<u8>)> = NAMES.iter().map(|n| (format!("{n}{CUR}"), two_by_two_cur())).collect();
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
    let mut want: Vec<String> = NAMES.iter().map(|n| n.to_ascii_lowercase()).collect();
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

/// When the platform window resets the displayed cursor behind winit's back (e.g. macOS AppKit resetting `NSCursor`
/// on cursor ungrab/unhide, focus regain, resize, move, or pointer re-entry), `mark_stale` bounces through the system
/// cursor for one frame when the same cursor name is requested so winit's `view.cursor_icon() == cursor` check does
/// not short-circuit, then restores the custom cursor on the next frame and skips steady frames again.
#[test]
fn stale_cursor_bounces_then_reapplies_same_name_and_skips_steady_frames() {
    let mut cursors = two_cursors();
    assert_eq!(set(&mut cursors, STANDARD), Some((1, 1)));
    assert_eq!(set(&mut cursors, STANDARD), None);
    cursors.mark_stale();
    assert!(
        cursors.set_cursor_by_name(STANDARD, true, true).is_none(),
        "held orbit still suppresses cursor writes and preserves the stale bounce"
    );
    assert!(
        matches!(
            cursors.set_cursor_by_name(STANDARD, true, false),
            Some(CursorWrite::BounceSystem)
        ),
        "first free frame emits a system bounce so winit invalidates macOS cursor rects"
    );
    assert!(
        cursors.set_cursor_by_name(STANDARD, true, false).is_none(),
        "a second apply in the same frame does not clobber the pending system bounce"
    );
    cursors.begin_frame();
    assert_eq!(
        set(&mut cursors, STANDARD),
        Some((1, 1)),
        "next frame restores the custom cursor once winit holds the bounced system icon"
    );
    assert_eq!(
        set(&mut cursors, STANDARD),
        None,
        "subsequent steady frames skip redundant writes again"
    );
}

/// If a stale cursor immediately switches to a different cursor name, winit already sees a distinct `NSCursor` so no
/// system bounce is needed.
#[test]
fn stale_cursor_switching_to_different_name_applies_directly_without_bounce() {
    let mut cursors = two_cursors();
    assert_eq!(set(&mut cursors, STANDARD), Some((1, 1)));
    cursors.mark_stale();
    assert_eq!(set(&mut cursors, "hand"), Some((2, 2)));
    assert_eq!(set(&mut cursors, "hand"), None);
}

/// If the desired cursor changes on the same frame a system bounce was already emitted, keep the bounce intact for
/// that frame and install the newly requested cursor on the next frame.
#[test]
fn cursor_change_during_bounce_frame_applies_new_cursor_next_frame() {
    let mut cursors = two_cursors();
    assert_eq!(set(&mut cursors, STANDARD), Some((1, 1)));
    cursors.mark_stale();
    assert!(matches!(
        cursors.set_cursor_by_name(STANDARD, true, false),
        Some(CursorWrite::BounceSystem)
    ));
    assert!(cursors.set_cursor_by_name("hand", true, false).is_none());
    cursors.begin_frame();
    assert_eq!(set(&mut cursors, "hand"), Some((2, 2)));
    assert_eq!(set(&mut cursors, "hand"), None);
}
