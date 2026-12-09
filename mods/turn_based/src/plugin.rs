//! Bevy ECS plugin integrating [`crate::core::machine::TurnMachine`] into Paragon via
//! [`paragon_plugin`] and native Scaleform movies (`turnorder.swf` + `turnbased_tactics.swf`).

pub mod bridge;
pub mod options;
pub mod preview;
pub mod scaleform;
pub mod state;

use paragon_plugin::prelude::*;

/// Installs turn-based combat systems, command gating, 3D previews, native Scaleform UI movies,
/// native Options/KeyBindings, and per-save co-save persistence.
#[derive(Clone, Copy, Debug, Default)]
pub struct TurnBasedPlugin;

impl Plugin for TurnBasedPlugin {
    fn build(&self, app: &mut App) {
        let mut sf_bridge = scaleform::TurnScaleformBridge::default();
        if let Some(scaleform) = app.world().get_resource::<ModScaleform>().cloned() {
            scaleform::install_scaleform(&scaleform, &mut sf_bridge);
        }
        app.init_resource::<state::TurnBasedState>()
            .init_resource::<state::TurnHudState>()
            .insert_resource(sf_bridge)
            .add_systems(
                Startup,
                (
                    options::register_options,
                    scaleform::register_scaleform_movies,
                    bridge::install_command_gate,
                ),
            )
            .add_systems(
                Update,
                (options::sync_options_and_hotkeys, bridge::pre_tick_turn_machine)
                    .chain()
                    .in_set(ModStage::PreWorldTick),
            )
            .add_systems(
                Update,
                (
                    bridge::post_tick_turn_machine,
                    preview::update_hover_preview,
                    scaleform::sync_scaleform_ui,
                )
                    .chain()
                    .in_set(ModStage::PostWorldTick),
            )
            .add_systems(
                Update,
                options::capture_cosave
                    .in_set(ModStage::OnSaveCapture)
                    .run_if(on_save_capture),
            )
            .add_systems(
                Update,
                options::restore_cosave
                    .in_set(ModStage::OnSaveRestore)
                    .run_if(on_save_restore),
            );
    }
}
