//! Forward live client options to the rules through host orders.

use bevy::prelude::*;
use paragon_core::app::host_orders::HostOrders;

/// The client options the scripts read, ordered to the rules (core's `HostOrders`, made the world's at the frame's
/// head): the graphics detail (`GetGraphicsDetailLevel`, 0x00654CE0), AutoPauseCombat (+0xB8), ShowSpecialMoveFloaties
/// (+0xF8) and PlotAssist (+0xA8) of `ClientOptions` (0x00C32938), each read by its getter at the call, so as the
/// Options screen has them now and not as an OK last kept them (core's `Options::script_read`): given each frame from
/// the interface's options, which hold the screen's changes (a new world after a load has its own start values until
/// the next head); before those are loaded, the player's DragonAge.ini with Paragon's kept changes over it
/// (options.rs), read once.
#[cfg(feature = "gui")]
pub(super) fn client_options(
    tree: Option<Res<crate::ui::gui::SharedTree>>,
    mut orders: ResMut<HostOrders>,
    settings: Option<Res<crate::settings::Settings>>,
    mut start: Local<Option<paragon_core::gui::panels::options::ScriptRead>>,
) {
    let live = tree.and_then(|tree| {
        let t = tree.0.lock().unwrap();
        t.options.loaded().then(|| t.options.script_read())
    });
    let read = live.unwrap_or_else(|| {
        *start.get_or_insert_with(|| {
            crate::ui::options::load_from(settings.as_ref().and_then(|s| s.options_file.as_deref())).script_read()
        })
    });
    orders.set_client_options(read);
}

/// [`client_options`] without the interface: no screen changes an option, so the files' values, read once.
#[cfg(not(feature = "gui"))]
pub(super) fn client_options(
    mut orders: ResMut<HostOrders>,
    settings: Option<Res<crate::settings::Settings>>,
    mut start: Local<Option<paragon_core::gui::panels::options::ScriptRead>>,
) {
    let read = *start.get_or_insert_with(|| {
        crate::ui::options::load_from(settings.as_ref().and_then(|s| s.options_file.as_deref())).script_read()
    });
    orders.set_client_options(read);
}

/// The client option `ShowTutorials` (DragonAge.ini [GameOptions], gui_options.rs's `apply` loads the options) ordered
/// to the tutorials' control (core's `HostOrders`, made the world's at the frame's head); on until the options are
/// loaded, as the game starts. Without the interface (PARAGON_GUI=off) there is no tree, and the option stays on.
#[cfg(feature = "gui")]
pub(super) fn tutorial_option(
    tree: Option<Res<crate::ui::gui::SharedTree>>,
    interface: Res<paragon_core::gui::Interface>,
    mut orders: ResMut<HostOrders>,
    settings: Option<Res<crate::settings::Settings>>,
    mut loaded: Local<bool>,
) {
    let Some(tree) = tree else { return };
    let mut t = tree.0.lock().unwrap();
    if t.options.loaded() {
        // The training modes seen (ClientOptions +0x1C8, which `SetTrainingMode` 0x00692E90 adds to on leaving a mode
        // and saves, 0x00692F1A..0x00692F6C): kept in Paragon's own options file, never the game's DragonAge.ini. Read
        // once and ordered to the world, then written when the world's word moves.
        const SEEN: &str = "GameOptions.CompletedTraining";

        orders.set_show_tutorials(t.options.number("GameOptions.ShowTutorials") != 0.0);
        let stored = t
            .options
            .get(&["GameOptions", "CompletedTraining"])
            .and_then(|s| s.parse::<u32>().ok());
        if !*loaded {
            *loaded = true;
            orders.add_completed_training(stored.unwrap_or(0));
        }
        // The world's word as the next head leaves it: what it holds joined with what is ordered and not yet taken.
        let completed = interface.completed_training | orders.completed_training_waiting();
        if stored != Some(completed) && (stored.is_some() || completed != 0) {
            t.options.set(SEEN, &completed.to_string());
            crate::ui::options::commit_to(
                &mut t.options,
                settings.as_ref().and_then(|s| s.options_file.as_deref()),
            );
        }
    }
}
