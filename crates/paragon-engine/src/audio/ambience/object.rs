use crate::audio::mixer::VoiceId;
use crate::audio::soundbank::EventRef;
use crate::vector::{ToCore, ToGlam};
use bevy::prelude::*;
use paragon_assets::AreaSound;
use paragon_core::audio::event_properties::SoundObjectFields;
use paragon_core::audio::sound_object::SoundObjectState;
use paragon_core::audio::sound_object_pannable::{Pannable, PannableOrder, PannableRegion};
use paragon_core::audio::voice::cone_direction;
use paragon_core::gui::GameMode;
use paragon_core::math::Vec2 as CoreVec2;
use std::sync::Arc;

/// The sounds region a pannable object belongs to (`CCTriggerAudioVolume`, the object's +0x4B8).
pub(super) struct Region {
    /// Its outline on the ground, in the coordinates the containment test reads.
    pub(super) outline: Vec<CoreVec2>,
    /// Its corners in the world, x, y and z (+0x490).
    pub(super) corners: Vec<paragon_core::math::Vec3>,
    /// Its place (+0x120).
    pub(super) at: paragon_core::math::Vec3,
    /// Its radius (+0x530, core's `audio_volume_radius`).
    pub(super) radius: f32,
}

pub(super) struct Object {
    pub(super) sound: AreaSound,
    pub(super) event: Option<EventRef>,
    /// A sounds region's: its region, and the pannable's own state (+0x4C0, +0x4D0).
    pub(super) region: Option<Arc<Region>>,
    pub(super) pannable: Pannable,
    /// Where its event is heard from, the game's space (Z up): its own place (`CreateEventInstance` 0x007C23D0 sets
    /// +0x120) until a pannable's tick moves it.
    pub(super) heard: Vec3,
    /// Unit forward direction of the emitter (`CCObject::ReadFields` `placementRotation.GetYAxis()`, passed to
    /// `CContent_FMOD::Set3DOrientation` 0x005BF660), updated when a pannable pans along its region's outline.
    pub(super) direction: Vec3,
    /// The reverb preset of its place.
    pub(super) reverb: String,
    pub(super) voices: Vec<VoiceId>,
    /// The sounds region (its index among the area's triggers) that holds it, none for an object of the area's own
    /// list.
    pub(super) trigger: Option<usize>,
    /// An object of the area's own list: its object in the script world (the area's load made it, level.rs), once
    /// linked (`Ambience::link`). Its Active and playing flags are that object's (core's `Sound`), which the
    /// scripts' sound commands change: `Ambience::follow` takes them each tick and `Ambience::give_back` returns
    /// the tick's changes.
    pub(super) object: Option<u32>,
    /// The sound object's in-world flag (+0x4A2; core's `Sound::in_world`): the area shown puts its objects in, and an
    /// object of the own list follows its object in the script world, which a script's SetObjectActive takes out
    /// (`CCSoundObject::SetActive(unsigned char)` 0x007C2090). Out of the world it has no event instance: it is stopped
    /// and not started.
    pub(super) in_world: bool,
    /// The sound object's playing flag (+0x4A1; core's `SoundObjectState::playing`): set where the event is started
    /// (the tick's, a script's `PlaySoundObject`, `SetActive`) and cleared only by a stop (`StopSoundObject`,
    /// `SetActive` false), never by the event ending or by the listener going out of earshot, which is FMOD's. So an
    /// object that is out of earshot and comes back resumes without the tick's tests (a load's wait), and one a script
    /// stopped is started again by the tick while it is active (DAOLib dev/script_commands/sounds.md).
    pub(super) started: bool,
}

impl Object {
    pub(super) fn playing(&self) -> bool {
        !self.voices.is_empty()
    }

    /// Ends its runs, giving the voices they had sounding.
    pub(super) fn take_voices(&mut self) -> impl Iterator<Item = VoiceId> + '_ {
        self.voices.drain(..)
    }

    /// The flags core's rules read (an instance is there while the object is in the world: the host makes the event
    /// with the object).
    pub(super) fn state(&self) -> SoundObjectState {
        state_of(&self.sound, self.started, self.in_world)
    }

    /// Writes the flags core's rules changed back.
    pub(super) fn keep(&mut self, state: SoundObjectState) {
        self.sound.active = state.active;
        self.started = state.playing;
        self.in_world = state.in_world;
    }

    /// Its object in the script world, while it is a sound object of the area it was linked in (core's
    /// `World::sound_object_mut`).
    #[cfg(test)]
    pub(super) fn world_object<'w>(
        &self,
        world: &'w mut paragon_core::world::World,
        area: u32,
    ) -> Option<&'w mut paragon_core::world::objects::sound::Sound> {
        world.sound_object_mut(self.object?, area)
    }

    /// A sounds region's object's tick (`CCSoundObjectPannable::AIUpdate` 0x007C2EE0, core's `Pannable::ai_update`):
    /// moves where its event is heard from and updates its 3D orientation (a pannable's cone outside volume is forced
    /// to 1.0 by `CCSoundObjectPannable::CreateEventInstance` 0x007C2750).
    pub(super) fn pannable_ai_update(
        &mut self,
        seconds: f32,
        mode: GameMode,
        listener: paragon_core::math::Vec3,
        max_distance: f32,
        inside: bool,
        rand: impl FnOnce() -> u32,
    ) {
        let Some(region) = &self.region else { return };
        let order = self.pannable.ai_update(
            seconds,
            mode,
            listener,
            PannableRegion {
                at: region.at,
                radius: region.radius,
                outline: &region.corners,
            },
            max_distance,
            inside,
            rand,
        );
        match order {
            Some(PannableOrder::Position(at)) => {
                self.heard = at.glam();
            }
            Some(PannableOrder::Panned { position, orientation }) => {
                self.heard = position.glam();
                self.direction = cone_direction(orientation).glam();
            }
            None => {}
        }
    }

    /// Authored range in metres, also used by pannable regions regardless of rolloff.
    pub(super) fn range(&self, event: &EventRef) -> f32 {
        let mult = if self.sound.max_distance_mult > 0.0 {
            self.sound.max_distance_mult
        } else {
            1.0
        };
        event.effective_max_distance() * mult
    }
}

/// A sound object's flags as `play_sounds` knows them, with an instance while it is in the world.
pub(super) fn state_of(s: &AreaSound, playing: bool, in_world: bool) -> SoundObjectState {
    SoundObjectState {
        active: s.active,
        playing,
        in_world,
        has_instance: in_world,
    }
}

/// Forward direction of a placed sound object from its GFF orientation quaternion (`CCObject::ReadFields`
/// `placementRotation.GetYAxis()`, passed to `CContent_FMOD::Set3DOrientation` 0x005BF660).
pub(super) fn sound_forward(turn: [f32; 4]) -> Vec3 {
    let q = Quat::from_xyzw(turn[0], turn[1], turn[2], turn[3]);
    let forward = if q.is_finite() && q.length_squared() > 0.0 {
        q.normalize() * Vec3::Y
    } else {
        Vec3::ZERO
    };
    cone_direction(forward.core()).glam()
}

/// A sound object's fields that reach its event (0x007C21C0).
pub(super) fn fields(s: &AreaSound) -> SoundObjectFields {
    SoundObjectFields {
        volume_db: s.volume,
        pitch: s.pitch,
        fade_in_ms: s.fade_in_ms,
        fade_out_ms: s.fade_out_ms,
        max_distance_mult: s.max_distance_mult,
        cone_inside: s.cone_inside,
        cone_outside: s.cone_outside,
        cone_volume_db: s.cone_volume,
    }
}
