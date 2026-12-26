//! Native Paragon Options registration and live synchronization for resolution-independent [`UiScale`] and
//! independent PC [`UiFontScale`].

use bevy::prelude::*;
use paragon_plugin::gui::{GuiTaken, UiFontScale, UiScale};
use paragon_plugin::options::{ModOptionEntry, ModOptionSection, ModOptionsColumn, ModOptionsRegistry, ModOptionsTab};
use paragon_types::options::{FontScalePreset, META_FONT_SCALE, META_UI_SCALE, SECTION_INTERFACE, UiScalePreset};

pub use paragon_types::options::{KEY_FONT_SCALE, KEY_UI_SCALE, UI_MOD_ID};

/// Registers the native **Interface → UI Scale** and **Font Scale** sliders on the Paragon options tab
/// (left column, under **Gameplay**).
pub(crate) fn register_options(registry: Option<ResMut<ModOptionsRegistry>>) {
    let Some(mut registry) = registry else {
        return;
    };
    let scale_labels = UiScalePreset::LABELS.iter().map(|&label| label.to_owned()).collect();
    let font_labels = FontScalePreset::LABELS.iter().map(|&label| label.to_owned()).collect();
    registry.register_section(ModOptionSection {
        mod_id: UI_MOD_ID.to_owned(),
        title: SECTION_INTERFACE.to_owned(),
        tab: ModOptionsTab::Paragon,
        column: Some(ModOptionsColumn::Left),
        entries: vec![
            ModOptionEntry::choice(
                KEY_UI_SCALE,
                META_UI_SCALE.label,
                META_UI_SCALE.tooltip,
                scale_labels,
                UiScalePreset::DEFAULT_INDEX,
            ),
            ModOptionEntry::choice(
                KEY_FONT_SCALE,
                META_FONT_SCALE.label,
                META_FONT_SCALE.tooltip,
                font_labels,
                FontScalePreset::DEFAULT_INDEX,
            ),
        ],
    });
}

/// Syncs Paragon Options **UI Scale** and **Font Scale** selections into [`UiScale`] and [`UiFontScale`] live so open
/// movies resize and re-render immediately.
pub(crate) fn sync_ui_scale(
    registry: Option<Res<ModOptionsRegistry>>,
    mut ui_scale: ResMut<UiScale>,
    mut ui_font_scale: Option<ResMut<UiFontScale>>,
    mut last_choice: Local<Option<usize>>,
    mut last_font_choice: Local<Option<usize>>,
    settings: Option<Res<crate::settings::Settings>>,
    gui_taken: Option<Res<GuiTaken>>,
) {
    let Some(registry) = registry else {
        return;
    };
    let mouse_dragging_gui = gui_taken.as_deref().is_some_and(|g| g.1[0]);
    if let Some(selected) = registry.get_choice(UI_MOD_ID, KEY_UI_SCALE) {
        let should_apply = if last_choice.is_none() {
            *last_choice = Some(selected);
            !settings.as_deref().is_some_and(|s| s.gui.scale.is_some())
        } else if *last_choice == Some(selected) || mouse_dragging_gui {
            false
        } else {
            *last_choice = Some(selected);
            true
        };
        if should_apply && let Some(&preset) = UiScalePreset::ALL.get(selected) {
            let wanted = UiScale {
                auto: true,
                user_scale: preset.factor(),
            };
            if *ui_scale != wanted {
                *ui_scale = wanted;
            }
        }
    }
    if let Some(ref mut font_scale) = ui_font_scale
        && let Some(selected) = registry.get_choice(UI_MOD_ID, KEY_FONT_SCALE)
        && *last_font_choice != Some(selected)
    {
        *last_font_choice = Some(selected);
        if let Some(&preset) = FontScalePreset::ALL.get(selected) {
            let wanted = UiFontScale(preset.percent());
            if **font_scale != wanted {
                **font_scale = wanted;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paragon_options_ui_scale_and_font_scale_sync_into_resources() {
        let mut app = App::new();
        app.init_resource::<ModOptionsRegistry>()
            .init_resource::<UiScale>()
            .init_resource::<UiFontScale>()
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
        assert_eq!(section.entries.len(), 2);
        assert_eq!(section.entries[0].key, KEY_UI_SCALE);
        assert!(!section.entries[0].dropdown);
        assert_eq!(section.entries[1].key, KEY_FONT_SCALE);
        assert!(!section.entries[1].dropdown);
        assert_eq!(
            *app.world().resource::<UiScale>(),
            UiScale {
                auto: true,
                user_scale: 1.0,
            }
        );
        assert_eq!(*app.world().resource::<UiFontScale>(), UiFontScale(100));

        app.world_mut()
            .resource_mut::<ModOptionsRegistry>()
            .set_choice(UI_MOD_ID, KEY_UI_SCALE, 3);
        app.world_mut()
            .resource_mut::<ModOptionsRegistry>()
            .set_choice(UI_MOD_ID, KEY_FONT_SCALE, 4);
        app.update();
        assert_eq!(
            *app.world().resource::<UiScale>(),
            UiScale {
                auto: true,
                user_scale: 1.15,
            }
        );
        assert_eq!(*app.world().resource::<UiFontScale>(), UiFontScale(150));

        app.world_mut()
            .resource_mut::<ModOptionsRegistry>()
            .set_choice(UI_MOD_ID, KEY_UI_SCALE, 4);
        app.world_mut()
            .resource_mut::<ModOptionsRegistry>()
            .set_choice(UI_MOD_ID, KEY_FONT_SCALE, 0);
        app.update();
        assert_eq!(
            *app.world().resource::<UiScale>(),
            UiScale {
                auto: true,
                user_scale: 1.25,
            }
        );
        assert_eq!(*app.world().resource::<UiFontScale>(), UiFontScale(85));
    }
}
