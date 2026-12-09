//! Bevy UI pointer blocking and hover/click helpers for mods that spawn Bevy UI nodes alongside
//! Dragon Age's native Scaleform interface.

use bevy_ecs::component::Component;
use bevy_ecs::resource::Resource;
use paragon_math::math::Vec2;

/// Marker for any Bevy UI node spawned by a mod that should block Paragon's 3D world picking and
/// click-to-move/attack when the pointer hovers or clicks it.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BlocksWorldPointer;

/// Lightweight interactive state updated every frame by the host mod runtime for any Bevy UI node
/// carrying this component. Works reliably alongside Scaleform even when Bevy's built-in picking
/// backend is disabled.
///
/// Nodes with [`ModInteractive`] automatically block world pointer clicks too.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModInteractive {
    pub hovered: bool,
    pub pressed: bool,
    pub just_clicked: bool,
    pub just_right_clicked: bool,
}

/// Live UI pointer & input-focus snapshot maintained by the host.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct ModUiState {
    /// Current logical cursor coordinates inside the primary window, if present.
    pub cursor_logical: Option<Vec2>,
    /// True when the pointer is over a vanilla Scaleform movie.
    pub over_vanilla_gui: bool,
    /// True when the pointer is over any visible mod [`BlocksWorldPointer`] / [`ModInteractive`] node.
    pub over_mod_ui: bool,
    /// True when a text input field (e.g. character name, save description) has keyboard focus.
    /// Mods should ignore single-key hotkeys while this is true.
    pub text_input_focused: bool,
}

impl ModUiState {
    pub fn over_any_ui(&self) -> bool {
        self.over_vanilla_gui || self.over_mod_ui
    }
}
