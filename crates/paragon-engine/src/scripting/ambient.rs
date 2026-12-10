//! The engine's `EVENT_TYPE_AMBIENT_CONTINUE`: the clock and the check are each creature's update's
//! (`paragon_core::game::creature_update`'s `ambient`, at each creature's turn in the world pass); here only the hero's
//! place in a level shown with no creature walked, which the check measures from.

use crate::vector::ToCore;
use bevy::prelude::*;
use paragon_core::app::host_orders::HostOrders;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::gui::GameMode;

/// With no creature walked, the hero stands where the camera is (Bevy's (x, y, z) is the game's (x, -z, y)), so the
/// ambient check's party member is there: ordered to the rules (core's `HostOrders`), which place it at the frame's
/// head, before the pass that checks; with one, it is that creature, where its walk puts it.
///
/// Skipped while loading (`GameMode::Loading` or `ActiveLoad`): a level teardown despawns `Player` before the next
/// area's hero spawns, and queuing `place_hero(old_camera)` would teleport the arriving hero out of the new area.
pub(super) fn hero_at_camera(
    mut orders: ResMut<HostOrders>,
    controller: Option<Res<GameModeController>>,
    active_load: Option<Res<crate::world::transition::ActiveLoad>>,
    cameras: Query<&GlobalTransform, With<crate::render::render_path::PathCamera>>,
    player: Query<(), With<crate::world::level::Player>>,
) {
    if active_load.is_some()
        || controller.is_some_and(|controller| controller.mode() == GameMode::Loading)
        || !player.is_empty()
    {
        return;
    }
    let Some(camera) = cameras.iter().next() else { return };
    let at = camera.translation();
    orders.place_hero(Vec3::new(at.x, -at.z, at.y).core());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::render_path::PathCamera;
    use paragon_core::world::World as RulesWorld;

    #[test]
    fn hero_at_camera_does_not_overwrite_hero_position_during_loading() {
        let mut app = App::new();
        app.init_resource::<HostOrders>().add_systems(Update, hero_at_camera);
        let mut controller = GameModeController::default();
        controller.set_mode_for_test(GameMode::Loading);
        app.insert_resource(controller);
        app.world_mut()
            .spawn((PathCamera, GlobalTransform::from_xyz(255.0, 42.0, -282.0)));

        app.update();

        let mut rules = RulesWorld::default();
        let hero = rules.hero();
        let start = paragon_core::math::Vec3::new(129.0, 165.0, 26.0);
        rules.place_mut(hero).unwrap().position = start;
        app.world_mut().resource_mut::<HostOrders>().apply(&mut rules);
        assert_eq!(
            rules.place(hero).unwrap().position,
            start,
            "loading must not queue a stale camera position for the hero"
        );
    }

    #[test]
    fn hero_at_camera_skips_while_active_load_exists() {
        let mut app = App::new();
        app.init_resource::<HostOrders>().add_systems(Update, hero_at_camera);
        let mut controller = GameModeController::default();
        controller.set_mode_for_test(GameMode::Explore);
        app.insert_resource(controller);
        crate::world::transition::insert_test_active_load(app.world_mut());
        app.world_mut()
            .spawn((PathCamera, GlobalTransform::from_xyz(255.0, 42.0, -282.0)));

        app.update();

        let mut rules = RulesWorld::default();
        let hero = rules.hero();
        let start = paragon_core::math::Vec3::new(129.0, 165.0, 26.0);
        rules.place_mut(hero).unwrap().position = start;
        app.world_mut().resource_mut::<HostOrders>().apply(&mut rules);
        assert_eq!(rules.place(hero).unwrap().position, start);
    }
}
