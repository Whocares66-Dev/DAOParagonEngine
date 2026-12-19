//! The marks a save and a load leave for the holders they run: the words other areas read to know "this is a save's
//! load", "a save is being written" and "this area is being built from the save tree". They decide nothing here; each
//! holder's writer and reader asks them.
//!
//! - **Loaded from a save** (`GameModeLoadingState`+0x68): copied in when the loading mode takes a saved game's load
//!   (`GameModeLoading::AcceptData` 0x006C6D90, after `SetLoadKind`), zeroed when any later load of any kind begins
//!   (`GameModeLoadingState::Begin` 0x006C50B0). It stays set through the load's steps, the area steps after them and
//!   the play after those: its readers are all on load paths (an object's reader reads its commands only under it,
//!   `CCObject::LoadFromStruct` 0x00698ED0; the hero's reader its play time, 0x0069DBB0; the area steps pick the save's
//!   event numbers by it, 0x006C8EF0; the party's placement keeps the saved places, 0x006C73C0).
//! - **A save is being written** (+0x70, the save worker's step): set when the loading mode takes a save
//!   (`SetLoadKind(3)` 0x006C63F0), zeroed by the next `Begin`. An object's writer writes its commands only under it
//!   (`CCObject::SaveToStruct` 0x00697EE0), so an area a list swap writes into the tree keeps none. Here it ends with
//!   the save ([`SaveMarks::save_written`]): every other writer of the tree, the list swap, runs only after a `Begin`.
//! - **Built from the save tree** (`CCArea`+0x234, one word an area): set when an area is built from a struct of the
//!   tree that names an object id (`CCArea::Load` 0x0068B1B0, at 0x0068B36D), in a saved game's load and in a list swap
//!   alike; cleared for every area of the list by the load, after the party is placed (0x006C82BC), and by the swap
//!   before it (0x006C8DFC). While it is set no trigger and no area of effect of the area raises ENTER or EXIT
//!   (`CCObject::RaiseEnterOrExitEvent` 0x00698850 tests it first), so the creatures a load puts inside them are listed
//!   in silence.

use std::collections::BTreeSet;

/// The two words of the loading state and the areas' built-from-the-tree words.
#[derive(Clone, Debug, Default, bevy_ecs::resource::Resource)]
pub struct SaveMarks {
    loaded_from_save: bool,
    writing: bool,
    built_from_tree: BTreeSet<u32>,
}

impl crate::world::World {
    /// The marks a save and a load leave for the holders ([`SaveMarks`]), a resource of the rules' world.
    pub fn save_marks(&self) -> &SaveMarks {
        self.ecs().resource::<SaveMarks>()
    }

    /// [`Self::save_marks`], to change it.
    pub fn save_marks_mut(&mut self) -> &mut SaveMarks {
        self.ecs_mut().resource_mut::<SaveMarks>().into_inner()
    }
}

impl SaveMarks {
    /// Whether the load under way, or the last one, was a saved game's.
    pub fn loaded_from_save(&self) -> bool {
        self.loaded_from_save
    }

    /// Whether a save is being written.
    pub fn writing(&self) -> bool {
        self.writing
    }

    /// Whether `area` is being built from the save tree, so that its triggers and areas of effect raise no ENTER or
    /// EXIT.
    pub fn built_from_tree(&self, area: u32) -> bool {
        self.built_from_tree.contains(&area)
    }

    /// An area built from a struct of the save tree that names its object id (`CCArea::Load` 0x0068B1B0, 0x0068B36D).
    pub fn area_built_from_tree(&mut self, area: u32) {
        self.built_from_tree.insert(area);
    }

    /// Whether any area of the list is still being built from the tree.
    pub(crate) fn any_built_from_tree(&self) -> bool {
        !self.built_from_tree.is_empty()
    }

    /// Every area's word cleared (the load's step 0x16, 0x006C82BC; the swap's step 0xC, 0x006C8DFC).
    pub(crate) fn areas_built(&mut self) {
        self.built_from_tree.clear();
    }

    /// A load of any kind begins (`GameModeLoadingState::Begin` 0x006C50B0): both words zeroed. The areas' words are
    /// the areas' and are left.
    pub(crate) fn begin_load(&mut self) {
        self.loaded_from_save = false;
        self.writing = false;
    }

    /// The loading mode took a saved game's load (`AcceptData` 0x006C6D90, kind 2 with the request's flag).
    pub(crate) fn saved_game_accepted(&mut self) {
        self.loaded_from_save = true;
    }

    /// Marks a world being restored from a save as loaded from a save so object loaders restore saved commands and
    /// action queues before the loading mode replaces the active world.
    pub fn mark_loaded_from_save(&mut self) {
        self.loaded_from_save = true;
    }

    /// The loading mode took a save (`SetLoadKind(3)` 0x006C63F0: the worker's step 1).
    pub(crate) fn save_accepted(&mut self) {
        self.writing = true;
    }

    /// The save is written and the worker finished (its step 0xB, 0x006C6520).
    pub(crate) fn save_written(&mut self) {
        self.writing = false;
    }
}
