//! A sound object's own fields (`CCSoundObject`): whether it is on, whether it was asked to play, and whether it is in
//! the world. Only a sound object holds one (a component of its entity, [`World::sound`](crate::world::World::sound));
//! its event, positions and ranges are the audio host's, which reads these flags and hands the playing one back as its
//! tick changes it.

use crate::audio::sound_object::SoundObjectState;
use crate::world::state::object::ObjectType;

/// A sound object's three flags (`CCSoundObject`).
#[derive(Clone, Debug, PartialEq, Eq, bevy_ecs::component::Component)]
pub struct Sound {
    /// Active (+0x4A0): on as made (`CCSoundObject::CCSoundObject` 0x007C1F10, at 0x007C1FAE); the area's list and a
    /// save read it, ActivateSoundByTag (`SetActive` 0x007C2190) writes it, and the save keeps it.
    pub active: bool,
    /// Whether it was asked to play (+0x4A1): off as made (0x007C1FB5); PlaySoundObject (0x007C20F0) sets it,
    /// StopSoundObject (0x007C1FF0) clears it, and the audio host's tick writes it as it starts the sound. Neither load
    /// sets it.
    pub playing: bool,
    /// In the world (+0x4A2): off as made (0x007C1F10); the object's slot 0x140, `CCSoundObject::SetActive(unsigned
    /// char)` (0x007C2090, [`crate::world::World::sound_set_in_world`]), writes it: the area made current after a load
    /// puts each of its sound objects in (`CCArea::SetSoundsAndMusicActive` 0x0067C160,
    /// [`crate::world::World::set_area_sounds_in_world`]), the load's reset and a script's SetObjectActive(FALSE) take
    /// one out. Not saved (`SaveToStruct` 0x007C2970 has no field of it). The object holds an event instance (+0x440)
    /// while it is in, the audio host making the event with it.
    pub in_world: bool,
}

impl Default for Sound {
    fn default() -> Self {
        Self {
            active: true,
            playing: false,
            in_world: false,
        }
    }
}

crate::record! { Sound {
    active: Flag;
    playing: Flag;
    in_world: Flag;
} }

impl Sound {
    /// Its flags as the sound object's rules read them ([`crate::audio::sound_object`]): an event instance held while
    /// it is in the world.
    fn state(&self) -> SoundObjectState {
        SoundObjectState {
            active: self.active,
            playing: self.playing,
            in_world: self.in_world,
            has_instance: self.in_world,
        }
    }
}

impl crate::world::World {
    /// A sound object's flags (`CCSoundObject`'s), the part of the object of id `id`: none for an id naming no object
    /// and for an object of another kind.
    pub fn sound(&self, id: u32) -> Option<&Sound> {
        self.part(id)
    }

    /// [`Self::sound`], to change it: the part is marked changed, not the object.
    pub fn sound_mut(&mut self, id: u32) -> Option<&mut Sound> {
        self.part_mut(id)
    }

    /// A sound object's slot 0x140, `CCSoundObject::SetActive(unsigned char)` (0x007C2090), the in-world setter
    /// ([`SoundObjectState::set_in_world`]): the flag stored; out, the object stopped (its playing flag cleared where
    /// it had an instance, `Stop` 0x007C1FF0) and its instance deleted; in, its instance made where it had none. It
    /// never calls `CCObject::SetActive` (0x00698CD0): the object's active byte (+0x2C5), its scene and its commands
    /// are left as they are, and Active (+0x4A0) too. Whether `id` is a sound object.
    pub fn sound_set_in_world(&mut self, id: u32, in_world: bool) -> bool {
        let Some(sound) = self.sound_mut(id) else {
            return false;
        };
        let mut state = sound.state();
        state.set_in_world(in_world);
        (sound.playing, sound.in_world) = (state.playing, state.in_world);
        true
    }

    /// `CCArea::SetSoundsAndMusicActive` (0x0067C160), its sound objects' part: each sound object of the area's list
    /// given its in-world setter ([`Self::sound_set_in_world`], slot 0x140 at 0x0067C1D2) with `in_world`. The load's
    /// end puts the area made current in (`GameModeLoading`, the call with 1 after the load's events have run), the
    /// load's reset takes the old area out (with 0); the music's part is the audio host's.
    pub fn set_area_sounds_in_world(&mut self, area: u32, in_world: bool) {
        let sounds: Vec<u32> = self
            .ids()
            .into_iter()
            .filter(|&id| {
                self.get(id).is_some_and(|o| o.kind == ObjectType::Sound)
                    && self.place(id).is_some_and(|p| p.area == area)
            })
            .collect();
        for id in sounds {
            self.sound_set_in_world(id, in_world);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::math::Vec3;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// The in-world flag of each object, in the order given.
    fn in_world(w: &World, ids: &[u32]) -> Vec<bool> {
        ids.iter()
            .map(|&id| w.sound(id).expect("a sound object").in_world)
            .collect()
    }

    /// A sound object shall be made out of the world; when its area is put in the world, each sound object of that area
    /// and no other shall be in it, and when the area is taken out, each shall be out and stopped, its Active and the
    /// object's active byte left as they were. [`CCSoundObject::CCSoundObject` 0x007C1F10 (+0x4A2 0);
    /// `CCArea::SetSoundsAndMusicActive` 0x0067C160: slot 0x140 at 0x0067C1D2; `CCSoundObject::SetActive(unsigned
    /// char)` 0x007C2090, `Stop` 0x007C1FF0]
    #[test]
    fn set_sounds_and_music_active_0x0067c160_puts_the_areas_sound_objects_in_and_out() {
        let (mut w, area) = crate::test_support::world();
        let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let here = w.add(ObjectType::Sound, "fire", "", area, Vec3::ZERO);
        let away = w.add(ObjectType::Sound, "fire", "", other, Vec3::ZERO);
        assert_eq!(in_world(&w, &[here, away]), [false, false], "made out of the world");
        w.set_area_sounds_in_world(area, true);
        assert_eq!(in_world(&w, &[here, away]), [true, false], "the area's alone");
        w.sound_mut(here).unwrap().playing = true;
        w.set_area_sounds_in_world(area, false);
        let sound = w.sound(here).unwrap();
        assert_eq!((sound.in_world, sound.playing, sound.active), (false, false, true));
        assert!(
            w.activity(here).unwrap().active,
            "the active byte is not the in-world setter's"
        );
    }

    /// When a sound object out of the world is put out again, its playing flag shall be left as it is: it has no
    /// instance to stop. [`CCSoundObject::Stop` 0x007C1FF0: the test of +0x440]
    #[test]
    fn set_active_0x007c2090_out_of_the_world_stops_nothing_without_an_instance() {
        let (mut w, area) = crate::test_support::world();
        let o = w.add(ObjectType::Sound, "fire", "", area, Vec3::ZERO);
        w.sound_mut(o).unwrap().playing = true;
        assert!(w.sound_set_in_world(o, false));
        assert_eq!(w.sound(o).map(|s| (s.in_world, s.playing)), Some((false, true)));
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        assert!(!w.sound_set_in_world(c, false), "not a sound object");
    }
}
