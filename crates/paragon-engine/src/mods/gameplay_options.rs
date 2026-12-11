//! Native Paragon tab Gameplay options (`Gameplay` → `Controlled character tactics`) and live sync into
//! `paragon_core`'s [`ControlledTactics`] resource.

use bevy::prelude::*;
use paragon_core::ai::tactics::controlled::ControlledTactics;
use paragon_plugin::options::{ModOptionEntry, ModOptionSection, ModOptionsColumn, ModOptionsRegistry, ModOptionsTab};

/// Mod ID used to register and persist Paragon's built-in Gameplay options (`mods/paragon_gameplay.ini`).
pub const GAMEPLAY_MOD_ID: &str = "paragon_gameplay";
/// Option key for automatic combat tactics on the controlled character.
pub const KEY_CONTROLLED_TACTICS: &str = "ControlledCharacterTactics";

/// Registers the native **Gameplay → Controlled character tactics** checkbox on the Paragon options tab.
pub(crate) fn register_options(registry: Option<ResMut<ModOptionsRegistry>>) {
    let Some(mut registry) = registry else {
        return;
    };
    registry.register_section(ModOptionSection {
        mod_id: GAMEPLAY_MOD_ID.to_owned(),
        title: "Gameplay".to_owned(),
        tab: ModOptionsTab::Paragon,
        column: Some(ModOptionsColumn::Left),
        entries: vec![ModOptionEntry::toggle(
            KEY_CONTROLLED_TACTICS,
            "Controlled character tactics",
            "Automatically run party tactics for the currently controlled character during combat.",
            false,
        )],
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

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_plugin::options::ModOptionsTab;

    #[test]
    fn gameplay_option_registers_on_paragon_tab_and_syncs_live_and_restores_defaults() {
        let mut app = App::new();
        app.init_resource::<ModOptionsRegistry>()
            .init_resource::<ControlledTactics>()
            .add_systems(Startup, register_options)
            .add_systems(Update, sync_controlled_tactics);

        app.update();
        assert!(!app.world().resource::<ControlledTactics>().enabled());
        assert_eq!(
            app.world()
                .resource::<ModOptionsRegistry>()
                .get_bool(GAMEPLAY_MOD_ID, KEY_CONTROLLED_TACTICS),
            Some(false)
        );

        app.world_mut()
            .resource_mut::<ModOptionsRegistry>()
            .set_bool(GAMEPLAY_MOD_ID, KEY_CONTROLLED_TACTICS, true);
        app.update();
        assert!(app.world().resource::<ControlledTactics>().enabled());

        // Restore Defaults on Tab::Paragon (group 1) resets the toggle back to false.
        let retained = app
            .world_mut()
            .resource_mut::<ModOptionsRegistry>()
            .restore_tab_defaults(ModOptionsTab::Paragon, true);
        assert!(retained.is_empty());
        app.update();
        assert!(!app.world().resource::<ControlledTactics>().enabled());
    }
}
