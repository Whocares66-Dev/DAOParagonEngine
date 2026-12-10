//! Module-to-module script events raised by game mode switches, character generation, party picker, and death screens
//! (`GAMEMODE_CHANGE`, `CHARGEN_*`, `PARTYMEMBER_*`, `PARTYPICKER_*`, `DEATH_RES_PARTY`).

use crate::scripting::events::EventData;

/// Builds a module-to-module script event: creator and target `module`, optional `objects` and `ints` lists.
pub fn module_event(module: u32, kind: i32, objects: Vec<u32>, ints: Vec<i32>) -> EventData {
    let mut e = EventData::new(kind);
    e.creator = module;
    e.target = module;
    e.data.set_objects(objects);
    if !ints.is_empty() {
        e.data.set_ints(ints);
    }
    e
}
