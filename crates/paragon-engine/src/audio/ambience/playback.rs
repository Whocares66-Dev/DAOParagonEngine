use super::Ambience;
use super::object::{Object, Region, fields, sound_forward};
use super::reverb::area_reverb_preset_at;
use crate::audio::mixer::EventOwner;
use crate::audio::mixer::{Listener, Mixer, Spatial, VoiceSpec};
use crate::vector::ToCore;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_assets::AreaSound;
use paragon_core::audio::event::{self as sound_event, MODE_CUSTOM_ROLLOFF, MODE_HEAD_RELATIVE, Repeat};
use paragon_core::audio::event_properties::EventProperties;
use paragon_core::audio::sound_object::{InWorldOrder, SoundObjectState};
use paragon_core::audio::sound_object_pannable::{Pannable, audio_volume_radius};
use paragon_core::audio::voice::Cone;
use paragon_core::gui::GameMode;
use paragon_core::world::interact::contains_point;
use std::sync::Arc;

/// Some random encounters still name the old generic wind group (dev/AREAS.md).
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
            for v in o.take_voices() {
                mixer.stop(v);
            }
        }
        ambience.playing = 0;
        let objects = &mut ambience.objects;
        let mut add = |sound: &AreaSound, region: Option<(usize, Arc<Region>)>| {
            let event = (!sound.event.is_empty())
                .then(|| area_event(&sound.event, |path| mixer.bank.event(path)))
                .flatten();
            if event.is_none() && !sound.event.is_empty() {
                warn!("ambience: no event {}", sound.event);
            }
            let reverb = area_reverb_preset_at(area, Vec2::new(sound.at[0], sound.at[1])).to_owned();
            objects.push(Object {
                sound: sound.clone(),
                event,
                trigger: region.as_ref().map(|(i, _)| *i),
                region: region.map(|(_, region)| region),
                pannable: Pannable::default(),
                heard: Vec3::from_array(sound.at),
                direction: sound_forward(sound.turn),
                reverb,
                voices: Vec::new(),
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
                outline: t.outline.iter().map(|p| p.core()).collect(),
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
    if ambience.linked.is_none()
        && let Some((area, kept)) = frame.shown_area.as_ref().and_then(|s| s.0).zip(frame.kept.as_ref())
        && let Some(kept) = kept.0.get(&area)
        && ambience.link_objects(area, &kept.area.tag, &kept.sounds)
    {
        sounds.set_in_world(area, true);
    }
    if let Some(area) = ambience.linked {
        for o in &mut ambience.objects {
            if let Some(w) = o.object.and_then(|id| sounds.get(id, area)) {
                o.sound.active = w.active;
                o.started = w.playing;
                o.in_world = w.in_world;
            }
        }
    }
    if !frame.listener.placed {
        return;
    }
    play(
        &mut random,
        &mut ambience,
        &mut mixer,
        &frame.listener,
        frame.time.delta_secs(),
        *mode.get(),
    );
    if let Some(area) = ambience.linked {
        for o in &ambience.objects {
            if let Some(id) = o.object {
                sounds.sync_back(id, area, o.sound.active, o.started);
            }
        }
    }
}

/// Sound flags reached by object id, with the same kind and area gates as core's sound-object helpers.
#[derive(SystemParam)]
pub(super) struct SoundObjects<'w, 's> {
    table: Option<Res<'w, paragon_core::world::state::object_table::Objects>>,
    objects: Query<'w, 's, &'static paragon_core::world::state::object::Object>,
    sounds: Query<
        'w,
        's,
        (
            Option<&'static paragon_core::world::state::object::Object>,
            &'static paragon_core::world::state::object::place::Place,
            &'static mut paragon_core::world::objects::sound::Sound,
        ),
    >,
}

impl SoundObjects<'_, '_> {
    fn get(&self, id: u32, area: u32) -> Option<&paragon_core::world::objects::sound::Sound> {
        let entity = self.table.as_ref()?.entity(id)?;
        let (_, place, sound) = self.sounds.get(entity).ok()?;
        (place.area == area).then_some(sound)
    }

    #[cfg(test)]
    pub(super) fn get_mut(
        &mut self,
        id: u32,
        area: u32,
    ) -> Option<Mut<'_, paragon_core::world::objects::sound::Sound>> {
        let entity = self.table.as_ref()?.entity(id)?;
        let (_, place, sound) = self.sounds.get_mut(entity).ok()?;
        (place.area == area).then_some(sound)
    }

    fn sync_back(&mut self, id: u32, area: u32, active: bool, playing: bool) {
        let Some(entity) = self.table.as_ref().and_then(|t| t.entity(id)) else {
            return;
        };
        let Ok((_, place, mut sound)) = self.sounds.get_mut(entity) else {
            return;
        };
        if place.area == area && (sound.active != active || sound.playing != playing) {
            (sound.active, sound.playing) = (active, playing);
        }
    }

    pub(super) fn set_in_world(&mut self, area: u32, in_world: bool) {
        use paragon_core::world::state::object::ObjectType;
        let Some(entity) = self.table.as_ref().and_then(|t| t.entity(area)) else {
            return;
        };
        if !self.objects.get(entity).is_ok_and(|o| o.kind == ObjectType::Area) {
            return;
        }
        for (object, place, mut sound) in &mut self.sounds {
            if object.is_none_or(|o| o.kind != ObjectType::Sound) || place.area != area {
                continue;
            }
            let mut state = SoundObjectState {
                active: sound.active,
                playing: sound.playing,
                in_world: sound.in_world,
                has_instance: sound.in_world,
            };
            state.set_in_world(in_world);
            if sound.playing != state.playing || sound.in_world != state.in_world {
                (sound.playing, sound.in_world) = (state.playing, state.in_world);
            }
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

/// The area's own objects followed from the rules' world, ticked and played by the mixer, and their flags given back.
fn play(
    random: &mut paragon_core::random::Randoms,
    ambience: &mut Ambience,
    mixer: &mut Mixer,
    listener: &Listener,
    seconds: f32,
    mode: GameMode,
) {
    if !listener.placed {
        return;
    }
    let mut playing = ambience.playing();
    let listener_at = listener.at.core();
    let listener_xy = listener.at.truncate().core();
    let mut region_at_listener = None;
    for o in &mut ambience.objects {
        // An object taken out of the world (a script's SetObjectActive, `CCSoundObject::SetActive(unsigned char)`
        // 0x007C2090) is stopped and its instance deleted at once, which cuts the fade as the area's teardown does
        // (INFERRED, #169), and nothing of it sounds until it is put back.
        if !o.in_world {
            if o.playing() {
                for v in o.take_voices() {
                    mixer.stop(v);
                }
                playing -= 1;
            }
            continue;
        }
        let Some(event) = &o.event else { continue };
        let range = o.range(event);
        // Sounds sharing a region are contiguous and use the same point-in-polygon result.
        if let Some((trigger, region)) = o.trigger.zip(o.region.as_deref()) {
            let inside = match region_at_listener {
                Some((last, inside)) if last == trigger => inside,
                _ => contains_point(listener_xy, &region.outline),
            };
            region_at_listener = Some((trigger, inside));
            // Each object's timer draws its own random value.
            o.pannable_ai_update(seconds, mixer.mode, listener_at, range, inside, || random.crt_rand());
        }
        let Some(event) = &o.event else { continue };
        let at = o.heard;
        let d = at.distance(listener.at);
        // Sounding is the event's, FMOD's: an active object, or one a script played (PlaySoundObject leaves Active
        // alone), within the event's range.
        let max = sound_event::max_distance(event.event().mode, range);
        let near = (o.sound.active || o.started) && d < max;
        if !near {
            if o.playing() {
                for v in o.take_voices() {
                    mixer.stop_event(v);
                }
                playing -= 1;
            }
            continue;
        }
        if o.playing() {
            for &v in &o.voices {
                mixer.set_at(v, at);
                mixer.set_orientation(v, o.direction);
            }
            continue;
        }
        // AIUpdate (0x007C2150) starts an active object whose playing flag is clear, and waits out a load; the
        // range gate above stands for FMOD's own distance. One whose flag is set has an event already (a script's
        // play, or the tick's earlier start) that FMOD sounds again on the listener's return.
        // The exe's sound-object tick has no count of its own (AIUpdate 0x007C2150 starts any active object whose
        // flag is clear); the bound is FMOD's: `internal_soundsettings` row 1, "Virtual Channels", the event
        // system's maxchannels (Settings::Load 0x005B5F20 into +0x44, `EventSystem::init`), which every sounding
        // object takes at least one of. None where the table lacks the row.
        if mixer
            .settings
            .virtual_channels
            .is_some_and(|channels| playing >= channels)
        {
            continue;
        }
        if !o.started {
            if !o.state().ai_update_plays(mode) {
                continue;
            }
            let mut state = o.state();
            state.play_sound_object();
            o.started = state.playing;
        }
        o.voices = mixer.play_fev(event, &[("(distance)", d)], EventOwner::Caller, true, |part, i| {
            let (wave, _, file) = &part.entries[i];
            // CreateEventInstance (0x007C23D0) step 5 over the event's properties, core's `EventProperties`.
            let custom_rolloff = event.event().mode & MODE_CUSTOM_ROLLOFF != 0;
            let mut props = EventProperties {
                volume: 1.0,
                pitch: part.pitch,
                fade_in_ms: event.event().fade_in_ms as i32,
                fade_out_ms: event.event().fade_out_ms as i32,
                min_distance: event.event().min_distance,
                max_distance: event.effective_max_distance(),
                cone_inside: event.event().cone_inside,
                cone_outside: event.event().cone_outside,
                cone_outside_volume: event.event().cone_outside_volume,
                custom_rolloff,
            };
            props.apply_object_fields_to_event(&fields(&o.sound), o.region.is_some());
            let gain = part.gain * props.volume;
            let pitch = props.pitch;
            let fade_in = props.fade_in_ms as f32 / 1000.0;
            let mut spec = VoiceSpec::new(format!("ambient {} [{file}]", event.path()), wave.clone(), gain);
            spec.pitch = pitch;
            spec.reverb_path = event.path().to_owned();
            spec.reverb_preset = o.reverb.clone();
            spec.category = event.event().category.to_ascii_lowercase();
            spec.fade_out = paragon_core::audio::event::fade_out_seconds(props.fade_out_ms.max(0) as u32);
            spec.looping = part.repeat == Repeat::Loop;
            spec.fade_in = fade_in;
            spec.spatial = Some(Spatial {
                at,
                // SetEventProperties (0x005BEC30) writes the block's minimum only where it is 0 or more.
                min: props.min_distance_property(event.event().min_distance),
                max,
                envelope: part.distance_envelope().cloned(),
                occludable: o.sound.occludable,
                scale: 1.0,
                custom_rolloff,
                relative: event.event().mode & MODE_HEAD_RELATIVE != 0,
                cone: Cone::new(
                    props.cone_inside,
                    props.cone_outside,
                    props.cone_outside_volume,
                    o.direction.core(),
                ),
            });
            spec
        });
        if o.playing() {
            playing += 1;
        }
    }
    ambience.playing = playing;
}

#[cfg(test)]
#[test]
fn ambient_log_rolloff_survives_authored_max_distance() {
    use crate::audio::mixer::{
        spatial_gains,
        tests::{event_named, test_mixer},
    };
    use paragon_core::audio::event::MODE_3D;
    use paragon_formats::fev;
    let mut mixer = test_mixer();
    let listener = Listener {
        at: Vec3::Y * 12.0,
        placed: true,
        ..Default::default()
    };
    let mut ambience = Ambience::default();
    for mode in [MODE_3D, MODE_3D | MODE_CUSTOM_ROLLOFF] {
        let mut event = event_named("ambient/loop", &[]);
        let project = Arc::make_mut(&mut event.fev);
        let e = &mut project.events[0].event;
        e.mode = mode;
        e.layers.push(fev::Layer {
            flags: 0,
            priority: 0,
            parameter: -1,
            envelopes: vec![],
            instances: vec![fev::Instance {
                definition: 0,
                start: 0.0,
                length: 1.0,
                loop_mode: 0,
                unknown1: 0,
                loop_count: -1,
                unknown2: [0; 4],
                unknown3: [1.0, -1.0, -1.0],
                fade_in_curve: 0,
                fade_out_curve: 0,
            }],
        });
        project.project.templates.push(fev::Template {
            play_mode: 0,
            spawn_min: 0,
            spawn_max: 0,
            max_spawned: 1,
            volume: 1.0,
            unknown1: [0; 3],
            volume_randomization: 0.0,
            pitch: 0.0,
            unknown2: [0; 3],
            pitch_randomization: 0.0,
            position_randomization: 0.0,
        });
        project.project.definitions.push(fev::SoundDefinition {
            name: "loop".into(),
            template: 0,
            entries: vec![fev::Entry {
                weight: 1,
                sound: fev::Sound::Wave {
                    file: "loop.wav".into(),
                    bank: "loop".into(),
                    sample_index: 0,
                    length_ms: 1000,
                },
            }],
        });
        let mut obj = super::tests::object("loop", None);
        obj.sound.max_distance_mult = 1.0;
        obj.event = Some(event);
        ambience.objects.push(obj);
    }
    play(
        &mut Default::default(),
        &mut ambience,
        &mut mixer,
        &listener,
        0.016,
        GameMode::Explore,
    );
    assert!(!ambience.objects[1].playing());
    assert!(ambience.objects[0].playing());
    let mut gains = vec![];
    mixer.each_spatial(&Default::default(), |s, _, gain, _| {
        let (l, r, _) = spatial_gains(&listener, s);
        gains.push((l + r) * gain);
    });
    assert_eq!(gains.len(), 1);
    assert!(gains[0] > 0.0);
}
