//! An area's ambient sound (#30): its sound objects, the `SoundList` of the `.are` and of its sounds
//! regions (trigger Type 4), as the engine plays them (DAOLib dev/AUDIO.md, "Ambience", Q5 and Q7,
//! lib-agent-2's reading).
//!
//! A sound object is an FMOD event placed in the world. The engine starts the event of every active
//! object as the area is entered and leaves the distance to FMOD. Only custom rolloff ends
//! at the authored maximum times `MaxDistanceMult`. Logarithmic voices remain audible beyond
//! that distance. The object's own fields change the event as the engine changes it when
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
//! Not done: priorities (the engine never gives them to FMOD).

mod object;
mod playback;
mod reverb;
#[cfg(test)]
mod tests;

pub(crate) use reverb::listener_reverb;
pub use reverb::{ListenerReverbState, area_reverb_preset_at};

use crate::audio::mixer::{Listener, Mixer};
use bevy::prelude::*;
use object::Object;
use paragon_assets::AreaSound;

/// An area's sound objects and what they play.
#[derive(Resource, Default)]
pub struct Ambience {
    objects: Vec<Object>,
    /// The area the objects are of.
    area: String,
    /// The area object the sound objects were linked under (`Ambience::link_objects`), none before.
    linked: Option<u32>,
}

impl Ambience {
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

    fn link_objects(&mut self, area: u32, tag: &str, objects: &[u32]) -> bool {
        if self.linked.is_some() {
            return true;
        }
        if !self.area.eq_ignore_ascii_case(tag) {
            return false;
        }
        // Area loading appends Type 4 sound region objects after the area's own list, matching `area_sounds`.
        if self.objects.len() != objects.len() {
            return false;
        }
        for (o, &id) in self.objects.iter_mut().zip(objects) {
            o.object = Some(id);
            o.sound.id = id;
        }
        self.linked = Some(area);
        true
    }

    /// PlaySoundObject (`SoundRequest::StartObject`, `ForScript_PlaySoundObject` 0x007C20F0): the object played
    /// ([`playback::play_object`]): its playing flag set, Active left as it is, its event started again.
    pub fn play(&mut self, object: u32, mixer: &mut Mixer, listener: &Listener) -> usize {
        let objects = self.objects.iter_mut().filter(|o| o.object == Some(object));
        objects.map(|o| playback::play_object(o, mixer, listener)).count()
    }

    /// StopSoundObject (`SoundRequest::StopObject`, `ForScript_StopSoundObject` 0x007C1FF0): the playing flag cleared
    /// and the event stopped; Active left, so the tick starts an active object again.
    pub fn stop(&mut self, object: u32, mixer: &mut Mixer) {
        for o in self.objects.iter_mut().filter(|o| o.object == Some(object)) {
            let mut state = o.state();
            state.stop_sound_object();
            o.keep(state);
            if let Some(id) = o.instance.take() {
                mixer.stop_event(id, false);
            }
        }
    }
}

/// `Update` set for area sound object setup and per-frame playback, ordered before creature and projectile sounds.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct AmbienceSet;

pub(crate) fn register(app: &mut App) {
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
                .in_set(AmbienceSet)
                .in_set(crate::frame::WorldLiveSet)
                .after(crate::frame::WorldPassSet)
                .before(crate::frame::ModeUpdateSet),
        );
}
