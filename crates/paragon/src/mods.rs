//! Host runtime for Bevy-native Paragon mods ([`paragon_plugin`]).
//!
//! Wires every SDK resource, message, UI pointer guard, portrait bridge, 3D overlay renderer,
//! built-in Mod Settings overlay (`F9`), and per-save co-save lifecycle into Paragon's ECS app.

pub(crate) mod actions;
pub(crate) mod cosave;
pub(crate) mod events;
pub(crate) mod options_ui;
pub(crate) mod portraits;
pub(crate) mod ui_art;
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
        app.init_resource::<options_ui::ModOptionsOverlayState>()
            .add_systems(
                PreUpdate,
                ui_guard::update_mod_ui_pointer
                    .after(crate::input::InputSet::Read)
                    .before(crate::input::clicks::ClickMessages)
                    .before(crate::input::controls::Pick),
            )
            .add_systems(
                Update,
                (
                    events::sync_providers,
                    events::mirror_cursor_target,
                    events::drain_core_events,
                )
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
                events::drain_core_events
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
                    ui_art::sync_mod_ui_art,
                    portraits::sync_mod_portraits,
                    world_draw::draw_mod_world_overlays,
                    options_ui::load_and_persist_mod_options,
                    options_ui::toggle_mod_options_overlay,
                    options_ui::sync_mod_options_overlay,
                )
                    .after(crate::frame::ModeUpdateSet),
            );
    }
}
