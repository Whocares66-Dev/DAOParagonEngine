//! Character creation's requirements (the creation and level-up screens, `GUICharGen`, `GUICharGenBase`, `GUILevelUp`,
//! their paperdoll `GUIPaperdoll`, and `CCPlayer`'s part, GOG 1.05), a file a mechanism:
//!
//! - [`reset`]: a new game's reset as creation's first scene starts, and the start menu's choice of hero.
//! - [`import`]: a saved hero brought into creation, whole or for its looks alone.
//! - [`choices`]: each choice's message as the script event the module hears, and a made character's order of events.
//! - [`ending`]: the end of creation or of a level-up.
//! - [`character_file`]: the attribute and ability picks kept by the paperdoll.
//! - [`appearance`]: the appearance page's start and the paper creature made again.
//! - [`save_info`]: the file name the host uses on Save.
//! - [`paperdoll`]: the paperdoll's portrait, figure, voice and head.
//! - [`sound_set`]: the voice page's pick and audition.
//! - [`commands`]: the script commands that start creation and read a background's defaults.
//!
//! A test calls the screen's message handler (or the player's function the handler calls) on a world made by [`world`]
//! or [`hero_at_row`] (the root's), with what the host would hand it, and reads what the handler answers for the host
//! to carry out, the events the module hears, and the world.
//!
//! Its open items are the root's 7 to 10.

use super::*;
use crate::game::party::membership::{ACTIVE, AVAILABLE, members, set_follower_state};
use crate::game_modes::chargen::cc_player::reset_for_char_gen;
use crate::math::Vec3;
use crate::scripting::events::EventData;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::state::object::ObjectType;

mod appearance;
mod character_file;
mod choices;
mod commands;
mod ending;
mod import;
mod paperdoll;
mod reset;
mod save_info;
mod sound_set;
