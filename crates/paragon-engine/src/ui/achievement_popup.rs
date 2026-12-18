//! Offline achievement notifications use the game's own non-blocking movie.
use crate::conversation::dialogue::talks::Talks;
use paragon_core::gui::Interface;
use paragon_core::tables::achievements::ID;
use paragon_data::tables::{Cell, Tables};

/// OnlineFeatures::Update (0x004896D0) and CanShowOnlineScreen (0x00474C20).
/// Only the default award group raises a notification. Hidden script awards
/// (for example specializations) still remain unlocked.
pub(super) fn notify(
    mut ui: bevy::prelude::ResMut<Interface>,
    mode: bevy::prelude::Res<paragon_core::game_modes::game_mode_controller::GameModeController>,
    tree: bevy::prelude::Res<super::gui::SharedTree>,
    install: bevy::prelude::Res<crate::world::level::Install>,
    talks: bevy::prelude::Res<Talks>,
) {
    use paragon_core::gui::{GameMode, full_screen::Screen, panels::profile::AchievementPopup};
    if ui.pending_achievements.is_empty()
        || matches!(
            mode.mode(),
            GameMode::Dialog | GameMode::Cutscene | GameMode::Loading | GameMode::Movie | GameMode::Gui
        )
    {
        return;
    }
    let mut tree = tree.lock();
    // The movie sends HideGUIScreen from its last frame. The host must consume
    // that close and retire the finished player before another award can start.
    if tree.up(Screen::AchievementUnlocked) || tree.full_screens.closed().contains(&Screen::AchievementUnlocked) {
        return;
    }
    while let Some(id) = ui.pending_achievements.pop_front() {
        let Ok(row) = install.0.worksheet_row(ID, id) else {
            continue;
        };
        if row.get("GroupID").and_then(Cell::text) != Some("default") {
            continue;
        }
        let Some(text) = row
            .get("TitleStrRef")
            .and_then(Cell::number)
            .and_then(|n| talks.string(n as u32))
        else {
            continue;
        };
        let Some(icon) = row.get("Icon").and_then(Cell::text) else {
            continue;
        };
        tree.achievement_popup = Some(AchievementPopup {
            title: talks.string(0x5b89b).unwrap_or_default(),
            text,
            icon: format!("{}.dds", icon.to_ascii_lowercase()),
            display_time: tree.options.number("GameOptions.AchievementDisplayTime"),
        });
        tree.full_screens.show(Screen::AchievementUnlocked);
        break;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::gui::SharedTree;
    use crate::world::level::Install;
    use bevy::prelude::*;
    use paragon_core::game_modes::game_mode_controller::GameModeController;
    use paragon_core::gui::{GameMode, full_screen::Screen};

    #[test]
    fn awards_wait_for_their_turn_and_close_without_popping_a_menu() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut app = App::new();
        app.insert_resource(Talks::new(install.clone()))
            .insert_resource(Install(install))
            .init_resource::<GameModeController>()
            .init_resource::<SharedTree>()
            .init_resource::<Interface>()
            .add_systems(Update, notify);
        let mut ui = app.world_mut().resource_mut::<Interface>();
        assert!(ui.unlock_achievement(1, "one".into()));
        assert!(!ui.unlock_achievement(1, "one".into()));
        assert!(ui.unlock_achievement(2, "two".into()));
        let screen = Screen::AchievementUnlocked;
        for mode in [
            GameMode::Dialog,
            GameMode::Cutscene,
            GameMode::Loading,
            GameMode::Movie,
            GameMode::Gui,
        ] {
            app.world_mut()
                .resource_mut::<GameModeController>()
                .set_mode_for_test(mode);
            app.update();
            assert!(!app.world().resource::<SharedTree>().lock().up(screen));
        }
        app.world_mut()
            .resource_mut::<GameModeController>()
            .set_mode_for_test(GameMode::Combat);
        app.update();
        app.update();
        assert_eq!(app.world().resource::<Interface>().pending_achievements, [2]);
        let mut world = paragon_core::world::World::default();
        let first = {
            let mut tree = app.world().resource::<SharedTree>().lock();
            assert!(tree.up(screen));
            assert!(!tree.any_screen());
            let first = tree.get("GUIAchievementUnlocked.Text").unwrap();
            assert!(!first.is_empty());
            tree.full_screens.show_and_push(Screen::Inventory);
            tree.handle_message_hide_gui_screen_message(&mut world, screen.name());
            assert_eq!(tree.top(), Screen::Inventory);

            first
        };
        app.update();
        {
            let mut tree = app.world().resource::<SharedTree>().lock();
            assert!(!tree.up(screen));
            assert_eq!(tree.full_screens.take_closed(), [screen]);
            tree.full_screens.pop();
        }
        app.update();
        let tree = app.world().resource::<SharedTree>().lock();
        assert!(tree.up(screen));
        assert_ne!(tree.get("GUIAchievementUnlocked.Text").unwrap(), first);
        assert!(app.world().resource::<Interface>().pending_achievements.is_empty());
    }
}
