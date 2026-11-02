//! The Options screen (issue #19): the game's own `optionsmenu` movie over the options (options.rs, which says where the values
//! are from and what takes effect).

use crate::audio::mixer::Volumes;
use crate::ui::gui::SharedTree;
use crate::ui::options::Options;
use bevy::prelude::*;

/// The options' messages. False where the message is not one.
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
        _ => false,
    }
}

/// The screen's show and close (`GUIOptions::OnShow` 0x0072EBE0, `Close` 0x0072EC00): a show takes the live values as the backup,
/// and every close puts it back, however the screen went: its own Cancel and OK (the OK has committed, so it changes nothing),
/// a hide, a Tab to another screen, a mode's pop. The values are read each frame (`apply`), so the revert takes effect with the
/// next. (The exe re-applies the controls, audio and video groups at the close; Paragon acts on the volumes and the
/// difficulty only.)
pub fn show_and_close(tree: Res<SharedTree>, mut was_up: Local<bool>) {
    let mut t = tree.0.lock().unwrap();
    let up = t.up(crate::ui::tree::Screen::Options);
    if up && !*was_up {
        t.options.backup();
    } else if !up && *was_up {
        t.options.revert();
    }
    *was_up = up;
}

/// Reads the options at the start and hands what Paragon acts on to the game: the difficulty, the sound volumes.
pub fn apply(
    tree: Res<SharedTree>,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<crate::scripting::ScriptWorld>,
    mut volumes: ResMut<Volumes>,
    mut gamma: ResMut<crate::render::display_gamma::GammaOption>,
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
    // The Gamma option, applied to the whole picture (0x00412F1B, render/display_gamma.rs).
    let want = crate::render::display_gamma::GammaOption(crate::render::display_gamma::gamma_of_slider(
        t.options.number("VideoOptions.Gamma"),
    ));
    if *gamma != want {
        *gamma = want;
    }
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
