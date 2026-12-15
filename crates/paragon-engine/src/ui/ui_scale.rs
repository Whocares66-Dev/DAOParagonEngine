//! Native Paragon Options registration and live synchronization for resolution-independent [`UiScale`].

use bevy::prelude::*;
use paragon_plugin::gui::UiScale;
use paragon_plugin::options::{ModOptionEntry, ModOptionSection, ModOptionsColumn, ModOptionsRegistry, ModOptionsTab};

/// Mod ID used to register and persist Paragon's built-in UI options (`[UI]` in `paragon.ini`).
pub const UI_MOD_ID: &str = "paragon_ui";
/// Option key for the resolution-independent UI scale preset.
pub const KEY_UI_SCALE: &str = "ui_scale";

const PRESETS: [(&str, UiScale); 6] = [
    (
        "Auto (100%)",
        UiScale {
            auto: true,
            user_scale: 1.0,
        },
    ),
    (
        "Small (75%)",
        UiScale {
            auto: true,
            user_scale: 0.75,
        },
    ),
    (
        "Compact (85%)",
        UiScale {
            auto: true,
            user_scale: 0.85,
        },
    ),
    (
        "Large (115%)",
        UiScale {
            auto: true,
            user_scale: 1.15,
        },
    ),
    (
        "Max (125%)",
        UiScale {
            auto: true,
            user_scale: 1.25,
        },
    ),
    (
        "Original (1:1)",
        UiScale {
            auto: false,
            user_scale: 1.0,
        },
    ),
];

/// Registers the native **Interface → UI Scale** dropdown on the Paragon options tab (left column,
/// under **Gameplay**).
pub(crate) fn register_options(registry: Option<ResMut<ModOptionsRegistry>>) {
    let Some(mut registry) = registry else {
        return;
    };
    let labels = PRESETS.iter().map(|(label, _)| (*label).to_owned()).collect();
    registry.register_section(ModOptionSection {
        mod_id: UI_MOD_ID.to_owned(),
        title: "Interface".to_owned(),
        tab: ModOptionsTab::Paragon,
        column: Some(ModOptionsColumn::Left),
        entries: vec![
            ModOptionEntry::choice(
                KEY_UI_SCALE,
                "UI Scale",
                "Keep the interface the same visual size regardless of game resolution.",
                labels,
                0,
            )
            .dropdown(),
        ],
    });
}

/// Syncs Paragon Options UI Scale selection into [`UiScale`] live so open movies resize immediately.
pub(crate) fn sync_ui_scale(
    registry: Option<Res<ModOptionsRegistry>>,
    mut ui_scale: ResMut<UiScale>,
    mut last_choice: Local<Option<usize>>,
    settings: Option<Res<crate::settings::Settings>>,
) {
    let Some(registry) = registry else {
        return;
    };
    let Some(selected) = registry.get_choice(UI_MOD_ID, KEY_UI_SCALE) else {
        return;
    };
    if last_choice.is_none() {
        *last_choice = Some(selected);
        if settings.is_some_and(|s| s.gui.scale.is_some()) {
            return;
        }
    } else if *last_choice == Some(selected) {
        return;
    } else {
        *last_choice = Some(selected);
    }
    if let Some(&(_, wanted)) = PRESETS.get(selected)
        && *ui_scale != wanted
    {
        *ui_scale = wanted;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paragon_options_ui_scale_syncs_selected_preset_into_resource() {
        let mut app = App::new();
        app.init_resource::<ModOptionsRegistry>()
            .init_resource::<UiScale>()
            .add_systems(Startup, register_options)
            .add_systems(Update, sync_ui_scale);

        app.update();
        let section = app
            .world()
            .resource::<ModOptionsRegistry>()
            .sections()
            .iter()
            .find(|s| s.mod_id == UI_MOD_ID)
            .expect("Interface section registered");
        assert_eq!(section.title, "Interface");
        assert_eq!(section.tab, ModOptionsTab::Paragon);
        assert_eq!(section.column, Some(ModOptionsColumn::Left));
        assert_eq!(
            *app.world().resource::<UiScale>(),
            UiScale {
                auto: true,
                user_scale: 1.0,
            }
        );

        app.world_mut()
            .resource_mut::<ModOptionsRegistry>()
            .set_choice(UI_MOD_ID, KEY_UI_SCALE, 3);
        app.update();
        assert_eq!(
            *app.world().resource::<UiScale>(),
            UiScale {
                auto: true,
                user_scale: 1.15,
            }
        );

        app.world_mut()
            .resource_mut::<ModOptionsRegistry>()
            .set_choice(UI_MOD_ID, KEY_UI_SCALE, 5);
        app.update();
        assert_eq!(
            *app.world().resource::<UiScale>(),
            UiScale {
                auto: false,
                user_scale: 1.0,
            }
        );
    }
}
