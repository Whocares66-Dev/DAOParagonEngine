//! Listener placement, distance rolloff, and stereo panning.

use super::Mixer;
use crate::audio::soundbank::envelope_value;
use crate::coords::to_game;
use crate::vector::{ToCore, ToGlam};
use bevy::prelude::*;
use paragon_core::audio::voice;
use paragon_formats::fev;

/// Where a voice is heard from (the game's space, Z up), with the distances FMOD rolls it off by.
#[derive(Clone, Debug)]
pub struct Spatial {
    pub at: Vec3,
    pub min: f32,
    pub max: f32,
    /// The event's own curve of volume over distance (x the distance over `max`); FMOD's
    /// rolloff (1 within `min`, `min` over the distance beyond) where it has none.
    pub envelope: Option<fev::Envelope>,
    /// Whether the occlusion test applies (the instance's +0xBD: a sound object's `Occludable`; set for every event but
    /// the conversation and narration voices, which `Load` 0x005BAB98 clears).
    pub occludable: bool,
    /// The instance's max-distance scale (+0x34): 1.0, or `sound_settings` row 14 while a cutscene's sound is widened
    /// (`SoundEventInstance::Start` 0x005BAC80, undone by `SoundManager::Update` 0x005BD970).
    pub scale: f32,
    /// The event's rolloff is its own curve (the mode's 0x04000000), the only kind `ApplyMaxDistanceScale` (0x005B6AF0)
    /// widens: the scale times the max distance is then what the curve is laid along.
    pub custom_rolloff: bool,
    /// `FMOD_3D_LINEARROLLOFF` (`mode & 0x0020_0000`, `fmodex.dll` `0x1000b9b1..0x1000ba0d`): linear attenuation from
    /// 1.0 at `min` to 0.0 at `max` (used when `custom_rolloff` is false).
    pub linear_rolloff: bool,
    /// The position is already relative to the listener (the instance's +0x1C, the mode's head-relative 0x40000).
    pub relative: bool,
    /// Directional 3D cone settings (`FMOD_EVENT_PROPERTY` 0x14–0x16) and emitter forward axis (`Set3DOrientation`
    /// 0x005BF660).
    pub cone: voice::Cone,
    /// Per-instance and per-spawn 3D position randomization offset in metres (FMOD Ex `position_randomization`),
    /// added to `at` when computing listener offset without overwriting the tracked emitter position.
    pub random_offset: Vec3,
}

impl Spatial {
    /// The maximum distance for attenuation ([`voice::rolloff_reach`], `ApplyMaxDistanceScale` 0x005B6AF0).
    pub fn reach(&self) -> f32 {
        voice::rolloff_reach(self.max, self.scale, self.custom_rolloff)
    }

    /// The listener's offset to the sound, as FMOD takes it ([`voice::listener_offset`]).
    pub fn offset(&self, listener: &Listener) -> Vec3 {
        voice::listener_offset((self.at + self.random_offset).core(), listener.at.core(), self.relative).glam()
    }
}
/// The listener in the game's space: where FMOD's is, and its right and forward axes.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Listener {
    pub at: Vec3,
    pub right: Vec3,
    pub forward: Vec3,
    /// Whether something has placed it yet.
    pub placed: bool,
}

impl Default for Listener {
    fn default() -> Self {
        Self {
            at: Vec3::ZERO,
            right: Vec3::X,
            forward: Vec3::Y,
            placed: false,
        }
    }
}

/// The level a voice's distance gives it ([`voice::rolloff`], or [`voice::rolloff_linear`] under
/// `FMOD_3D_LINEARROLLOFF`): its own curve over the distance, or FMOD's rolloff.
pub(super) fn rolloff(s: &Spatial, d: f32) -> f32 {
    if !s.custom_rolloff && s.linear_rolloff {
        return voice::rolloff_linear(s.min, s.max, d);
    }
    let curve = s.envelope.as_ref().map(|e| move |x: f32| envelope_value(e, x));
    voice::rolloff(
        s.reach(),
        s.min,
        s.custom_rolloff,
        curve.as_ref().map(|c| c as &dyn Fn(f32) -> f32),
        d,
    )
}

/// A voice's audibility, what `Event::getInfo` answers the occlusion test with (0x005B72F9, [`voice::audibility`]).
pub fn audibility(s: &Spatial, listener: &Listener, gain: f32, occlusion: f32) -> f32 {
    let to = s.offset(listener);
    let level = rolloff(s, to.length()) * voice::cone_gain(&s.cone, to.core());
    voice::audibility(gain, level, occlusion)
}

/// Speaker dry gains, unpanned mono wet attenuation (`rolloff * cone`), and distance.
/// Both dry and wet paths share distance and cone attenuation; FMOD Ex feeds `FMOD_DSP_SFXREVERB` unpanned mono, so
/// hard-panned sources retain full wet energy instead of losing 3 dB when summed to mono.
pub fn spatial_gains(
    listener: &Listener,
    s: &Spatial,
    speakers: voice::SpeakerMode,
    pan: voice::Pan,
) -> ([f32; voice::MAX_SPEAKERS], f32, f32) {
    let to = s.offset(listener).core();
    let (right, forward) = if s.relative {
        // FMOD head-relative coordinates are already in listener space (+X right, +Z forward).
        (to.x, to.z)
    } else {
        (to.dot(listener.right.core()), to.dot(listener.forward.core()))
    };
    let d = to.length();
    let level = rolloff(s, d) * voice::cone_gain(&s.cone, to);
    let dry = pan.gains(speakers, right, forward).map(|g| g * level);
    (dry, level, d)
}

/// FMOD's listener, placed as `CClientExoApp::UpdateSoundListener` (0x005D6610) and a playing cut place it
/// ([`paragon_core::audio::listener::update_sound_listener`]): outside a conversation or a cutscene 0.17 of the way
/// (sound_settings row 17) from the controlled creature's place 1.8 m up to the camera; in one, where a cut plays, its
/// camera actor's place and orientation (`CutscenePlayer::Step` 0x007DD4C0: `SoundManager::SetListenerPosition(camera
/// position, null)` at 0x007DD717, `SetListenerOrientationFromQuat` after it), else the game camera's
/// (`CutscenePlayer::Update`, 0x007E3DAC), and with no cut left where it was.
pub(super) fn place_listener(
    cutscenes: Option<Res<crate::conversation::cutscene::Cutscenes>>,
    mode: Res<bevy::state::state::State<paragon_core::gui::GameMode>>,
    mixer: Res<Mixer>,
    mut listener: ResMut<Listener>,
    cameras: Query<&GlobalTransform, With<crate::render::render_path::PathCamera>>,
    player: Query<&GlobalTransform, With<crate::movement::follow::Controlled>>,
) {
    use paragon_core::gui::GameMode;

    let _phase = paragon_assets::profile::phase("sys mixer::place_listener");
    let playing = cutscenes.as_ref().and_then(|c| c.playing.as_ref());
    if let Some((eye, turn, _)) = playing.and_then(|p| p.camera) {
        // SoundManager::SetListenerOrientationFromQuat (0x005B64C0) rotates +Y and -Z
        // into FMOD's forward and up, giving +X as the listener's right.
        listener.set_if_neq(Listener {
            at: eye,
            right: turn * Vec3::X,
            forward: turn * Vec3::Y,
            placed: true,
        });
        return;
    }
    let cam = cameras.iter().next();
    let cam_at = cam.map(|c| to_game(c.translation()));
    let mode = *mode.get();
    let place = paragon_core::audio::listener::update_sound_listener(
        mode,
        cam_at.core(),
        player.single().ok().map(|p| to_game(p.translation()).core()),
        playing.and(cam_at).core(),
        mixer.settings.listener_blend,
    );
    let paragon_core::audio::listener::ListenerPlace::At(at) = place else {
        return;
    };
    // The orientation is the camera's where the position is (0x005D6701), not in a load, the start menu or no mode.
    let (right, forward) = cam
        .filter(|_| !matches!(mode, GameMode::Loading | GameMode::Pregame | GameMode::Invalid))
        .map_or((listener.right, listener.forward), |cam| {
            (to_game(cam.right().as_vec3()), to_game(cam.forward().as_vec3()))
        });
    listener.set_if_neq(Listener {
        at: at.glam(),
        right,
        forward,
        placed: true,
    });
}
