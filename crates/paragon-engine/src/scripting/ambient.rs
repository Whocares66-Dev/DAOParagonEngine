//! The engine's `EVENT_TYPE_AMBIENT_CONTINUE`: the clock and the check are each creature's update's
//! (`paragon_core::game::creature_update`'s `ambient`, at each creature's turn in the world pass); here only the hero's
//! place in a level shown with no creature walked, which the check measures from.

use crate::vector::ToCore;
use bevy::prelude::*;
use paragon_core::app::host_orders::HostOrders;

/// Run condition for [`hero_at_camera`]: skips free-camera hero placement while `GameMode::Loading` is active
/// (including the frame before `ActiveLoad` starts).
pub(super) fn not_loading(
    controller: Option<Res<paragon_core::game_modes::game_mode_controller::GameModeController>>,
) -> bool {
    controller.is_none_or(|c| c.mode() != paragon_core::gui::GameMode::Loading)
}

/// With no creature walked, the hero stands where the camera is (Bevy's (x, y, z) is the game's (x, -z, y)), so the
/// ambient check's party member is there: ordered to the rules (core's `HostOrders`), which place it at the frame's
/// head, before the pass that checks; with one, it is that creature, where its walk puts it.
///
/// Scheduled in [`crate::frame::WorldLiveSet`] and gated on [`not_loading`] so loading transitions never queue stale
/// camera coordinates.
pub(super) fn hero_at_camera(
    mut orders: ResMut<HostOrders>,
    cameras: Query<&GlobalTransform, With<crate::render::render_path::PathCamera>>,
    player: Query<(), With<crate::world::level::Player>>,
) {
    if !player.is_empty() {
        return;
    }
    let Some(camera) = cameras.iter().next() else { return };
    let at = camera.translation();
    orders.place_hero(Vec3::new(at.x, -at.z, at.y).core());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::{FrameOrderPlugin, WorldLiveSet};
    use crate::render::render_path::PathCamera;
    use paragon_core::game_modes::game_mode_controller::GameModeController;
    use paragon_core::gui::GameMode;
    use paragon_core::world::World as RulesWorld;

    #[test]
    fn hero_at_camera_pauses_during_loading_and_active_load_then_runs_when_live() {
        let mut app = App::new();
        app.add_plugins(FrameOrderPlugin)
            .init_resource::<HostOrders>()
            .add_systems(Update, hero_at_camera.in_set(WorldLiveSet).run_if(not_loading));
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
            "not_loading must pause hero_at_camera during GameMode::Loading"
        );

        app.world_mut()
            .resource_mut::<GameModeController>()
            .set_mode_for_test(GameMode::Explore);
        crate::world::transition::insert_test_active_load(app.world_mut());
        app.update();

        app.world_mut().resource_mut::<HostOrders>().apply(&mut rules);
        assert_eq!(
            rules.place(hero).unwrap().position,
            start,
            "WorldLiveSet must pause hero_at_camera while ActiveLoad exists"
        );

        app.world_mut()
            .remove_resource::<crate::world::transition::ActiveLoad>();
        app.update();
        app.world_mut().resource_mut::<HostOrders>().apply(&mut rules);
        assert_eq!(
            rules.place(hero).unwrap().position,
            paragon_core::math::Vec3::new(255.0, 282.0, 42.0),
            "hero_at_camera must place hero once live without a Player entity"
        );
    }
}
