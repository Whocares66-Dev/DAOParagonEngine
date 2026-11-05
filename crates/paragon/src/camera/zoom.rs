//! The zoom's script side (issue #26): a script's pending zoom taken into the controller. The zoom's rules (the setting,
//! the eased scene zoom, the view switch, the pitch that goes with them) are `paragon_core::camera`'s.

use super::GameCamera;
use bevy::prelude::*;

/// SetZoomLevel's value (0x00666790) becomes the controller's pending zoom.
pub(super) fn script_zoom(mut world: ResMut<crate::scripting::ScriptWorld>, mut game: ResMut<GameCamera>) {
    if let Some(zoom) = world.0.interface.camera_zoom.take() {
        game.zoom_pending = Some(zoom);
    }
}
