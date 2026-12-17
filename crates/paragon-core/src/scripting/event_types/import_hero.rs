//! script.ldf's `EVENT_TYPE_IMPORT_HERO`: a whole hero import completed (`CCPlayer::CreateHeroFromChargen`).

use crate::scripting::events::EventData;

/// Its type number (0x35).
pub const KIND: i32 = 0x35;

/// Part of `CCPlayer::CreateHeroFromChargen` (0x0069DF10, 0x0069E0C4) (the IMPORT_HERO event it queues): creator the
/// imported hero, target the module, no slots.
pub fn create_hero(hero: u32, module: u32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = hero;
    e.target = module;
    e
}
