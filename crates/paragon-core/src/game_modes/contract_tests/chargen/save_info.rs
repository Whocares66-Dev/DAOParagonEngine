//! Character creation's requirements: the review page's Save, the hero written as a character file
//! (`GUICharGen::HandleMessage_CharGenSaveInfoMessage` 0x007371C0).

use super::*;
use crate::game_modes::chargen::gui_char_gen::{
    SAVE_INFO_SCENE, SaveInfoStep, chr_path, handle_message_char_gen_save_info_message,
};
use std::path::{Path, PathBuf};

/// The PLAYERS alias's folder the host hands the handler.
const PLAYERS: &str = "players";

/// A new game whose hero is a creature of that name.
fn hero_named(name: &str) -> World {
    let (mut w, hero) = hero_at_row(1);
    w.get_mut(hero).unwrap().name.text = Some(name.into());
    w
}

/// Whether the game mode controller has its character-creation mode.
#[derive(Clone, Copy, PartialEq)]
enum CreationMode {
    Up,
    Gone,
}

/// Whether the hero's folder could be made.
#[derive(Clone, Copy, PartialEq)]
enum Folder {
    Made,
    NotMade,
}

/// The Save message run on `w` with the game's hero folder `folder`: the steps, the folder after, the folders asked
/// made.
fn save_info(
    w: &World,
    mode: CreationMode,
    folder: Option<&str>,
    made: Folder,
) -> (Vec<SaveInfoStep>, Option<String>, Vec<PathBuf>) {
    let mut folder = folder.map(str::to_owned);
    let mut asked = Vec::new();
    let steps = handle_message_char_gen_save_info_message(
        w,
        mode == CreationMode::Up,
        &mut folder,
        Path::new(PLAYERS),
        || "Fresh".to_owned(),
        |path| {
            asked.push(path.to_path_buf());
            made == Folder::Made
        },
    );
    (steps, folder, asked)
}

/// When the review page's Save comes, the character creation screen shall immediately show scene 0x24, make the folder,
/// write the pictures where it was made, write the file, close the scene. [CharGenSaveInfo 0x007371C0: 0x0073722A,
/// CreateCharacterFolder 0x00645FC0 at 0x0073723E, 0x00737245, RefreshPaperdoll 0x00719490 at 0x00737249, WriteCharFile
/// at 0x0073739F, 0x007373FD, 0x0073742A]
#[test]
fn the_save_shows_the_scene_makes_the_folder_writes_pictures_and_file_then_closes() {
    struct Case<'a> {
        case: &'a str,
        made: Folder,
        steps: Vec<SaveInfoStep>,
    }
    fn row<'a>(case: &'a str, made: Folder, steps: Vec<SaveInfoStep>) -> Case<'a> {
        Case { case, made, steps }
    }

    let w = hero_named("Ana");
    let file = Some(Path::new(PLAYERS).join("Ana").join("Ana.chr"));

    #[rustfmt::skip]
    let cases = [
        row("the folder made", Folder::Made, vec![SaveInfoStep::ShowScene(0x24), SaveInfoStep::RefreshPaperdoll, SaveInfoStep::WriteCharFile(file.clone()), SaveInfoStep::CloseScene(0x24)]),
        row("the folder not made", Folder::NotMade, vec![SaveInfoStep::ShowScene(0x24), SaveInfoStep::WriteCharFile(file), SaveInfoStep::CloseScene(0x24)]),
    ];
    for Case { case, made, steps } in cases {
        assert_eq!(save_info(&w, CreationMode::Up, Some("Ana"), made).0, steps, "{case}");
    }
    assert_eq!(SAVE_INFO_SCENE, 0x24);
}

/// When the review page's Save comes in character creation, the character creation screen shall immediately name the
/// game's hero folder where it has none and make `<players>\<folder>` once. [CharGenSaveInfo 0x007371C0:
/// CreateCharacterFolder 0x00645FC0 at 0x0073723E]
#[test]
fn the_save_names_and_makes_the_heros_folder() {
    struct Case {
        case: &'static str,
        before: Option<&'static str>,
        after: &'static str,
    }
    const fn row(case: &'static str, before: Option<&'static str>, after: &'static str) -> Case {
        Case { case, before, after }
    }
    const CASES: [Case; 2] = [
        row("no folder", None, "Fresh"),
        row("a folder kept", Some("Kept"), "Kept"),
    ];

    let w = hero_named("Ana");
    for Case { case, before, after } in CASES {
        let (_, folder, asked) = save_info(&w, CreationMode::Up, before, Folder::Made);
        assert_eq!(folder.as_deref(), Some(after), "{case}");
        assert_eq!(asked, [Path::new(PLAYERS).join(after)], "{case}");
    }
}

/// When the review page's Save comes, the character creation screen shall immediately write `<players>\<folder>\<hero's
/// name>.chr`, "Hero" for no hero creature, none for a name no file can have. [CharGenSaveInfo 0x007371C0:
/// Aliases::Find 0x004CA8D0, 0x00737305, 0x0073726C, 0x0073726E..0x0073727B, 0x007372D0.. 0x0073738B, 0x00B04D58,
/// 0x00B1B258; fopen in WriteCharFile 0x007BFC27]
#[test]
fn the_save_writes_the_file_named_by_the_hero_in_the_games_folder() {
    struct Case<'a> {
        case: &'a str,
        w: World,
        folder: Option<&'a str>,
        file: Option<PathBuf>,
    }
    fn row<'a>(case: &'a str, w: World, folder: Option<&'a str>, file: Option<PathBuf>) -> Case<'a> {
        Case { case, w, folder, file }
    }

    let players = Path::new(PLAYERS);
    let hero_gone = {
        let (mut w, hero) = hero_at_row(1);
        w.destroy(hero);
        w
    };

    #[rustfmt::skip]
    let cases = [
        row("the hero's name", hero_named("Ana Maria"), Some("AnaMaria1"), Some(players.join("AnaMaria1").join("Ana Maria.chr"))),
        row("a folder named in the call", hero_named("Ana Maria"), None, Some(players.join("Fresh").join("Ana Maria.chr"))),
        row("no hero creature", hero_gone, Some("Kept"), Some(players.join("Kept").join("Hero.chr"))),
        row("an empty name as it is", hero_named(""), Some("Kept"), Some(players.join("Kept").join(".chr"))),
        row("a name no file can have", hero_named("../x"), Some("Kept"), None),
    ];
    for Case { case, w, folder, file } in cases {
        let (steps, ..) = save_info(&w, CreationMode::Up, folder, Folder::Made);
        let written = steps.iter().find_map(|s| match s {
            SaveInfoStep::WriteCharFile(path) => Some(path.clone()),
            _ => None,
        });
        assert_eq!(written, Some(file), "{case}");
    }
}

/// If the game mode controller has no character-creation mode, then the character creation screen shall immediately do
/// nothing for the review page's Save: no scene, no folder named or made, no file. [CharGenSaveInfo 0x007371C0:
/// 0x00737217]
#[test]
fn the_save_outside_creation_does_nothing() {
    let w = hero_named("Ana");
    let (steps, folder, asked) = save_info(&w, CreationMode::Gone, None, Folder::Made);
    assert!(steps.is_empty());
    assert_eq!(folder, None);
    assert!(asked.is_empty());
}

/// CharGenSaveInfo (0x007371C0, 0x0073726C..0x0073738B) uses the creature's name in the player's folder.
/// Without a hero it uses Hero. The host must also reject names that could escape the folder.
#[test]
fn the_character_file_is_named_for_the_hero_in_the_players_folder() {
    let players = Path::new("players");
    for (folder, name, file) in [
        ("AnaMaria1", Some("Ana Maria"), Some("AnaMaria1/Ana Maria.chr")),
        ("Fresh", Some("Ana Maria"), Some("Fresh/Ana Maria.chr")),
        ("Kept", None, Some("Kept/Hero.chr")),
        ("Kept", Some(""), Some("Kept/.chr")),
        ("Kept", Some("../x"), None),
    ] {
        assert_eq!(
            chr_path(players, folder, name),
            file.map(|p| players.join(p)),
            "{name:?}"
        );
    }
}
