//! A sound object's own fields (`CCSoundObject`): whether it is on, and whether it was asked to play. Only a sound
//! object holds one (a component of its entity, [`World::sound`](crate::world::World::sound)); its event, positions and
//! ranges are the audio host's, which reads these two flags and hands the playing one back as its tick changes it.

/// A sound object's two flags (`CCSoundObject`).
#[derive(Clone, Debug, PartialEq, Eq, bevy_ecs::component::Component)]
pub struct Sound {
    /// Active (+0x4A0): on as made (`CCSoundObject::CCSoundObject` 0x007C1F10, at 0x007C1FAE); the area's list and a save
    /// read it, ActivateSoundByTag (`SetActive` 0x007C2190) writes it, and the save keeps it.
    pub active: bool,
    /// Whether it was asked to play (+0x4A1): off as made (0x007C1FB5); PlaySoundObject (0x007C20F0) sets it, StopSoundObject
    /// (0x007C1FF0) clears it, and the audio host's tick writes it as it starts the sound. Neither load sets it.
    pub playing: bool,
}

impl Default for Sound {
    fn default() -> Self {
        Self {
            active: true,
            playing: false,
        }
    }
}

crate::record! { Sound {
    active: Flag;
    playing: Flag;
} }

impl crate::world::World {
    /// A sound object's flags (`CCSoundObject`'s), the part of the object of id `id`: none for an id naming no object
    /// and for an object of another kind.
    pub fn sound(&self, id: u32) -> Option<&Sound> {
        self.part(id)
    }

    /// [`World::sound`], to change it: the part is marked changed, not the object.
    pub fn sound_mut(&mut self, id: u32) -> Option<&mut Sound> {
        self.part_mut(id)
    }
}
