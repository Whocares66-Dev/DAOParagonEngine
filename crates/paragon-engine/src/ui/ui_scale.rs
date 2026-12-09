//! Native Video Options registration and live synchronization for resolution-independent [`UiScale`].

use bevy::prelude::*;
use paragon_plugin::gui::UiScale;
use paragon_plugin::options::{ModOptionEntry, ModOptionSection, ModOptionsRegistry, ModOptionsTab};

const SECTION_ID: &str = "paragon_ui";
const KEY_UI_SCALE: &str = "ui_scale";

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

/// Registers the native **Interface → UI Scale** dropdown on the Video options tab.
pub(crate) fn register_options(registry: Option<ResMut<ModOptionsRegistry>>) {
    let Some(mut registry) = registry else {
        return;
    };
    let labels = PRESETS.iter().map(|(label, _)| (*label).to_owned()).collect();
    registry.register_section(ModOptionSection {
        mod_id: SECTION_ID.to_owned(),
        title: "Interface".to_owned(),
        tab: ModOptionsTab::Video,
        column: None,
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

/// Syncs Video Options UI Scale selection into [`UiScale`] live so open movies resize immediately.
pub(crate) fn sync_ui_scale(
    registry: Option<Res<ModOptionsRegistry>>,
    mut ui_scale: ResMut<UiScale>,
    mut last_choice: Local<Option<usize>>,
    mut env_override: Local<Option<bool>>,
) {
    let env_locked = *env_override
        .get_or_insert_with(|| UiScale::parse_env(std::env::var("PARAGON_UI_SCALE").ok().as_deref()).is_some());
    let Some(registry) = registry else {
        return;
    };
    let Some(selected) = registry.get_choice(SECTION_ID, KEY_UI_SCALE) else {
        return;
    };
    if last_choice.is_none() {
        *last_choice = Some(selected);
        if env_locked {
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
    fn video_options_ui_scale_syncs_selected_preset_into_resource() {
        let mut app = App::new();
        app.init_resource::<ModOptionsRegistry>()
            .init_resource::<UiScale>()
            .add_systems(Startup, register_options)
            .add_systems(Update, sync_ui_scale);

        app.update();
        assert_eq!(
            *app.world().resource::<UiScale>(),
            UiScale {
                auto: true,
                user_scale: 1.0,
            }
        );

        app.world_mut()
            .resource_mut::<ModOptionsRegistry>()
            .set_choice(SECTION_ID, KEY_UI_SCALE, 3);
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
            .set_choice(SECTION_ID, KEY_UI_SCALE, 5);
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
