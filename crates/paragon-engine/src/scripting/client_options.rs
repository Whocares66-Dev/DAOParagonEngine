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
) {
    let Some(tree) = tree else { return };
    let mut t = tree.0.lock().unwrap();
    if t.options.loaded() {
        // The training modes seen (ClientOptions +0x1C8, which `SetTrainingMode` 0x00692E90 adds to on leaving a mode
        // and saves, 0x00692F1A..0x00692F6C): kept in Paragon's own options file, never the game's DragonAge.ini.
        // Monotonically unioned between the stored options and the live world so module unloads or fresh worlds never
        // clear persisted training bits.
        const SEEN: &str = "GameOptions.CompletedTraining";

        orders.set_show_tutorials(t.options.number("GameOptions.ShowTutorials") != 0.0);
        let stored = t
            .options
            .get(&["GameOptions", "CompletedTraining"])
            .and_then(|s| s.parse::<u32>().ok());
        let stored_bits = stored.unwrap_or(0);
        let known_in_world = interface.completed_training | orders.completed_training_waiting();
        let missing_in_world = stored_bits & !known_in_world;
        if missing_in_world != 0 {
            orders.add_completed_training(missing_in_world);
        }
        let completed = stored_bits | known_in_world;
        if stored != Some(completed) && (stored.is_some() || completed != 0) {
            t.options.set(SEEN, &completed.to_string());
            crate::ui::options::commit_to(
                &mut t.options,
                settings.as_ref().and_then(|s| s.options_file.as_deref()),
            );
        }
    }
}

#[cfg(all(test, feature = "gui"))]
mod tests {
    use super::*;
    use crate::settings::Settings;
    use crate::ui::gui::SharedTree;
    use paragon_core::gui::Interface;
    use paragon_core::gui::panels::options::Options;

    #[test]
    fn tutorial_option_never_wipes_stored_completed_training_and_unions_new_bits() {
        let unique = format!("paragon_test_completed_training_{}.ini", std::process::id());
        let options_path = std::env::temp_dir().join(unique);
        let _ = std::fs::remove_file(&options_path);

        let tree = SharedTree::default();
        tree.lock().options = Options::from_texts(None, Some("[GameOptions]\nCompletedTraining=5\n"));

        let mut app = App::new();
        app.insert_resource(tree.clone())
            .insert_resource(Interface::default())
            .init_resource::<HostOrders>()
            .insert_resource(Settings {
                options_file: Some(options_path.clone()),
                ..Default::default()
            })
            .add_systems(Update, tutorial_option);

        // Fresh/unloaded world with completed_training == 0 must receive stored bits and never wipe them to 0.
        app.update();
        assert_eq!(app.world().resource::<HostOrders>().completed_training_waiting(), 5);
        assert_eq!(
            tree.lock().options.get(&["GameOptions", "CompletedTraining"]),
            Some("5".to_owned())
        );
        assert!(!options_path.exists(), "no disk rewrite when stored bits already match");

        // Even after a second frame where world still has 0 (e.g. another unload), stored bits are re-ordered.
        app.world_mut().insert_resource(HostOrders::default());
        app.update();
        assert_eq!(app.world().resource::<HostOrders>().completed_training_waiting(), 5);
        assert_eq!(
            tree.lock().options.get(&["GameOptions", "CompletedTraining"]),
            Some("5".to_owned())
        );

        // Completing a new training bit merges monotonically with stored bits and persists the union.
        app.world_mut().resource_mut::<Interface>().completed_training = 0b1000;
        app.update();
        assert_eq!(
            tree.lock().options.get(&["GameOptions", "CompletedTraining"]),
            Some("13".to_owned())
        );
        let written = std::fs::read_to_string(&options_path).expect("options file written");
        assert!(written.contains("CompletedTraining=13"), "got: {written}");
        let _ = std::fs::remove_file(&options_path);
    }
}
