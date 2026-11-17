//! The script machine's engine structures, kept by handle. To go to `scripting/`.

use crate::game::commands::CommandData;
use crate::game::commands::Location;
use crate::game::effects::EffectData;
use crate::scripting::events::EventData;
use crate::world::World;

/// What an engine structure's handle stands for.
#[derive(Clone, Debug)]
pub enum EngineData {
    Event(EventData),
    Location(Location),
    Command(CommandData),
    Effect(EffectData),
}

impl World {
    /// Keeps an engine structure and returns its handle (never 0, the null handle).
    pub fn keep(&mut self, data: EngineData) -> u64 {
        let id = self.next_engine;
        self.next_engine += 1;
        self.engines.insert(id, data);
        id
    }

    pub fn engine(&self, id: u64) -> Option<&EngineData> {
        self.engines.get(&id)
    }
}
