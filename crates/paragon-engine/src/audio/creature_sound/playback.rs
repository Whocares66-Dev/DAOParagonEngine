use bevy::prelude::*;
use paragon_core::audio::event::{MODE_3D, MODE_CUSTOM_ROLLOFF, MODE_HEAD_RELATIVE};

use crate::audio::mixer::EventOwner;
use crate::audio::mixer::{Listener, Mixer, Spatial, VoiceId, VoiceSpec};

/// Parameters for [`start_event`].
#[derive(Clone, Copy, Debug)]
pub struct StartEvent<'a> {
    pub path: &'a str,
    pub at: Vec3,
    pub attenuated: bool,
    pub keep: bool,
    pub owner: EventOwner,
    pub cutscene_scale: bool,
    pub values: &'a [(&'a str, f32)],
    pub what: &'a str,
}

/// Plays an event once at a place, picking one wave of each of its parts. `at` is the game's
/// space; none plays it unattenuated (the controlled creature's own sounds). Nothing plays for an
/// event that does not exist (the data names some that don't).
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
        StartEvent {
            path,
            at,
            attenuated,
            keep: false,
            owner: EventOwner::Manager,
            cutscene_scale: false,
            values,
            what,
        },
    );
}

fn listener_distance(listener: &Listener, at: Vec3) -> f32 {
    if listener.placed { at.distance(listener.at) } else { 0.0 }
}

/// `SoundEventInstance::Resolve` (0x005BA530) for sound objects, one-shots and voice lines, including
/// the voice preflight. The bank tries the path and core's voice templates. Core checks the resulting
/// event's group (0x005BAC30) and the ambient VO limit for a line with its own event (0x005BA66C).
pub fn resolve_event(mixer: &Mixer, path: &str, what: &str) -> Option<crate::audio::soundbank::EventRef> {
    let Some(event) = mixer.bank.event(path) else {
        debug!("sound: no event {path}");
        return None;
    };
    event_allowed(mixer, &event, what).then_some(event)
}

/// Admission can change while a voice waits for its face. Recheck the live gates on the
/// chosen event without resolving its project or template again.
pub fn event_allowed(mixer: &Mixer, event: &crate::audio::soundbank::EventRef, what: &str) -> bool {
    let path = &event.asked;
    if !paragon_core::audio::sound_manager::resolves_in_its_group(event.path(), event.event().category_name()) {
        debug!("sound: {what} {path} refused, a music event outside a cutscene");
        return false;
    }
    if mixer.refuses_ambient_vo(event) {
        debug!(
            "sound: {what} {path} refused, {} ambient voices playing",
            mixer.ambient_vo
        );
        return false;
    }
    true
}

/// [`play_event`] for an event that is kept: its looping parts loop (an effect's duration sound)
/// until the caller stops the voices returned. `cutscene_scale` is `SoundEventInstance::Start`'s second argument
/// (0x005BAC80): asked, a sound started in a conversation or a cutscene has its custom rolloff widened and its
/// `cutscene` parameter at 1 ([`paragon_core::audio::sound_manager::cutscene_start`]).
pub fn start_event(mixer: &mut Mixer, listener: &Listener, req: StartEvent<'_>) -> Vec<VoiceId> {
    let StartEvent {
        path,
        at,
        attenuated,
        keep,
        owner,
        cutscene_scale,
        values,
        what,
    } = req;
    if mixer.off || path.is_empty() {
        return Vec::new();
    }
    let Some(event) = resolve_event(mixer, path, what) else {
        return Vec::new();
    };
    // FMOD_MODE: 0x10 is 3-D (else the event is heard as it is); 0x04000000 rolls it off along the
    // event's own curve out to its farthest distance, any other kind (log, linear) by the usual law
    // from the nearest, which fades but does not end (DAOLib dev/AUDIO.md, "VO is 3-D at its speaker").
    let mode = event.event().mode;
    let attenuated = attenuated && mode & MODE_3D != 0;
    // The start's cutscene block (0x005BAD48..0x005BADF9), on the leaf category name (`EventCategory::getInfo`,
    // `DAODecomp/src/Audio/CContent_FMOD.cpp:2647`, `SoundManager.cpp:2033`).
    let block = paragon_core::audio::sound_manager::cutscene_start(
        cutscene_scale,
        mixer.mode,
        event.event().category_name(),
        1.0,
        mixer.settings.conversation_scale,
    );
    let scale = block.and_then(|b| b.scale).unwrap_or(1.0);
    // No distance refuses the start (`PlayOneShot` 0x005BC7F0, `Start` 0x005BAC80): an instance beyond its reach is
    // FMOD's virtual voice, kept with its orders and timeline, heard once the listener comes near.
    let distance = listener_distance(listener, at);
    // The "(distance)" parameter is the emitter's distance from the listener, as FMOD sets it: the
    // layers of a weapon's swish fade in over it.
    let heard = attenuated.then_some((at, scale));
    let cutscene_param = block.is_some();
    // Its preset is the one its emitter gives it later (`update_sound_emitters`), none at its start.
    let mut params = values.to_vec();
    params.push(("(distance)", distance));
    if cutscene_param {
        params.push(("cutscene", 1.0));
    }
    let voices = play_parts(mixer, &event, &params, (what, path), heard, keep, owner, "");
    if cutscene_param && let Some(&id) = voices.first() {
        mixer.mark_cutscene_scaled(id);
    }
    voices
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
    let category = e.category_name().to_ascii_lowercase();
    let occludable = paragon_core::audio::occlusion::occludable_category(&category);
    // The instance's properties as its load and resolve leave them, ms (`EventRef::properties`).
    let props = event.properties();
    let (fade_in, fade_out) = (
        props.fade_in_ms.max(0) as f32 / 1000.0,
        props.fade_out_ms.max(0) as f32 / 1000.0,
    );
    let min = e.min_distance.max(0.0);
    let max = props.max_distance;
    let custom_rolloff = e.mode & MODE_CUSTOM_ROLLOFF != 0;
    let relative = e.mode & MODE_HEAD_RELATIVE != 0;
    let keep = keep
        || (owner == EventOwner::Manager
            && e.parameters
                .iter()
                .any(|p| paragon_core::audio::event_parameters::is_time_parameter(&p.name)));
    mixer.play_fev(event, values, owner, keep, |part, i| {
        let mut spec = VoiceSpec::for_part(what, path, part, i, &category);
        // The event's path as its content loaded it, which its reverb send is judged by (`ApplyReverbInstance`
        // 0x005C1B40: `audio_cat` and the parent group).
        spec.reverb_path = event.loaded().to_owned();
        spec.reverb_preset = reverb.to_owned();
        spec.fade_out = fade_out;
        spec.fade_in = fade_in;
        spec.looping = keep && part.repeat == paragon_core::audio::event::Repeat::Loop;
        spec.spatial = heard.map(|(at, scale)| Spatial {
            at,
            min,
            max,
            envelope: part.distance_envelope().cloned(),
            occludable,
            scale,
            custom_rolloff,
            linear_rolloff: e.mode & paragon_core::audio::event::MODE_LINEAR_ROLLOFF != 0,
            relative,
            cone: paragon_core::audio::voice::Cone::new(
                e.cone_inside,
                e.cone_outside,
                e.cone_outside_volume,
                paragon_core::audio::voice::DEFAULT_CONE_DIRECTION,
            ),
            random_offset: Vec3::ZERO,
        });
        spec
    })
}

/// A line's voice as `PlayVO` plays it (0x00A5DA60): the voice event (`<bank>/VO/<strref>_m`) as `Resolve`
/// (0x005BA530) finds it, the line's own event or, for most lines, the template of its project that lists it
/// (`SoundBank::event`), through the mixer, at `at` when the event is 3-D (VOconversation, VOambient and VOambient_ss:
/// mode 0x04080010; VOnarration, 0x00180008, is 2-D), with the event's own volume, category, fade-out and rolloff. The
/// start passes no cutscene scale (0x00A5DCFB: 0), and nothing refuses a voice for its distance: the line is timed by
/// its clip. None where there is no such event, the line is an ambient voice of its own event beyond the limit
/// (0x005BA66C), or the mixer is off.
pub fn start_voice(
    mixer: &mut Mixer,
    listener: &Listener,
    event: Option<&crate::audio::soundbank::EventRef>,
    at: Vec3,
    reverb: &str,
) -> Option<Vec<VoiceId>> {
    if mixer.off {
        return None;
    }
    let event = event.filter(|e| event_allowed(mixer, e, "voice"))?;
    let spatial = event.event().mode & MODE_3D != 0;
    let distance = listener_distance(listener, at);
    let heard = spatial.then_some((at, 1.0));
    let started = play_parts(
        mixer,
        event,
        &[("(distance)", distance)],
        ("voice", &event.asked),
        heard,
        false,
        EventOwner::Caller,
        reverb,
    );
    // The line's own `#duck:` orders (`bhm100_jowan/VO/36451_m`'s `#duck:music,500,0,2000,-6`) duck while it sounds.
    (!started.is_empty()).then_some(started)
}
