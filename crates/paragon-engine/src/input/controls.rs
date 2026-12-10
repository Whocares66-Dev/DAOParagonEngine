//! The mouse in the world: the cursor's pick (the engine's, `UpdateCursor` 0x0070F270 over the ray through the physics
//! scene), the camera's hold on the act button, and the select button's drag box. What a click then does is its
//! messages' (input/clicks.rs), which the mapper sends and the cursor's group lets through.
//!
//! - **The buttons:** the right button acts and the left selects, swapped where the options' `SwapMouseButtons` is set
//!   (ClientOptions +0x350 through 0x00838210, which swaps DirectInput's 0x0C and 0x0D both for events, 0x00880230, and
//!   for the polled query, 0x0087E13B): [`MouseButtons`].
//! - **The look** is the act button held: the camera's (`CameraControllerBase::ReadInput` 0x007EDC60) latches once the
//!   mouse's x and y motion, summed with their signs (input 11 plus input 12, as whole mickeys into its +0x18,
//!   0x007EDEB7 and 0x007EDEDE), is more than 30 mickeys either way (`DelayCameraLookOffset`, ClientOptions +0x634
//!   rounded by 0x008E34F0), the motion before it dropped ([`Orbit`]). While it is latched the cursor's group is
//!   `CursorLookMode` (0x00710120), which lets no click through.
//! - **The target under the cursor** (#256) is the engine's: the cursor's ray through the physics scene and the pick's
//!   walk over its hits (`cursor_pick`; DAOLib dev/GUI.md, "The cursor's pick"). UpdateCursor (0x0070F270) lets the
//!   attribute GUITargetedPlayer (0x00C35FF0), when neither 0 nor -1, stand for the pick's answer; it is set with the
//!   cursor over a portrait (gui.rs). The pick runs as the mode's update calls it ([`update_cursor`], [`UnderCursor`]).
//!
//! Inferred (#169): a creature met by a capsule in place of its own shapes and selection volume (`object_verdict` and
//! `pick` list the pick's other inferences). The cursor's shapes are cursor.rs's (#338), the glow glow.rs's (#339).
mod actions;
mod creatures;
mod cursor;
mod drag;
mod mouse;
mod picking;

pub(crate) use actions::act_on;
pub use actions::{ClickHost, creature_kind};
pub use creatures::{CreatureShapes, Creatures, HeldShapes};
pub(crate) use creatures::{body_hit, body_size, selection_capsule};
pub use cursor::*;
pub use drag::*;
pub(crate) use mouse::read_look;
pub use mouse::{MouseButtons, MouseOptions, Orbit, Pointer};
pub use picking::PickScene;
#[cfg(feature = "remote")]
pub use picking::{PickFrom, pick_at};

use bevy::prelude::*;

/// The ground under a click that acted on no object, for the party's group move (walk.rs `click_route`): the point the
/// cursor's pick met, in the game's axes. `UpdateCursor` (0x0070F270) keeps the pick's ground record (explore +0xD0)
/// and the move goes to it (`MoveCharacterToLocationMessage` 0x0070C9A0 → `MoveTo` 0x0070BE80; DAOLib dev/GUI.md).
#[derive(Resource, Default)]
pub struct GroundClick(pub Option<Vec3>);

pub struct ControlsPlugin;

impl Plugin for ControlsPlugin {
    fn build(&self, app: &mut App) {
        let settings = crate::settings::Settings::in_world(app.world());
        let options = crate::ui::options::load_from(settings.options_file.as_deref());
        if !app.world().contains_resource::<MouseButtons>() {
            app.insert_resource(MouseButtons::from_options(&options));
        }
        if !app.world().contains_resource::<MouseOptions>() {
            app.insert_resource(MouseOptions::from_options(&options));
        }
        app.init_resource::<Orbit>()
            .init_resource::<GroundClick>()
            .init_resource::<DragBox>()
            .init_resource::<UnderCursor>()
            .init_resource::<LastPick>()
            .add_systems(Startup, spawn_drag_outline)
            // The messages of the frame's clicks are handled as they are dispatched, before the mode's update
            // (`EclipseGame::Update` 0x00412EB0: the dispatch, then `FrameUpdate`).
            .configure_sets(PreUpdate, Pick.after(crate::input::clicks::ClickMessages))
            .add_systems(
                PreUpdate,
                (
                    read_look,
                    update_cursor.in_set(Pick),
                    // The mode's update reads the inputs `InputSet::Read` filled (GameModeExplore::Update 0x00712F90).
                    drag_box.after(update_cursor),
                )
                    .after(crate::input::InputSet::Read),
            );
    }
}

#[cfg(test)]
fn with_hero() -> (paragon_core::world::World, u32, u32) {
    let mut w = paragon_core::world::World::default();
    let hero = w.hero();
    paragon_core::game::party::selection::restore_selected(
        &mut w,
        hero,
        paragon_core::scripting::value::OBJECT_INVALID,
    );
    let area = w.place(hero).map_or(0, |o| o.area);
    (w, hero, area)
}
