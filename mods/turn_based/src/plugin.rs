//! Bevy ECS plugin integrating [`crate::core::machine::TurnMachine`] into Paragon via
//! [`paragon_plugin`].

pub mod bar_ui;
pub mod bridge;
pub mod options;
pub mod preview;
pub mod sheet_ui;
pub mod state;
pub mod tactics_ui;

use paragon_plugin::prelude::*;

/// Installs turn-based combat systems, command gating, 3D previews, HUD bar, stat sheet, options,
/// and per-save co-save persistence.
#[derive(Clone, Copy, Debug, Default)]
pub struct TurnBasedPlugin;

impl Plugin for TurnBasedPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<state::TurnBasedState>()
            .init_resource::<state::TurnHudState>()
            .init_resource::<tactics_ui::TacticsUiState>()
            .add_systems(Startup, (options::register_options, bridge::install_command_gate))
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
                    bar_ui::sync_turn_order_bar,
                    sheet_ui::sync_creature_sheet,
                    tactics_ui::sync_tactics_checkbox,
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
