//! Character creation's requirements (the creation and level-up screens, `GUICharGen`, `GUICharGenBase`, `GUILevelUp`,
//! their paperdoll `GUIPaperdoll`, and `CCPlayer`'s part, GOG 1.05), a file a mechanism:
//!
//! - [`reset`]: a new game's reset as creation's first scene starts, and the start menu's choice of hero.
//! - [`import`]: a saved hero brought into creation, whole or for its looks alone.
//! - [`choices`]: each choice's message as the script event the module hears, and a made character's order of events.
//! - [`ending`]: the end of creation or of a level-up.
//! - [`character_file`]: what the paperdoll keeps of the picks, and the character file it writes and reads.
//! - [`seeded`]: the seeded characters listed and one put on the screen.
//! - [`appearance`]: the appearance page: its start, the head preset's slider, the paper creature made again, a
//!   character file's head.
//! - [`save_info`]: the review page's Save, the character file written.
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
use crate::game_modes::chargen::gui_paperdoll::{CharData, CharFields, handle_message_load_seeded_characters};
use crate::math::Vec3;
use crate::scripting::events::EventData;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::state::object::ObjectType;

/// A seeded character's file as the reader gives it: its name, race and file name, with two attributes, two abilities
/// and two portrait floats.
fn seeded_file(name: &str, race: u32) -> CharFields {
    CharFields {
        gender: 1,
        race,
        class: 2,
        background: 3,
        name: name.into(),
        attributes: vec![(1, 4), (2, 5)],
        abilities: vec![10, 11],
        portrait: vec![0.5, 1.0],
        filename: format!("{name}.chr"),
    }
}

/// The seeded characters' load, each listed file's read giving the entry of `files` in the list's order.
fn load_seeded(seeded: &mut Vec<CharData>, screen_paperdoll: bool, files: Vec<Option<CharFields>>) -> bool {
    let names: Vec<String> = (0..files.len()).map(|i| i.to_string()).collect();
    handle_message_load_seeded_characters(seeded, screen_paperdoll, &names, |name| {
        files[name.parse::<usize>().unwrap()].clone()
    })
}

mod appearance;
mod character_file;
mod choices;
mod commands;
mod ending;
mod import;
mod paperdoll;
mod reset;
mod save_info;
mod seeded;
mod sound_set;
