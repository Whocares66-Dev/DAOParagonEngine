//! What an area places for sound (DAOParagonEngine #30): its sound objects and its triggers' music states.
//! The sound projects (`.fev`) and sample banks (`.fsb`) are `paragon-formats`' (#565).

/// A sound an area places (a `SoundList` entry): an event by its path, where, and how the engine
/// changes the event's own properties (see DAOLib dev/AUDIO.md, "Q5").
#[derive(Clone, Debug, Default)]
pub struct AreaSound {
    /// Its object id: the SoundList entry's ObjectId of a `.are` or the ObjectID a save gave it, as
    /// `CCArea::ReadSoundList` (0x0067DA40) hands it to `CCSoundObject::CCSoundObject` (and so `CCObject`); 0 for an
    /// entry of a `.are` without one (-1 goes on to `CGameObject`'s constructor, which makes the id; the audio host
    /// holds no id counter), and for a sounds region's objects.
    pub id: u32,
    pub event: String,
    pub tag: String,
    pub at: [f32; 3],
    pub turn: [f32; 4],
    pub active: bool,
    /// Decibels, 0 or less.
    pub volume: f32,
    pub pitch: f32,
    pub fade_in_ms: i32,
    pub fade_out_ms: i32,
    pub max_distance_mult: f32,
    pub cone_inside: f32,
    pub cone_outside: f32,
    pub cone_volume: f32,
    /// Which of the four fields above the struct holds (bit 0 `MaxDistanceMult`, 1 `ConeInside`, 2 `ConeOutside`,
    /// 3 `ConeVolume`); the others are 0, as the engine reads them (0x007C21C0).
    pub present: u8,
    pub priority: i32,
    pub occludable: bool,
}

#[cfg(test)]
impl AreaSound {
    /// An object id as `ReadSoundList` reads it (`ReadFieldDWORD` default 0xFFFFFFFF, 0x0067DBF2): the id of an entry
    /// that has one, 0 for -1.
    pub(crate) fn id_of(object_id: i32) -> u32 {
        u32::try_from(object_id).unwrap_or(0)
    }
}

/// A music region's states: the `music_state` set as the party enters and leaves it, after delays.
#[derive(Clone, Copy, Debug, Default)]
pub struct MusicRegion {
    pub enter_state: i32,
    pub enter_delay_ms: i32,
    pub exit_state: i32,
    pub exit_delay_ms: i32,
}

#[cfg(test)]
mod tests {
    use super::AreaSound;

    #[test]
    fn a_sound_object_keeps_the_id_its_entry_carries() {
        assert_eq!(AreaSound::id_of(7), 7);
        assert_eq!(AreaSound::id_of(-1), 0);
    }
}
