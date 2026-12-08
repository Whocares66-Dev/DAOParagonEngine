//! Where the game's core meets DAOLib: the install's files read into core's plain values, with no Bevy (issue #392).
//!
//! paragon-core holds the game's rules and reads no file; DAOLib, through paragon-assets, reads the game's formats and
//! holds no rule. Each module here reads something of the player's install and gives it as the plain value a rule of
//! core takes, so the app, a tool and a test all get the same reading. Nothing here needs a running game: there is no
//! Bevy type, no level being played and no log (a read that fails comes back to its caller). The app (crates/paragon)
//! keeps the readers that make Bevy's values and the answers only a running game has.
//!
//! - [`add_ins`]: the add-in manager's records, from the settings' AddIns.xml and the add-ins' folders.
//! - [`campaign`]: a campaign's info files (the campaign's own and its add-ins') as the module's script variables.
//! - [`install_data`]: core's data trait answered from the install, which the script functions and the rules ask: the
//!   data tables as `GetM2DA*` reads them, the talk tables' strings, the templates and the items they carry.
//! - [`item_views`]: an item as the interface's movies read it, its template's and base item's texts read once.
//! - [`tables`]: the data tables' cells, rows and columns, of a table file or a merged table, read by
//!   paragon-formats and kept on the install; an area's colour grade.
//! - [`talk_tables`]: the text of a string id, in the order of the hero's gender.
//! - [`conversations`]: a conversation's `.dlg` as core's plain file.
//! - [`templates`]: a creature's, placeable's, item's, store's and trigger's template as the script world takes it.
//! - [`placeable_types`]: a placeable's type: its state controller, its transition animations, its walk-grid patches.
//! - [`animation_clips`]: a clip read once and shared.
//! - [`dialogue_dof`]: the dialogue's depth of field's values from the conversation tables.
//! - [`world_maps`]: the world maps' files, and the world map's part of a save.
//! - [`plot_files`]: the install's `.plo` files as core's plot records, for the plot manager.
//! - [`sound_files`]: a sound project (`.fev`) with its events by path, and a sample bank (`.fsb`) read from its file.
//! - [`saved_effects`]: a holder's effects as a save holds them, and back.
//! - [`savegame`]: a saved game of the original read by paragon-formats into Paragon's model of a save.
//! - [`fields`]: core's record walkers answered from a template's fields, a save's struct and the save's editor.
//!
//! `examples/` are the tools that read the install's scripts (the disassembler, the census, the command names, the
//! coverage, an event's run); `tests/` check core against the real install and are skipped where there is none.

pub mod add_ins;
pub mod animation_clips;
pub mod campaign;
pub mod conversations;
pub mod cursor_file;
pub mod dialogue_dof;
pub mod fields;
pub mod install_data;
pub mod item_views;
pub mod placeable_types;
pub mod plot_files;
pub mod saved_effects;
pub mod savegame;
pub mod sound_files;
pub mod tables;
pub mod talk_tables;
pub mod templates;
pub mod visual_clips;
pub mod world_maps;

#[cfg(test)]
mod test_support;
