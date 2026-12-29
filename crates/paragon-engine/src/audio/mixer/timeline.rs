//! A playing FEV event owns its clock and parameters. Each authored part has a stable
//! handle for its emitter, including between the waves it plays.
use super::voice::{Entry, State};
use super::{Listener, Mixer, Spatial, VoiceId, VoiceSpec};
use crate::audio::soundbank::{
    AudioRng, EventRef, Part, SoundBank, collect_parts, curve_parameter, distance_parameter, envelope_value,
};
use bevy::prelude::Vec3;
use paragon_core::audio::event::{
    MODE_3D, Repeat, event_pitch_randomization_octaves, event_position_randomization, event_volume_randomization,
    instance_plays, parameter_fraction, template_pitch_randomization_octaves, template_position_randomization,
    template_volume_randomization,
};
use paragon_core::audio::event_parameters::{
    ParameterDesign, ParameterState, cut_curve_value, deletes_silent_instance, is_time_parameter,
    keeps_silent_instance, stops_playing_instance,
};
use paragon_core::audio::event_properties::decibels_to_gain;
use paragon_formats::fev;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventOwner {
    Manager,
    Caller,
    Cutscene,
    Music,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Modulation {
    pub gain: f32,
    pub wet: f32,
    pub pan: f32,
    pub speed: f32,
    pub lowpass: f32,
    pub highpass: f32,
}

impl Default for Modulation {
    fn default() -> Self {
        Self {
            gain: 1.0,
            wet: 1.0,
            pan: 1.0,
            speed: 1.0,
            lowpass: 0.0,
            highpass: 0.0,
        }
    }
}

struct Parameter {
    design: ParameterDesign,
    state: ParameterState,
    previous: f32,
}

struct Slot {
    ids: Vec<VoiceId>,
    part: Part,
    inside: bool,
    selected: usize,
    played: bool,
    /// Whether a one-shot may start: clear once it has, until an update finds the parameter outside its interval and
    /// not across it (the sound's played bit 0x100: set at `fmod_event.dll` `0x100189d0`, cleared at `0x100186c3`).
    armed: bool,
    began: f32,
    respawn: Option<f32>,
}

pub(super) struct Timeline {
    event: EventRef,
    /// The sound bank paired with `event`'s `.fev`, kept so looping/spawning waves still resolve their original
    /// `.fsb` sample indices if `Mixer::bank` switches to another campaign mid-playback.
    bank: Arc<SoundBank>,
    parameters: Vec<Parameter>,
    slots: Vec<Slot>,
    elapsed: f32,
    /// Whether any of its parts has ever sounded (`timeAudible`, +0xC of the instance, not negative).
    heard: bool,
    owner: EventOwner,
    time_max: Option<f32>,
    playback_time: f32,
    event_gain: f32,
    event_pitch: f32,
    event_pos_offset: Vec3,
}

fn in_range(p: &Parameter, inst: &fev::Instance) -> bool {
    instance_plays(p.design.min, p.design.max, inst.start, inst.length, p.state.value())
}

fn apply_wave_randomization(
    entry: &mut Entry,
    part: &Part,
    event_gain: f32,
    event_pitch: f32,
    event_pos_offset: Vec3,
    rng: &mut AudioRng,
) {
    let (tpl_gain, tpl_pitch, tpl_offset) = if let Some(template) = part.template() {
        let gain =
            template_volume_randomization(template.unknown1[0], template.volume_randomization, || rng.next_f32());
        let pitch =
            template_pitch_randomization_octaves(template.unknown2[0], template.pitch_randomization, || rng.next_f32());
        let offset = Vec3::from_array(template_position_randomization(template.position_randomization, || {
            rng.next_f32()
        }));
        (gain, pitch, offset)
    } else {
        (1.0, 0.0, Vec3::ZERO)
    };
    entry.random_gain = event_gain * tpl_gain;
    entry.random_pitch = event_pitch + tpl_pitch;
    if let Some(spatial) = &mut entry.spec.spatial {
        spatial.random_offset = event_pos_offset + tpl_offset;
    }
}

fn estimate_audibility(event: &EventRef, parts: &[Part], values: &[(&str, f32)]) -> f32 {
    let e = event.event();
    let base_gain = if parts.is_empty() {
        e.volume.max(0.0)
    } else {
        parts.iter().map(|p| p.gain).fold(0.0_f32, f32::max)
    };
    if e.mode & MODE_3D == 0 {
        return base_gain;
    }
    let distance = values
        .iter()
        .find(|(name, _)| distance_parameter(name))
        .map_or(0.0, |(_, d)| *d);
    let props = event.properties();
    let spatial = Spatial {
        at: Vec3::ZERO,
        min: e.min_distance.max(0.0),
        max: props.max_distance,
        envelope: parts.iter().find_map(Part::distance_envelope).cloned(),
        occludable: false,
        scale: 1.0,
        custom_rolloff: props.custom_rolloff,
        linear_rolloff: e.mode & paragon_core::audio::event::MODE_LINEAR_ROLLOFF != 0,
        relative: false,
        cone: paragon_core::audio::voice::Cone::OMNI,
        random_offset: Vec3::ZERO,
    };
    base_gain * super::spatial::rolloff(&spatial, distance)
}

impl Timeline {
    fn draw_event_randomization(&mut self, rng: &mut AudioRng) {
        let e = self.event.event();
        self.event_gain = event_volume_randomization(e.volume_randomization, || rng.next_f32());
        self.event_pitch = event_pitch_randomization_octaves(e.pitch_randomization, || rng.next_f32());
        self.event_pos_offset = Vec3::from_array(event_position_randomization(e.position_randomization, || {
            rng.next_f32()
        }));
    }

    fn add_part(&mut self, mixer: &mut Mixer, part: Part, i: usize, mut voice: VoiceSpec, start: bool) -> Vec<VoiceId> {
        let modulation = modulation(&part, &self.parameters, voice.spatial.is_some());
        voice.music = self.owner == EventOwner::Music;
        let event = part.event.event();
        voice.priority = event.priority;
        voice.pan.speakers = event.speakers;
        voice.pan.level = event.pan_level;
        voice.reverb_wet = if event.reverb_wet.is_finite() {
            decibels_to_gain(event.reverb_wet)
        } else {
            1.0
        };
        let capacity = if matches!(part.repeat, Repeat::Spawn { .. }) {
            part.template().map_or(1, |t| t.max_spawned.clamp(1, 32) as usize)
        } else {
            1
        };
        let mut spec_slot = Some(voice);
        let mut ids = Vec::with_capacity(capacity);
        for slot_idx in 0..capacity {
            let slot_start = start && slot_idx == 0;
            let spec = if slot_idx + 1 == capacity {
                spec_slot.take().expect("voice spec")
            } else {
                spec_slot.as_ref().expect("voice spec").clone()
            };
            let id = mixer.reserve_with_bank(spec, slot_start, &self.bank);
            let entry = mixer.voices.get_mut(&id).expect("reserved voice");
            entry.modulation = modulation;
            if slot_start {
                apply_wave_randomization(
                    entry,
                    &part,
                    self.event_gain,
                    self.event_pitch,
                    self.event_pos_offset,
                    &mut mixer.rng,
                );
            }
            ids.push(id);
        }
        self.heard |= start;
        self.slots.push(Slot {
            ids: ids.clone(),
            part,
            inside: start,
            selected: i,
            played: start,
            armed: !start,
            began: self.playback_time,
            respawn: None,
        });
        ids
    }

    pub(super) fn set_named(&mut self, name: &str, value: f32) {
        if let Some(index) = self
            .event
            .event()
            .parameters
            .iter()
            .position(|p| p.name.eq_ignore_ascii_case(name))
        {
            let p = &mut self.parameters[index];
            p.state.set(&p.design, value, false);
        }
    }

    #[cfg(test)]
    pub(super) fn parameter_value(&self, name: &str) -> Option<f32> {
        let index = self
            .event
            .event()
            .parameters
            .iter()
            .position(|p| p.name.eq_ignore_ascii_case(name))?;
        Some(self.parameters[index].state.value())
    }

    fn retain_silent(&self) -> bool {
        self.owner == EventOwner::Cutscene
            || (self.owner == EventOwner::Manager && keeps_silent_instance(self.elapsed, self.time_max))
    }

    fn step_parts(
        &mut self,
        voices: &mut std::collections::BTreeMap<VoiceId, Entry>,
        rng: &mut AudioRng,
        dt: f32,
    ) -> bool {
        let manager = self.owner == EventOwner::Manager;
        let expired = manager && stops_playing_instance(self.elapsed, self.time_max);
        let (mut active, mut pending, mut stopped) = (false, false, true);
        let mut waiting_for_music = false;
        for slot in &mut self.slots {
            for id in &slot.ids {
                let entry = voices.get_mut(id).expect("event owns its part");
                if expired && entry.stop_after.is_none() {
                    entry.fade_out(entry.spec.fade_out);
                }
            }
            pending |= slot.step(
                voices,
                &self.bank,
                rng,
                &self.parameters,
                (self.event_gain, self.event_pitch, self.event_pos_offset),
                self.playback_time,
                dt,
            );
            let first = &voices[&slot.ids[0]];
            waiting_for_music |= first.spec.music && first.stop_after.is_none() && !slot.inside;
            stopped &= first.stop_after.is_some();
            active |= slot.ids.iter().any(|id| !matches!(voices[id].state, State::Dormant));
        }
        self.heard |= active;
        let keep = active
            || match self.owner {
                EventOwner::Cutscene => !stopped,
                EventOwner::Manager => !stopped && !deletes_silent_instance(self.elapsed, self.heard, self.time_max),
                EventOwner::Caller | EventOwner::Music => pending,
            };
        // Mage Origin/main is silent at state 0, but must still respond to a subsequent state 1 or 3.
        keep || (waiting_for_music && self.slots.iter().all(|s| !s.inside))
    }

    fn new(event: &EventRef, bank: Arc<SoundBank>, values: &[(&str, f32)], owner: EventOwner) -> Self {
        let e = event.event();
        let parameters = e
            .parameters
            .iter()
            .map(|p| {
                let design = ParameterDesign::of_file(p.min, p.max, p.velocity, p.flags, p.seek_speed);
                let mut state = ParameterState::started(&design);
                if let Some((_, v)) = values.iter().find(|(name, _)| {
                    p.name.eq_ignore_ascii_case(name) || (distance_parameter(name) && distance_parameter(&p.name))
                }) {
                    state.set(&design, *v, false);
                }
                Parameter {
                    design,
                    state,
                    previous: state.value(),
                }
            })
            .collect();
        Self {
            event: event.clone(),
            bank,
            parameters,
            slots: Vec::new(),
            elapsed: 0.0,
            heard: false,
            owner,
            playback_time: 0.0,
            time_max: e.parameters.iter().find(|p| is_time_parameter(&p.name)).map(|p| p.max),
            event_gain: 1.0,
            event_pitch: 0.0,
            event_pos_offset: Vec3::ZERO,
        }
    }
}

fn modulation(part: &Part, parameters: &[Parameter], spatial: bool) -> Modulation {
    let mut result = Modulation::default();
    let mut spatial_rolloff = spatial;
    for env in &part.event.event().layers[part.layer].envelopes {
        if env.flags & 4 == 0 || env.points.is_empty() {
            continue;
        }
        let input = parameters.get(curve_parameter(env));
        let x = input.map_or(0.0, |p| parameter_fraction(p.design.min, p.design.max, p.state.value()));
        let value = || envelope_value(env, x);
        match (env.dsp.as_str(), env.flags) {
            // The spatial mixer already applies the distance rolloff.
            ("", 0x0c) => {
                if spatial_rolloff && part.is_distance_curve(env) {
                    spatial_rolloff = false;
                } else {
                    result.gain *= value();
                }
            }
            // fmod_event.dll 0x10014326..0x10014351: 2^(8y - 4) times the base speed.
            ("", 0x14) => result.speed *= f64::from(value().clamp(0.0, 1.0) * 8.0 - 4.0).exp2() as f32,
            ("", 0x204) => result.wet *= value().clamp(0.0, 1.0),
            // fmod_event.dll 0x10014822..0x1001486A scales the event's 3D pan before set3DPanLevel (0x10015341).
            ("", 0x404) if spatial => result.pan *= value(),
            ("FMOD Lowpass Simple" | "FMOD Lowpass", _) if env.unknown1 == 0 => {
                result.lowpass = filter_hz(env, value(), 10.0);
            }
            ("FMOD Highpass", _) if env.unknown1 == 0 => result.highpass = filter_hz(env, value(), 1.0),
            _ => {}
        }
    }
    result
}

/// fmod_event.dll 0x1001BF5D selects log interpolation for frequency controls
/// with mapping 1, otherwise 0x1001C23B interpolates the DSP descriptor's range.
/// fmodex.dll 0x100852D4 and 0x100851D0 hold the simple lowpass and highpass ranges.
fn filter_hz(env: &fev::Envelope, value: f32, min: f32) -> f32 {
    let value = value.clamp(0.0, 1.0);
    if env.unknown3[1] == 1 {
        min * f64::from(22000.0 / min).powf(f64::from(value)) as f32
    } else {
        min + (22000.0 - min) * value
    }
}

impl Slot {
    fn step(
        &mut self,
        voices: &mut std::collections::BTreeMap<VoiceId, Entry>,
        bank: &Arc<SoundBank>,
        rng: &mut AudioRng,
        parameters: &[Parameter],
        (event_gain, event_pitch, event_pos_offset): (f32, f32, Vec3),
        now: f32,
        dt: f32,
    ) -> bool {
        if self.ids.iter().any(|id| voices[id].stop_after.is_some()) {
            return false;
        }
        let first = &voices[&self.ids[0]];
        let spatial = first.spec.spatial.is_some();
        let looping = first.spec.looping;
        let music = first.spec.music;
        let layer = &self.part.event.event().layers[self.part.layer];
        let param = layer.parameter_index().and_then(|i| parameters.get(i));
        let m = modulation(&self.part, parameters, spatial);
        for id in &self.ids {
            voices.get_mut(id).expect("event owns its part").modulation = m;
        }
        let inst = &layer.instances[self.part.instance];
        let inside = param.is_none_or(|p| in_range(p, inst));
        let was_inside = std::mem::replace(&mut self.inside, inside);
        // A long frame can cross a whole short interval, or the start of a new cycle.
        let crossed = param.is_some_and(|p| {
            p.state
                .crossed_interval(&p.design, p.previous, dt, inst.start, inst.length)
        });
        let initial = !self.played
            && param.is_some_and(|p| instance_plays(p.design.min, p.design.max, inst.start, inst.length, p.previous));
        if !inside && !crossed {
            self.armed = true;
        }
        // An interval as long as a looping parameter's range is never left, so the wrap starts no one-shot again (#673).
        let entered = if looping {
            inside && !was_inside
        } else {
            self.armed && (inside && !was_inside || crossed || initial)
        };

        if inside && entered {
            let entry = voices.get_mut(&self.ids[0]).expect("event owns its part");
            if let State::Live(live) = &mut entry.state
                && live.stopping
            {
                live.restart(&entry.spec);
                live.stopping = false;
            }
        }
        if !inside {
            self.respawn = None;
        }
        if was_inside && !inside && (looping || music) {
            for id in &self.ids {
                let entry = voices.get_mut(id).expect("event owns its part");
                match &mut entry.state {
                    State::Live(l) => {
                        l.target = 0.0;
                        l.rate = paragon_core::audio::voice::fade_rate(Some(entry.spec.fade_out), 0.0);
                        l.stopping = true;
                    }
                    State::Loading(_) => entry.state = State::Dormant,
                    State::Dormant => {}
                }
            }
        }
        let free = self
            .ids
            .iter()
            .copied()
            .find(|id| matches!(voices[id].state, State::Dormant));
        if let Some(target_id) = free {
            if inside
                && was_inside
                && let Repeat::Spawn { min_ms, max_ms } = self.part.repeat
            {
                // Music intervals and concurrent spawn pools (`max_spawned > 1`) run from the start of the last wave.
                let from = if music || self.ids.len() > 1 { self.began } else { now };
                self.respawn
                    .get_or_insert_with(|| from + Repeat::spawn_wait(min_ms, max_ms, rng.next_f32()));
            }
            if entered || self.respawn.is_some_and(|at| now >= at) {
                let entry = voices.get_mut(&target_id).expect("event owns its part");
                if self.played
                    && let Some(i) = self.part.pick(Some(self.selected), rng)
                {
                    self.selected = i;
                    entry.spec.wave = self.part.entries[i].0.clone();
                }
                apply_wave_randomization(entry, &self.part, event_gain, event_pitch, event_pos_offset, rng);
                self.played = true;
                self.armed = false;
                self.began = now;
                entry.state = State::load(bank, &entry.spec);
                self.respawn = None;
            }
        }
        let future = param.is_some_and(|p| p.state.approaches_interval(&p.design, inst.start, inst.length));
        self.respawn.is_some() || future
    }
}

impl Mixer {
    pub(crate) fn play_fev(
        &mut self,
        event: &EventRef,
        values: &[(&str, f32)],
        owner: EventOwner,
        repeat: bool,
        mut spec: impl FnMut(&Part, usize) -> VoiceSpec,
    ) -> Vec<VoiceId> {
        if self.off {
            return Vec::new();
        }
        let parts = collect_parts(event, |_, _| true);
        let est_audibility = estimate_audibility(event, &parts, values);
        if owner != EventOwner::Music && !self.enforce_max_playbacks(event, est_audibility) {
            return Vec::new();
        }
        let bank = event.bank_or(&self.bank);
        let mut timeline = Timeline::new(event, bank, values, owner);
        timeline.draw_event_randomization(&mut self.rng);
        let mut ids = Vec::new();
        for mut part in parts {
            let layer = &event.event().layers[part.layer];
            let parameter = layer.parameter_index().and_then(|i| timeline.parameters.get(i));
            let inside = parameter.is_none_or(|p| in_range(p, &layer.instances[part.instance]));
            let Some(i) = part.pick(None, &mut self.rng) else {
                continue;
            };
            let voice = spec(&part, i);
            let start = inside && owner != EventOwner::Cutscene;
            if !repeat {
                part.repeat = Repeat::Once;
            }
            ids.extend(timeline.add_part(self, part, i, voice, start));
        }
        if owner == EventOwner::Music {
            // SwitchTrack (0x005C2D00) plays the theme directly through FMOD. Only the
            // triggering sound goes through SoundEventInstance::OnStart (0x005B9170).
            if let Some(&id) = ids.first() {
                self.link_layers(id, &ids);
            }
        } else {
            // An order-only event needs a stoppable instance even without a wave or a Time parameter.
            if ids.is_empty()
                && (timeline.time_max.is_some()
                    || super::events::has_duck_orders(event)
                    || !super::pause_orders(event).is_empty())
            {
                ids.push(self.allocate_id());
            }
            self.on_start(&ids, event);
            if let Some(&id) = ids.first()
                && let Some(inst) = self.instances.get_mut(&id)
            {
                inst.last_audibility = est_audibility;
            }
        }
        if let Some(&id) = ids.first() {
            self.timelines.insert(id, timeline);
        }
        ids
    }

    pub(crate) fn set_parameter(&mut self, id: VoiceId, name: &str, value: f32) {
        if let Some(t) = self.timelines.get_mut(&id) {
            t.set_named(name, value);
        }
    }

    pub(crate) fn set_cut_curves(&mut self, id: VoiceId, values: &[(usize, f32)]) {
        let Some(t) = self.timelines.get_mut(&id) else { return };
        for &(index, value) in values {
            if let Some(p) = t.parameters.get_mut(index) {
                p.state
                    .set(&p.design, cut_curve_value(value, p.design.min, p.design.max), false);
            }
        }
        // The player can run several action steps in one mixer frame.
        for p in &mut t.parameters {
            p.previous = p.state.value();
        }
        t.step_parts(&mut self.voices, &mut self.rng, 0.0);
    }

    /// `SoundEventInstance::PinProject(true)` (0x005BAF30): an instance not yet the manager's and holding no project
    /// loads its event's project (the path's first segment, `LoadProject` 0x005BA220), held until it is deleted
    /// (`~SoundEventInstance` 0x005BA350 unloads it); it is the manager's from then on, to play out.
    pub(crate) fn pin_event(&mut self, id: VoiceId) {
        let Some(t) = self.timelines.get_mut(&id) else { return };
        if t.owner != EventOwner::Manager
            && let Some(instance) = self.instances.get_mut(&id).filter(|i| i.project.is_none())
        {
            let name = instance.path.split('/').next().unwrap_or_default().to_ascii_lowercase();
            if self.projects.load_project(&name, self.bank.project(&name).is_some()) {
                instance.project = Some(name);
            }
        }
        t.owner = EventOwner::Manager;
    }

    /// Whether the manager owns the event (+0xBE), its starter having let it go.
    #[cfg(test)]
    pub(crate) fn is_managers(&self, id: VoiceId) -> bool {
        self.timelines.get(&id).is_some_and(|t| t.owner == EventOwner::Manager)
    }

    pub(super) fn step_events(&mut self, dt: f32, listener: &Listener, ended: &mut Vec<VoiceId>) {
        let voices = &mut self.voices;
        let rng = &mut self.rng;
        self.timelines.retain(|id, t| {
            t.elapsed += dt;
            let Some(first) = voices.get(id) else {
                let keep = t.time_max.is_none() || t.retain_silent();
                if !keep {
                    ended.push(*id);
                }
                return keep;
            };
            let event = t.event.event();
            let distance = first
                .spec
                .spatial
                .as_ref()
                .filter(|_| listener.placed)
                .map(|s| s.offset(listener).length() / s.scale.max(f32::EPSILON));
            let frame = super::voice::CategoryFrame {
                ducks: &self.ducks,
                pitches: &self.pitches,
                volumes: &self.category_volumes,
                paused: &self.paused_categories,
                tree: &self.categories,
            };
            let held = first.paused || first.limited || first.category_held(&frame);

            for (p, file) in t.parameters.iter_mut().zip(&event.parameters) {
                if distance_parameter(&file.name)
                    && let Some(d) = distance
                {
                    p.state.set(&p.design, d, true);
                }
                p.previous = p.state.value();
                if !held {
                    p.state.advance(&p.design, dt);
                }
            }
            let dt = if held { 0.0 } else { dt };
            t.playback_time += dt;
            let keep = t.step_parts(voices, rng, dt);
            if !keep {
                ended.extend(t.slots.iter().flat_map(|s| s.ids.iter().copied()));
            }
            keep
        });
    }
}

/// The armour equip cue has reduced fronts and a full centre. Party picker clips have
/// only reduced fronts, while the music projects use full fronts.
#[test]
fn stereo_events_deliver_their_speaker_levels_to_the_decoder() {
    use super::tests::{front_gains_for_voice, test_mixer, test_spec};
    for (front, centre, expected) in [
        (0.501_187, 1.0, 0.866_711),
        (0.398_107, 0.0, 0.398_107),
        (1.0, 0.0, 1.0),
    ] {
        let mut mixer = test_mixer();
        crate::audio::mixer::tests::cache_test_sound(&mixer);
        let mut event = mixer.bank.event("fixture/loop").unwrap();
        let design = &mut Arc::make_mut(&mut event.fev).events[0].event;
        design.speakers = [front, front, centre, 0.0, 0.0, 0.0, 0.0, 0.0];
        let id = mixer.play_fev(&event, &[], EventOwner::Caller, false, |_, _| test_spec())[0];
        for gain in front_gains_for_voice(mixer, id) {
            assert!((gain - expected).abs() < 1e-6);
        }
    }
}

#[test]
fn music_waits_for_its_state_and_times_each_spawn_from_the_last_start() {
    use super::tests::{event_named, test_mixer, test_spec};
    let mut mixer = test_mixer();
    crate::audio::mixer::tests::cache_test_sound(&mixer);
    let mut event = mixer.bank.event("fixture/loop").unwrap();
    let design = &mut Arc::make_mut(&mut event.fev).events[0].event;
    design.parameters = event_named("fixture/loop", &["music_state"]).event().parameters.clone();
    design.layers[0].parameter = 0;
    design.layers[0].instances[0].start = 0.5;
    let id = mixer.play_fev(&event, &[("music_state", 0.0)], EventOwner::Music, true, |_, _| {
        test_spec()
    })[0];
    mixer.timelines.get_mut(&id).unwrap().slots[0].part.repeat = Repeat::Spawn {
        min_ms: 5000,
        max_ms: 5000,
    };
    let listener = Listener::default();
    let mut ended = Vec::new();
    mixer.step_events(7.0, &listener, &mut ended);
    assert!(ended.is_empty() && !mixer.is_loading(id));
    mixer.set_parameter(id, "music_state", 1.0);
    mixer.step_events(0.0, &listener, &mut ended);
    assert!(mixer.is_loading(id));
    // A four-second wave at a five-second interval leaves a one-second gap.
    mixer.voices.get_mut(&id).unwrap().state = State::Dormant;
    mixer.step_events(4.0, &listener, &mut ended);
    assert!(!mixer.is_loading(id));
    mixer.step_events(1.0, &listener, &mut ended);
    assert!(mixer.is_loading(id));
    mixer.set_parameter(id, "music_state", 0.0);
    mixer.step_events(0.0, &listener, &mut ended);
    assert!(ended.is_empty() && !mixer.is_loading(id));
    mixer.stop_event(id, true);
    mixer.step_events(0.0, &listener, &mut ended);
    assert_eq!(ended, [id]);
}
