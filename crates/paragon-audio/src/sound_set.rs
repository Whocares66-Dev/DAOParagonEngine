//! A creature's sound-set line: which line of an entry a `PlaySoundSet` plays, and whether it plays at all, as the
//! exe's backend decides it (`ScriptBackend::ForScript_PlaySoundSet` 0x006B5740 with the sound manager's shuffle
//! bags, `SoundManager::PickRandomSoundSetEntry` 0x005B8890 and `AddSoundSetEntries` 0x005B8970; DAOLib
//! `dev/script_commands/sounds.md`). The tables' values come from the host; the draws come from
//! [`paragon_math::random::Randoms`].
//!
//! The manager keeps, per sound set and entry, a bag of the lines not yet played and the line played last. A line is
//! drawn from the bag by the C runtime's `rand` (`rand() % size`) and leaves it; an empty bag is dropped, and the next
//! play fills a new one with every line but the last played, so no line plays twice in a row across a refill.
//!
//! The bags live in the entry of the sound project the set names: `AddSoundSetEntries` finds it (`WStringMap::Find`
//! 0x005B8060, called at 0x005B89AF) and does nothing where the manager holds no such project; `LoadSoundSet`
//! 0x005B80B0 is only a project group's property getter (its slot 5, `CContentBank_FMOD::GetGroupProperty` 0x005C2290),
//! not a registration. Projects come in by `LoadProject` 0x005BA220 (`SyncProjects` 0x005BB040, a conversation's start)
//! and go by `UnloadProject` 0x005B8630 (`SyncProjects`, a creature's destruction, a conversation's end), taking their
//! bags with them: a project is held once for each load of its name ([`SoundSetBags::load_project`]) and goes at the
//! unload of its last ([`SoundSetBags::unload_project`]). The creatures' loads and unloads reach the host in the order
//! the exe made the calls, one message type of [`ProjectStep`]s told it ([`crate::world::World::tell`]). A set whose
//! project is not held (its load failed) gets no bag, so an entry of several lines plays none of them and draws
//! nothing.

mod bags;
mod play;

#[cfg(test)]
mod bags_tests;
#[cfg(test)]
mod play_tests;
#[cfg(test)]
mod project_tests;

pub use bags::{NO_LAST_PLAYED, ProjectStep, SOLE_HOLDER, SoundSetBags};
pub use play::{
    EntryTables, SOUND_SET_COMBAT_DEATH, SoundSetVoice, choose_line, disables_2da_probabilities,
    for_script_play_sound_set_gate, play_sound_set_voice,
};
