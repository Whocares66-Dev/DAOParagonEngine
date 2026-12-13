use bevy::prelude::*;
use paragon_core::audio::event::{self as sound_event, MODE_3D, MODE_CUSTOM_ROLLOFF, MODE_HEAD_RELATIVE};
use paragon_core::audio::voice;

use crate::audio::mixer::EventOwner;
use crate::audio::mixer::{Listener, Mixer, Spatial, VoiceId, VoiceSpec};

/// Plays an event once at a place, picking one wave of each of its parts. `at` is the game's
/// space; none plays it unattenuated (the controlled creature's own sounds). Nothing plays for an
/// event that does not exist (the data names some that don't) or is out of earshot.
pub fn play_event(
    mixer: &mut Mixer,
    listener: &Listener,
    path: &str,
    at: Vec3,
    attenuated: bool,
    values: &[(&str, f32)],
    what: &str,
) {
    start_event(
        mixer,
        listener,
        path,
        at,
        attenuated,
        false,
        EventOwner::Manager,
        false,
        values,
        what,
    );
}

fn listener_distance(listener: &Listener, at: Vec3) -> f32 {
    if listener.placed { at.distance(listener.at) } else { 0.0 }
}

fn refuses_ambient_vo(mixer: &Mixer, event: &crate::audio::soundbank::EventRef, what: &str, path: &str) -> bool {
    if mixer.refuses_ambient_vo(event) {
        debug!(
            "sound: {what} {path} refused, {} ambient voices playing",
            mixer.ambient_vo
        );
        true
    } else {
        false
    }
}

/// [`play_event`] for an event that is kept: its looping parts loop (an effect's duration sound)
/// until the caller stops the voices returned. `cutscene_scale` is `SoundEventInstance::Start`'s second argument
/// (0x005BAC80): asked, a sound started in a conversation or a cutscene has its custom rolloff widened and its
/// `cutscene` parameter at 1 ([`paragon_core::audio::sound_manager::cutscene_start`]).
pub fn start_event(
    mixer: &mut Mixer,
    listener: &Listener,
    path: &str,
    at: Vec3,
    attenuated: bool,
    keep: bool,
    owner: EventOwner,
    cutscene_scale: bool,
    values: &[(&str, f32)],
    what: &str,
) -> Vec<VoiceId> {
    if mixer.off || path.is_empty() {
        return Vec::new();
    }
    let Some(event) = mixer.bank.event(path) else {
        debug!("sound: no event {path}");
        return Vec::new();
    };
    // A `music` event outside the group `cutscene` does not resolve (0x005BAC30).
    if !paragon_core::audio::sound_manager::resolves_in_its_group(event.path(), &event.event().category) {
        debug!("sound: {what} {path} refused, a music event outside a cutscene");
        return Vec::new();
    }
    // Ambient VO beyond sound_settings row 1's limit is not started (the resolver, 0x005BA66C).
    if refuses_ambient_vo(mixer, &event, what, path) {
        return Vec::new();
    }
    // FMOD_MODE: 0x10 is 3-D (else the event is heard as it is); 0x04000000 rolls it off along the
    // event's own curve out to its farthest distance, any other kind (log, linear) by the usual law
    // from the nearest, which fades but does not end (DAOLib dev/AUDIO.md, "VO is 3-D at its speaker").
    let mode = event.event().mode;
    let attenuated = attenuated && mode & MODE_3D != 0;
    let custom_rolloff = mode & MODE_CUSTOM_ROLLOFF != 0;
    let max = sound_event::max_distance(mode, event.effective_max_distance());
    // The start's cutscene block (0x005BAD48..0x005BADF9), on the category as the event names it.
    let block = paragon_core::audio::sound_manager::cutscene_start(
        cutscene_scale,
        mixer.mode,
        &event.event().category,
        1.0,
        mixer.settings.conversation_scale,
    );
    let scale = block.and_then(|b| b.scale).unwrap_or(1.0);
    let reach = voice::rolloff_reach(max, scale, custom_rolloff);
    let distance = listener_distance(listener, at);
    if attenuated && sound_event::out_of_earshot(distance, reach) {
        debug!(
            "sound: {what} {path} out of earshot ({:.0} m, event reaches {max:.0} m)",
            at.distance(listener.at)
        );
        // The bound stands for FMOD's virtual voice, met in the event's own start (slot 0x0C, 0x005BAE26): `Start` has
        // already run `OnStart` and handed the track (0x005BACD2..0x005BAD02), so the instance starts with no voice.
        mixer.on_start(&[], &event);
        return Vec::new();
    }
    // The "(distance)" parameter is the emitter's distance from the listener, as FMOD sets it: the
    // layers of a weapon's swish fade in over it.
    let heard = attenuated.then_some((at, scale));
    let cutscene_param = block.is_some_and(|b| b.cutscene_parameter);
    // Its preset is the one its emitter gives it later (`update_sound_emitters`), none at its start.
    let mut params = values.to_vec();
    params.push(("(distance)", distance));
    if cutscene_param {
        params.push(("cutscene", 1.0));
    }
    play_parts(mixer, &event, &params, (what, path), heard, keep, owner, "")
}

/// One voice of each of `event`'s parts as `values` pick them, with the event's category, fade-out and rolloff; heard
/// from a place at a max-distance scale, or as it is; looped where `keep` and the part loops; `reverb` its preset.
fn play_parts(
    mixer: &mut Mixer,
    event: &crate::audio::soundbank::EventRef,
    values: &[(&str, f32)],
    label: (&str, &str),
    heard: Option<(Vec3, f32)>,
    keep: bool,
    owner: EventOwner,
    reverb: &str,
) -> Vec<VoiceId> {
    let e = event.event();
    let (what, path) = label;
    let category = e.category.to_ascii_lowercase();
    let occludable = paragon_core::audio::occlusion::occludable_category(&category);
    // The fade-out property is in ms (`LoadEvent` 0x005C3390 raises it to at least 34).
    let fade_out = sound_event::fade_out_seconds(e.fade_out_ms);
    let min = e.min_distance.max(1.0);
    let max = sound_event::max_distance(e.mode, event.effective_max_distance());
    let custom_rolloff = e.mode & MODE_CUSTOM_ROLLOFF != 0;
    let relative = e.mode & MODE_HEAD_RELATIVE != 0;
    let keep = keep
        || (owner == EventOwner::Manager
            && e.parameters
                .iter()
                .any(|p| paragon_core::audio::event_parameters::is_time_parameter(&p.name)));
    mixer.play_fev(event, values, owner, keep, |part, i| {
        let (wave, _, file) = &part.entries[i];
        let mut spec = VoiceSpec::new(format!("{what} {path} [{file}]"), wave.clone(), part.gain);
        spec.pitch = part.pitch;
        spec.category = category.clone();
        // The event's path as its content loaded it, which its reverb send is judged by (`ApplyReverbInstance`
        // 0x005C1B40: `audio_cat` and the parent group).
        spec.reverb_path = event.loaded().to_owned();
        spec.reverb_preset = reverb.to_owned();
        spec.fade_out = fade_out;
        spec.looping = keep && part.repeat == paragon_core::audio::event::Repeat::Loop;
        spec.spatial = heard.map(|(at, scale)| Spatial {
            at,
            min,
            max,
            envelope: part.distance_envelope().cloned(),
            occludable,
            scale,
            custom_rolloff,
            relative,
            cone: paragon_core::audio::voice::Cone::new(
                e.cone_inside,
                e.cone_outside,
                e.cone_outside_volume,
                paragon_core::audio::voice::DEFAULT_CONE_DIRECTION,
            ),
        });
        spec
    })
}

/// A line's voice as `PlayVO` plays it (0x00A5DA60): the voice event `path` (`<bank>/VO/<strref>_m`) as `Resolve`
/// (0x005BA530) finds it, the line's own event or, for most lines, the template of its project that lists it
/// (`SoundBank::event`), through the mixer, at `at` when the event is 3-D (VOconversation, VOambient and VOambient_ss:
/// mode 0x04080010; VOnarration, 0x00180008, is 2-D), with the event's own volume, category, fade-out and rolloff. The
/// start passes no cutscene scale (0x00A5DCFB: 0), and nothing refuses a voice for its distance: the line is timed by
/// its clip. None where there is no such event, the line is an ambient voice of its own event beyond the limit
/// (0x005BA66C), or the mixer is off.
pub fn start_voice(mixer: &mut Mixer, listener: &Listener, path: &str, at: Vec3, reverb: &str) -> Option<Vec<VoiceId>> {
    if mixer.off {
        return None;
    }
    let event = mixer.bank.event(path)?;
    if refuses_ambient_vo(mixer, &event, "voice", path) {
        return None;
    }
    let spatial = event.event().mode & MODE_3D != 0;
    let distance = listener_distance(listener, at);
    let heard = spatial.then_some((at, 1.0));
    let started = play_parts(
        mixer,
        &event,
        &[("(distance)", distance)],
        ("voice", path),
        heard,
        false,
        EventOwner::Caller,
        reverb,
    );
    // The line's own `#duck:` orders (`bhm100_jowan/VO/36451_m`'s `#duck:music,500,0,2000,-6`) duck while it sounds.
    (!started.is_empty()).then_some(started)
}
