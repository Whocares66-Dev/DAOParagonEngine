//! Host runtime for Bevy-native Paragon mods ([`paragon_plugin`]).
//!
//! Wires every SDK resource, message, UI pointer guard, portrait bridge, 3D overlay renderer,
//! native `optionsmenu.swf` option & keybinding patching, and per-save co-save lifecycle into Paragon's ECS app.

pub(crate) mod actions;
pub(crate) mod cosave;
pub(crate) mod events;
pub(crate) mod gameplay_options;
pub(crate) mod native_options;
pub(crate) mod ui_guard;
pub(crate) mod wasm_host;
pub(crate) mod world_draw;

use std::sync::Arc;

use bevy::prelude::*;
use paragon_plugin::{ModStage, ParagonModHostPlugin};
use paragon_wasm::{HostEngineAdapter, WasmModsPlugin};

/// Installs the host systems that power [`paragon_plugin`] and [`paragon_wasm`] mods.
pub struct ModsHostPlugin;

impl Plugin for ModsHostPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<ParagonModHostPlugin>() {
            app.add_plugins(ParagonModHostPlugin);
        }
        app.insert_resource(HostEngineAdapter(Arc::new(wasm_host::LiveEngineAdapter)));
        if !app.is_plugin_added::<WasmModsPlugin>() {
            app.add_plugins(WasmModsPlugin::default());
        }
        app.register_type::<crate::camera::GameCamera>()
            .register_type::<crate::ui::loadscreen::Kind>()
            .register_type::<crate::ui::loadscreen::LoadScreen>();
        #[cfg(feature = "gui")]
        app.add_systems(
            Startup,
            (
                gameplay_options::register_options,
                crate::ui::ui_scale::register_options,
                crate::ui::stats_overlay::register_options,
            )
                .chain(),
        );
        #[cfg(not(feature = "gui"))]
        app.add_systems(
            Startup,
            (
                gameplay_options::register_options,
                crate::ui::stats_overlay::register_options,
            )
                .chain(),
        );
        app.init_schedule(cosave::ModSaveCaptureSchedule)
            .init_resource::<native_options::NativeOptionsHostState>()
            .add_systems(PostStartup, cosave::migrate_capture_systems)
            .add_systems(
                PreUpdate,
                (
                    ui_guard::update_mod_ui_pointer
                        .after(crate::input::InputSet::Read)
                        .before(crate::input::clicks::ClickMessages)
                        .before(crate::input::controls::Pick),
                    wasm_host::sync_wasm_viewport_and_cursor.after(crate::input::controls::Pick),
                ),
            )
            .add_systems(
                Update,
                (events::sync_providers, events::drain_pre_tick_core_events)
                    .chain()
                    .after(ModStage::InputDispatch)
                    .before(ModStage::PreWorldTick),
            )
            .add_systems(
                Update,
                actions::flush_pre_tick_mod_actions
                    .after(ModStage::PreWorldTick)
                    .before(ModStage::WorldTick),
            )
            .add_systems(
                Update,
                (events::drain_post_tick_core_events, events::emit_world_state_events)
                    .chain()
                    .after(ModStage::WorldTick)
                    .before(ModStage::PostWorldTick),
            )
            .add_systems(
                Update,
                actions::flush_post_tick_mod_actions
                    .after(ModStage::PostWorldTick)
                    .before(ModStage::ModeUpdate),
            )
            .add_systems(
                Update,
                (cosave::run_save_capture_in_update, cosave::finish_save_capture)
                    .chain()
                    .run_if(paragon_plugin::hooks::on_save_capture)
                    .after(ModStage::OnSaveCapture)
                    .before(ModStage::OnSaveRestore),
            )
            .add_systems(
                Update,
                cosave::finish_save_restore
                    .run_if(paragon_plugin::hooks::on_save_restore)
                    .after(ModStage::OnSaveRestore),
            )
            .add_systems(First, crate::ui::content::flush_pending_mod_toggles)
            .add_systems(
                Update,
                (
                    native_options::load_and_persist_mod_options,
                    native_options::sync_native_options_and_keys,
                    gameplay_options::sync_controlled_tactics,
                    gameplay_options::sync_detailed_stats,
                    gameplay_options::sync_tap_to_highlight,
                    crate::ui::stats_overlay::sync_option,
                )
                    .chain()
                    .in_set(ModStage::FrameStep),
            )
            .add_systems(
                Update,
                world_draw::draw_mod_world_overlays.after(crate::frame::ModeUpdateSet),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::modding::ModCoreEvents;
    use paragon_core::world::state::timer::WorldClock;
    use paragon_plugin::actions::{ModAction, ModActions};
    use paragon_plugin::hooks::GameLoaded;

    #[derive(Resource, Default)]
    struct Trace(Vec<&'static str>);

    /// Regression test for mod stage synchronization:
    /// - Host core-event drains must run strictly BEFORE any mod system in `PreWorldTick` / `PostWorldTick`.
    /// - Host `ModActions` flushes must run strictly AFTER the whole `PreWorldTick` / `PostWorldTick` stage
    ///   and BEFORE the following stage (`WorldTick` / `ModeUpdate`), with no private barrier required on mods.
    #[test]
    fn mod_actions_and_core_events_sync_at_stage_boundaries() {
        let mut app = App::new();
        app.add_plugins((
            AssetPlugin::default(),
            bevy::gizmos::GizmoPlugin,
            crate::frame::FrameOrderPlugin,
            ModsHostPlugin,
        ))
        .init_resource::<ButtonInput<MouseButton>>()
        .init_asset::<Mesh>()
        .init_asset::<bevy::mesh::skinning::SkinnedMeshInverseBindposes>()
        .init_asset::<Image>()
        .init_asset::<StandardMaterial>();
        paragon_core::world::World::install(app.world_mut());
        app.init_resource::<Trace>();

        // Seed a core event before the frame (e.g. from `Last`) and register mod systems using ONLY public `ModStage`s.
        app.world_mut().resource_mut::<ModCoreEvents>().mark_game_loaded();

        app.add_systems(
            Update,
            (
                // PreWorldTick mod system: observes pre-drained GameLoaded and queues pause before WorldTick.
                (|mut loaded: MessageReader<GameLoaded>, mut actions: ResMut<ModActions>, mut trace: ResMut<Trace>| {
                    if loaded.read().next().is_some() {
                        trace.0.push("pre_saw_loaded");
                    }
                    actions.push(ModAction::SetPaused {
                        paused: true,
                        by_player: false,
                    });
                    trace.0.push("pre_queued_pause");
                })
                .in_set(ModStage::PreWorldTick),
                // WorldTick: must see the pause already flushed, and emits a new core event for PostWorldTick.
                (|clock: Res<WorldClock>,
                  actions: Res<ModActions>,
                  mut events: ResMut<ModCoreEvents>,
                  mut trace: ResMut<Trace>| {
                    assert!(
                        actions.is_empty(),
                        "PreWorldTick actions must be flushed before WorldTick"
                    );
                    assert!(
                        clock.paused(),
                        "PreWorldTick SetPaused(true) must apply before WorldTick"
                    );
                    trace.0.push("world_tick_saw_pause");
                    events.mark_game_loaded();
                })
                .in_set(ModStage::WorldTick),
                // PostWorldTick mod system: observes WorldTick's event and queues unpause before ModeUpdate.
                (|mut loaded: MessageReader<GameLoaded>, mut actions: ResMut<ModActions>, mut trace: ResMut<Trace>| {
                    if loaded.read().next().is_some() {
                        trace.0.push("post_saw_loaded");
                    }
                    actions.push(ModAction::SetPaused {
                        paused: false,
                        by_player: false,
                    });
                    trace.0.push("post_queued_unpause");
                })
                .in_set(ModStage::PostWorldTick),
                // ModeUpdate: must see the unpause already flushed.
                (|clock: Res<WorldClock>, actions: Res<ModActions>, mut trace: ResMut<Trace>| {
                    assert!(
                        actions.is_empty(),
                        "PostWorldTick actions must be flushed before ModeUpdate"
                    );
                    assert!(
                        !clock.paused(),
                        "PostWorldTick SetPaused(false) must apply before ModeUpdate"
                    );
                    trace.0.push("mode_update_saw_unpause");
                })
                .in_set(ModStage::ModeUpdate),
            ),
        );

        app.update();
        assert_eq!(
            app.world().resource::<Trace>().0,
            vec![
                "pre_saw_loaded",
                "pre_queued_pause",
                "world_tick_saw_pause",
                "post_saw_loaded",
                "post_queued_unpause",
                "mode_update_saw_unpause",
            ]
        );
    }
}
