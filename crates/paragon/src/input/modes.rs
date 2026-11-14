//! The modes' gate as a resource: the rules are [`paragon_core::input::modes`]'s (#392).

use bevy::prelude::*;


/// The groups, their rules and which are on now (core's [`paragon_core::input::modes::InputModes`]).
#[derive(Resource, Debug, Default, Deref, DerefMut)]
pub struct InputModes(pub paragon_core::input::modes::InputModes);
