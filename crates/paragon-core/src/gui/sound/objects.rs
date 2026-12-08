impl crate::world::World {
    /// The flags of the sound object `id` of `area`, while it is one: an area's own sound list's objects are the area's
    /// (`CCArea::ReadSoundList` 0x0067DA40, `world::area::add_sound`), and a world made again by a load holds other
    /// objects under the ids, which are left alone.
    pub fn sound_object_mut(&mut self, id: u32, area: u32) -> Option<&mut crate::world::objects::sound::Sound> {
        if self.place(id)?.area != area {
            return None;
        }
        self.sound_mut(id)
    }
}

#[cfg(test)]
mod tests;
