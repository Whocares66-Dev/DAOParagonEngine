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
                    .in_set(ModStage::PreWorldTick)
                    .before(actions::PreTickActionsBarrier),
            )
            .add_systems(
                Update,
                actions::flush_mod_actions
                    .in_set(ModStage::PreWorldTick)
                    .after(actions::PreTickActionsBarrier),
            )
            .add_systems(
                Update,
                (events::drain_core_events, events::emit_world_state_events)
                    .in_set(ModStage::PostWorldTick)
                    .before(actions::PostTickActionsBarrier),
            )
            .add_systems(
                Update,
                actions::flush_mod_actions
                    .in_set(ModStage::PostWorldTick)
                    .after(actions::PostTickActionsBarrier),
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
