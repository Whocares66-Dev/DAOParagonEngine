use super::*;
use crate::math::{Quat, Vec3};
use std::cell::RefCell;
use std::path::PathBuf;

use super::super::target_of;

/// `UpdateCharacterPortrait` for a game whose folder is `folder`, an unnamed one named "Aeducan": what it answers,
/// the folder after it and the directories it made.
fn portrait(
    folder: Option<&str>,
    paper_creature: bool,
    portrait_renderer: bool,
    screenshot_paperdoll: bool,
    made: bool,
) -> (CharacterPortrait, Option<String>, Vec<PathBuf>) {
    let mut folder = folder.map(str::to_owned);
    let dirs = RefCell::new(Vec::new());
    let answer = update_character_portrait(
        &mut folder,
        Path::new("players"),
        || "Aeducan".to_owned(),
        |path| {
            dirs.borrow_mut().push(path.to_path_buf());
            made
        },
        paper_creature,
        portrait_renderer,
        screenshot_paperdoll,
    );
    (answer, folder, dirs.into_inner())
}

fn file(folder: &str, name: &str) -> PathBuf {
    ["players", folder, name].iter().collect()
}

/// UpdateCharacterPortrait 0x007B2AF0: CreateCharacterFolder (0x007B2B3E) comes before the paper creature's test
/// (0x007B2B4F), so a paperdoll with no creature still has the folder made, and asks for no picture.
#[test]
fn update_character_portrait_0x007b2af0_makes_the_folder_with_no_paper_creature() {
    let (answer, folder, dirs) = portrait(None, false, true, true, true);
    assert_eq!(answer, CharacterPortrait::default());
    assert_eq!(folder.as_deref(), Some("Aeducan"));
    assert_eq!(dirs, [Path::new("players").join("Aeducan")]);
}

/// CreateCharacterFolder 0x00645FC0 from 0x007B2B3E: a game with no hero folder (+0x2C zero) is given an unused
/// name (0x00645FFC), which stays the game's, and `<players><folder>` is made (0x0064608F).
#[test]
fn update_character_portrait_0x007b2af0_names_a_game_with_no_folder() {
    let (answer, folder, dirs) = portrait(None, true, true, true, true);
    assert_eq!(folder.as_deref(), Some("Aeducan"));
    assert_eq!(dirs, [Path::new("players").join("Aeducan")]);
    assert_eq!(
        answer.screenshot.map(|r| r.path),
        Some(file("Aeducan", "Aeducan.jpg")),
        "the pictures go in the folder just named"
    );
}

/// CreateCharacterFolder 0x00645FC0: a game that has its folder keeps the name (JNZ at 0x00645FF5, no new name
/// asked for); the folder is made again and the pictures are named by it.
#[test]
fn update_character_portrait_0x007b2af0_keeps_a_folder_the_game_has() {
    let mut folder = Some("Cousland2".to_owned());
    let dirs = RefCell::new(Vec::new());
    let answer = update_character_portrait(
        &mut folder,
        Path::new("players"),
        || panic!("a named folder is not named again"),
        |path| {
            dirs.borrow_mut().push(path.to_path_buf());
            true
        },
        true,
        true,
        true,
    );
    assert_eq!(folder.as_deref(), Some("Cousland2"));
    assert_eq!(dirs.into_inner(), [Path::new("players").join("Cousland2")]);
    assert_eq!(
        answer.portrait.map(|r| r.path),
        Some(file("Cousland2", "Cousland2_portrait.png"))
    );
    assert_eq!(
        answer.screenshot.map(|r| r.path),
        Some(file("Cousland2", "Cousland2.jpg"))
    );
}

/// SavePortraitImage 0x007F3AB0 from 0x007B2B76: the paper creature's portrait renderer queues
/// `<players><folder>\<folder>_portrait.png` (the suffix 0x00B21CA4) in format 3, PNG (0x007F3C5E).
#[test]
fn update_character_portrait_0x007b2af0_asks_the_portrait_as_a_png() {
    let (answer, ..) = portrait(Some("Tabris"), true, true, false, true);
    assert_eq!(
        answer.portrait,
        Some(Request {
            path: file("Tabris", &format!("Tabris{PORTRAIT_FILE_SUFFIX}.png")),
            format: ImageFormat::Png,
        })
    );
    assert_eq!(PORTRAIT_FILE_SUFFIX, "_portrait");
}

/// 0x007B2B63 taken: a paper creature with no portrait renderer has no portrait asked for, and the figure's picture
/// is asked for all the same.
#[test]
fn update_character_portrait_0x007b2af0_no_portrait_renderer_asks_no_portrait() {
    let (answer, ..) = portrait(Some("Tabris"), true, false, true, true);
    assert_eq!(answer.portrait, None);
    assert!(answer.screenshot.is_some());
}

/// 0x007B2C94 to 0x007B2D22: the screenshot paperdoll's renderer queues `<players><folder>\<folder>.jpg`
/// (0x00B06A64) in format 4, JPG (0x007B2CB7).
#[test]
fn update_character_portrait_0x007b2af0_asks_the_figure_as_a_jpg() {
    let (answer, ..) = portrait(Some("Mahariel"), true, false, true, true);
    assert_eq!(
        answer.screenshot,
        Some(Request {
            path: file("Mahariel", "Mahariel.jpg"),
            format: ImageFormat::Jpg,
        })
    );
}

/// 0x007B2C9B taken: with no screenshot paperdoll (+0x30C null) no `.jpg` is asked for, with a portrait or without.
#[test]
fn update_character_portrait_0x007b2af0_no_screenshot_paperdoll_asks_no_jpg() {
    for portrait_renderer in [false, true] {
        let (answer, ..) = portrait(Some("Mahariel"), true, portrait_renderer, false, true);
        assert_eq!(answer.screenshot, None);
        assert_eq!(answer.portrait.is_some(), portrait_renderer);
    }
}

/// 0x007B2B43: CreateCharacterFolder's answer is dropped, so a folder that could not be made changes nothing asked.
#[test]
fn update_character_portrait_0x007b2af0_asks_the_pictures_where_the_folder_was_not_made() {
    let (failed, ..) = portrait(Some("Amell"), true, true, true, false);
    let (made, ..) = portrait(Some("Amell"), true, true, true, true);
    assert!(failed.portrait.is_some() && failed.screenshot.is_some());
    assert_eq!(failed, made);
}

/// 0x007C01CB: with no paper creature (+0x5C null) the function leaves at once: no screenshot paperdoll, the
/// counter as it was, no draw of `rand`.
#[test]
fn update_char_gen_screenshot_0x007c0190_does_nothing_with_no_paper_creature() {
    let mut doll = Paperdoll::new(|| 0);
    let (mut index, mut draws) = (7, 0);
    let asked = doll.update_char_gen_screenshot(false, &mut index, || {
        draws += 1;
        0
    });
    assert!(!asked);
    assert!(doll.screenshot.is_none());
    assert_eq!((index, draws), (7, 0));
}

/// 0x007C01D3 to 0x007C0255: the first call makes the screenshot paperdoll (+0x30C), its target named
/// `CharGenScreenshot` and the counter's value in decimal, and raises the counter (0x007C022F). 0x007C01D9: with
/// the screenshot paperdoll made already the making is jumped over: the same one and its name are kept, the counter
/// is not raised and `rand` is not drawn again. 0x007C021E to 0x007C022F: the counter is the function's static
/// (0x00C38BE4), so another paperdoll's first screenshot takes the next count.
#[test]
fn update_char_gen_screenshot_0x007c0190_makes_the_paperdoll_named_by_the_counter_once() {
    let mut doll = Paperdoll::new(|| 0);
    assert!(doll.screenshot.is_none(), "0x007C0141: none as constructed");
    let mut index = 12;
    assert!(doll.update_char_gen_screenshot(true, &mut index, || 0));
    let screenshot = doll.screenshot.as_ref().expect("made");
    assert_eq!(screenshot.target, "CharGenScreenshot12");
    assert_eq!(screenshot.target, format!("{CHAR_GEN_SCREENSHOT_NAME}12"));
    assert_eq!(index, 13);

    let mut doll = Paperdoll::new(|| 0);
    let (mut index, mut draws) = (0, 0);
    for _ in 0..3 {
        assert!(doll.update_char_gen_screenshot(true, &mut index, || {
            draws += 1;
            0
        }));
    }
    assert_eq!(doll.screenshot.as_ref().expect("made").target, "CharGenScreenshot0");
    assert_eq!((index, draws), (1, 1), "later calls keep the one paperdoll");

    let mut index = 0;
    let names: Vec<String> = (0..3)
        .map(|_| {
            let mut doll = Paperdoll::new(|| 0);
            doll.update_char_gen_screenshot(true, &mut index, || 0);
            doll.screenshot.expect("made").target
        })
        .collect();
    assert_eq!(
        names,
        ["CharGenScreenshot0", "CharGenScreenshot1", "CharGenScreenshot2"]
    );
    assert_eq!(index, 3);
}

/// 0x007C030B: the second paperdoll is the constructor's (0x007BFE10): its figure at the origin turned 30 degrees,
/// and one draw of `rand` for its twitch's wait (`rand() % 0x28` + 10 seconds).
#[test]
fn update_char_gen_screenshot_0x007c0190_constructs_the_second_paperdoll() {
    let mut doll = Paperdoll::new(|| 0);
    let (mut index, mut draws) = (0, 0);
    doll.update_char_gen_screenshot(true, &mut index, || {
        draws += 1;
        45
    });
    let second = &doll.screenshot.as_ref().expect("made").doll;
    assert_eq!(draws, 1);
    assert_eq!(second.position, Vec3::ZERO);
    assert_eq!(second.orientation, Quat::from_yaw_pitch_roll(30.0, 0.0, 0.0));
    assert_eq!(second.twitch_in, 15.0);
    assert!(second.screenshot.is_none(), "the second paperdoll has none of its own");
}

/// 0x007C0362 and 0x007C0453: the scene is not drawn each frame (+0x10 cleared) and each call puts its draw-once
/// flag up (+0x11), so it is active (`IsActive` 0x00537F40) until drawn (`ClearDrawFlag` 0x00537F60), and a later
/// call puts the flag up again.
#[test]
fn update_char_gen_screenshot_0x007c0190_draws_the_scene_once_a_call() {
    let mut doll = Paperdoll::new(|| 0);
    let mut index = 0;
    doll.update_char_gen_screenshot(true, &mut index, || 0);
    let screenshot = doll.screenshot.as_mut().expect("made");
    assert!(screenshot.is_active());
    screenshot.clear_draw_flag();
    assert!(!screenshot.is_active(), "+0x10 is clear: drawn once, not each frame");
    doll.update_char_gen_screenshot(true, &mut index, || 0);
    assert!(doll.screenshot.as_ref().expect("kept").is_active());
    // A call with no paper creature leaves the flag as it is.
    doll.screenshot.as_mut().expect("kept").clear_draw_flag();
    doll.update_char_gen_screenshot(false, &mut index, || 0);
    assert!(!doll.screenshot.as_ref().expect("kept").is_active());
}

/// 0x007C0275, 0x007C0270: the target is 0x100 across and 0x200 down; 0x007C034C to 0x007C0391: the renderer
/// clears to four zeros; 0x007C0379: the scene's +0x8C is set.
#[test]
fn update_char_gen_screenshot_0x007c0190_target_is_256_by_512_cleared_transparent_keeping_alpha() {
    assert_eq!(CHAR_GEN_SCREENSHOT_SIZE, (256, 512));
    assert_eq!(CHAR_GEN_SCREENSHOT_CLEAR_COLOR, [0.0, 0.0, 0.0, 0.0]);
    assert!(std::hint::black_box(CHAR_GEN_SCREENSHOT_KEEPS_ALPHA));
}

/// `SetCreature` (0x007BC110 at 0x007C03FC) ends in `UpdateCamera(0)` (0x007BC5B1) on a paperdoll in mode 0: the
/// whole-body target of creation's game mode from the origin, with no shift along the camera's x axis
/// (`s_bodyShiftScale` is mode 1's alone), so the camera has the figure's x.
#[test]
fn update_char_gen_screenshot_0x007c0190_frames_the_figure_in_the_middle() {
    let mut doll = Paperdoll::new(|| 0);
    let mut index = 0;
    doll.update_char_gen_screenshot(true, &mut index, || 0);
    let camera = doll.screenshot.as_ref().expect("made").camera();
    let stage = target_of(Vec3::ZERO, 0, None).expect("preset 0 has a target");
    assert_eq!(camera.orientation, stage.orientation);
    assert_eq!(camera.pivot, stage.pivot);
    assert_eq!(camera.pivot, Vec3::new(0.0, 0.0, 0.95));
    // The stage's camera is this one shifted 0.7 m along the orientation's x axis.
    let unshifted = stage.place + stage.orientation.x_axis() * -0.7;
    assert!(camera.place.distance_squared(unshifted) < 1e-10);
    assert!(camera.place.x.abs() < 1e-5, "in the middle: {}", camera.place.x);
    assert!((stage.place.x.abs() - 0.7).abs() < 1e-5, "the stage's is 0.7 m aside");
}

/// `UpdateCharacterPortrait` (0x007B2AF0) tests +0x30C at 0x007B2C94: once this function has made the screenshot
/// paperdoll the figure's `.jpg` is asked for, and not before.
#[test]
fn update_char_gen_screenshot_0x007c0190_gives_update_character_portrait_its_jpg() {
    let mut doll = Paperdoll::new(|| 0);
    let (before, ..) = portrait(Some("Tabris"), true, true, doll.screenshot.is_some(), true);
    assert_eq!(before.screenshot, None);
    let mut index = 0;
    doll.update_char_gen_screenshot(true, &mut index, || 0);
    let (after, ..) = portrait(Some("Tabris"), true, true, doll.screenshot.is_some(), true);
    assert_eq!(after.screenshot.expect("asked").format, ImageFormat::Jpg);
}
