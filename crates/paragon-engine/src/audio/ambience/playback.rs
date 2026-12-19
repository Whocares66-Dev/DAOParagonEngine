use super::Ambience;
use super::object::{Object, ObjectEvent, Region, sound_forward};
use super::reverb::area_reverb_preset_at;
use crate::audio::creature_sound::resolve_event;
use crate::audio::mixer::EventOwner;
use crate::audio::mixer::{Listener, Mixer, Spatial, VoiceSpec};
use crate::vector::ToCore;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_assets::AreaSound;
use paragon_core::audio::event::{MODE_3D, MODE_HEAD_RELATIVE, Repeat};
use paragon_core::audio::sound_object::InWorldOrder;
use paragon_core::audio::sound_object_pannable::{Pannable, audio_volume_radius};
use paragon_core::audio::voice::Cone;
use paragon_core::gui::GameMode;
use paragon_core::world::interact::contains_point;
use paragon_core::world::objects::sound::SoundObjects;
use std::sync::Arc;

/// Improvement over the exe, whose `CCSoundObject::CreateEventInstance` (0x007C23D0) deletes an instance that does
/// not resolve: some random encounters still name the old generic wind group (dev/AREAS.md).
/// Keep overrides and restrict the fallback to the global wind group. Area-specific
/// projects such as kings_camp also contain events with these names.
pub(super) fn area_event<T>(path: &str, mut lookup: impl FnMut(&str) -> Option<T>) -> Option<T> {
    if let Some(event) = lookup(path) {
        return Some(event);
    }
    let name = path.strip_prefix("generic_ambience/ext_air_tones_wind/")?;
    if !matches!(
        name,
        "amb_ext_airtone1_lp" | "amb_ext_airtone2_lp" | "amb_ext_airtone3_lp"
    ) {
        return None;
    }
    let global = format!("global_amb_glo/exterior_air_wind/{name}");
    let event = lookup(&global)?;
    info!("ambience: resolved {path} as {global}");
    Some(event)
}

/// The area shown sets its sound objects (and ends those of the one left).
///
/// The old area's sound components are taken out of the world after the new area's objects are set.
pub(super) fn area_sounds(mut f: AreaSounds, mut sounds: SoundObjects) {
    let _phase = paragon_assets::profile::phase("sys ambience::area_sounds");
    let left = {
        if !f.shown.is_changed() {
            return;
        }
        let AreaSounds { shown, ambience, mixer } = &mut f;
        let Some(area) = &shown.0 else { return };
        // The load's reset takes the old area out of the world (`CCArea::SetSoundsAndMusicActive(false)` from
        // `ResetWorldForLoad`, CALL 0x006C5E61): each of its sound objects' in-world setter (slot 0x140, CALL
        // 0x0067C1D2) stops it and deletes its instance. The objects of the own list are taken out in the script world
        // too (core's `set_area_sounds_in_world`, after the area's objects are set), whose stop clears the playing flag
        // (0x007C1FF0) that the object keeps for the area's next showing.
        let left = ambience.linked.take();
        for mut o in ambience.objects.drain(..) {
            let mut state = o.state();
            let order = state.set_in_world(false); // CALL 0x0067C1D2
            o.keep(state);
            if order != InWorldOrder::StopAndDelete {
                continue;
            }
            if let Some(v) = o.instance.take() {
                mixer.stop_event(v, true);
            }
        }
        let objects = &mut ambience.objects;
        let mut add = |sound: &AreaSound, region: Option<(usize, Arc<Region>)>| {
            let event = (!sound.event.is_empty())
                .then(|| area_event(&sound.event, |path| resolve_event(mixer, path, "ambience")))
                .flatten();
            if event.is_none() && !sound.event.is_empty() {
                warn!("ambience: no event {}", sound.event);
            }
            let reverb = area_reverb_preset_at(area, Vec2::new(sound.at[0], sound.at[1])).to_owned();
            objects.push(Object {
                sound: sound.clone(),
                event: event.map(|e| ObjectEvent::new(e, sound, region.is_some())),
                trigger: region.as_ref().map(|(i, _)| *i),
                region: region.map(|(_, region)| region),
                pannable: Pannable::default(),
                heard: Vec3::from_array(sound.at),
                direction: sound_forward(sound.turn),
                reverb,
                instance: None,
                started: false,
                object: None,
                // The area shown puts its objects in the world; an object of the own list follows its object once
                // linked.
                in_world: true,
            });
        };
        for s in &area.sounds {
            add(s, None);
        }
        for (i, t) in area
            .triggers
            .iter()
            .enumerate()
            .filter(|(_, t)| t.kind == 4 && !t.sounds.is_empty())
        {
            // Its corners as the outline places them (its place added, not turned), with their heights.
            let at = t.placed.at.core();
            let corners: Vec<paragon_core::math::Vec3> = t
                .geometry
                .iter()
                .map(|p| (t.placed.at + Vec3::from_array(*p)).core())
                .collect();
            let region = Arc::new(Region {
                outline: t.outline.clone(),
                radius: audio_volume_radius(at, &corners),
                corners,
                at,
            });
            for sound in &t.sounds {
                add(sound, Some((i, Arc::clone(&region))));
            }
        }
        info!(
            "ambience: area {} (reverb {:?}) has {} sound objects ({} in its sounds regions, in {} reverb regions, {} under another preset), {} with an event",
            area.tag,
            area.reverb_preset,
            objects.len(),
            objects.iter().filter(|o| o.region.is_some()).count(),
            area.triggers.iter().filter(|t| !t.reverb.is_empty()).count(),
            objects.iter().filter(|o| o.reverb != area.reverb_preset).count(),
            objects.iter().filter(|o| o.event.is_some()).count()
        );
        ambience.area.clone_from(&area.tag);
        left
    };
    if let Some(area) = left {
        sounds.set_in_world(area, false);
    }
}

/// What the area's sound objects are set from and kept in.
#[derive(SystemParam)]
pub(super) struct AreaSounds<'w> {
    shown: Res<'w, crate::world::level::AreaToShow>,
    ambience: ResMut<'w, Ambience>,
    mixer: ResMut<'w, Mixer>,
}

/// Links and updates the area's sound components, then plays them through the mixer.
pub(super) fn play_sounds(
    frame: SoundsFrame,
    mut ambience: ResMut<Ambience>,
    mut mixer: ResMut<Mixer>,
    mode: Res<State<paragon_core::gui::GameMode>>,
    mut random: ResMut<paragon_core::random::Randoms>,
    mut sounds: SoundObjects,
) {
    let _phase = paragon_assets::profile::phase("sys ambience::play_sounds");
    let linking = ambience.linked.is_none();
    if linking
        && let Some((area, kept)) = frame.shown_area.as_ref().and_then(|s| s.0).zip(frame.kept.as_ref())
        && let Some(kept) = kept.0.get(&area)
        && ambience.link_objects(area, &kept.area.tag, &kept.sounds)
    {
        sounds.set_in_world(area, true);
    }
    let linked = ambience.linked;
    let mut region_at_listener = None;
    for o in &mut ambience.objects {
        let mut sound = o.object.zip(linked).and_then(|(id, area)| sounds.get_mut(id, area));
        if let Some(w) = &mut sound {
            if linking {
                w.has_instance = o.event.is_some();
            }
            o.sound.active = w.active;
            o.started = w.playing;
            o.in_world = w.in_world;
        }
        if !frame.listener.placed {
            continue;
        }
        play(
            o,
            &mut random,
            &mut mixer,
            &frame.listener,
            frame.time.delta_secs(),
            *mode.get(),
            &mut region_at_listener,
        );
        if let Some(mut sound) = sound
            && sound.playing != o.started
        {
            sound.playing = o.started;
        }
    }
}

/// What the ambience's frame reads of the app: the clock, the listener, the area shown and the areas' objects kept.
#[derive(SystemParam)]
pub(super) struct SoundsFrame<'w> {
    time: Res<'w, Time>,
    listener: Res<'w, Listener>,
    shown_area: Option<Res<'w, crate::world::level::ShownArea>>,
    kept: Option<Res<'w, crate::world::area::KeptAreas>>,
}

/// Each object's tick is `CCSoundObject::AIUpdate` (0x007C2150, core's `SoundObjectState::ai_update_plays`): an active
/// object in the world whose playing flag is clear is played, once; the listener's distance is FMOD's, which hears the
/// event at the gain its distance gives it and keeps it running out of earshot, so walking out of range and back
/// neither stops nor restarts it.
pub(super) fn play(
    o: &mut Object,
    random: &mut paragon_core::random::Randoms,
    mixer: &mut Mixer,
    listener: &Listener,
    seconds: f32,
    mode: GameMode,
    region_at_listener: &mut Option<(usize, bool)>,
) {
    // An object taken out of the world (a script's SetObjectActive, `CCSoundObject::SetActive(unsigned char)`
    // 0x007C2090) is stopped and its instance deleted at once, which cuts the fade as the area's teardown does
    // (INFERRED, #169), and nothing of it sounds until it is put back.
    if !o.in_world {
        if let Some(v) = o.instance.take() {
            mixer.stop_event(v, true);
        }
        return;
    }
    let Some(event) = &o.event else { return };
    // Sounds sharing a region are contiguous and use the same point-in-polygon result.
    if let Some((trigger, region)) = o.trigger.zip(o.region.as_deref()) {
        let inside = match *region_at_listener {
            Some((last, inside)) if last == trigger => inside,
            _ => contains_point(listener.at.truncate().core(), &region.outline),
        };
        *region_at_listener = Some((trigger, inside));
        // Each object's timer draws its own random value.
        o.pannable_ai_update(
            seconds,
            mixer,
            listener.at.core(),
            event.properties.max_distance,
            inside,
            || random.crt_rand(),
        );
    }
    if o.state().ai_update_plays(mode) {
        play_object(o, mixer, listener);
    }
}

/// Part of `CCSoundObject::Play` (0x007C20F0): with an event instance (the object in the world and its event resolved)
/// the playing flag is set (core's `SoundObjectState::play_sound_object`) and the event started from its beginning
/// (`Start(false, false)`), every time it is asked, whether or not the flag was set or the event still sounds: what it
/// still plays is stopped at once and it is played anew. The tick's own play ([`play`]), a script's `PlaySoundObject`
/// and `SetActive` (0x007C2190) all come here.
///
/// Left: the reverb preset looked up again at the object's place (0x007C2122): the object keeps the one its area's load
/// found there, the area's reverb regions being fixed.
pub(super) fn play_object(o: &mut Object, mixer: &mut Mixer, listener: &Listener) {
    let mut state = o.state();
    if !state.play_sound_object() {
        return;
    }
    o.keep(state);
    let Some(ObjectEvent {
        source: event,
        properties: props,
    }) = &o.event
    else {
        return;
    };
    if let Some(v) = o.instance.take() {
        mixer.stop_event(v, true);
    }
    let at = o.heard;
    let d = at.distance(listener.at);
    let voices = mixer.play_fev(event, &[("(distance)", d)], EventOwner::Caller, true, |part, i| {
        let (wave, _, file) = &part.entries[i];
        let gain = part.gain * props.volume;
        let mut spec = VoiceSpec::new(format!("ambient {} [{file}]", event.path()), wave.clone(), gain);
        spec.pitch = part.pitch + props.pitch;
        spec.reverb_path = event.path().to_owned();
        spec.reverb_preset = o.reverb.clone();
        spec.category = event.event().category_name().to_ascii_lowercase();
        // The object's own fades replace the resolved ones as they are (0x007C23D0): no load minimum again.
        spec.fade_out = props.fade_out_ms.max(0) as f32 / 1000.0;
        spec.looping = part.repeat == Repeat::Loop;
        spec.fade_in = props.fade_in_ms.max(0) as f32 / 1000.0;
        spec.spatial = (event.event().mode & MODE_3D != 0).then(|| Spatial {
            at,
            // SetEventProperties (0x005BEC30) writes the block's minimum only where it is 0 or more.
            min: props.min_distance_property(event.event().min_distance),
            max: props.max_distance,
            envelope: part.distance_envelope().cloned(),
            occludable: o.sound.occludable,
            scale: 1.0,
            custom_rolloff: props.custom_rolloff,
            relative: event.event().mode & MODE_HEAD_RELATIVE != 0,
            cone: Cone::new(
                props.cone_inside,
                props.cone_outside,
                props.cone_outside_volume,
                o.direction.core(),
            ),
            random_offset: Vec3::ZERO,
        });
        spec
    });
    o.instance = voices.first().copied();
}

#[cfg(test)]
#[test]
fn ambient_log_rolloff_survives_authored_max_distance() {
    use crate::audio::mixer::{
        spatial_gains,
        tests::{loop_event, test_mixer},
    };
    use paragon_core::audio::event::{MODE_3D, MODE_CUSTOM_ROLLOFF};
    let mut mixer = test_mixer();
    let listener = Listener {
        at: Vec3::Y * 12.0,
        placed: true,
        ..Default::default()
    };
    let mut ambience = Ambience::default();
    for mode in [MODE_3D, MODE_3D | MODE_CUSTOM_ROLLOFF] {
        let mut event = loop_event("ambient/loop");
        Arc::make_mut(&mut event.fev).events[0].event.mode = mode;
        let mut obj = super::tests::object("loop", None);
        obj.sound.max_distance_mult = 1.0;
        obj.event = Some(ObjectEvent::new(event, &obj.sound, false));
        ambience.objects.push(obj);
    }
    super::tests::tick(&mut ambience, &mut mixer, &listener);
    // AIUpdate (0x007C2150) starts both, whatever the listener's distance, which is FMOD's: the custom rolloff's is
    // silent past its reach, the logarithmic one's is not.
    assert!(ambience.objects.iter().all(|o| o.instance.is_some()));
    let mut gains = vec![];
    mixer.each_spatial(&Default::default(), |s, _, gain| {
        let ([l, r, ..], ..) = spatial_gains(
            &listener,
            s,
            paragon_core::audio::voice::SpeakerMode::Stereo,
            Default::default(),
        );
        gains.push((l + r) * gain);
    });
    assert_eq!(gains.len(), 2);
    assert!(gains[0] > 0.0);
    assert_eq!(gains[1], 0.0);
}

#[cfg(test)]
#[test]
fn ambient_sound_object_resolves_child_category_path_to_leaf_name() {
    use crate::audio::mixer::tests::{is_voice_held, loop_event, test_mixer};
    let mut mixer = test_mixer();
    mixer.categories.add("vfxambient", "vfxamb_combat");
    let listener = Listener {
        at: Vec3::ZERO,
        placed: true,
        ..Default::default()
    };
    let mut event = loop_event("ambient/torch");
    Arc::make_mut(&mut event.fev).events[0].event.category = "vfxambient/vfxamb_combat".into();
    let mut obj = super::tests::object("torch", None);
    obj.event = Some(ObjectEvent::new(event, &obj.sound, false));
    play_object(&mut obj, &mut mixer, &listener);
    let id = obj.instance.expect("torch sound object started");
    mixer.set_category_paused("vfxamb_combat", true);
    assert!(
        is_voice_held(&mixer, id),
        "leaf pause must hold child-path sound object"
    );
    mixer.set_category_paused("vfxamb_combat", false);
    mixer.set_category_paused("vfxambient", true);
    assert!(
        is_voice_held(&mixer, id),
        "parent pause must hold child-path sound object"
    );
}
