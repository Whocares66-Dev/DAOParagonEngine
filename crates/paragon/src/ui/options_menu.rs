//! The Options screen (issue #19): the game's own `optionsmenu` movie over the options (options.rs, which says where the values
//! are from and what takes effect).

use crate::audio::mixer::Volumes;
use crate::ui::gui::SharedTree;
use crate::ui::options::Options;
use bevy::prelude::*;

/// The options' messages. False where the message is not one (a hide of the screen is let on to the screen's handling, after
/// the values not kept are put back).
pub fn message(message: &str, tree: &SharedTree) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    match name {
        "ClientOptions.SetClientOptionMessage" => {
            if let Some((option, value)) = args.split_once(' ') {
                tree.0.lock().unwrap().options.set(option, value);
            }
            true
        }
        "ClientOptions.CommitOptions" => {
            tree.0.lock().unwrap().options.commit();
            true
        }
        "ClientOptions.RestoreDefaults" => {
            let group = args.trim().parse().unwrap_or(-1);
            tree.0.lock().unwrap().options.restore(group);
            true
        }
        "GameModeController.HideGUIScreen" | "HideGuiScene" if matches!(args.trim(), "Options" | "OptionsMenu") => {
            tree.0.lock().unwrap().options.revert();
            false
        }
        _ => false,
    }
}

/// Reads the options at the start and hands what Paragon acts on to the game: the difficulty, the sound volumes.
pub fn apply(
    tree: Res<SharedTree>,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<crate::scripting::ScriptWorld>,
    mut volumes: ResMut<Volumes>,
) {
    let mut t = tree.0.lock().unwrap();
    if !t.options.loaded() {
        t.options = Options::load();
    }
    if t.keys.is_empty() {
        t.keys = default_keys(&install.0);
    }
    let window = t.resolution;
    t.options.set_window(window);
    let difficulty = t.options.difficulty();
    if world.0.interface.game_difficulty != difficulty {
        world.0.interface.game_difficulty = difficulty;
    }
    let want = Volumes::from_options(&t.options);
    if *volumes != want {
        *volumes = want;
    }
    t.subtitles = t.options.subtitles();
}

/// The keys the game starts with, by action: keymap.gda (table 292), whose rows are `<Action>_0` and `_1` and whose en-us column
/// is the key as an ini name.
fn default_keys(install: &daolib_sys::Index) -> std::collections::HashMap<String, [String; 2]> {
    let mut keys: std::collections::HashMap<String, [String; 2]> = std::collections::HashMap::new();
    for row in install.worksheet_rows(292).unwrap_or_default() {
        let text = |column: &str| {
            install
                .worksheet_cell(292, row, column)
                .ok()
                .and_then(|c| c.text().map(str::to_owned))
                .unwrap_or_default()
        };
        let label = text("Label");
        if let Some((action, slot)) = label.rsplit_once('_')
            && let Ok(slot) = slot.parse::<usize>()
            && slot < 2
        {
            keys.entry(action.to_owned()).or_default()[slot] = crate::ui::tree::key_text(&text("en-us"));
        }
    }
    keys
}
