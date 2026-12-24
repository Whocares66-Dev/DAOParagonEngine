//! Native Paragon Options registration and live synchronization for resolution-independent [`UiScale`] and
//! independent PC [`UiFontScale`].

use bevy::prelude::*;
use paragon_plugin::gui::{GuiTaken, UiFontScale, UiScale};
use paragon_plugin::options::{ModOptionEntry, ModOptionSection, ModOptionsColumn, ModOptionsRegistry, ModOptionsTab};

/// Mod ID used to register and persist Paragon's built-in UI options (`[UI]` in `paragon.ini`).
pub const UI_MOD_ID: &str = "paragon_ui";
/// Option key for the resolution-independent UI scale preset.
pub const KEY_UI_SCALE: &str = "ui_scale";
/// Option key for the independent PC font scale multiplier (`0.85x`–`1.5x`, default `1.0x`).
pub const KEY_FONT_SCALE: &str = "font_scale";

const PRESETS: [(&str, UiScale); 5] = [
    (
        "75%",
        UiScale {
            auto: true,
            user_scale: 0.75,
        },
    ),
    (
        "85%",
        UiScale {
            auto: true,
            user_scale: 0.85,
        },
    ),
    (
        "100%",
        UiScale {
            auto: true,
            user_scale: 1.0,
        },
    ),
    (
        "115%",
        UiScale {
            auto: true,
            user_scale: 1.15,
        },
    ),
    (
        "125%",
        UiScale {
            auto: true,
            user_scale: 1.25,
        },
    ),
];
const DEFAULT_UI_SCALE_INDEX: usize = 2;

const FONT_SCALES: [(&str, u16); 5] = [
    ("0.85x", 85),
    ("1.0x", 100),
    ("1.15x", 115),
    ("1.25x", 125),
    ("1.5x", 150),
];
const DEFAULT_FONT_SCALE_INDEX: usize = 1;

/// Registers the native **Interface → UI Scale** and **Font Scale** sliders on the Paragon options tab
/// (left column, under **Gameplay**).
pub(crate) fn register_options(registry: Option<ResMut<ModOptionsRegistry>>) {
    let Some(mut registry) = registry else {
        return;
    };
    let scale_labels = PRESETS.iter().map(|(label, _)| (*label).to_owned()).collect();
    let font_labels = FONT_SCALES.iter().map(|(label, _)| (*label).to_owned()).collect();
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
                scale_labels,
                DEFAULT_UI_SCALE_INDEX,
            ),
            ModOptionEntry::choice(
                KEY_FONT_SCALE,
                "Font Scale",
                "Multiply text size across PC menus, tooltips, journal, and dialogue independently of UI scale.",
                font_labels,
                DEFAULT_FONT_SCALE_INDEX,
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
        if should_apply
            && let Some(&(_, wanted)) = PRESETS.get(selected)
            && *ui_scale != wanted
        {
            *ui_scale = wanted;
        }
    }
    if let Some(ref mut font_scale) = ui_font_scale
        && let Some(selected) = registry.get_choice(UI_MOD_ID, KEY_FONT_SCALE)
        && *last_font_choice != Some(selected)
    {
        *last_font_choice = Some(selected);
        if let Some(&(_, pct)) = FONT_SCALES.get(selected) {
            let wanted = UiFontScale(pct);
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
