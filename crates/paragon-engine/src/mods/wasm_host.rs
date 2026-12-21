//! Minimal parallel-safe [`paragon_wasm::EngineHostAdapter`] connecting WASM mods to the two
//! `paragon-engine` capabilities that are not plain reflected ECS data (`Inputs` custom action
//! polling and deferred `ScreenshotRequest` capture).
//!
//! Engine state resources like `GameCamera` and `LoadScreen` are exposed automatically to mods
//! via Bevy `Reflect` + `AppTypeRegistry` with zero adapter boilerplate.

use bevy::ecs::query::FilteredAccessSet;
use bevy::ecs::world::CommandQueue;
use bevy::ecs::world::unsafe_world_cell::UnsafeWorldCell;
use bevy::prelude::*;
use paragon_wasm::EngineHostAdapter;

use crate::input::Inputs;
use crate::render::screenshot::ScreenshotRequest;

/// Bridges `Inputs` action polling and deferred screenshot requests for WASM mods.
#[derive(Default)]
pub(crate) struct LiveEngineAdapter;

impl EngineHostAdapter for LiveEngineAdapter {
    fn declare_input_access(&self, world: &mut World, access: &mut FilteredAccessSet) {
        let id = world.register_component::<Inputs>();
        access.add_resource_read(id);
    }

    unsafe fn is_custom_action_down(&self, world: UnsafeWorldCell<'_>, action: &str) -> bool {
        // SAFETY: Caller declared read access on `Inputs` via `declare_input_access`.
        unsafe { world.get_resource::<Inputs>() }.is_some_and(|inputs| inputs.is_custom_down(action))
    }

    fn queue_screenshot(&self, commands: &mut CommandQueue, hide_mod_ui: bool) {
        commands.push(move |world: &mut World| {
            world.write_message(ScreenshotRequest { hide_mod_ui });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::gui::GameMode;
    use paragon_core::world::state::object::place::Place;
    use paragon_core::world::state::timer::WorldClock;
    use paragon_mod_sdk::engine::{self as sdk, EcsComponent, EcsResource};
    use paragon_wasm::reflect_ecs::{resolve_type_registration, serialize_reflect};
    use paragon_wasm::{WasmInputFrame, register_default_reflect_types};

    #[test]
    fn sdk_engine_views_roundtrip_from_real_reflected_host_types() {
        let mut registry = bevy::reflect::TypeRegistry::default();
        register_default_reflect_types(&mut registry);
        registry.register::<crate::camera::GameCamera>();
        registry.register::<crate::ui::loadscreen::Kind>();
        registry.register::<crate::ui::loadscreen::LoadScreen>();

        // Every SDK TYPE_PATH resolves cleanly against the host's AppTypeRegistry.
        for path in [
            sdk::GameMode::TYPE_PATH,
            sdk::WorldClock::TYPE_PATH,
            sdk::InputFrame::TYPE_PATH,
            sdk::GameCamera::TYPE_PATH,
            sdk::LoadScreen::TYPE_PATH,
            sdk::Place::TYPE_PATH,
        ] {
            assert!(
                resolve_type_registration(&registry, path).is_some(),
                "SDK type path {path:?} must resolve in host AppTypeRegistry"
            );
        }

        // State<GameMode> -> sdk::GameMode
        let mode_json = serialize_reflect(&State::new(GameMode::Explore), &registry).unwrap();
        let mode: sdk::GameMode = serde_json::from_str(&mode_json).unwrap();
        assert_eq!(mode, sdk::GameMode::Explore);
        assert!(mode.is_explore_or_combat());

        // WorldClock -> sdk::WorldClock
        let mut ecs_world = World::new();
        let rules = paragon_core::world::World::install(&mut ecs_world);
        rules.set_paused(true, true);
        let clock_json = serialize_reflect(ecs_world.resource::<WorldClock>(), &registry).unwrap();
        let sdk_clock: sdk::WorldClock = serde_json::from_str(&clock_json).unwrap();
        assert!(sdk_clock.paused);
        assert!(sdk_clock.user_paused);

        // WasmInputFrame -> sdk::InputFrame
        let mut frame = WasmInputFrame::default();
        frame.real_delta_secs = 0.016;
        frame.right_mouse_down = true;
        frame.fired_actions = vec!["PhotoCamToggle".to_owned()];
        let frame_json = serialize_reflect(&frame, &registry).unwrap();
        let sdk_frame: sdk::InputFrame = serde_json::from_str(&frame_json).unwrap();
        assert!(sdk_frame.right_mouse_down);
        assert!(sdk_frame.fired("PhotoCamToggle"));

        // GameCamera -> sdk::GameCamera
        let mut cam = crate::camera::GameCamera::default();
        cam.mark_placed_for_test();
        cam.rig.fov = 58.0;
        let cam_json = serialize_reflect(&cam, &registry).unwrap();
        let sdk_cam: sdk::GameCamera = serde_json::from_str(&cam_json).unwrap();
        assert!(sdk_cam.is_present());
        assert!(!sdk_cam.is_tactical());
        assert!((sdk_cam.fov_degrees() - 58.0).abs() < 1e-4);

        // LoadScreen -> sdk::LoadScreen
        let load = crate::ui::loadscreen::LoadScreen::default();
        let load_json = serialize_reflect(&load, &registry).unwrap();
        let sdk_load: sdk::LoadScreen = serde_json::from_str(&load_json).unwrap();
        assert!(!sdk_load.is_world_hidden());

        // Place -> sdk::Place
        let place = Place::new(42, paragon_core::math::Vec3::new(1.5, -2.0, 3.25));
        let place_json = serialize_reflect(&place, &registry).unwrap();
        let sdk_place: sdk::Place = serde_json::from_str(&place_json).unwrap();
        assert_eq!(sdk_place.area, 42);
        assert_eq!(sdk_place.position, paragon_mod_sdk::Vec3::new(1.5, -2.0, 3.25));
    }
}
