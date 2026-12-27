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
use bevy::window::PrimaryWindow;
use paragon_wasm::{EngineHostAdapter, HostPathResult, WasmInputFrame};

use crate::input::{Inputs, UnderCursor};
use crate::render::screenshot::ScreenshotRequest;

/// Bridges `Inputs` action polling, deferred screenshot requests, navmesh pathfinding,
/// line-of-sight queries, and portrait studio requests for WASM mods.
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

    fn find_path(&self, world: &World, from: paragon_core::math::Vec3, to: paragon_core::math::Vec3) -> HostPathResult {
        let Some(install) = world.get_resource::<paragon_plugin::gui::Install>() else {
            return HostPathResult {
                reachable: true,
                waypoints: vec![from, to],
                length: (to.x - from.x).hypot(to.y - from.y),
            };
        };
        let rules = paragon_core::world::World::from_ecs(world);
        let result = crate::movement::walk::find_path(rules, &install.0, from, to);
        HostPathResult {
            reachable: result.reachable,
            waypoints: result.waypoints,
            length: result.length,
        }
    }

    fn has_line_of_sight(&self, world: &World, from: paragon_core::math::Vec3, to: paragon_core::math::Vec3) -> bool {
        world
            .get_resource::<crate::movement::ground::Ground>()
            .is_none_or(|g| g.line_of_sight([from.x, from.y, from.z + 1.4], [to.x, to.y, to.z + 1.4]))
    }

    fn request_portrait(&self, commands: &mut CommandQueue, creature: u32) {
        #[cfg(feature = "gui")]
        commands.push(move |world: &mut World| {
            if let Some(mut studio) = world.get_resource_mut::<crate::ui::portrait::Studio>() {
                studio.request_portrait(creature);
            }
        });
        #[cfg(not(feature = "gui"))]
        let _ = (commands, creature);
    }

    fn room_shown(&self, world: &World, object: u32) -> bool {
        let rules = paragon_core::world::World::from_ecs(world);
        crate::movement::walk::room_shown(rules, object).unwrap_or(true)
    }
}

/// Non-exclusive `PreUpdate` system that copies the physical & UI-scaled viewport dimensions and
/// hovered [`UnderCursor`] pick onto [`WasmInputFrame`] so all WASM mods observe fresh cursor targets
/// and HUD viewport metrics in parallel via standard reflection.
pub(crate) fn sync_wasm_viewport_and_cursor(
    mut frame: ResMut<WasmInputFrame>,
    cursor: Option<Res<UnderCursor>>,
    ui_scale: Option<Res<paragon_plugin::gui::UiScale>>,
    windows: Query<&Window, With<PrimaryWindow>>,
) {
    if let Ok(win) = windows.single() {
        let (pw, ph) = (win.physical_width(), win.physical_height());
        frame.viewport_physical = [pw, ph];
        let scale_cfg = ui_scale.as_deref().copied().unwrap_or_default();
        let (uw, uh) = scale_cfg.stage_size_for((pw, ph));
        frame.viewport_ui = [uw, uh];
        frame.ui_scale = scale_cfg.factor_for((pw, ph)) as f32;
    }
    match cursor.as_deref().copied().unwrap_or_default() {
        UnderCursor::Nothing => {
            frame.cursor_kind = "Nothing".to_owned();
            frame.cursor_ground = [0.0; 3];
            frame.cursor_walkable = false;
            frame.cursor_object = 0;
        }
        UnderCursor::Object(id) => {
            frame.cursor_kind = "Object".to_owned();
            frame.cursor_ground = [0.0; 3];
            frame.cursor_walkable = false;
            frame.cursor_object = id;
        }
        UnderCursor::Ground { at, can_move, .. } => {
            frame.cursor_kind = "Ground".to_owned();
            frame.cursor_ground = [at.x, at.y, at.z];
            frame.cursor_walkable = can_move;
            frame.cursor_object = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::gui::GameMode;
    use paragon_core::world::state::object::place::Place;
    use paragon_core::world::state::timer::WorldClock;
    use paragon_mod_sdk::engine::{self as sdk, EcsComponent, EcsResource};
    use paragon_wasm::WasmInputFrame;
    use paragon_wasm::reflect_ecs::{resolve_type_registration, serialize_reflect};

    #[test]
    fn sdk_engine_views_roundtrip_from_real_reflected_host_types() {
        let mut registry = bevy::reflect::TypeRegistry::default();
        registry.register_derived_types();
        registry.register::<State<GameMode>>();

        // Every SDK TYPE_PATH resolves cleanly against the host's AppTypeRegistry.
        for path in [
            sdk::GameMode::TYPE_PATH,
            sdk::WorldClock::TYPE_PATH,
            sdk::InputFrame::TYPE_PATH,
            sdk::GameCamera::TYPE_PATH,
            sdk::LoadScreen::TYPE_PATH,
            sdk::Place::TYPE_PATH,
            sdk::ActiveModule::TYPE_PATH,
            sdk::ActiveHero::TYPE_PATH,
            sdk::ActiveParty::TYPE_PATH,
            sdk::PartyData::TYPE_PATH,
            sdk::PortraitNames::TYPE_PATH,
            sdk::EffectClockControl::TYPE_PATH,
            sdk::Object::TYPE_PATH,
            sdk::Activity::TYPE_PATH,
            sdk::ModelState::TYPE_PATH,
            sdk::CreatureData::TYPE_PATH,
            sdk::Orders::TYPE_PATH,
            sdk::Effects::TYPE_PATH,
            sdk::Abilities::TYPE_PATH,
            sdk::Holdings::TYPE_PATH,
            sdk::ItemData::TYPE_PATH,
            sdk::ScriptState::TYPE_PATH,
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

        // ActiveModule / ActiveHero / ActiveParty / PartyData / EffectClockControl / PortraitNames
        let mod_json = serialize_reflect(&paragon_core::world::ActiveModule(7), &registry).unwrap();
        let sdk_mod: sdk::ActiveModule = serde_json::from_str(&mod_json).unwrap();
        assert_eq!(sdk_mod.0, 7);

        let hero_json = serialize_reflect(&paragon_core::world::ActiveHero(101), &registry).unwrap();
        let sdk_hero: sdk::ActiveHero = serde_json::from_str(&hero_json).unwrap();
        assert_eq!(sdk_hero.0, 101);

        let party_json =
            serialize_reflect(ecs_world.resource::<paragon_core::game::party::PartyData>(), &registry).unwrap();
        let sdk_party: sdk::PartyData = serde_json::from_str(&party_json).unwrap();
        assert!(sdk_party.run);

        let mut portraits = paragon_plugin::gui::PortraitNames::default();
        portraits.0.insert(101, "po_hero".to_owned());
        let portraits_json = serialize_reflect(&portraits, &registry).unwrap();
        let sdk_portraits: sdk::PortraitNames = serde_json::from_str(&portraits_json).unwrap();
        assert_eq!(sdk_portraits.get(101), Some("po_hero"));

        let mut clocks = paragon_core::modding::EffectClockControl::default();
        clocks.set_held(true);
        clocks.set_conjure_held(101, true);
        let clocks_json = serialize_reflect(&clocks, &registry).unwrap();
        let sdk_clocks: sdk::EffectClockControl = serde_json::from_str(&clocks_json).unwrap();
        assert!(sdk_clocks.held);
        assert!(sdk_clocks.is_conjure_held(101));

        // Object / Activity / ModelState / CreatureData / Orders / Effects / Abilities / Holdings / ItemData
        let obj = paragon_core::world::state::object::Object {
            id: 101,
            kind: paragon_core::world::state::object::ObjectType::Creature,
            tag: "player".to_owned(),
            resref: "player.utc".to_owned(),
            list: String::new(),
            name: paragon_core::world::state::object::TlkString {
                strref: None,
                text: Some("Aedan".to_owned()),
            },
            dialog: Default::default(),
        };
        let obj_json = serialize_reflect(&obj, &registry).unwrap();
        let sdk_obj: sdk::Object = serde_json::from_str(&obj_json).unwrap();
        assert_eq!(sdk_obj.id, 101);
        assert!(sdk_obj.is_creature());
        assert_eq!(sdk_obj.tag, "player");
        assert_eq!(sdk_obj.display_name(|_| None), "Aedan");

        let act_json =
            serialize_reflect(&paragon_core::world::state::activity::Activity::default(), &registry).unwrap();
        let sdk_act: sdk::Activity = serde_json::from_str(&act_json).unwrap();
        assert!(sdk_act.is_active());

        let model = paragon_core::world::state::object::model_state::ModelState {
            appearance: 42,
            shown_in_room: true,
            ..Default::default()
        };
        let model_json = serialize_reflect(&model, &registry).unwrap();
        let sdk_model: sdk::ModelState = serde_json::from_str(&model_json).unwrap();
        assert_eq!(sdk_model.appearance, 42);
        assert!(sdk_model.shown_in_room);

        let mut creature = paragon_core::game::combat::CreatureData::default();
        creature.profile.rank = 3;
        creature.movement_state = 2;
        let creature_json = serialize_reflect(&creature, &registry).unwrap();
        let sdk_creature: sdk::CreatureData = serde_json::from_str(&creature_json).unwrap();
        assert_eq!(sdk_creature.profile.rank, 3);
        assert!(sdk_creature.is_moving());

        let orders = paragon_core::game::commands::queue::Orders {
            current: Some(paragon_core::game::commands::CommandData {
                kind: paragon_mod_sdk::command::ATTACK,
                ..Default::default()
            }),
            ..Default::default()
        };
        let orders_json = serialize_reflect(&orders, &registry).unwrap();
        let sdk_orders: sdk::Orders = serde_json::from_str(&orders_json).unwrap();
        assert_eq!(sdk_orders.current_kind(), paragon_mod_sdk::command::ATTACK);

        let eff = paragon_core::game::effects::EffectData {
            kind: paragon_mod_sdk::effect::STUN,
            duration_type: paragon_mod_sdk::effect::DURATION_TEMPORARY,
            duration_ms: 5000,
            elapsed_ms: 1500,
            ..Default::default()
        };
        let effects =
            paragon_core::world::state::effects_holder::Effects(paragon_core::game::effects::EffectList::from(vec![
                eff,
            ]));
        let effects_json = serialize_reflect(&effects, &registry).unwrap();
        let sdk_effects: sdk::Effects = serde_json::from_str(&effects_json).unwrap();
        let first_eff = sdk_effects.valid().next().unwrap();
        assert_eq!(first_eff.kind, paragon_mod_sdk::effect::STUN);
        assert_eq!(first_eff.remaining_ms(), Some(3500));

        let abilities_json =
            serialize_reflect(&paragon_core::game::abilities::held::Abilities::default(), &registry).unwrap();
        let sdk_abilities: sdk::Abilities = serde_json::from_str(&abilities_json).unwrap();
        assert!(!sdk_abilities.holds(100_110));

        let mut holdings = paragon_core::game::items::list_item_location::Holdings::default();
        holdings.equipped.insert(0, 777);
        let holdings_json = serialize_reflect(&holdings, &registry).unwrap();
        let sdk_holdings: sdk::Holdings = serde_json::from_str(&holdings_json).unwrap();
        assert_eq!(sdk_holdings.equipped.get(&0), Some(&777));

        let item = paragon_core::game::items::ItemData {
            base_item: 12,
            ..paragon_core::game::items::ItemData::of(&paragon_core::game::items::ItemTemplate::default())
        };
        let item_json = serialize_reflect(&item, &registry).unwrap();
        let sdk_item: sdk::ItemData = serde_json::from_str(&item_json).unwrap();
        assert_eq!(sdk_item.base_item, 12);

        let mut script_state = paragon_core::world::state::script_variables::ScriptState::default();
        script_state.script = "my_npc".to_owned();
        script_state.locals.ints.insert("STATE".to_owned(), 7);
        script_state
            .locals
            .strings
            .insert("NOTE".to_owned(), "ready".to_owned());
        let ss_json = serialize_reflect(&script_state, &registry).unwrap();
        let sdk_ss: sdk::ScriptState = serde_json::from_str(&ss_json).unwrap();
        assert_eq!(sdk_ss.script, "my_npc");
        assert_eq!(sdk_ss.int("STATE"), Some(7));
        assert_eq!(sdk_ss.string("NOTE"), Some("ready"));
    }
}
