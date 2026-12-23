//! Native Paragon tab Gameplay options (`Gameplay` → `Controlled character tactics`, `Detailed stats`), live sync
//! into `paragon_core`'s [`ControlledTactics`] and [`DetailedStats`] resources, and the `DragonAge.ini`-backed
//! **Interface → Skip intro movies** toggle descriptor.

use bevy::prelude::*;
use paragon_core::ai::tactics::controlled::ControlledTactics;
use paragon_core::gui::detailed_stats::DetailedStats;
use paragon_plugin::options::{ModOptionEntry, ModOptionSection, ModOptionsColumn, ModOptionsRegistry, ModOptionsTab};
use paragon_plugin::paragon_gui::options_movie::Toggle;

/// Mod ID used to register and persist Paragon's built-in Gameplay options (`[Gameplay]` in `paragon.ini`).
pub const GAMEPLAY_MOD_ID: &str = "paragon_gameplay";
/// Option key for automatic combat tactics on the controlled character.
pub const KEY_CONTROLLED_TACTICS: &str = "ControlledCharacterTactics";
/// Option key for dynamic detailed stat, ability, and item breakdowns in tooltips.
pub const KEY_DETAILED_STATS: &str = "DetailedStats";
/// Vanilla client option key (`[Movies] DisableIntroMovies` in `DragonAge.ini`, on by default) exposed on the
/// Paragon tab under **Interface → Skip intro movies** (above **UI Scale**).
pub const KEY_DISABLE_INTRO_MOVIES: &str = "Movies.DisableIntroMovies";

/// Native toggle descriptor for `[Movies] DisableIntroMovies` injected into the Paragon tab's `Interface` section
/// above `UI Scale`, reading and writing `DragonAge.ini` directly without duplicating the setting in `paragon.ini`.
pub(crate) fn intro_movies_toggle() -> Toggle {
    Toggle {
        option: KEY_DISABLE_INTRO_MOVIES.to_owned(),
        label: "Skip intro movies".to_owned(),
        tooltip: "Skip the EA and BioWare logo movies before the Start Menu.".to_owned(),
    }
}

/// Registers the native **Gameplay** checkboxes on the Paragon options tab.
pub(crate) fn register_options(registry: Option<ResMut<ModOptionsRegistry>>) {
    let Some(mut registry) = registry else {
        return;
    };
    registry.register_section(ModOptionSection {
        mod_id: GAMEPLAY_MOD_ID.to_owned(),
        title: "Gameplay".to_owned(),
        tab: ModOptionsTab::Paragon,
        column: Some(ModOptionsColumn::Left),
        entries: vec![
            ModOptionEntry::toggle(
                KEY_CONTROLLED_TACTICS,
                "Controlled character tactics",
                "Run tactics automatically for the controlled character.",
                false,
            ),
            ModOptionEntry::toggle(
                KEY_DETAILED_STATS,
                "Detailed stats",
                "Show in-depth breakdowns of attributes, talents, etc.",
                false,
            ),
        ],
    });
}

/// Synchronizes `Gameplay -> Controlled character tactics` into [`ControlledTactics`] live.
pub(crate) fn sync_controlled_tactics(
    registry: Option<Res<ModOptionsRegistry>>,
    controlled: Option<ResMut<ControlledTactics>>,
) {
    let (Some(registry), Some(mut controlled)) = (registry, controlled) else {
        return;
    };
    let Some(enabled) = registry.get_bool(GAMEPLAY_MOD_ID, KEY_CONTROLLED_TACTICS) else {
        return;
    };
    if controlled.enabled() != enabled {
        controlled.set_enabled(enabled);
    }
}

/// Synchronizes `Gameplay -> Detailed stats` into [`DetailedStats`] live.
pub(crate) fn sync_detailed_stats(registry: Option<Res<ModOptionsRegistry>>, detailed: Option<ResMut<DetailedStats>>) {
    let (Some(registry), Some(mut detailed)) = (registry, detailed) else {
        return;
    };
    let Some(enabled) = registry.get_bool(GAMEPLAY_MOD_ID, KEY_DETAILED_STATS) else {
        return;
    };
    if detailed.enabled() != enabled {
        detailed.set_enabled(enabled);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_plugin::options::ModOptionsTab;

    #[test]
    fn gameplay_option_registers_on_paragon_tab_and_syncs_live_and_restores_defaults() {
        let mut app = App::new();
        app.init_resource::<ModOptionsRegistry>()
            .init_resource::<ControlledTactics>()
            .init_resource::<DetailedStats>()
            .add_systems(Startup, register_options)
            .add_systems(Update, (sync_controlled_tactics, sync_detailed_stats));

        app.update();
        assert!(!app.world().resource::<ControlledTactics>().enabled());
        assert!(!app.world().resource::<DetailedStats>().enabled());
        assert_eq!(
            app.world()
                .resource::<ModOptionsRegistry>()
                .get_bool(GAMEPLAY_MOD_ID, KEY_CONTROLLED_TACTICS),
            Some(false)
        );
        assert_eq!(
            app.world()
                .resource::<ModOptionsRegistry>()
                .get_bool(GAMEPLAY_MOD_ID, KEY_DETAILED_STATS),
            Some(false)
        );

        app.world_mut()
            .resource_mut::<ModOptionsRegistry>()
            .set_bool(GAMEPLAY_MOD_ID, KEY_CONTROLLED_TACTICS, true);
        app.world_mut()
            .resource_mut::<ModOptionsRegistry>()
            .set_bool(GAMEPLAY_MOD_ID, KEY_DETAILED_STATS, true);
        app.update();
        assert!(app.world().resource::<ControlledTactics>().enabled());
        assert!(app.world().resource::<DetailedStats>().enabled());

        // Restore Defaults on Tab::Paragon (group 1) resets both toggles back to false.
        let retained = app
            .world_mut()
            .resource_mut::<ModOptionsRegistry>()
            .restore_tab_defaults(ModOptionsTab::Paragon, true);
        assert!(retained.is_empty());
        app.update();
        assert!(!app.world().resource::<ControlledTactics>().enabled());
        assert!(!app.world().resource::<DetailedStats>().enabled());
    }

    #[cfg(feature = "gui")]
    #[test]
    fn skip_intro_movies_toggle_defaults_on_and_updates_dragon_age_ini_in_place() {
        use crate::ui::gui::SharedTree;
        use crate::ui::options_menu::message_with_options;
        use paragon_core::gui::panels::options::Options;

        let dir = std::env::temp_dir().join(format!("paragon_intro_movies_opt_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dragon_age_ini = dir.join("DragonAge.ini");

        let game_ini = "[Settings]\nIniVersion=1040\n\n[Movies]\n0=dragon_age_ea_logo.bik\n1=dragon_age_main.bik\n";
        std::fs::write(&dragon_age_ini, game_ini).unwrap();

        let tree = SharedTree::default();
        tree.lock().options = Options::from_texts(Some(game_ini), None);
        // On by default when absent from DragonAge.ini.
        assert_eq!(
            tree.lock().options.get(&["Movies", "DisableIntroMovies"]).as_deref(),
            Some("1")
        );
        assert!(tree.lock().options.startup_movies().is_empty());

        // Unchecking the toggle writes DisableIntroMovies=0 into DragonAge.ini in-place, preserving other keys.
        assert!(message_with_options(
            "ClientOptions.SetClientOptionMessage Movies.DisableIntroMovies 0",
            &tree,
            None,
            Some(&dragon_age_ini),
        ));
        assert_eq!(tree.lock().options.startup_movies().len(), 2);
        assert!(message_with_options(
            "ClientOptions.CommitOptions",
            &tree,
            None,
            Some(&dragon_age_ini),
        ));
        let written = std::fs::read_to_string(&dragon_age_ini).unwrap();
        assert!(written.contains("IniVersion=1040"), "got:\n{written}");
        assert!(written.contains("DisableIntroMovies=0"), "got:\n{written}");
        assert!(written.contains("0=dragon_age_ea_logo.bik"), "got:\n{written}");

        // Restore Defaults on the Paragon tab (group 1) resets `Movies.DisableIntroMovies` back to 1 (on by default).
        assert!(message_with_options(
            "ClientOptions.RestoreDefaults 1",
            &tree,
            None,
            Some(&dragon_age_ini),
        ));
        assert!(tree.lock().options.startup_movies().is_empty());
        assert!(message_with_options(
            "ClientOptions.CommitOptions",
            &tree,
            None,
            Some(&dragon_age_ini),
        ));
        let restored = std::fs::read_to_string(&dragon_age_ini).unwrap();
        assert!(restored.contains("DisableIntroMovies=1"), "got:\n{restored}");
        assert!(!restored.contains("DisableIntroMovies=0"), "got:\n{restored}");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
