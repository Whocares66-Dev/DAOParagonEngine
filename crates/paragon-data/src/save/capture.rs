//! Capturing the running script world into Paragon's in-memory save model (`paragon_formats::save::Save`), which
//! `savewrite` writes as a vanilla `.das` + `.das.met` save in Paragon's own characters folder (never modifying the
//! player's original profile) and `savegame` reads back.
//!
//! What is kept: the creatures', placeables' and triggers' commands (the one under way and the queue), the party's
//! tactics, the event queue's events and the clocks (the world timer, the time played), journal, plot actions, world
//! map, audio state, stores, areas of effect, and object records. An area's sound objects and audio regions are the
//! audio host's (`AudioNow`). A store is kept as the engine keeps it (#154): its money, marks, buy lists and stock,
//! not its variables nor its items' trade state.

use std::path::PathBuf;

pub mod area_record;
pub mod audio_state;
pub mod game_record;
pub mod looping;
pub mod object_records;
pub mod save_slots;

/// The folder Paragon keeps its saves in: `PARAGON_SAVES` when set, else the vanilla Dragon Age profile folder
/// (`<Documents>/BioWare/Dragon Age`).
pub fn saves_dir() -> PathBuf {
    paragon_assets::save::own_saves_dir()
}
