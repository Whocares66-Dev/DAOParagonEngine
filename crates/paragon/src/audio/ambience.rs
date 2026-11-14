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
//! +0x460). Nothing sounds it yet: the reverb itself is FMOD's, its channel groups and DSP, with the area's three presets
//! at +0x414 on groups 1 to 3 (SetReverbPresets 0x005C37F0; DAOLib dev/AUDIO.md). A voice whose object is `Occludable` is
//! tested against the geometry (occlusion.rs).
//!
//! Not done: cones, the reverb's sound, priorities (the engine never gives them to FMOD).

use crate::audio::mixer::{Listener, Mixer, Spatial, VoiceId, VoiceSpec};
use crate::audio::soundbank::{EventRef, Part, Repeat, parts, rand};
use crate::vector::{ToCore, ToGlam};
use bevy::prelude::*;
use daolib_sys::AreaSound;
use paragon_core::GameMode;
use paragon_core::audio::{
    EventProperties, InWorldOrder, Pannable, PannableOrder, PannableRegion, SoundObjectFields, SoundObjectState,
    audio_volume_radius,
};

struct Run {
    part: Part,
    voice: Option<VoiceId>,
    next_at: Option<f32>,
    last_entry: Option<usize>,
    done: bool,
}

/// The sounds region a pannable object belongs to (`CCTriggerAudioVolume`, the object's +0x4B8).
struct Region {
    /// Its outline on the ground, which `inside` tests.
    outline: Vec<Vec2>,
    /// Its corners in the world, x, y and z (+0x490).
    corners: Vec<paragon_core::math::Vec3>,
    /// Its place (+0x120).
    at: paragon_core::math::Vec3,
    /// Its radius (+0x530, core's `audio_volume_radius`).
    radius: f32,
}

struct Object {
    sound: AreaSound,
    event: Option<EventRef>,
    /// A sounds region's: its region, and the pannable's own state (+0x4C0, +0x4D0).
    region: Option<Region>,
    pannable: Pannable,
    /// Where its event is heard from, the game's space (Z up): its own place (`CreateEventInstance` 0x007C23D0 sets +0x120)
    /// until a pannable's tick moves it.
    heard: Vec3,
    /// The reverb preset of its place.
    reverb: String,
    runs: Vec<Run>,
    /// The sounds region (its index among the area's triggers) that holds it, none for an object of the area's own list.
    trigger: Option<usize>,
    /// The sound object's playing flag (+0x4A1; core's `SoundObjectState::playing`): set where the event is started (the
    /// tick's, a script's `PlaySoundObject`, `SetActive`) and cleared only by a stop (`StopSoundObject`, `SetActive`
    /// false), never by the event ending or by the listener going out of earshot, which is FMOD's. So an object that is
    /// out of earshot and comes back resumes without the tick's tests (a load's wait), and one a script stopped is
    /// started again by the tick while it is active (DAOLib dev/script_commands/sounds.md).
    started: bool,
}

impl Object {
    fn playing(&self) -> bool {
        !self.runs.is_empty()
    }

    /// The flags core's rules read (an instance is always there: the host makes the event with the object).
    fn state(&self) -> SoundObjectState {
        state_of(&self.sound, self.started)
    }

    /// Writes the flags core's rules changed back.
    fn keep(&mut self, state: SoundObjectState) {
        self.sound.active = state.active;
        self.started = state.playing;
    }

    /// A sounds region's object's tick (`CCSoundObjectPannable::AIUpdate` 0x007C2EE0, core's `Pannable::ai_update`): moves
    /// where its event is heard from. Its `Set3DOrientation` has nothing to turn: the pannable's cone never attenuates
    /// (outside volume 1, 0x007C2750) and the mixer has no cones.
    fn pannable_ai_update(
        &mut self,
        seconds: f32,
        mode: GameMode,
        listener: &Listener,
        max_distance: f32,
        rand: impl FnOnce() -> u32,
    ) {
        let Some(region) = &self.region else { return };
        let order = self.pannable.ai_update(
            seconds,
            mode,
            listener.at.core(),
            PannableRegion {
                at: region.at,
                radius: region.radius,
                outline: &region.corners,
            },
            max_distance,
            inside(listener.at.truncate(), &region.outline),
            rand,
        );
        match order {
            Some(PannableOrder::Position(at) | PannableOrder::Panned { position: at, .. }) => {
                self.heard = at.glam();
            }
            None => {}
        }
    }

    /// The farthest the event is heard, metres.
    fn range(&self) -> f32 {
        let Some(e) = &self.event else { return 0.0 };
        let mult = if self.sound.max_distance_mult > 0.0 {
            self.sound.max_distance_mult
        } else {
            1.0
        };
        e.event().max_distance * mult
    }
}

/// A trigger volume holds a point by `CCTrigger::ContainsPoint` 0x00799130.
fn inside(p: Vec2, outline: &[Vec2]) -> bool {
    paragon_core::use_rules::contains_point(p.core(), &outline.iter().map(|v| v.core()).collect::<Vec<_>>())
}

/// A sound object's flags as `play_sounds` knows them: in the world (the area is shown), with an instance.
fn state_of(s: &AreaSound, playing: bool) -> SoundObjectState {
    SoundObjectState {
        active: s.active,
        playing,
        in_world: true,
        has_instance: true,
    }
}

/// A sound object's fields that reach its event (0x007C21C0).
fn fields(s: &AreaSound) -> SoundObjectFields {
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

/// The reverb preset of a point (CCArea::GetReverbPresetAtPoint 0x0067DCB0): of the triggers that hold one (their cast,
/// slot 0x1D4: CCTriggerAudioReverb, kind 3, and CCTriggerAudioVolume, kind 4) whose shape holds the point, the one whose
/// bounding box has the smallest area, the first of equals and only below 9999999; else the area's own.
pub fn reverb_preset_at<'a>(
    own: &'a str,
    triggers: impl IntoIterator<Item = (i32, &'a [Vec2], &'a str)>,
    point: Vec2,
) -> &'a str {
    paragon_core::audio::reverb_preset_at(
        own,
        triggers
            .into_iter()
            .filter(|(kind, ..)| matches!(kind, 3 | 4))
            .map(|(_, outline, reverb)| {
                let (min, max) = outline
                    .iter()
                    .fold((Vec2::MAX, Vec2::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
                (reverb, inside(point, outline), max.x - min.x, max.y - min.y)
            }),
    )
}

/// An area's sound objects and what they play.
#[derive(Resource, Default)]
pub struct Ambience {
    objects: Vec<Object>,
    clock: f32,
    /// The area the objects are of.
    area: String,
}

impl Ambience {
    pub fn playing(&self) -> usize {
        self.objects.iter().filter(|o| o.playing()).count()
    }

    /// The sound objects of the area `tag` as they stand, for a save (the area's own list at 0x007C2970, which writes each
    /// object's fields with its Active flag, and each sounds region's by its index among the area's triggers); none where
    /// the area's objects are not the ones made yet.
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

    /// ActivateSoundByTag (`SoundRequest::ActivateObject`): `CCSoundObject::SetActive` (0x007C2190), core's
    /// `SoundObjectState::set_active`, on the objects of the tag: a changed Active is kept and plays or stops the object
    /// (its playing flag with it); the same value does nothing.
    pub fn set_active(&mut self, tag: &str, active: bool) -> usize {
        self.each(tag, |s| {
            s.set_active(active);
        })
    }

    /// PlaySoundObject (`SoundRequest::StartObject`, `ForScript_PlaySoundObject` 0x007C20F0): the playing flag set, Active
    /// left as it is. The object sounds while the listener is within its range, as FMOD's event does.
    pub fn play(&mut self, tag: &str) -> usize {
        self.each(tag, |s| {
            s.play_sound_object();
        })
    }

    /// StopSoundObject (`SoundRequest::StopObject`, `ForScript_StopSoundObject` 0x007C1FF0): the playing flag cleared and
    /// the event stopped; Active left, so the tick starts an active object again.
    pub fn stop(&mut self, tag: &str) -> Vec<VoiceId> {
        let mut voices = Vec::new();
        self.each(tag, |s| {
            s.stop_sound_object();
        });
        for o in self
            .objects
            .iter_mut()
            .filter(|o| o.sound.tag.eq_ignore_ascii_case(tag))
        {
            voices.extend(o.runs.drain(..).filter_map(|r| r.voice));
        }
        voices
    }

    fn each(&mut self, tag: &str, mut f: impl FnMut(&mut SoundObjectState)) -> usize {
        let mut n = 0;
        for o in self
            .objects
            .iter_mut()
            .filter(|o| o.sound.tag.eq_ignore_ascii_case(tag))
        {
            let mut state = o.state();
            f(&mut state);
            o.keep(state);
            n += 1;
        }
        n
    }
}

/// The listener's reverb: the renderer's three reverb groups with their fade, and the regions the controlled creature
/// stands in (core's `audio`). The mixer's reverb buses sound it (reverb.rs).
#[derive(Resource, Default)]
pub struct ListenerReverbState {
    pub groups: paragon_core::audio::ReverbGroups,
    stack: paragon_core::audio::ListenerReverb,
    /// The area's own preset (area +0x424) and the reverb regions (trigger indices) the creature is in.
    area_preset: String,
    inside: std::collections::HashSet<usize>,
}

pub struct AmbiencePlugin;

impl Plugin for AmbiencePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Ambience>()
            .init_resource::<ListenerReverbState>()
            .add_systems(Update, (area_sounds, listener_reverb, play_sounds).chain());
    }
}

/// The area shown sets its sound objects (and ends those of the one left).
fn area_sounds(shown: Res<crate::world::level::AreaToShow>, mut ambience: ResMut<Ambience>, mut mixer: ResMut<Mixer>) {
    let _phase = daolib_sys::profile::phase("sys ambience::area_sounds");
    if !shown.is_changed() {
        return;
    }
    let Some(area) = &shown.0 else { return };
    // The load's reset takes the old area out of the world (`CCArea::SetSoundsAndMusicActive(false)` from
    // `ResetWorldForLoad`, CALL 0x006C5E61): each of its sound objects' in-world setter (slot 0x140, CALL 0x0067C1D2) stops
    // it and deletes its instance.
    for o in ambience.objects.drain(..) {
        let order = o.state().set_in_world(false); // CALL 0x0067C1D2
        if order != InWorldOrder::StopAndDelete {
            continue;
        }
        for r in o.runs {
            if let Some(v) = r.voice {
                // The area's teardown stops an object and deletes its instance at once, which cuts the fade (INFERRED, #169).
                mixer.stop(v);
            }
        }
    }
    let mut objects = Vec::new();
    let mut add = |sound: &AreaSound, region: Option<(usize, Region)>| {
        let event = (!sound.event.is_empty())
            .then(|| mixer.bank.event(&sound.event))
            .flatten();
        if event.is_none() && !sound.event.is_empty() {
            warn!("ambience: no event {}", sound.event);
        }
        let reverb = reverb_preset_at(
            &area.reverb_preset,
            area.triggers
                .iter()
                .map(|t| (t.kind, t.outline.as_slice(), t.reverb.as_str())),
            Vec2::new(sound.at[0], sound.at[1]),
        )
        .to_owned();
        objects.push(Object {
            sound: sound.clone(),
            event,
            trigger: region.as_ref().map(|(i, _)| *i),
            region: region.map(|(_, region)| region),
            pannable: Pannable::default(),
            heard: Vec3::from_array(sound.at),
            reverb,
            runs: Vec::new(),
            started: false,
        });
    };
    for s in &area.sounds {
        add(s, None);
    }
    for (i, t) in area.triggers.iter().enumerate().filter(|(_, t)| t.kind == 4) {
        // Its corners as the outline places them (its place added, not turned), with their heights.
        let at = t.placed.at.core();
        let corners: Vec<paragon_core::math::Vec3> = t
            .geometry
            .iter()
            .map(|p| (t.placed.at + Vec3::from_array(*p)).core())
            .collect();
        let region = || Region {
            outline: t.outline.clone(),
            radius: audio_volume_radius(at, &corners),
            corners: corners.clone(),
            at,
        };
        for s in &t.sounds {
            add(s, Some((i, region())));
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
    ambience.objects = objects;
    ambience.area = area.tag.clone();
}

fn play_sounds(
    time: Res<Time>,
    listener: Res<Listener>,
    mut world: ResMut<crate::scripting::ScriptWorld>,
    mut ambience: ResMut<Ambience>,
    mut mixer: ResMut<Mixer>,
) {
    let mode = world.0.interface.game_mode;
    let _phase = daolib_sys::profile::phase("sys ambience::play_sounds");
    if !listener.placed {
        return;
    }
    let seconds = time.delta_secs();
    ambience.clock += seconds;
    let now = ambience.clock;
    let mut playing = ambience.playing();
    for o in &mut ambience.objects {
        let Some(event) = o.event.clone() else { continue };
        // A sounds region's object is placed by its own tick, the C runtime's rand() drawn for its timer.
        let range = o.range();
        o.pannable_ai_update(seconds, mixer.mode, &listener, range, || world.0.random.crt_rand());
        let at = o.heard;
        let d = at.distance(listener.at);
        // Sounding is the event's, FMOD's: an active object, or one a script played (PlaySoundObject leaves Active
        // alone), within the event's range.
        let near = (o.sound.active || o.started) && d < o.range();
        if !near {
            if o.playing() {
                for r in o.runs.drain(..) {
                    if let Some(v) = r.voice {
                        mixer.stop_event(v);
                    }
                }
                playing -= 1;
            }
            continue;
        }
        if !o.playing() {
            // AIUpdate (0x007C2150) starts an active object whose playing flag is clear, and waits out a load; the range
            // gate above stands for FMOD's own distance. One whose flag is set has an event already (a script's play, or
            // the tick's earlier start) that FMOD sounds again on the listener's return.
            // The exe's sound-object tick has no count of its own (AIUpdate 0x007C2150 starts any active object whose flag is
            // clear); the bound is FMOD's: `internal_soundsettings` row 1, "Virtual Channels", the event system's
            // maxchannels (Settings::Load 0x005B5F20 into +0x44, `EventSystem::init`), which every sounding object takes
            // at least one of. None where the table lacks the row.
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
                o.keep(state);
            }
            let ps = parts(&event, &[]);
            if ps.is_empty() {
                continue;
            }
            playing += 1;
            o.runs = ps
                .into_iter()
                .map(|part| Run {
                    part,
                    voice: None,
                    next_at: None,
                    last_entry: None,
                    done: false,
                })
                .collect();
        }
        let mult = o.sound.max_distance_mult;
        let range = o.range();
        let (min, max) = if mult > 0.0 {
            (event.event().min_distance * mult, range)
        } else {
            (event.event().min_distance, range)
        };
        for r in &mut o.runs {
            if let Some(v) = r.voice {
                if mixer.alive(v) {
                    mixer.set_at(v, at);
                    continue;
                }
                r.voice = None;
                if let Repeat::Spawn { min_ms, max_ms } = r.part.repeat {
                    let wait = min_ms as f32 + rand() * (max_ms.saturating_sub(min_ms)) as f32;
                    r.next_at = Some(now + wait / 1000.0);
                } else if r.part.repeat == Repeat::Once {
                    r.done = true;
                }
            }
            if r.done || r.next_at.is_some_and(|t| now < t) {
                continue;
            }
            let Some(i) = r.part.pick(r.last_entry) else {
                r.done = true;
                continue;
            };
            r.last_entry = Some(i);
            let (wave, _, file) = &r.part.entries[i];
            // CreateEventInstance (0x007C23D0) step 5 over the event's properties, core's `EventProperties`.
            let mut props = EventProperties {
                volume: 1.0,
                pitch: r.part.pitch,
                fade_in_ms: event.event().fade_in_ms as i32,
                fade_out_ms: event.event().fade_out_ms as i32,
                min_distance: event.event().min_distance,
                max_distance: event.event().max_distance,
                cone_inside: o.sound.cone_inside,
                cone_outside: o.sound.cone_outside,
                cone_outside_volume: 1.0,
                custom_rolloff: false,
            };
            props.apply_object_fields_to_event(&fields(&o.sound), o.region.is_some());
            let gain = r.part.gain * props.volume;
            let pitch = props.pitch;
            let fade_in = props.fade_in_ms as f32 / 1000.0;
            let fade_out = props.fade_out_ms as f32 / 1000.0;
            let mut spec = VoiceSpec::new(format!("ambient {} [{file}]", event.path()), wave.clone(), gain);
            spec.pitch = pitch;
            spec.reverb_path = event.path().to_owned();
            spec.reverb_preset = o.reverb.clone();
            spec.category = event.event().category.to_ascii_lowercase();
            spec.fade_out = fade_out.max(crate::audio::mixer::MIN_FADE_OUT);
            spec.looping = r.part.repeat == Repeat::Loop;
            spec.fade_in = fade_in;
            spec.spatial = Some(Spatial {
                at,
                min,
                max,
                envelope: r.part.distance_envelope().cloned(),
                occludable: o.sound.occludable,
                scale: 1.0,
                custom_rolloff: event.event().mode & 0x0400_0000 != 0,
                relative: event.event().mode & 0x0004_0000 != 0,
            });
            let voice = mixer.play(spec);
            mixer.start_pauses(&[voice], &event);
            r.voice = Some(voice);
            r.next_at = None;
        }
    }
}

/// An area made current sets its reverb at once (0x006881C9, `CCArea` 0x0067A080 with time 0; the region stack is not
/// consulted), and the regions the controlled creature crosses enter and leave its stack (`CCTriggerAudioReverb`'s
/// slots 0x0079B3D0 and 0x0079AB70, cross-fading 0.33 s). The slots are raised by `CCTrigger::RaiseEnterOrExitEvent`
/// (0x00799850) from `CCCreature::UpdateTriggerSet` (0x006AE100), whose set `RefreshTriggerMembership` (0x006B2F70, from
/// `OnPositionChanged` at 0x006B610A) takes from the area's objects that hold the creature's position by `ContainsPoint`
/// (vtable slot 0x180, `CCTrigger::ContainsPoint` 0x00799130): the outline alone, in the plane, with no height and no
/// physics shape (`CPhysicsTriggerReport::OnTrigger` 0x007E96B0 reports placeables only). The creature's crossing of the
/// outline is therefore the exe's own test. The groups fade every frame (0x005C09A0).
fn listener_reverb(
    shown: Res<crate::world::level::AreaToShow>,
    time: Res<Time>,
    player: Query<&GlobalTransform, With<crate::movement::follow::Controlled>>,
    mut state: ResMut<ListenerReverbState>,
) {
    let state = &mut *state;
    if shown.is_changed() {
        let Some(area) = &shown.0 else { return };
        state.stack = Default::default();
        state.inside.clear();
        state.area_preset = area.reverb_preset.clone();
        state.groups.set_reverb(&area.reverb_preset, 0.0);
    }
    state.groups.update_fade(time.delta_secs());
    let (Some(area), Ok(p)) = (&shown.0, player.single()) else {
        return;
    };
    let here = crate::audio::mixer::to_game(p.translation()).truncate();
    let now: std::collections::HashSet<usize> = area
        .triggers
        .iter()
        .enumerate()
        .filter(|(_, t)| matches!(t.kind, 3 | 4) && t.outline.len() >= 3 && inside(here, &t.outline))
        .map(|(i, _)| i)
        .collect();
    let before = state.inside.clone();
    let mut order = None;
    for &i in now.difference(&before) {
        let t = &area.triggers[i];
        order = state.stack.enter(i as u32, &t.reverb, true).or(order);
    }
    for &i in before.difference(&now) {
        let presets: Vec<String> = area.triggers.iter().map(|t| t.reverb.clone()).collect();
        let area_preset = state.area_preset.clone();
        order = state
            .stack
            .leave(
                i as u32,
                true,
                |id| presets.get(id as usize).cloned(),
                Some(&area_preset),
            )
            .or(order);
    }
    state.inside = now;
    if let Some(o) = order {
        info!("reverb: the listener's preset {:?}", o.preset);
        state.groups.set_reverb(&o.preset, o.time);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(at: f32, half: f32) -> Vec<Vec2> {
        vec![
            Vec2::new(at - half, -half),
            Vec2::new(at + half, -half),
            Vec2::new(at + half, half),
            Vec2::new(at - half, half),
        ]
    }

    #[test]
    fn a_point_takes_the_smallest_reverb_region_that_holds_it_else_the_areas() {
        let (big, small, music) = (square(0.0, 10.0), square(0.0, 2.0), square(0.0, 1.0));
        let triggers = || {
            [
                (3, big.as_slice(), "hall"),
                (4, small.as_slice(), "closet"),
                // A music region has no preset to give, however small.
                (5, music.as_slice(), "music"),
            ]
        };
        assert_eq!(reverb_preset_at("own", triggers(), Vec2::ZERO), "closet");
        assert_eq!(reverb_preset_at("own", triggers(), Vec2::new(5.0, 0.0)), "hall");
        assert_eq!(reverb_preset_at("own", triggers(), Vec2::new(50.0, 0.0)), "own");
    }

    /// A script's `ActivateSoundByTag` (0x007C2190) is what a save of the area keeps (the writer 0x007C2970 writes Active
    /// as it stands), for the area's own objects and a sounds region's apart, and for no other area.
    #[test]
    fn a_save_keeps_the_active_flag_a_script_left() {
        let object = |tag: &str, trigger: Option<usize>| Object {
            sound: AreaSound {
                tag: tag.into(),
                active: true,
                ..Default::default()
            },
            event: None,
            region: None,
            pannable: Pannable::default(),
            heard: Vec3::ZERO,
            reverb: String::new(),
            runs: Vec::new(),
            trigger,
            started: false,
        };
        let mut ambience = Ambience {
            objects: vec![object("amb", None), object("in_region", Some(3))],
            clock: 0.0,
            area: "tst100ar_audio".into(),
        };
        assert_eq!(ambience.set_active("AMB", false), 1);
        assert_eq!(ambience.set_active("in_region", false), 1);
        let (own, regions) = ambience.saved("TST100AR_AUDIO").expect("the area's");
        assert!(!own[0].active);
        assert_eq!((regions[0].0, regions[0].1[0].active), (3, false));
        assert!(ambience.saved("another_area").is_none());
    }
}
