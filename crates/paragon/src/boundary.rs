//! Where what the rules decide reaches presentation: a list core fills for the app (a camera shake, a sound asked, a
//! notice for the interface) becomes the app's messages of core's own payload type, read by a `MessageReader` in the
//! system that carries it out.
//!
//! Each list is relayed by its own [`relay`], placed immediately before its reader, at the point of the frame where the
//! list was taken before (never at one central point: a list a later set fills would be read a frame late). A message
//! keeps the list's order, and each reader reads each message once.
//!
//! A message is kept until Bevy updates the message buffers, which, with the time plugin, waits for a fixed step
//! (`message_update_condition`); while the game is paused (`Time<Virtual>` paused, `frame::follow_pause`) no fixed step
//! runs and every message written in the pause stays readable to its end. So a reader of these messages is registered
//! with the plugin that relays them and runs every frame, with no run condition: a reader skipped for a while, or one
//! added later, would read the pause's backlog again. A list whose taker legitimately waits (gated by the game mode, or
//! returning before it takes while what it needs is missing) stays a list core keeps.

use crate::scripting::ScriptWorld;
use bevy::prelude::*;

/// A system that takes a list of core's world with `take` and writes it as messages, in its order. The take is the app's
/// own bookkeeping, not a change of the world's (`redraw_changed` and `redraw_worn` wait on one).
pub(crate) fn relay<M: Message>(
    take: fn(&mut paragon_core::world::World) -> Vec<M>,
) -> impl FnMut(ResMut<ScriptWorld>, MessageWriter<M>) {
    move |mut world: ResMut<ScriptWorld>, mut told: MessageWriter<M>| {
        let list = take(&mut world.bypass_change_detection().0);
        if !list.is_empty() {
            told.write_batch(list);
        }
    }
}
