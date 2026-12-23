//! The engine's input as rules (#392), in two parts (DAOLib dev/INPUT.md; the area's page):
//!
//! - **The stack**, device to action, which knows nothing of the game: the input word ([`word`]), the key events a
//!   frame's devices make ([`clicks`] for the mouse's double click), the registrations as data ([`tables`]), the keys'
//!   messages and the numbered inputs' bindings ([`bindings`]), and the gate that says what may pass now ([`modes`],
//!   with the movies' commands on it in [`contexts`]).
//! - **The explore mode's pointer**, one game mode's use of the stack: what is under the cursor ([`pick`]), the
//!   cursor's group and name ([`contexts`], [`cursor`]), the mode's input state across switches and frames
//!   ([`explore`]) and the aim of an ability waiting for its target ([`aim`]).
//!
//! The world keeps the gate, the explore mode's state and the aim ([`InputState`]); the app's input/ reads the devices,
//! casts the cursor's ray and runs the systems.

pub mod aim;
pub mod contexts;
#[cfg(test)]
mod contract_tests;
pub mod explore;
pub mod pick;

pub use paragon_input::{bindings, clicks, cursor, modes, tables, word};

/// What the world keeps of the input: the gate's groups and which are on (`InputModes`), the explore mode's state
/// ([`explore::ExploreInput`]) and the aim ([`aim::CursorTarget`]). The game mode switch moves them ([`explore`]).
#[derive(Debug, bevy_ecs::resource::Resource)]
pub struct InputState {
    pub modes: modes::InputModes,
    pub explore: explore::ExploreInput,
    pub aim: aim::CursorTarget,
    pub idle_cursor: cursor::Idle,
}

impl crate::world::World {
    /// The input's state ([`InputState`]): its gate, the explore mode's input and the aim, a resource of the rules'
    /// world.
    pub fn input(&self) -> &InputState {
        self.ecs().resource::<InputState>()
    }

    /// [`Self::input`], to change it.
    pub fn input_mut(&mut self) -> &mut InputState {
        self.ecs_mut().resource_mut::<InputState>().into_inner()
    }
}

impl Default for InputState {
    /// The input as a new game has it: the controller starts in the explore mode with no switch made, so the explore
    /// mode's group is in the game mode's slot (`GameModeExplore::Enter`'s `Activate`, 0x0070E8C8).
    fn default() -> Self {
        let mut modes = modes::InputModes::default();
        modes.activate(modes::Slot::GameMode, tables::Group::GameModeExplore);
        Self {
            modes,
            explore: Default::default(),
            aim: Default::default(),
            idle_cursor: Default::default(),
        }
    }
}
