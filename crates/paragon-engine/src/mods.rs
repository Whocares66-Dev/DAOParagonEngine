//! Host runtime for Bevy-native Paragon mods ([`paragon_plugin`]).
//!
//! Wires every SDK resource, message, UI pointer guard, portrait bridge, 3D overlay renderer,
//! native `optionsmenu.swf` option & keybinding patching, and per-save co-save lifecycle into Paragon's ECS app.

pub(crate) mod actions;
pub(crate) mod cosave;
pub(crate) mod events;
pub(crate) mod native_options;
pub(crate) mod ui_guard;
pub(crate) mod world_draw;

use bevy::prelude::*;
use paragon_plugin::{ModStage, ParagonModHostPlugin};

/// Installs the host systems that power [`paragon_plugin`] mods.
pub struct ModsHostPlugin;

impl Plugin for ModsHostPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<ParagonModHostPlugin>() {
            app.add_plugins(ParagonModHostPlugin);
        }
        app.init_resource::<native_options::NativeOptionsHostState>()
            .add_systems(
                PreUpdate,
                ui_guard::update_mod_ui_pointer
                    .after(crate::input::InputSet::Read)
                    .before(crate::input::clicks::ClickMessages)
                    .before(crate::input::controls::Pick),
            )
            .add_systems(
                Update,
                (events::sync_providers, events::drain_core_events)
                    .chain()
                    .after(ModStage::InputDispatch)
                    .before(ModStage::PreWorldTick),
            )
            .add_systems(
                Update,
                actions::flush_mod_actions
                    .after(ModStage::PreWorldTick)
                    .before(ModStage::WorldTick),
            )
            .add_systems(
                Update,
                (events::drain_core_events, events::emit_world_state_events)
                    .after(ModStage::WorldTick)
                    .before(ModStage::PostWorldTick),
            )
            .add_systems(
                Update,
                actions::flush_mod_actions
                    .after(ModStage::PostWorldTick)
                    .before(ModStage::ModeUpdate),
            )
            .add_systems(
                Update,
                cosave::finish_save_capture
                    .after(ModStage::OnSaveCapture)
                    .before(ModStage::OnSaveRestore),
            )
            .add_systems(Update, cosave::finish_save_restore.after(ModStage::OnSaveRestore))
            .add_systems(
                Update,
                (
                    native_options::load_and_persist_mod_options,
                    native_options::sync_native_options_and_keys,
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
    use paragon_core::world::World as RulesWorld;
    use paragon_core::world::state::timer::WorldClock;
    use paragon_plugin::actions::ModActions;

    #[test]
    fn mod_actions_flush_after_producing_stage_and_before_next_stage() {
        #[derive(Resource, Default)]
        struct Observed {
            world_tick_saw_paused: Option<bool>,
            world_tick_queue_empty: Option<bool>,
            mode_update_saw_paused: Option<bool>,
            mode_update_queue_empty: Option<bool>,
        }

        let mut app = App::new();
        RulesWorld::install(app.world_mut());
        app.init_resource::<Observed>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<GizmoConfigStore>()
            .init_gizmo_group::<DefaultGizmoConfigGroup>()
            .add_plugins(ModsHostPlugin)
            .add_systems(
                Update,
                (
                    (|mut actions: ResMut<ModActions>| {
                        actions.set_paused(true, false);
                    })
                    .in_set(ModStage::PreWorldTick),
                    (|clock: Res<WorldClock>, actions: Res<ModActions>, mut obs: ResMut<Observed>| {
                        obs.world_tick_saw_paused = Some(clock.paused());
                        obs.world_tick_queue_empty = Some(actions.is_empty());
                    })
                    .in_set(ModStage::WorldTick),
                    (|mut actions: ResMut<ModActions>| {
                        actions.set_paused(false, false);
                    })
                    .in_set(ModStage::PostWorldTick),
                    (|clock: Res<WorldClock>, actions: Res<ModActions>, mut obs: ResMut<Observed>| {
                        obs.mode_update_saw_paused = Some(clock.paused());
                        obs.mode_update_queue_empty = Some(actions.is_empty());
                    })
                    .in_set(ModStage::ModeUpdate),
                ),
            );

        app.world_mut().run_schedule(Update);

        let obs = app.world().resource::<Observed>();
        assert_eq!(obs.world_tick_saw_paused, Some(true));
        assert_eq!(obs.world_tick_queue_empty, Some(true));
        assert_eq!(obs.mode_update_saw_paused, Some(false));
        assert_eq!(obs.mode_update_queue_empty, Some(true));
    }
}
