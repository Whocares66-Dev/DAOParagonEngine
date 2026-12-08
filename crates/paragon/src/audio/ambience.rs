//! An area's ambient sound (#30): its sound objects, the `SoundList` of the `.are` and of its sounds
//! regions (trigger Type 4), as the engine plays them (DAOLib dev/AUDIO.md, "Ambience", Q5 and Q7,
//! lib-agent-2's reading).
//!
//! A sound object is an FMOD event placed in the world. The engine starts the event of every active
//! object as the area is entered and leaves the distance to FMOD (its rolloff, its virtual
//! voices); with 64 real channels a machine cannot do that and neither need Paragon: an object is
//! played while the listener is within the event's farthest distance (times the object's
//! `MaxDistanceMult`) and stopped beyond it, which sounds the same and keeps the voices to the
//! few near. The object's own fields change the event as the engine changes it when
//! `MaxDistanceMult` is above 0: volume times 10^(Volume/20) (Volume 0 or less), pitch added,
//! fade-in and fade-out replaced, both distances times the multiplier. A sounds region's sounds
//! are heard from the listener's own place while it is inside the region and from the nearest
//! point of its outline otherwise, moved there about every 0.06 s once the listener has moved
//! (the pannable object's tick, 0x007C2EE0, core's `Pannable::ai_update`).
//!
//! Each object keeps the reverb preset of its place ([`reverb_preset_at`]), as the engine's does (0x007C2122, object
//! +0x460), and is wet into the reverb that holds that preset among the area's three (reverb.rs). A voice whose object
//! is `Occludable` is tested against the geometry (occlusion.rs).
//!
//! Not done: cones, the reverb's sound, priorities (the engine never gives them to FMOD).

mod object;
mod playback;
mod reverb;
#[cfg(test)]
mod tests;

pub(crate) use reverb::listener_reverb;
pub use reverb::{ListenerReverbState, area_reverb_preset_at, reverb_preset_at};

use crate::audio::mixer::VoiceId;
use bevy::prelude::*;
use object::Object;
use paragon_assets::AreaSound;
use paragon_core::audio::sound_object::SoundObjectState;

/// An area's sound objects and what they play.
#[derive(Resource, Default)]
pub struct Ambience {
    objects: Vec<Object>,
    clock: f32,
    /// Objects with active runs, including those waiting to respawn a voice.
    playing: usize,
    /// The area the objects are of.
    area: String,
    /// The area object the own list's objects were linked under (`Ambience::link`), none before.
    linked: Option<u32>,
}

impl Ambience {
    pub fn playing(&self) -> usize {
        self.playing
    }

    /// The sound objects of the area `tag` as they stand, for a save (the area's own list at 0x007C2970, which writes
    /// each object's fields with its Active flag, and each sounds region's by its index among the area's triggers);
    /// none where the area's objects are not the ones made yet.
    pub fn saved(&self, tag: &str) -> Option<(Vec<AreaSound>, Vec<(usize, Vec<AreaSound>)>)> {
        if !self.area.eq_ignore_ascii_case(tag) {
            return None;
        }
        let mut own = Vec::new();
        let mut regions: Vec<(usize, Vec<AreaSound>)> = Vec::new();
        for o in &self.objects {
            match o.trigger {
                None => own.push(o.sound.clone()),
                Some(t) => match regions.iter_mut().find(|(i, _)| *i == t) {
                    Some((_, list)) => list.push(o.sound.clone()),
                    None => regions.push((t, vec![o.sound.clone()])),
                },
            }
        }
        Some((own, regions))
    }

    /// Links the area's own objects to the objects the area's load made of them in the script world (level.rs, in the
    /// list's order, `KeptArea::sounds`), once the area object `area` of the area shown is made: `objects` must be as
    /// many as the own list, else nothing is linked (the load has not made them yet). Whether they are linked. A new
    /// link is the load's end for them: the area's sound objects put in the world
    /// (`CCArea::SetSoundsAndMusicActive(true)` 0x0067C160, core's `set_area_sounds_in_world`).
    #[cfg(test)]
    pub fn link(&mut self, world: &mut paragon_core::world::World, area: u32, tag: &str, objects: &[u32]) -> bool {
        if self.linked.is_some() {
            return true;
        }
        if !self.link_objects(area, tag, objects) {
            return false;
        }
        world.set_area_sounds_in_world(area, true);
        true
    }

    fn link_objects(&mut self, area: u32, tag: &str, objects: &[u32]) -> bool {
        if self.linked.is_some() {
            return true;
        }
        if !self.area.eq_ignore_ascii_case(tag) {
            return false;
        }
        // Area loading appends region sounds after the area's own list.
        let own = self.objects.partition_point(|o| o.trigger.is_none());
        if own != objects.len() {
            return false;
        }
        for (o, &id) in self.objects[..own].iter_mut().zip(objects) {
            o.object = Some(id);
        }
        self.linked = Some(area);
        true
    }

    /// The flags of the own list's objects as their objects in the script world hold them (the scripts'
    /// `ActivateSoundByTag`, `PlaySoundObject` and `StopSoundObject` change them there), before the tick reads them.
    #[cfg(test)]
    pub fn follow(&mut self, world: &mut paragon_core::world::World) {
        let Some(area) = self.linked else { return };
        for o in &mut self.objects {
            let Some(w) = o.world_object(world, area) else { continue };
            o.sound.active = w.active;
            o.started = w.playing;
            o.in_world = w.in_world;
        }
    }

    /// The flags the tick changed (its start sets the playing flag, `AIUpdate` 0x007C2150 calling `PlaySoundObject`)
    /// given back to the objects in the script world.
    #[cfg(test)]
    pub fn give_back(&self, world: &mut paragon_core::world::World) {
        let Some(area) = self.linked else { return };
        for o in &self.objects {
            if let Some(w) = o.world_object(world, area) {
                (w.active, w.playing) = (o.sound.active, o.started);
            }
        }
    }

    /// ActivateSoundByTag (`SoundRequest::ActivateObject`): `CCSoundObject::SetActive` (0x007C2190), core's
    /// `SoundObjectState::set_active`, on the object: a changed Active is kept and plays or stops the object (its
    /// playing flag with it); the same value does nothing. Only an object of the area's own list is one
    /// (`CCArea::ActivateSoundByTag` 0x0067C230 walks the area's list).
    pub fn set_active(&mut self, object: u32, active: bool) -> usize {
        self.each(object, |s| {
            s.set_active(active);
        })
    }

    /// PlaySoundObject (`SoundRequest::StartObject`, `ForScript_PlaySoundObject` 0x007C20F0): the playing flag set,
    /// Active left as it is. The object sounds while the listener is within its range, as FMOD's event does.
    pub fn play(&mut self, object: u32) -> usize {
        self.each(object, |s| {
            s.play_sound_object();
        })
    }

    /// StopSoundObject (`SoundRequest::StopObject`, `ForScript_StopSoundObject` 0x007C1FF0): the playing flag cleared
    /// and the event stopped; Active left, so the tick starts an active object again.
    pub fn stop(&mut self, object: u32) -> Vec<VoiceId> {
        let mut voices = Vec::new();
        for o in self.objects.iter_mut().filter(|o| o.object == Some(object)) {
            let mut state = o.state();
            state.stop_sound_object();
            o.keep(state);
            self.playing -= usize::from(o.playing());
            voices.extend(o.take_voices());
        }
        voices
    }

    fn each(&mut self, object: u32, mut f: impl FnMut(&mut SoundObjectState)) -> usize {
        let mut n = 0;
        for o in self.objects.iter_mut().filter(|o| o.object == Some(object)) {
            let mut state = o.state();
            f(&mut state);
            o.keep(state);
            n += 1;
        }
        n
    }
}

pub struct AmbiencePlugin;

impl Plugin for AmbiencePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Ambience>()
            .init_resource::<ListenerReverbState>()
            // The area's sound objects follow the world pass that made or moved them (`UpdateSound`, after
            // `GameModeController::Update` in `FrameUpdate` 0x005D7560).
            .add_systems(
                Update,
                (
                    playback::area_sounds.run_if(resource_exists_and_changed::<crate::world::level::AreaToShow>),
                    playback::play_sounds,
                )
                    .chain()
                    .after(crate::frame::WorldPassSet)
                    .before(crate::frame::ModeUpdateSet),
            );
    }
}
