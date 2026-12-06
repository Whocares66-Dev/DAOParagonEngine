//! The sounds creatures make as their clips play (#30): footsteps by the ground's surface, foley,
//! swishes, weapon hits, body falls, the sheathing and drawing of weapons, and the clips' own
//! `Playsound` events. All of it is the creature's animation-event sound player of the exe
//! (`0x006B6290`, DAOLib dev/AUDIO.md "Q8. Animation events", lib-agent-2's reading), which runs on
//! every event a clip raises and turns it into FMOD event paths through the `sound_*` tables.
//!
//! The clips' events ride the clips: [`add_events`] puts a clip's sound events (its `.evt`) into
//! the Bevy clip, which raises them as it plays at whatever rate, looped or not, and [`ClipSound`]
//! carries each to the one system here.
//!
//! The walk/run parameter is ramped by the creature's movement state (`UpdateMovementSoundState` 0x006AD8F0, read from the
//! creature's controller: [`paragon_core::ai::movement::movement_controller::MovementController::sound_state`]), not from its speed.
//! That function's rules (the gait, the vegetation's rustle, the reverb's countdown) are core's
//! ([`paragon_core::audio::movement_sound_state`]), run in each creature's turn of the client pass ([`movement_sound_turns`]);
//! the rustles and the presets they tell are played here ([`play_vegetation`], [`update_sound_emitters`]).
//!
//! Each sound plays on one of the creature's two emitters, the body's or the main-hand weapon's, which
//! `UpdateSoundEmitters` (0x006AA4D0, [`update_sound_emitters`]) places every update and gives the reverb preset of their
//! place; the hit of an ability cast (`|PlayHit`) takes the creature's attack target.

use crate::audio::mixer::{Listener, Mixer, Spatial, VoiceId, VoiceSpec, to_game};
use crate::audio::soundbank::parts;
use crate::creature::clipset::ClipSet;
use crate::scripting::install_data::InstallData;
use crate::scripting::objects::Drawing;
use crate::scripting::{Draws, rules};
use crate::vector::{ToCore, ToGlam};
use crate::world::level::Install;
use bevy::animation::graph::{AnimationGraph, AnimationNodeType};
use bevy::camera::primitives::Aabb;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use daolib_sys::Index;
use paragon_core::audio::clip_sounds::clip_name;
use paragon_core::audio::clip_sounds::release_clip_attachments;
use paragon_core::audio::event::{self as sound_event, MODE_3D, MODE_CUSTOM_ROLLOFF, MODE_HEAD_RELATIVE};
use paragon_core::audio::materials::{self as sound_tables, Materials, set_sound_materials};
use paragon_core::audio::movement_sound_state::{EmitterReverb, MovementSoundHost, VegetationSound};
use paragon_core::audio::movement_sounds::FOLEY_GAP_MS;
use paragon_core::audio::movement_sounds::STEP_GAP_MS;
use paragon_core::audio::movement_sounds::gap_passed;
use paragon_core::audio::voice;
use paragon_data::tables::Tables;
use std::sync::Arc;

/// The animation event ids that make a sound (events.gda; AUDIO.md 8.2).
const SOUND_IDS: [u32; 14] = [1, 3, 4, 5, 6, 7, 9, 10, 14, 17, 18, 19, 20, 28];

/// A sound event of a clip, reached.
#[derive(Message, Clone, Debug)]
pub struct ClipSound {
    pub entity: Entity,
    /// The name of the clip that raised it (the event's +0x18, `PlayAnimationEventSound` 0x006B6290): what the sounds it
    /// keeps are filed under (`KeepClipEventHandle` 0x00A60260).
    pub clip: Arc<str>,
    pub id: u32,
    pub text: String,
    pub weight: f32,
}

/// The names of the clips `add_events` made, by asset, written where a clip is put into the assets
/// (`creature::anim::figure_clip`, and the area's drawing as it reserves a clip's handle): a clip let go is
/// named by its node's clip (the name `SetWeight` 0x00A605E0 gives `ReleaseClipAttachments` 0x00A603C0).
/// Each with the game clip's length in seconds, which `ReleaseClipAttachments` reads (`GetNodeLengthByName` 0x00A5EE50).
#[derive(Resource, Default)]
pub struct ClipNames(std::collections::HashMap<AssetId<AnimationClip>, (Arc<str>, f32)>);

impl ClipNames {
    /// Records the name of the clip `handle` holds, made by [`add_events`] for `file`, and the clip's `length` in seconds.
    pub fn insert(&mut self, handle: &Handle<AnimationClip>, file: &str, length: f32) {
        self.0.insert(handle.id(), (clip_name(file), length));
    }

    fn of(&self, id: AssetId<AnimationClip>) -> Option<(Arc<str>, f32)> {
        self.0.get(&id).cloned()
    }
}

/// The animation clip assets with the names of their clips, for a system that makes clips with [`add_events`], and the
/// area's figure clips made so far (`creature::anim::figure_clip`).
#[derive(bevy::ecs::system::SystemParam)]
pub struct NamedClips<'w> {
    pub assets: ResMut<'w, Assets<AnimationClip>>,
    pub names: ResMut<'w, ClipNames>,
    pub cache: ResMut<'w, crate::creature::anim::ClipCache>,
}

/// A projectile's sounds, a ranged attack's arrow or an ability's bolt (CProjectile, DAOLib dev/EFFECTS.md "prj_base"):
/// its row's `SoundFlying` loops from the launch, following it, and stops at the arrival (`CProjectile::Arrive`
/// 0x007E90B0), where the object it ended on plays the impact of the row's `SoundMatType` (its slot +0xD8:
/// `paragon_core::game::effects::projectiles::arrive`).
#[derive(Message, Clone, Debug)]
pub struct ProjectileSound {
    pub shooter: u32,
    pub target: u32,
    /// The prj_base row.
    pub row: i32,
    pub phase: ProjectilePhase,
}

#[derive(Clone, Debug)]
pub enum ProjectilePhase {
    /// Launched from `from` toward `to` (the game's space), arriving after `seconds`.
    Launched { from: Vec3, to: Vec3, seconds: f32 },
    /// Its flight is over (`CProjectile::Arrive` 0x007E90B0). `ended` is the object it ended on (its +0x4C0: its target,
    /// or the object that stopped it) and the projectile's place, in the game's space, where that object's impact plays;
    /// none for a miss's flight or a wall.
    Arrived { ended: Option<(u32, Vec3)> },
    /// Stopped by a wall at `at` (the arrow's sweep, 0x007E8C10, at its static hit 0x007E8CCE), whose surface is a row of
    /// `sound_geometry_mat_types`: the sweep plays the surface's impact there and then (0x007E67F0, see [`wall_impact`]).
    Wall { at: Vec3, surface: i32 },
}

/// A clip's events (`<stem>.evt`), in the file's order; none where it has no such file.
fn clip_events(install: &Index, file: &str) -> Vec<daolib_sys::ClipEvent> {
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    install
        .read(&format!("{stem}.evt"))
        .ok()
        .and_then(|b| daolib_sys::clip_events(&b).ok())
        .unwrap_or_default()
}

/// A clip's sound events, for a player that sets the clip's time itself: a cutscene's, which drives its clips by
/// `set_seek_time` with no speed, so that Bevy's events, which fire only as the player advances a clip, never come.
/// `EC::Cutscene::Actor::SetAnimationTime` (0x007CE1B0) seeks the node with its events fired (the player's +0x11B), and
/// the seek (`ModelAnimationTree::Seek` 0x00813B00, replaced in the ledger by Bevy's `seek_to`) sweeps the events between
/// the node's previous time and its new one as Bevy's forward sweep does: [`ClipSounds::crossed`].
pub struct ClipSounds {
    /// The clip's name, what the sounds it keeps are filed under ([`ClipSound::clip`]).
    pub name: Arc<str>,
    /// Its sound events by time, earliest first.
    events: Vec<daolib_sys::ClipEvent>,
}

impl ClipSounds {
    /// The sound events of `file`'s `.evt`.
    pub fn read(install: &Index, file: &str) -> Self {
        Self::new(clip_name(file), clip_events(install, file))
    }

    /// The sound events among `events`, in the order of their times.
    pub(crate) fn new(name: Arc<str>, events: Vec<daolib_sys::ClipEvent>) -> Self {
        let mut events: Vec<_> = events.into_iter().filter(|e| SOUND_IDS.contains(&e.id)).collect();
        events.sort_by(|a, b| a.time.total_cmp(&b.time));
        Self { name, events }
    }

    /// The events the clip's time passed going from `from` to `to`, both within the clip (`from <= time < to`, as Bevy's
    /// forward sweep takes them); a time that went back has wrapped past the clip's end, and takes those from `from` on
    /// and those before `to` (Bevy's looping sweep).
    pub fn crossed(&self, from: f32, to: f32) -> impl Iterator<Item = &daolib_sys::ClipEvent> {
        let at = |t: f32| self.events.partition_point(|e| (e.time as f32) < t);
        let (first, second) = if to >= from {
            (at(from)..at(to), 0..0)
        } else {
            (at(from)..self.events.len(), 0..at(to))
        };
        self.events[first].iter().chain(&self.events[second])
    }

    /// The message of `event` raised on `entity`'s clip at `weight`.
    pub fn sound(&self, entity: Entity, event: &daolib_sys::ClipEvent, weight: f32) -> ClipSound {
        ClipSound {
            entity,
            clip: self.name.clone(),
            id: event.id,
            text: event.text.clone(),
            weight,
        }
    }
}

/// A clip's events (`<stem>.evt`) put into the Bevy clip: every mark for the game's hand-out (creature/clip_events.rs),
/// and the sound events for their sounds. A sound is a mark like any other, raised only while its clip has weight (core's
/// [`marks_raised`](paragon_core::animation::clip_set::marks_raised): `Entry::FireEvents` 0x00811D10 gives `SweepEvents`
/// `currentWeight > 0`); `PlayAnimationEventSound` (0x006B6290) itself tests no weight.
pub fn add_events(install: &Index, file: &str, clip: &mut AnimationClip) {
    let clip_name = clip_name(file);
    let events = clip_events(install, file);
    crate::creature::clip_events::add_events(file, &events, clip);
    for e in events.into_iter().filter(|e| SOUND_IDS.contains(&e.id)) {
        let (id, text) = (e.id, e.text);
        let clip_name = clip_name.clone();
        clip.add_event_fn(e.time as f32, move |commands, entity, _time, weight| {
            if !paragon_core::animation::clip_set::marks_raised(weight) {
                return;
            }
            commands.write_message(ClipSound {
                entity,
                clip: clip_name.clone(),
                id,
                text: text.clone(),
                weight,
            });
        });
    }
}

/// The ground's sound byte under the creatures (set by the level; the game's coordinates).
fn surface_byte(grid: Option<&paragon_core::ai::pathfinding::grid::WalkGrid>, at: Vec3) -> u8 {
    grid.map_or(0, |g| g.sound_byte(at.truncate().core()))
}

/// A creature's sound materials (`CCCreature::SetSoundMaterials` 0x006A0910, core's `set_sound_materials`); none for no
/// such object and for an object that is no creature.
fn materials(data: &InstallData, world: &paragon_core::world::World, id: u32) -> Option<Materials> {
    world
        .creature(id)
        .zip(world.model_state(id))
        .and_then(|(c, m)| set_sound_materials(data, c, m))
}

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
    start_event(mixer, listener, path, at, attenuated, false, false, values, what);
}

/// [`play_event`] for an event that is kept: its looping parts loop (an effect's duration sound)
/// until the caller stops the voices returned. `cutscene_scale` is `SoundEventInstance::Start`'s second argument (0x005BAC80):
/// asked, a sound started in a conversation or a cutscene has its custom rolloff widened and its `cutscene` parameter at 1
/// ([`paragon_core::audio::sound_manager::cutscene_start`]).
pub fn start_event(
    mixer: &mut Mixer,
    listener: &Listener,
    path: &str,
    at: Vec3,
    attenuated: bool,
    keep: bool,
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
    if mixer.refuses_ambient_vo(&event) {
        debug!(
            "sound: {what} {path} refused, {} ambient voices playing",
            mixer.ambient_vo
        );
        return Vec::new();
    }
    // FMOD_MODE: 0x10 is 3-D (else the event is heard as it is); 0x04000000 rolls it off along the
    // event's own curve out to its farthest distance, any other kind (log, linear) by the usual law
    // from the nearest, which fades but does not end (DAOLib dev/AUDIO.md, "VO is 3-D at its speaker").
    let mode = event.event().mode;
    let attenuated = attenuated && mode & MODE_3D != 0;
    let custom_rolloff = mode & MODE_CUSTOM_ROLLOFF != 0;
    let max = sound_event::max_distance(mode, event.event().max_distance);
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
    let distance = if listener.placed { at.distance(listener.at) } else { 0.0 };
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
    let mut values = values.to_vec();
    values.push(("(distance)", distance));
    if block.is_some_and(|b| b.cutscene_parameter) {
        values.push(("cutscene", 1.0));
    }
    let mut started = Vec::new();
    for part in parts(&event, &values) {
        let Some(i) = part.pick(None) else { continue };
        let (wave, _, file) = &part.entries[i];
        let mut spec = VoiceSpec::new(format!("{what} {path} [{file}]"), wave.clone(), part.gain);
        spec.pitch = part.pitch;
        spec.category = event.event().category.to_ascii_lowercase();
        // The event's path as its content loaded it, which its reverb send is judged by (`ApplyReverbInstance` 0x005C1B40:
        // `audio_cat` and the parent group); its preset is the one its emitter gives it later (`update_sound_emitters`), none
        // at its start.
        spec.reverb_path = event.loaded().to_owned();
        // The fade-out property is in ms (`LoadEvent` 0x005C3390 raises it to at least 34).
        spec.fade_out = sound_event::fade_out_seconds(event.event().fade_out_ms);
        spec.looping = keep && part.repeat == paragon_core::audio::event::Repeat::Loop;
        spec.spatial = attenuated.then(|| Spatial {
            at,
            min: event.event().min_distance.max(1.0),
            max,
            envelope: part.distance_envelope().cloned(),
            occludable: paragon_core::audio::occlusion::occludable_category(&spec.category),
            scale,
            custom_rolloff,
            relative: mode & MODE_HEAD_RELATIVE != 0,
        });
        started.push(mixer.play(spec));
    }
    mixer.on_start(&started, &event);
    started
}

/// A line's voice as `PlayVO` plays it (0x00A5DA60): the voice event `path` (`<bank>/VO/<strref>_m`) as `Resolve` (0x005BA530)
/// finds it, the line's own event or, for most lines, the template of its project that lists it (`SoundBank::event`), through
/// the mixer, at `at` when the event is 3-D (VOconversation, VOambient and VOambient_ss: mode 0x04080010; VOnarration,
/// 0x00180008, is 2-D), with the event's own volume, category, fade-out and rolloff. The start passes no cutscene scale
/// (0x00A5DCFB: 0), and nothing refuses a voice for its distance: the line is timed by its clip. None where there is no
/// such event, the line is an ambient voice of its own event beyond the limit (0x005BA66C), or the mixer is off.
pub fn start_voice(mixer: &mut Mixer, listener: &Listener, path: &str, at: Vec3, reverb: &str) -> Option<Vec<VoiceId>> {
    if mixer.off {
        return None;
    }
    let event = mixer.bank.event(path)?;
    if mixer.refuses_ambient_vo(&event) {
        debug!(
            "sound: voice {path} refused, {} ambient voices playing",
            mixer.ambient_vo
        );
        return None;
    }
    let mode = event.event().mode;
    let custom_rolloff = mode & MODE_CUSTOM_ROLLOFF != 0;
    let spatial = mode & MODE_3D != 0;
    let distance = if listener.placed { at.distance(listener.at) } else { 0.0 };
    let mut started = Vec::new();
    for part in parts(&event, &[("(distance)", distance)]) {
        let Some(i) = part.pick(None) else { continue };
        let (wave, _, file) = &part.entries[i];
        let mut spec = VoiceSpec::new(format!("voice {path} [{file}]"), wave.clone(), part.gain);
        spec.pitch = part.pitch;
        spec.category = event.event().category.to_ascii_lowercase();
        spec.reverb_path = event.loaded().to_owned();
        spec.reverb_preset = reverb.to_owned();
        // The fade-out property is in ms (`LoadEvent` 0x005C3390 raises it to at least 34).
        spec.fade_out = sound_event::fade_out_seconds(event.event().fade_out_ms);
        spec.spatial = spatial.then(|| Spatial {
            at,
            min: event.event().min_distance.max(1.0),
            max: sound_event::max_distance(mode, event.event().max_distance),
            envelope: part.distance_envelope().cloned(),
            occludable: paragon_core::audio::occlusion::occludable_category(&spec.category),
            scale: 1.0,
            custom_rolloff,
            relative: mode & MODE_HEAD_RELATIVE != 0,
        });
        started.push(mixer.play(spec));
    }
    // The line's own `#duck:` orders (`bhm100_jowan/VO/36451_m`'s `#duck:music,500,0,2000,-6`) duck while it sounds.
    mixer.on_start(&started, &event);
    (!started.is_empty()).then_some(started)
}

/// Each creature's state for its sounds.
#[derive(Default)]
struct Voice {
    /// The last step of each foot (right, left) and the last foley that played, in the wall clock's milliseconds.
    last_foot: [u32; 2],
    last_foley: u32,
    /// The sound instances the footsteps and the foley keep, a slot each (CCCreature +0x948 and +0x94C the left and right
    /// foot, +0x95C and +0x960 the foley's two, 0x006B6290): a sound started in a slot stops the one that was in it
    /// (`PlayMovementSoundInstance` 0x006AA940, `SoundEventInstance::Stop`). The four instances are the body emitter's,
    /// attached to it as the creature is made (`InitMembers` 0x006B4070, `SoundEmitter::AttachInstance` 0x005B9520 on +0x870).
    feet: [Vec<VoiceId>; 2],
    foley: [Vec<VoiceId>; 2],
    /// Which foley slot the next sound takes (+0x968, flipped after each one that played).
    foley_flip: bool,
    /// The sounds kept by the clip that raised them, by its name, released with it (`AnimBase::KeepClipEventHandle` 0x00A60260).
    attached: Vec<(Arc<str>, VoiceId)>,
    /// The sounds `PlayOnEmitter` (0x005BC940) started on the creature's two emitters, the body's (CCCreature +0x870) and the
    /// weapon's (+0x8D0): every clip sound but the footsteps and the foley, which play in the slots above
    /// (`PlayAnimationEventSound` 0x006B6290: ids 14 and 17 go to `PlayMovementSoundInstance` 0x006AA940; ids 1, 3 to 7, 9,
    /// 10 and 19 to the weapon's emitter, the rest to the body's). A spider's step is a new instance the body's holds
    /// (0x006B6584). [`Voice::held_by_body`] is all the body's emitter holds.
    body: Vec<VoiceId>,
    weapon: Vec<VoiceId>,
    /// Where the two emitters are (+0x8A0 and +0x900), none before the first update has placed them.
    places: Option<(Vec3, Vec3)>,
    /// The reverb preset name the body's emitter holds (its first member, which `SoundEmitter::SetReverbPresetName`
    /// 0x005B76B0 writes at 0x005B7704 after handing it to the instances): empty until `update_sound_emitters` gives one.
    body_reverb_preset: String,
    /// The place its last position change was heard at ([`movement_sound_turns`]), none before its first turn.
    heard_at: Option<paragon_core::math::Vec3>,
}

impl Voice {
    /// Every sound the body's emitter holds: the movement slots' (attached at `InitMembers` 0x006B4070) and those
    /// `PlayOnEmitter` started on it.
    fn held_by_body(&self) -> impl Iterator<Item = VoiceId> + '_ {
        self.feet.iter().chain(&self.foley).flatten().chain(&self.body).copied()
    }

    /// `SoundEmitter::SetReverbPresetName` (0x005B76B0) on both the creature's emitters, the body's (CALL 0x006AA787 on +0x870)
    /// and the weapon's (CALL 0x006AA796 on +0x8D0): every sound each holds now is given the name
    /// (`SoundEventInstance::SetReverbPresetName` 0x005B69A0, CALL 0x005B76F5), and the body's keeps it (0x005B7704), whether
    /// or not it holds any. The weapon's kept name is not held: nothing reads it.
    pub(crate) fn set_reverb_preset_name(&mut self, mixer: &mut Mixer, name: &str) {
        for v in self.held_by_body().chain(self.weapon.iter().copied()) {
            mixer.set_reverb_preset_name(v, name);
        }
        name.clone_into(&mut self.body_reverb_preset);
    }

    /// `SoundManager::UnregisterInstance` (0x005B7AC0, from `~SoundEventInstance` 0x005BA350): an instance that has ended
    /// leaves the list of every emitter that holds it (`VectorRemoveValue` 0x004E9640 on +0x20, CALL 0x005B7B9D). Every copy
    /// goes, and the others stay in their order. Its leaving the manager's own list (+0xA8, CALL 0x005B7AD6) is the voice
    /// leaving the [`Mixer`] ([`Mixer::alive`]). The movement slots' instances are replaced where they are kept, and one
    /// that has ended is no longer in the mixer, so nothing reaches it.
    pub(crate) fn unregister_ended(&mut self, mixer: &Mixer) {
        self.body.retain(|&v| mixer.alive(v));
        self.weapon.retain(|&v| mixer.alive(v));
    }
}

#[derive(Resource, Default)]
pub(crate) struct Voices(HashMap<Entity, Voice>);

impl Voices {
    /// The reverb preset name a creature's body emitter holds (CCCreature +0x870), which a sound-set line's voice is given
    /// (`CCCreature::PlaySoundSetVoice` 0x0069FE50, pushed at 0x0069FF3F): empty for a creature whose emitter has none.
    pub(crate) fn body_reverb_preset(&self, creature: Entity) -> &str {
        self.0.get(&creature).map_or("", |v| v.body_reverb_preset.as_str())
    }
}

/// `CCCreature::StopAllSounds` (0x0069E590): the creature's emitters stop every sound they hold (`SoundEmitter::StopAllInstances`
/// 0x005B95C0: `SoundEventInstance::Stop(instance, 0)` on each, the event's own fade-out), the movement slots' with the body's.
#[derive(Message, Clone, Copy, Debug)]
pub struct StopAllSounds(pub Entity);

/// The messages of [`StopAllSounds`]: the two emitters' calls (0x0069E599, the tail jump 0x0069E5A5) are one list here.
pub(crate) fn stop_all_sounds(
    mut stops: MessageReader<StopAllSounds>,
    mut mixer: ResMut<Mixer>,
    mut voices: ResMut<Voices>,
) {
    for StopAllSounds(entity) in stops.read() {
        if let Some(voice) = voices.0.get_mut(entity) {
            for id in voice.held_by_body().chain(voice.weapon.iter().copied()) {
                mixer.stop_event(id);
            }
            voice.body.clear();
            voice.weapon.clear();
        }
    }
}

/// The fade of a sound stopped by its clip (`StopEvent` 0x005BE650: event property 0x25, the fade-out, set to 400 ms before
/// `Event::stop`; `sound_settings` row 6).
pub(crate) const CLIP_RELEASE_FADE: f32 = 0.4;

pub struct CreatureSoundPlugin;

impl Plugin for CreatureSoundPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Voices>()
            .init_resource::<ClipNames>()
            .init_resource::<crate::creature::anim::ClipCache>()
            .add_systems(Update, cache_model_centres)
            .init_resource::<Flights>()
            .add_message::<ProjectileSound>()
            .add_message::<StopAllSounds>()
            // The movement sounds' part of each creature's client update (`UpdateMovementSoundState` 0x006AD8F0, CALL at
            // 0x006BD53A in `AIUpdate` 0x006BD4D0), past its throttle, with the movement's position change after it: in
            // the client pass, after the gate and the movement with its root motion, before the look-at.
            .add_systems(
                crate::scripting::world_pass::ClientPass,
                movement_sound_turns
                    .after(crate::creature::update_gate::UpdateGateSet)
                    .after(crate::creature::root_motion::RootMotionSet)
                    .before(crate::creature::lookat::update_look_at),
            )
            .add_systems(
                Update,
                (
                    play_vegetation,
                    emitter_rules.pipe(update_sound_emitters),
                    release_clip_sounds,
                    clip_rules.pipe(clip_sounds),
                    // A cut's bind stops them in the frame it binds (`bound_to_cut`, after the cutscene mode's enter).
                    stop_all_sounds.after(crate::scripting::performer::combat_moves::bound_to_cut),
                )
                    .chain()
                    // What the creatures' updates of the world pass asked of their emitters, in the frame they asked.
                    .after(crate::frame::WorldPassSet)
                    .before(crate::frame::ModeUpdateSet),
            )
            // In the frame the scripts launch or land a projectile (carry_out).
            .add_systems(
                Update,
                projectile_rules
                    .pipe(projectile_sounds)
                    .after(crate::scripting::world_pass::world_frame),
            );
    }
}

/// `Audio::ShouldPlayMovementSound` (0x007C4A80) for a creature: its size, the level its model is drawn at
/// (`GetModelLodLevel` 0x00695DE0) and the game's mode.
fn movement_sound_allowed(w: &paragon_core::world::World, id: u32, m: &Materials) -> bool {
    paragon_core::game::creature_update::should_play_movement_sound(
        &m.size,
        w.get_model_lod_level(id),
        w.game_mode_controller().mode(),
    )
}

/// The centre of a model's bounding box in its owner's own space, kept the first time the model's boxes are known: the exe's
/// box is the model's cached static one (`Object::GetWorldBoundingBoxCorners` 0x00543010 reads the box fields it holds), so a
/// node an animation moves later does not move it.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct ModelCentre(Vec3);

/// Keeps each animated model's [`ModelCentre`] once its meshes have boxes (the first frames after it is drawn, before a clip
/// can have moved a node far: a placeable's sound is a clip's event).
fn cache_model_centres(
    mut commands: Commands,
    roots: Query<(Entity, &GlobalTransform), (Drawing, With<AnimationPlayer>, Without<ModelCentre>)>,
    children: Query<&Children>,
    boxes: Query<(&GlobalTransform, &Aabb)>,
) {
    for (entity, root) in &roots {
        let places = children
            .iter_descendants(entity)
            .filter_map(|e| boxes.get(e).ok())
            .map(|(gt, aabb)| (*gt, *aabb));
        // `CCPlaceable::OnAnimationEvent` asks the model for its box corners at 0x0074C609 (slot 0xB0, 0x00543010).
        let centre = model_centre(root, places); // 0x0074C609
        if let Some(centre) = centre {
            commands
                .entity(entity)
                .insert(ModelCentre(root.affine().inverse().transform_point3(centre)));
        }
    }
}

/// Where a placeable's sound is played: the centre of its model's bounding box, in the placeable's own space (the model's boxes
/// joined) taken through the placeable's transform. `CCPlaceable::OnAnimationEvent` (0x0074C360) takes two of the corners
/// `Object::GetWorldBoundingBoxCorners` (0x00543010) gives, the first and the seventh, which are opposite corners of the box, and
/// puts the sound at half of the way from the one to the other (`ScaledXYZ` by 0.5, the `s = 0.5` of 0x0074C360). None where the
/// model has no box, as the exe plays at the object's own position (+0x120) then.
fn model_centre(root: &GlobalTransform, boxes: impl IntoIterator<Item = (GlobalTransform, Aabb)>) -> Option<Vec3> {
    let into_root = root.affine().inverse();
    let (mut least, mut most) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
    let mut any = false;
    for (gt, aabb) in boxes {
        let (centre, half) = (Vec3::from(aabb.center), Vec3::from(aabb.half_extents));
        for x in [-1.0, 1.0] {
            for y in [-1.0, 1.0] {
                for z in [-1.0, 1.0] {
                    let corner = into_root.transform_point3(gt.transform_point(centre + half * Vec3::new(x, y, z)));
                    least = least.min(corner);
                    most = most.max(corner);
                    any = true;
                }
            }
        }
    }
    // 0x0074C360: the half way (`ScaledXYZ` by `s = 0.5`) from the one corner to the other.
    any.then(|| root.transform_point((least + most) * 0.5))
}

/// The game's position of an entity, metres.
fn game_at(g: &GlobalTransform) -> Vec3 {
    to_game(g.translation())
}

/// What the movement sounds' turns read of the app: each drawing's place as it stands (its transforms brought up to date,
/// [`crate::transforms::world_transform`]: the client pass runs before the frame's propagation) and its walker.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct TurnFrame<'w, 's> {
    transforms: bevy::transform::helper::TransformHelper<'w, 's>,
    walkers: Query<'w, 's, &'static crate::world::level::hero::Walker>,
}

/// The movement sounds' part of each creature's client update, in the client pass's order (the gate's, its
/// [`crate::creature::update_gate::ClientAiMaster`] turns), each creature's whole before the next's (#577):
/// `UpdateMovementSoundState` (0x006AD8F0, core's [`paragon_core::audio::movement_sound_state::update_movement_sound_state`]:
/// `UpdateSoundEmitters`' rustle in a conversation or a cut and its reverb countdown, then the gait), then, where its place
/// changed since its last turn, the position change's rustle (`OnPositionChanged` 0x006B5EF0, core's
/// [`paragon_core::audio::movement_sound_state::position_changed`]). So the CRT stream's draws of the creatures' movement
/// sounds come in the exe's order, inside the rules' frame.
///
/// What the host gives core: the creature's place is its drawing's, which is its model's and its object's alike here, so
/// the animation's place (`AnimBase::GetPosition`) is the same; its mover's state byte is its walker's (0 with none).
///
/// Differences of timing, each a host's: the exe's `UpdateMovementSoundState` runs before the creature's movement (0x006BD53A
/// against slot 0x110 at 0x006BD55A) and reads its place before the step, which this turn, after the movement, reads after
/// it; and the exe rustles inside every call that changes the place, where a place changed outside the movement (a
/// script's jump in the world update) is heard here at the creature's next turn.
pub(crate) fn movement_sound_turns(world: &mut World, frame: &mut bevy::ecs::system::SystemState<TurnFrame>) {
    let _phase = daolib_sys::profile::phase("sys creature_sound::movement_sound_turns");
    let turns = world
        .get_resource_mut::<crate::creature::update_gate::ClientAiMaster>()
        .map(|mut client| std::mem::take(&mut client.turns))
        .unwrap_or_default();
    if !rules::has_rules(world) {
        return;
    }
    let Some(install) = world.get_resource::<Install>().map(|i| i.0.clone()) else {
        return;
    };
    let hosts: Vec<(Entity, u32, f32, MovementSoundHost)> = {
        let Ok(f) = frame.get(world) else { return };
        turns
            .into_iter()
            .filter_map(|(entity, id, dt)| {
                let place = game_at(&crate::transforms::world_transform(&f.transforms, entity)?).core();
                let mover_state = f.walkers.get(entity).map_or(0, |w| w.sound_state());
                let host = MovementSoundHost {
                    place,
                    animation: Some(place),
                    mover_state,
                };
                Some((entity, id, dt, host))
            })
            .collect()
    };
    let data = InstallData::new(&install, None);
    for (entity, id, dt, host) in hosts {
        paragon_core::audio::movement_sound_state::update_movement_sound_state(
            rules::rules_mut(world),
            &data,
            id,
            dt,
            host,
        );
        let heard = world.get_resource_mut::<Voices>().map(|mut voices| {
            let voice = voices.0.entry(entity).or_default();
            voice.heard_at.replace(host.place)
        });
        if heard.is_some_and(|was| was != Some(host.place)) {
            paragon_core::audio::movement_sound_state::position_changed(rules::rules_mut(world), &data, id, host.place);
        }
    }
}

/// The vegetation's rustles the creatures' turns told (core's [`VegetationSound`], `PlayOneShot` 0x006A5644 in
/// `UpdateVegetationSound` 0x006A5510), each played once at its place, whoever the creature, in the order told; read every
/// frame, played only once the listener is placed.
fn play_vegetation(mut told: MessageReader<VegetationSound>, listener: Res<Listener>, mut mixer: ResMut<Mixer>) {
    for sound in told.read() {
        if listener.placed {
            play_event(
                &mut mixer,
                &listener,
                &sound.path,
                sound.at.glam(),
                true,
                &[],
                "vegetation",
            );
        }
    }
}

/// `CCCreature::UpdateSoundEmitters` (0x006AA4D0), each creature's update: its two emitters placed
/// ([`paragon_core::audio::emitters`]), the body's at the creature raised by half its height, the weapon's at its main hand's
/// model; and the reverb preset of the body's place given to every sound either holds where the creature's turn asked it
/// (core's [`EmitterReverb`], every 0.3 to 0.5 s for a creature in an area that is not the controlled one: the countdown,
/// its draw and the test are core's, [`movement_sound_turns`]).
///
/// A sound an emitter holds is moved with it: the emitter keeps its place and marks itself changed (+0x1D, 0x006AA65B and
/// 0x006AA6D4), and the sound manager's update hands a changed place to every instance it holds
/// (`SoundEmitter::FlushTransformToInstances` 0x005B7710, from `SoundManager::Update` 0x005BD880).
///
/// Each creature's height is read from the rules' world first ([`emitter_rules`]). The body's emitter is at the creature's
/// place as it stands this frame (+0x120, the object's own), its transforms brought up to date
/// ([`crate::transforms::world_transform`]: this runs in `Update`, before the frame's propagation); the main hand's model
/// is read as the graphics last placed it (`GetPlace` 0x0054F6F0). The preset asked is of the place core's turn gave
/// (the body's emitter as the turn found it). The asks are read every frame.
fn update_sound_emitters(
    In(heights): In<HashMap<Entity, f32>>,
    mut asked: MessageReader<EmitterReverb>,
    drawings: crate::scripting::objects::ObjectDrawings,
    shown: Res<crate::world::level::AreaToShow>,
    mut mixer: ResMut<Mixer>,
    mut voices: ResMut<Voices>,
    creatures: Query<Entity, (Drawing, With<GlobalTransform>)>,
    transforms: bevy::transform::helper::TransformHelper,
    weapons: crate::creature::figure::Figured<&crate::world::level::creature_spawn::Weapons>,
    models: Query<&GlobalTransform>,
) {
    use paragon_core::audio::emitters::{body_emitter_at, weapon_emitter_at};
    let _phase = daolib_sys::profile::phase("sys creature_sound::update_sound_emitters");
    voices.0.retain(|e, _| creatures.contains(*e));
    for entity in &creatures {
        let Some(g) = crate::transforms::world_transform(&transforms, entity) else {
            continue;
        };
        let Some(&height) = heights.get(&entity) else {
            continue;
        };
        let body = body_emitter_at(game_at(&g).core(), Some(height)).glam();
        // `AnimBaseWield::GetWeapon(3)` (0x006AA690): the model in the main hand's slot, where the figure wields.
        let main_hand = weapons
            .of(entity)
            .and_then(|held| {
                held.0
                    .iter()
                    .find(|h| h.slot == crate::world::level::creature_spawn::MAIN_HAND_SLOT)
            })
            .and_then(|h| models.get(h.holder).ok())
            .map(|m| game_at(m).core());
        let weapon = weapon_emitter_at(body.core(), main_hand).glam();
        let state = voices.0.entry(entity).or_default();
        state.places = Some((body, weapon));
        state.unregister_ended(&mixer);
        for v in state.held_by_body() {
            mixer.set_at(v, body);
        }
        for &v in &state.weapon {
            mixer.set_at(v, weapon);
        }
    }
    for ask in asked.read() {
        // `CCArea::GetReverbPresetAtPoint` (CALL 0x006AA776) at the body's place, then `SetReverbPresetName` on both emitters
        // (CALL 0x006AA787 on +0x870, CALL 0x006AA796 on +0x8D0).
        let (Some(area), Some(entity)) = (shown.0.as_ref(), drawings.entity(ask.creature)) else {
            continue;
        };
        let preset = crate::audio::ambience::reverb_preset_at(
            &area.reverb_preset,
            area.triggers
                .iter()
                .map(|t| (t.kind, t.outline.as_slice(), t.reverb.as_str())),
            ask.at.glam().truncate(),
        );
        // The body's emitter keeps the name, which a sound-set line's voice takes from it (0x0069FF3F).
        voices
            .0
            .entry(entity)
            .or_default()
            .set_reverb_preset_name(&mut mixer, preset);
    }
}

/// What [`update_sound_emitters`] reads of each creature of the rules' world, by its entity: its height (`GetHeight(0)`).
fn emitter_rules(world: &World, creatures: Query<(Entity, &Draws)>) -> HashMap<Entity, f32> {
    let (Some(install), true) = (world.get_resource::<Install>(), rules::has_rules(world)) else {
        return HashMap::default();
    };
    let w = rules::rules(world);
    let data = InstallData::new(&install.0, None);
    creatures
        .iter()
        .filter_map(|(entity, draws)| {
            let o = world
                .get::<paragon_core::world::state::object::Object>(draws.0)
                .filter(|o| o.kind == paragon_core::world::state::object::ObjectType::Creature)?;
            // `InitMembers` makes the appearance object with the creature (0x006B4114), so `GetHeight(0)` is always asked.
            let height = paragon_core::world::objects::get_height(w, &data, o.id, true); // 0x006AA61C
            Some((entity, height))
        })
        .collect()
}

/// The clip event a placeable's own sound is (events.gda 27, PlaceableSound: a door's ClosedToOpened).
const PLACEABLE_SOUND: u32 = 27;

/// A placeable's clip's sound events put into the Bevy clip: its PlaceableSound, whose text names a column of
/// placeable_types that its row gives the event of (CCPlaceable's handler 0x0074C360: `ClosedToOpened` is
/// `glo_fly_plc/da_doors/door_open/small_open`; DAOLib dev/AUDIO.md 8.8). Played at the placeable, attenuated: `ForScript_PlaySound`
/// (0x005BC7F0) gives the instance the position with `Set3DPosition`, and a 3-D event's rolloff is the event's own.
pub fn add_placeable_events(install: &Index, file: &str, clip: &mut AnimationClip) {
    let clip_name = clip_name(file);
    let events = clip_events(install, file);
    for e in events.into_iter().filter(|e| e.id == PLACEABLE_SOUND) {
        let text = e.text;
        let clip_name = clip_name.clone();
        clip.add_event_fn(e.time as f32, move |commands, entity, _time, weight| {
            if !paragon_core::animation::clip_set::marks_raised(weight) {
                return;
            }
            commands.write_message(ClipSound {
                entity,
                clip: clip_name.clone(),
                id: PLACEABLE_SOUND,
                text: text.clone(),
                weight,
            });
        });
    }
}

/// A clip let go lets go the sounds its events kept: each fades out over 0.4 s (`AnimBase::ReleaseClipAttachments`
/// 0x00A603C0, called from `SetWeight` 0x00A605E0 with weight 0 and from `StopClipGroup` 0x00A60740); a clip under 1 ms
/// drops them unstopped (core's `release_clip_attachments`).
fn release_clip_sounds(
    mut mixer: ResMut<Mixer>,
    mut voices: ResMut<Voices>,
    graphs: Res<Assets<AnimationGraph>>,
    names: Res<ClipNames>,
    mut sets: Query<(Entity, &mut ClipSet, &AnimationGraphHandle)>,
) {
    for (entity, mut set, graph) in &mut sets {
        let released = set.take_released();
        if released.is_empty() {
            continue;
        }
        let Some(voice) = voices.0.get_mut(&entity) else {
            continue;
        };
        let Some(graph) = graphs.get(&graph.0) else {
            continue;
        };
        for node in released {
            let named = graph.get(node).and_then(|n| match &n.node_type {
                AnimationNodeType::Clip(clip) => names.of(clip.id()),
                _ => None,
            });
            if let Some((name, length)) = named {
                for id in release_clip_attachments(&mut voice.attached, &name, length) {
                    mixer.fade_out(id, CLIP_RELEASE_FADE);
                }
            }
        }
    }
}

/// What [`clip_sounds`] reads of the rules' world for a clip's sound event of a creature: the placeable's own sound (event
/// 27), the creature's sound materials and whether its movement sounds play, whether it is the party's controlled one and
/// stealthed, its appearance, and an impact's or a hit's sound (events 1 and 7, none where the attacker is no object).
struct ClipRules {
    /// The creature's id, for the log.
    object: u32,
    placeable: Option<String>,
    materials: Option<Materials>,
    allowed: bool,
    party_controlled: bool,
    stealthed: bool,
    appearance: i32,
    /// The creature's walk/run parameter (+0x954), as its turn's `UpdateMovementSoundState` left it (core's
    /// `MovementSoundState`), 0 before its first.
    gait: f32,
    hit: Option<Option<String>>,
}

/// [`ClipRules`] for each sound event its clips raised, in the order raised: none for an entity that is no object.
fn clip_rules(world: &World, mut events: MessageReader<ClipSound>, creatures: Query<&Draws>) -> Vec<Option<ClipRules>> {
    let (Some(install), true) = (world.get_resource::<Install>(), rules::has_rules(world)) else {
        return events.read().map(|_| None).collect();
    };
    let w = rules::rules(world);
    let data = InstallData::new(&install.0, None);
    events
        .read()
        .map(|ev| {
            let id = creatures.get(ev.entity).ok()?.id(world)?;
            let placeable = (ev.id == PLACEABLE_SOUND)
                .then(|| {
                    w.model_state(id)
                        .and_then(|o| sound_tables::placeable_sound(&data, o.appearance, &ev.text))
                })
                .flatten();
            let materials = (ev.id != PLACEABLE_SOUND).then(|| materials(&data, w, id)).flatten();
            let allowed = materials.as_ref().is_some_and(|m| movement_sound_allowed(w, id, m));
            // `CCCreature::SwingIsMainHand` (0x0069E690), as `PlayAnimationEventSound` (0x006B6290) asks it of the event.
            let left = !paragon_core::game::combat::attack::swing::swing_is_main_hand(&ev.text);
            let hit = match (&materials, ev.id) {
                (Some(m), 1 | 7) => sound_tables::hit(&data, w, id, m, ev.id, &ev.text, left),
                _ => None,
            };
            Some(ClipRules {
                object: id,
                placeable,
                allowed,
                party_controlled: id == paragon_core::game::party::selection::controlled(w.party_state()),
                stealthed: w.creature(id).is_some_and(|o| o.concealment.stealth_mode != 0),
                appearance: w.model_state(id).map_or(0, |o| o.appearance),
                gait: w.movement_sound_state(id).map_or(0.0, |s| s.gait),
                hit,
                materials,
            })
        })
        .collect()
}

/// The creature's sounds for each sound event its clips raised (0x006B6290), with what [`clip_rules`] read of the rules'
/// world for each.
fn clip_sounds(
    In(read): In<Vec<Option<ClipRules>>>,
    mut events: MessageReader<ClipSound>,
    real: Res<Time<Real>>,
    install: Res<Install>,
    listener: Res<Listener>,
    mut mixer: ResMut<Mixer>,
    mut voices: ResMut<Voices>,
    creatures: Query<&GlobalTransform, With<Draws>>,
    names: Query<&Name>,
    centres: Query<&ModelCentre>,
) {
    let _phase = daolib_sys::profile::phase("sys creature_sound::clip_sounds");
    let now = real.elapsed().as_millis() as u32;
    let install = &install.0;
    let data = InstallData::new(install, None);
    // The layout's sound bytes, of the world's grid of the area shown.
    let grid = crate::movement::walk::current();
    for (ev, read) in events.read().zip(read) {
        if mixer.off {
            continue;
        }
        debug!(
            "sound: clip event {} {:?} of {:?} {:?} (weight {:.2})",
            ev.id,
            ev.text,
            ev.entity,
            names.get(ev.entity).ok(),
            ev.weight
        );
        let Ok(g) = creatures.get(ev.entity) else {
            continue;
        };
        let Some(read) = read else {
            continue;
        };
        if ev.id == PLACEABLE_SOUND {
            match read.placeable {
                Some(path) => {
                    // 0x0074C64C: the sound is at the centre of the model's bounds, else at the object's own place (+0x120).
                    let at = centres
                        .get(ev.entity)
                        .map_or_else(|_| game_at(g), |c| to_game(g.transform_point(c.0)));
                    // 0x0074C6A9: `ForScript_PlaySound(event, position, 0, 0)` (0x005BC7F0): no volume, pitch or parameter block, the
                    // 3-D position set (`Set3DPosition`), so the event's own rolloff applies: `attenuated` follows its 3-D mode.
                    play_event(&mut mixer, &listener, &path, at, true, &[], "placeable")
                }
                None => debug!("sound: placeable {} has no {:?}", read.object, ev.text),
            }
            continue;
        }
        let Some(m) = read.materials else { continue };
        // The footsteps and the foley, and the vegetation's rustle, are the movement sounds the gate refuses for a far model.
        if matches!(ev.id, 14 | 17) && !read.allowed {
            continue;
        }
        let ground = game_at(g);
        // A spider's foot downs each take a new instance on the body's emitter, not a foot's slot (0x006B6445).
        let new_step = ev.id == 14 && sound_tables::steps_take_new_instances(&m);
        // The footsteps and the foley play in the movement slots (`PlayMovementSoundInstance` 0x006AA940), whose `IsControlled`
        // (0x006A7D30) is the party's controlled creature.
        let movement = matches!(ev.id, 14 | 17) && !new_step;
        let party_controlled = read.party_controlled;
        // The parameter block the other sounds are started with by `PlayOnEmitter` (0x005BC940); a slot's start and a
        // spider's step pass the cutscene scale (0x006AAA39, 0x006B6596) and leave the occlusion to the slot's own rule.
        let emitter_start =
            (!matches!(ev.id, 14 | 17)).then(|| paragon_core::audio::emitters::emitter_start(ev.id, party_controlled));
        let cutscene_scale = emitter_start.is_none_or(|s| s.cutscene_scale);
        // `CCCreature::SwingIsMainHand` (0x0069E690), as `PlayAnimationEventSound` (0x006B6290) asks it of the event.
        let left = !paragon_core::game::combat::attack::swing::swing_is_main_hand(&ev.text);
        let surface = sound_tables::surface_of(surface_byte(grid.as_deref(), ground));
        let state = voices.0.entry(ev.entity).or_default();
        // The emitter the event's sound plays on, where `update_sound_emitters` last put it (an object that is no creature has
        // none: its own place).
        let on_weapon = paragon_core::audio::emitters::plays_on_weapon_emitter(ev.id);
        let (body, weapon) = state.places.unwrap_or((ground, ground));
        let at = if on_weapon { weapon } else { body };
        // The voices the last play started, for the sounds that are kept.
        let started = std::cell::RefCell::new(Vec::new());
        // Whether the last `play` had an event path to play: `PlayAnimationEventSound` (0x006B6290) calls
        // `PlayMovementSoundInstance` once per path `LookupSoundEventPaths` gives, so with none the slot is left alone.
        let tried = std::cell::Cell::new(false);
        // The sounds started through `PlayOnEmitter` (every id but 14 and 17, see `Voice::body`).
        let emitted = std::cell::RefCell::new(Vec::new());
        let stealthed = read.stealthed;
        // `sound_settings` row 0, through the manager's settings (audio/mixer.rs): none where the table lacks it.
        let stealth_db = mixer.settings.stealth_db.unwrap_or(0.0);
        let mut play = |path: Option<String>, values: &[(&str, f32)], what: &str| match path {
            Some(p) => {
                tried.set(true);
                // Every clip sound is 3-D at its emitter, whoever the creature is; for the controlled creature a movement
                // slot's instance (`PlayMovementSoundInstance` 0x006AA940, +0xBD) and a table's sound (the block's flag 8)
                // only have their occlusion test refused.
                let voices = start_event(&mut mixer, &listener, &p, at, true, false, cutscene_scale, values, what);
                let refused = if movement {
                    Some(party_controlled)
                } else {
                    emitter_start.map(|s| s.occlusion_refused)
                };
                if let Some(refused) = refused {
                    for &v in &voices {
                        mixer.set_movement_instance_occludable(v, refused);
                    }
                }
                // A stealthed creature's footsteps and foley are quieter (`SetStealthEnabled` 0x006A2400 sets the
                // four movement emitters' volume to `sound_settings` row 0). Its sounds are the ones those emitters play
                // (ids 14 and 17). A sound started after the change keeps the volume: the slot instances persist, and the content's gain
                // (+0x68) is written only by its constructor and `SetVolume` (0x005BF570), which `ApplyVolumeAndPitch` 0x005C3D10 applies.
                if stealthed && movement {
                    for &v in &voices {
                        mixer.add_decibels(v, stealth_db);
                    }
                }
                emitted.borrow_mut().extend(voices.iter().copied());
                *started.borrow_mut() = voices;
            }
            None => debug!(
                "sound: {what} of {} has no event (surface {surface}, {:?})",
                read.object, m
            ),
        };
        // A sound kept in a slot stops the one before it (always, as `PlayMovementSoundInstance` stops it first), and is attached to the clip that played it
        // (`PlayMovementSoundInstance` 0x006AA940, `KeepClipEventHandle` 0x00A60260; only ids 14 and 17 fill the handle).
        let mut to_stop = Vec::new();
        let mut keep = |slot: &mut Vec<VoiceId>, attached: &mut Vec<(Arc<str>, VoiceId)>| {
            let new = std::mem::take(&mut *started.borrow_mut());
            // `PlayMovementSoundInstance` is called only for a path (0x006B6612, 0x006B664F and 0x006B66AF of 0x006B6290).
            if !tried.replace(false) {
                return false;
            }
            paragon_core::audio::movement_sounds::play_movement_sound_slot(slot, attached, &ev.clip, new, &mut to_stop)
        };
        let weapon_action = |left: bool, column: &str| sound_tables::weapon_action(&data, &m, left, column);
        match ev.id {
            14 => {
                // `BuildFootDownSoundKey` (0x006AAAA0) builds no key for the controlled creature of appearance 12 while its
                // gait is up (0x006AAB15); the sound is not played. `IsControlled` (0x006A7D30) is the party's controlled
                // creature, not the hero.
                if !paragon_core::game::creature_update::build_foot_down_sound_key(
                    party_controlled,
                    read.appearance,
                    read.gait,
                ) {
                    continue;
                }
                let path = sound_tables::footstep(&data, &m, surface, &ev.text);
                let walk_run = read.gait;
                let parameters = paragon_core::audio::movement_sounds::movement_sound_parameters(walk_run);
                if new_step {
                    // The spider's step (0x006B64F2..0x006B65CF): the body's emitter holds it, nothing keeps it, no foot
                    // is stamped.
                    play(path, &parameters, "footstep");
                } else {
                    let foot = usize::from(left);
                    if !gap_passed(state.last_foot[foot], now, STEP_GAP_MS) {
                        continue;
                    }
                    started.borrow_mut().clear();
                    play(path, &parameters, "footstep");
                    // The foot down's sound plays in a movement slot (`PlayMovementSoundInstance` 0x006AA940, from
                    // `PlayAnimationEventSound` 0x006B6290), which no emitter holds.
                    emitted.borrow_mut().clear();
                    // The stamp is taken only when a sound started (`PlayMovementSoundInstance`'s answer, 0x006B6290).
                    if keep(&mut state.feet[foot], &mut state.attached) {
                        state.last_foot[foot] = now;
                    }
                }
            }
            17 => {
                if !gap_passed(state.last_foley, now, FOLEY_GAP_MS) || ev.text.trim().is_empty() {
                    continue;
                }
                let walk_run = read.gait;
                started.borrow_mut().clear();
                play(
                    sound_tables::foley(&data, &m, &ev.text),
                    &paragon_core::audio::movement_sounds::movement_sound_parameters(walk_run),
                    "foley",
                );
                // The foley takes a movement slot as well (0x006B6290 -> `PlayMovementSoundInstance`), not an emitter.
                emitted.borrow_mut().clear();
                // The two slots take it in turn, the turn passing when the sound played (0x006B6290).
                let slot = usize::from(state.foley_flip);
                if keep(&mut state.foley[slot], &mut state.attached) {
                    state.last_foley = now;
                    state.foley_flip = !state.foley_flip;
                }
            }
            18 => {
                let [fall, foley] = sound_tables::bodyfall(&data, &m, surface);
                play(fall, &[], "bodyfall");
                play(foley, &[], "bodyfall foley");
            }
            19 => play(weapon_action(left, "Swish"), &[], "swish"),
            9 => play(weapon_action(left, "LoadProjectile"), &[], "load"),
            10 => play(weapon_action(left, "Fire"), &[], "fire"),
            3 => play(weapon_action(false, "Sheath"), &[], "draw"),
            4 => play(weapon_action(true, "Sheath"), &[], "draw"),
            5 => play(weapon_action(false, "Unsheath"), &[], "sheathe"),
            6 => play(weapon_action(true, "Unsheath"), &[], "sheathe"),
            20 | 28 => play(
                Some(ev.text.trim().to_owned()).filter(|t| !t.is_empty()),
                &[],
                "clip sound",
            ),
            1 | 7 => {
                // An attack's impact (1) or a cast's hit (7 with `|PlayHit`): the weapon's material against what the
                // target is made of (AUDIO.md 8.6, core's `hit`).
                let Some(path) = read.hit else {
                    continue;
                };
                play(path, &[], "hit");
            }
            _ => {}
        }
        for old in to_stop {
            mixer.stop_event(old);
        }
        // `SoundEmitter::AttachInstance` (0x005B9520, from `PlayOnEmitter`): the instance joins the emitter's list.
        state.unregister_ended(&mixer);
        let held = if on_weapon { &mut state.weapon } else { &mut state.body };
        held.extend(emitted.into_inner());
    }
}

/// m2da_base's Projectiles, prj_base.
const PROJECTILES: i32 = 1006;

/// A projectile's flying sound under way.
struct InFlight {
    shooter: u32,
    target: u32,
    from: Vec3,
    to: Vec3,
    started: f32,
    seconds: f32,
    voices: Vec<VoiceId>,
}

#[derive(Resource, Default)]
struct Flights(Vec<InFlight>);

/// A flying sound left without its arrival (the shot cleared in flight) is stopped this long after it was due.
const FLIGHT_GRACE: f32 = 1.0;

/// The impact sound of each projectile's arrival on an object (`arrival_on`, read from the rules' world), in the order the
/// projectiles' sounds are asked; none for any other phase.
fn projectile_rules(world: &World, mut events: MessageReader<ProjectileSound>) -> Vec<Option<String>> {
    let (Some(install), true) = (world.get_resource::<Install>(), rules::has_rules(world)) else {
        return events.read().map(|_| None).collect();
    };
    let w = rules::rules(world);
    let data = InstallData::new(&install.0, None);
    events
        .read()
        .map(|ev| match ev.phase {
            ProjectilePhase::Arrived { ended: Some((on, _)) } => {
                paragon_core::game::effects::projectiles::arrival_on(&data, w, ev.row, on)
                    .and_then(|arrival| arrival.impact_sound)
            }
            _ => None,
        })
        .collect()
}

/// The projectiles' sounds (`ProjectileSound`): the flying loop started at the launch and moved along the flight each
/// frame, stopped at the arrival, and the impact on the target ([`projectile_rules`]).
fn projectile_sounds(
    In(impacts): In<Vec<Option<String>>>,
    mut events: MessageReader<ProjectileSound>,
    time: Res<Time>,
    install: Res<Install>,
    listener: Res<Listener>,
    mut mixer: ResMut<Mixer>,
    mut flights: ResMut<Flights>,
) {
    let now = time.elapsed_secs();
    let install = &install.0;
    let data = InstallData::new(install, None);
    let prj_text = |row: i32, column: &str| {
        install
            .worksheet_cell(PROJECTILES, row, column)
            .ok()
            .and_then(|c| c.text().map(|t| t.trim().to_owned()))
            .filter(|t| !t.is_empty())
    };
    for (ev, impact) in events.read().zip(impacts) {
        match ev.phase {
            ProjectilePhase::Launched { from, to, seconds } => {
                let voices = prj_text(ev.row, "SoundFlying").map_or_else(Vec::new, |path| {
                    start_event(&mut mixer, &listener, &path, from, true, true, false, &[], "projectile")
                });
                flights.0.push(InFlight {
                    shooter: ev.shooter,
                    target: ev.target,
                    from,
                    to,
                    started: now,
                    seconds,
                    voices,
                });
            }
            ProjectilePhase::Wall { at, surface } => {
                let material = install
                    .worksheet_cell(PROJECTILES, ev.row, "SoundMatType")
                    .ok()
                    .and_then(|c| c.number())
                    .map(|v| v as i32);
                match sound_tables::wall_impact(&data, material, surface) {
                    Some(p) => play_event(&mut mixer, &listener, &p, at, true, &[], "projectile on a wall"),
                    None => debug!("sound: projectile {} on surface {surface} has no impact event", ev.row),
                }
            }
            ProjectilePhase::Arrived { ended } => {
                // The flight sound stops (0x007E9155). A projectile stopped on its way, or a miss, has another target than
                // it was heard leaving for: then its shooter's oldest flight is its own.
                if let Some(i) = flights
                    .0
                    .iter()
                    .position(|f| f.shooter == ev.shooter && f.target == ev.target)
                    .or_else(|| flights.0.iter().position(|f| f.shooter == ev.shooter))
                {
                    for v in flights.0.remove(i).voices {
                        mixer.stop_event(v);
                    }
                }
                // The object it ended on plays its impact where the projectile is (0x007E9147).
                let Some((on, at)) = ended else { continue };
                match impact {
                    Some(p) => play_event(&mut mixer, &listener, &p, at, true, &[], "projectile hit"),
                    None => debug!("sound: projectile {} on {on} has no hit event", ev.row),
                }
            }
        }
    }
    flights.0.retain(|f| {
        let t = now - f.started;
        if t > f.seconds + FLIGHT_GRACE {
            for &v in &f.voices {
                mixer.stop_event(v);
            }
            return false;
        }
        let along = if f.seconds > 0.0 { (t / f.seconds).min(1.0) } else { 1.0 };
        for &v in &f.voices {
            mixer.set_at(v, f.from.lerp(f.to, along));
        }
        true
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sounding_mixer() -> Mixer {
        let mut m = Mixer::new(Arc::new(crate::audio::soundbank::SoundBank::new(std::path::Path::new(
            ".",
        ))));
        m.off = false;
        m
    }

    /// `ForScript_PlaySound` 0x005BC7F0 returns at once on a path of length 0 (0x005BC819): no instance, nothing played.
    #[test]
    fn for_script_play_sound_plays_nothing_for_an_empty_path() {
        let mut m = sounding_mixer();
        let listener = Listener::default();
        assert!(start_event(&mut m, &listener, "", Vec3::ZERO, true, false, false, &[], "test").is_empty());
        assert!(m.take_music_orders().is_empty());
    }

    /// An event the bank does not hold fails `Resolve` (0x005BA530, the JZ at 0x005BC874): the instance is destroyed
    /// (0x005BC90F) and nothing plays, with a position or without one.
    #[test]
    fn for_script_play_sound_plays_nothing_for_an_event_that_does_not_resolve() {
        let mut m = sounding_mixer();
        let listener = Listener::default();
        let path = "no_project/no_group/no_event";
        assert!(
            start_event(
                &mut m,
                &listener,
                path,
                Vec3::new(1.0, 2.0, 3.0),
                true,
                false,
                false,
                &[],
                "test"
            )
            .is_empty()
        );
        assert!(start_event(&mut m, &listener, path, listener.at, false, false, false, &[], "test").is_empty());
        assert!(m.take_music_orders().is_empty());
    }

    /// `ActionSound::ActionSound` (0x007DA670): a cut's sound action whose event the bank does not resolve (`Resolve`
    /// 0x005BA530 false, `JNZ` not taken at 0x007DA794) has its instance destroyed and nulled (0x007DA79F-0x007DA7AD), so its
    /// start, kept and at the cutscene's scale as `cutscene_sounds` asks it, sounds nothing at its actor's emitter.
    #[test]
    fn action_sound_0x007da670_plays_nothing_for_an_event_that_does_not_resolve() {
        let mut m = sounding_mixer();
        let listener = Listener::default();
        let voices = start_event(
            &mut m,
            &listener,
            "no_project/no_group/no_event",
            Vec3::new(1.0, 2.0, 3.0),
            true,
            true,
            true,
            &[],
            "cutscene",
        );
        assert!(voices.is_empty());
        assert!(m.take_music_orders().is_empty());
    }

    /// 0x006B62FB..0x006B6315: the first switch on `id - 1` builds a key for 1, 3 to 7, 9, 10, 14, 17, 18 and 19 and plays
    /// 20 and 28 themselves; every other id is its default (0x006B6331), which plays nothing.
    #[test]
    fn only_the_events_the_handler_switches_on_make_a_sound() {
        let event = |id: u32| daolib_sys::ClipEvent {
            time: f64::from(id),
            id,
            text: "x".into(),
            ..Default::default()
        };
        let sounds = ClipSounds::new("clip".into(), (0..64).map(event).collect());
        let ids: Vec<u32> = sounds.crossed(0.0, 64.0).map(|e| e.id).collect();
        assert_eq!(ids, [1, 3, 4, 5, 6, 7, 9, 10, 14, 17, 18, 19, 20, 28]);
    }

    /// A clip whose time is set by its player (`SetAnimationTime` 0x007CE1B0's seek, 0x00813B00) raises the sound events its
    /// time passed, from the previous time on and short of the new one; a time that wrapped past the end takes the rest of
    /// the clip and its start; and only the sound events of the `.evt` (an attack's impact, 2, makes none: SOUND_IDS).
    #[test]
    fn a_seeked_clip_raises_the_sound_events_its_time_passed() {
        let event = |time: f64, id: u32, text: &str| daolib_sys::ClipEvent {
            time,
            id,
            text: text.into(),
            ..Default::default()
        };
        let sounds = ClipSounds::new(
            "cut_clip".into(),
            vec![
                event(0.9, 9, "late"),
                event(0.1, 9, "early"),
                event(0.5, 2, "impact"),
                event(0.5, 17, "middle"),
            ],
        );
        let texts = |from: f32, to: f32| sounds.crossed(from, to).map(|e| e.text.as_str()).collect::<Vec<_>>();
        assert_eq!(texts(0.0, 0.5), ["early"]);
        assert_eq!(texts(0.5, 0.6), ["middle"]);
        assert_eq!(texts(0.6, 0.6), Vec::<&str>::new());
        // Wrapped: the end of the clip, then its start.
        assert_eq!(texts(0.8, 0.2), ["late", "early"]);
        let message = sounds.sound(Entity::PLACEHOLDER, sounds.crossed(0.4, 0.6).next().unwrap(), 0.75);
        assert_eq!((&*message.clip, message.id, message.weight), ("cut_clip", 17, 0.75));
    }

    // Object::GetWorldBoundingBoxCorners 0x00543010 reads the model's cached box: a node moved after it was kept moves nothing.
    #[test]
    fn a_models_centre_is_kept_and_a_node_moved_later_does_not_shift_it() {
        let mut app = App::new();
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.add_systems(Update, cache_model_centres);
        let placeable = {
            let w = rules::rules_mut(app.world_mut());
            let area = w.module();
            w.add(
                paragon_core::world::state::object::ObjectType::Placeable,
                "placeable",
                "",
                area,
                paragon_core::math::Vec3::ZERO,
            )
        };
        let root = crate::scripting::objects::spawn_drawing(
            app.world_mut(),
            placeable,
            (AnimationPlayer::default(), GlobalTransform::default()),
        );
        let aabb = Aabb::from_min_max(Vec3::new(-1.0, -1.0, -1.0), Vec3::new(1.0, 1.0, 1.0));
        let node = app
            .world_mut()
            .spawn((
                ChildOf(root),
                aabb,
                GlobalTransform::from(Transform::from_translation(Vec3::new(2.0, 0.0, 0.0))),
            ))
            .id();
        app.update();
        let kept = *app.world().get::<ModelCentre>(root).expect("kept");
        assert_eq!(kept, ModelCentre(Vec3::new(2.0, 0.0, 0.0)));
        *app.world_mut().get_mut::<GlobalTransform>(node).unwrap() =
            GlobalTransform::from(Transform::from_translation(Vec3::new(9.0, 3.0, 0.0)));
        app.update();
        assert_eq!(*app.world().get::<ModelCentre>(root).unwrap(), kept);
    }

    // CCPlaceable::OnAnimationEvent 0x0074C360: the sound is at the middle of the model's box, taken through the placeable.
    #[test]
    fn a_placeables_sound_is_at_the_centre_of_its_models_box_through_its_transform() {
        let root = GlobalTransform::from(Transform::from_translation(Vec3::new(10.0, 0.0, 0.0)));
        let part = GlobalTransform::from(Transform::from_translation(Vec3::new(11.0, 0.0, 2.0)));
        let aabb = Aabb::from_min_max(Vec3::new(-1.0, -1.0, -1.0), Vec3::new(1.0, 1.0, 1.0));
        let other = GlobalTransform::from(Transform::from_translation(Vec3::new(13.0, 0.0, 2.0)));
        let centre = model_centre(&root, [(part, aabb), (other, aabb)]).expect("a box");
        assert!((centre - Vec3::new(12.0, 0.0, 2.0)).length() < 1e-5, "{centre}");
        assert_eq!(model_centre(&root, []), None);
    }

    /// The movement state byte the walk/run parameter ramps by (0x006AD8F0): 1 walking, 2 running, 0 standing.
    #[test]
    fn the_sound_state_is_the_controllers() {
        use crate::world::level::hero::Walker;
        use paragon_core::ai::movement::Motion;
        let mut w = Walker::default();
        assert_eq!(w.sound_state(), 0);
        w.motion = Motion::Moving;
        assert_eq!(w.sound_state(), 1);
        w.running = true;
        assert_eq!(w.sound_state(), 2);
        w.motion = Motion::Stopping;
        assert_eq!(w.sound_state(), 3);
        w.motion = Motion::Turning;
        assert_eq!(w.sound_state(), 4);
    }

    /// The tables a footstep, a hit and an interface click read, over this machine's install: a human
    /// on stone, a sword on chain mail, the menu's click. Each is named as the engine's own reads name it, without the
    /// extension: the by-name lookup keys a table file by its stem (`GdaStore::FindTableByName` 0x004E0590).
    #[test]
    fn the_sound_tables_give_the_events_the_engine_builds() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let data = InstallData::new(&install, None);
        let text = |t: &str, row, column: &str| sound_tables::cell_text(&data, t, row, column);
        // Surface 5 is Stone (AUDIO.md 8.3).
        assert_eq!(
            text("sound_movement_footsteps", 5, "Humanoid_Large").as_deref(),
            Some("glo_fly_fs/humanoid/large/stone")
        );
        assert_eq!(
            text("sound_movement_scuffing", 5, "ScuffingSound").as_deref(),
            Some("glo_fly_fs/scuff/stone")
        );
        // Sword (1) against chain (armour material 12 is Armor-Chain).
        let label = sound_tables::material_label(&data, 12).expect("a label");
        assert!(label.eq_ignore_ascii_case("Armor-Chain"));
        assert_eq!(
            text("sound_weapon_hits", 1, &label).as_deref(),
            Some("glo_fly_wep/weapon_impacts/sword/impact_armor/chain_arm")
        );
        assert_eq!(
            text("sound_weapon_actions", 1, "Swish").as_deref(),
            Some("glo_fly_wep/weapon_impacts/sword/movement/swish")
        );
        // The click of the button row.
        assert!(text("sound_gui", 1, "Click").is_some_and(|p| p.starts_with("glo_gui/gui/")));
        // An arrow (prj_base SoundMatType 21) on a wall: surface 5 is Stone, 12 "Hollow_wood" (the column "Hollow_Wood"),
        // a row past the table none; no SoundMatType none.
        assert_eq!(
            sound_tables::wall_impact(&data, Some(21), 5).as_deref(),
            Some("glo_fly_wep/weapon_impacts/arrow/impact_materials/metal")
        );
        assert_eq!(
            sound_tables::wall_impact(&data, Some(21), 12).as_deref(),
            Some("glo_fly_wep/weapon_impacts/arrow/impact_materials/wood")
        );
        assert_eq!(sound_tables::wall_impact(&data, Some(21), 99), None);
        assert_eq!(sound_tables::wall_impact(&data, None, 5), None);
    }

    /// A mixer that plays, with no bank behind it (its voices stay loading).
    fn test_mixer() -> Mixer {
        use crate::audio::soundbank::SoundBank;
        bevy::tasks::AsyncComputeTaskPool::get_or_init(Default::default);
        let mut mixer = Mixer::new(Arc::new(SoundBank::new(std::path::Path::new("."))));
        mixer.off = false;
        mixer
    }

    /// A voice heard from a place, as a 3-D event's is.
    fn test_voice(mixer: &mut Mixer, at: Vec3) -> VoiceId {
        use crate::audio::soundbank::Wave;
        let mut spec = VoiceSpec::new(
            "test",
            Wave {
                bank: "none".into(),
                index: 0,
            },
            1.0,
        );
        spec.spatial = Some(Spatial {
            at,
            min: 1.0,
            max: 40.0,
            envelope: None,
            occludable: false,
            scale: 1.0,
            custom_rolloff: false,
            relative: false,
        });
        mixer.play(spec)
    }

    /// `CCCreature::StopAllSounds` (0x0069E590, the calls at 0x0069E599 and 0x0069E5A5): every sound the creature's two emitters
    /// hold is stopped by its own fade-out, the movement slots' too (the body's emitter holds them, `InitMembers` 0x006B4070);
    /// another creature's sounds play on.
    #[test]
    fn stop_all_sounds_ends_every_sound_the_creatures_emitters_hold() {
        let mut mixer = test_mixer();
        let [body, weapon, foot, foley, other] = std::array::from_fn(|_| test_voice(&mut mixer, Vec3::ZERO));
        let mut app = App::new();
        let (a, b) = (app.world_mut().spawn_empty().id(), app.world_mut().spawn_empty().id());
        let mut voices = Voices::default();
        let mine = voices.0.entry(a).or_default();
        mine.body.push(body);
        mine.weapon.push(weapon);
        mine.feet[0].push(foot);
        mine.foley[1].push(foley);
        voices.0.entry(b).or_default().body.push(other);
        app.insert_resource(mixer)
            .insert_resource(voices)
            .add_message::<StopAllSounds>()
            .add_systems(Update, stop_all_sounds);
        app.world_mut().write_message(StopAllSounds(a));
        app.update();
        let mixer = app.world().resource::<Mixer>();
        for v in [body, weapon, foot, foley] {
            assert!(mixer.is_stopping(v), "{v}");
        }
        assert!(!mixer.is_stopping(other));
        let voices = &app.world().resource::<Voices>().0;
        assert!(voices[&a].body.is_empty() && voices[&a].weapon.is_empty());
        assert_eq!(voices[&b].body, vec![other]);
    }

    /// `SoundEmitter::SetReverbPresetName` (0x005B76B0, CALL 0x005B76F5): every sound the emitters hold is given the name, the
    /// body's movement slots and the weapon's sounds with the body's own; another creature's sounds are not.
    #[test]
    fn set_reverb_preset_name_gives_every_held_sound_the_name() {
        let mut mixer = test_mixer();
        let [body, weapon, foot, foley, other] = std::array::from_fn(|_| test_voice(&mut mixer, Vec3::ZERO));
        let mut voice = Voice::default();
        voice.body.push(body);
        voice.weapon.push(weapon);
        voice.feet[0].push(foot);
        voice.foley[1].push(foley);
        voice.set_reverb_preset_name(&mut mixer, "cave");
        for v in [body, weapon, foot, foley] {
            assert_eq!(mixer.place_and_preset(v).expect("alive").1, "cave", "{v}");
        }
        assert_eq!(mixer.place_and_preset(other).expect("alive").1, "");
    }

    /// 0x005B7704: the body's emitter keeps the name after handing it out, the one a sound-set line's voice is given
    /// (0x0069FF3F); a creature whose emitter was never given one has an empty name, and a later name replaces the kept one.
    #[test]
    fn set_reverb_preset_name_keeps_the_name_on_the_body_emitter() {
        let mut mixer = test_mixer();
        let mut app = App::new();
        let (a, b) = (app.world_mut().spawn_empty().id(), app.world_mut().spawn_empty().id());
        let mut voices = Voices::default();
        voices.0.entry(b).or_default();
        let mine = voices.0.entry(a).or_default();
        mine.body.push(test_voice(&mut mixer, Vec3::ZERO));
        mine.set_reverb_preset_name(&mut mixer, "cave");
        assert_eq!(voices.body_reverb_preset(a), "cave");
        assert_eq!(voices.body_reverb_preset(b), "");
        voices.0.get_mut(&a).unwrap().set_reverb_preset_name(&mut mixer, "hall");
        assert_eq!(voices.body_reverb_preset(a), "hall");
    }

    /// 0x005B76D1 skips the loop when the emitter holds nothing, but the name is still kept (0x005B7704).
    #[test]
    fn set_reverb_preset_name_keeps_the_name_on_an_empty_emitter() {
        let mut mixer = test_mixer();
        let mut app = App::new();
        let a = app.world_mut().spawn_empty().id();
        let mut voices = Voices::default();
        voices
            .0
            .entry(a)
            .or_default()
            .set_reverb_preset_name(&mut mixer, "cave");
        assert_eq!(voices.body_reverb_preset(a), "cave");
    }

    /// The name is handed out when it is given, not after: a sound the emitter takes on later keeps its own
    /// (`SoundEmitter::AttachInstance` 0x005B9520 copies the place, not the name), while the emitter's kept name stands.
    #[test]
    fn set_reverb_preset_name_does_not_reach_a_sound_held_later() {
        let mut mixer = test_mixer();
        let mut voice = Voice::default();
        voice.set_reverb_preset_name(&mut mixer, "cave");
        let later = test_voice(&mut mixer, Vec3::ZERO);
        voice.body.push(later);
        assert_eq!(mixer.place_and_preset(later).expect("alive").1, "");
        assert_eq!(voice.body_reverb_preset, "cave");
    }

    /// The world, mixer and area `update_sound_emitters` runs over: an area holding a creature of apr_base row 1 at (10, 20, 0),
    /// the hero (the controlled creature) itself where `controlled` and elsewhere where not, and the area shown with its own
    /// preset `hall` and a reverb region of preset `cave` over the creature's place (outline (5, 15) to (15, 25)). The
    /// creature's drawing has its transform and no propagation, as in the frame it is drawn: `UpdateSoundEmitters` reads the
    /// creature's place as it stands (crate::transforms), not its `GlobalTransform`, still at the origin.
    fn emitter_app(install: Arc<Index>, controlled: bool) -> (App, Entity) {
        use paragon_core::math::Vec3 as CoreVec3;
        use paragon_core::world::state::object::ObjectType;
        let mut w = paragon_core::world::World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), CoreVec3::ZERO);
        let creature = if controlled {
            w.hero()
        } else {
            w.add(ObjectType::Creature, "c", "c", area, CoreVec3::ZERO)
        };
        w.put_in_area(creature, area);
        w.place_mut(creature).unwrap().position = CoreVec3::new(10.0, 20.0, 0.0);
        w.model_state_mut(creature).unwrap().appearance = 1;
        if controlled {
            // `GetControlledCreatureId` (0x005D5CA0): the selection's first, as `SetSelection` makes it.
            paragon_core::game::party::selection::set_selection(&mut w, creature, false);
        }
        let mut app = App::new();
        rules::rules_into(app.world_mut(), w);
        let entity = crate::scripting::objects::spawn_drawing(
            app.world_mut(),
            creature,
            Transform::from_translation(crate::coords::to_bevy(Vec3::new(10.0, 20.0, 0.0))),
        );
        // The reverb region as a whole save gives it (class 3, its points less its place at (10, 20)).
        let saved = daolib_sys::save::SavedArea {
            whole: true,
            triggers: vec![daolib_sys::save::SavedTrigger {
                tag: "reverb_region".into(),
                position: [10.0, 20.0, 0.0],
                orientation: [0.0, 0.0, 0.0, 1.0],
                active: true,
                trigger_type: Some(paragon_core::audio::reverb_regions::TRIGGER_AUDIO_REVERB),
                geometry: vec![[-5.0, -5.0, 0.0], [5.0, -5.0, 0.0], [5.0, 5.0, 0.0], [-5.0, 5.0, 0.0]],
                reverb: Some("cave".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut shown = crate::world::area::Area {
            reverb_preset: "hall".into(),
            ..Default::default()
        };
        crate::save::savegame::area_overlay::overlay_area(&mut shown, &saved, 1);
        app.insert_resource(Install(install))
            .insert_resource(crate::world::level::AreaToShow(Some(shown)))
            .insert_resource(test_mixer())
            .init_resource::<Voices>()
            .init_resource::<Time>()
            .add_systems(Update, emitter_rules.pipe(update_sound_emitters));
        (app, entity)
    }

    /// The creature's turn of the client pass for its movement sounds, as [`movement_sound_turns`] runs it (core's
    /// `update_movement_sound_state`), a frame of 16 ms at its drawn place, (10, 20, 0).
    fn turn(app: &mut App, entity: Entity) {
        let install = app.world().resource::<Install>().0.clone();
        let data = InstallData::new(&install, None);
        let id = crate::scripting::objects::drawn_id(app.world(), entity).unwrap();
        let place = paragon_core::math::Vec3::new(10.0, 20.0, 0.0);
        let host = MovementSoundHost {
            place,
            animation: Some(place),
            mover_state: 0,
        };
        paragon_core::audio::movement_sound_state::update_movement_sound_state(
            rules::rules_mut(app.world_mut()),
            &data,
            id,
            0.016,
            host,
        );
    }

    /// `UpdateSoundEmitters` (0x006AA4D0) over the install's apr_base: the body's emitter is the creature's place raised by half its
    /// `GetHeight(0)`, and the sounds the body's emitter holds (a footstep's slot with them) are moved there; the weapon's emitter is the
    /// body's where the figure holds nothing in its main hand. The first turn runs out the countdown of `InitMembers` and asks
    /// the preset of the body's place, which every sound either holds is given.
    #[test]
    fn the_emitters_are_placed_at_half_the_creatures_height_and_take_their_places_reverb() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        // apr_base row 1's Height, as the install has it.
        let height = install.table_number("apr_base.gda", 1, "Height").expect("a height") as f32;
        let (mut app, entity) = emitter_app(install, false);
        let mut mixer = app.world_mut().resource_mut::<Mixer>();
        let [body, weapon, foot] = std::array::from_fn(|_| test_voice(&mut mixer, Vec3::ZERO));
        let mut voices = app.world_mut().resource_mut::<Voices>();
        let state = voices.0.entry(entity).or_default();
        state.body.push(body);
        state.weapon.push(weapon);
        state.feet[1].push(foot);
        turn(&mut app, entity);
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_millis(16));
        app.update();
        let expected = Vec3::new(10.0, 20.0, height * 0.5);
        let places = app.world().resource::<Voices>().0[&entity].places.expect("placed");
        assert!((places.0 - expected).length() < 1e-4, "{:?}", places.0);
        assert_eq!(places.1, places.0);
        let mixer = app.world().resource::<Mixer>();
        for v in [body, weapon, foot] {
            let (at, preset) = mixer.place_and_preset(v).expect("alive");
            assert!((at.expect("3-D") - expected).length() < 1e-4, "{v}: {at:?}");
            assert_eq!(preset, "cave", "{v}");
        }
        // SetReverbPresetName 0x005B76B0 keeps the name on the body's emitter (0x005B7704).
        assert_eq!(app.world().resource::<Voices>().0[&entity].body_reverb_preset, "cave");
    }

    /// 0x006AA548..0x006AA580: in a dialog or a cutscene the emitters are placed from the model's place (`AnimBase::GetPosition`
    /// 0x00A5D9B0), which for a creature acting in a cut is not its object's: the drawn entity's place is the one taken.
    #[test]
    fn an_acting_creatures_emitters_follow_its_model_not_its_object() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let height = install.table_number("apr_base.gda", 1, "Height").expect("a height") as f32;
        let (mut app, entity) = emitter_app(install, false);
        let id = crate::scripting::objects::drawn_id(app.world(), entity).unwrap();
        // The cut moved the model; the object stays where it was.
        rules::rules_mut(app.world_mut()).place_mut(id).unwrap().position =
            paragon_core::math::Vec3::new(-50.0, -60.0, 0.0);
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_millis(16));
        app.update();
        let places = app.world().resource::<Voices>().0[&entity].places.expect("placed");
        let expected = Vec3::new(10.0, 20.0, height * 0.5);
        assert!((places.0 - expected).length() < 1e-4, "{:?}", places.0);
    }

    /// 0x006AA74C: the controlled creature's emitters are placed but their sounds are given no preset, and the countdown is drawn
    /// all the same (0x006AA6FE comes before the test): the CRT stream moves on, in the creature's turn.
    #[test]
    fn the_controlled_creatures_emitters_take_no_preset() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let (mut app, entity) = emitter_app(install, true);
        let mut mixer = app.world_mut().resource_mut::<Mixer>();
        let body = test_voice(&mut mixer, Vec3::ZERO);
        app.world_mut()
            .resource_mut::<Voices>()
            .0
            .entry(entity)
            .or_default()
            .body
            .push(body);
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_millis(16));
        let mut stream = *app.world().resource::<paragon_core::random::Randoms>();
        turn(&mut app, entity);
        app.update();
        let (at, preset) = app.world().resource::<Mixer>().place_and_preset(body).expect("alive");
        assert!(at.is_some_and(|p| p.z > 0.0), "{at:?}");
        assert_eq!(preset, "");
        stream.crt_rand();
        assert_eq!(*app.world().resource::<paragon_core::random::Randoms>(), stream);
        let id = crate::scripting::objects::drawn_id(app.world(), entity).unwrap();
        let countdown = rules::rules(app.world()).movement_sound_state(id).unwrap().reverb.0;
        assert!((0.3..0.5).contains(&countdown), "{countdown}");
    }

    /// The movement sounds' part of a creature's client update (`UpdateMovementSoundState` 0x006AD8F0, CALL 0x006BD53A in
    /// `AIUpdate` 0x006BD4D0) shall run in the client pass, after the gate (`ThrottleUpdate` 0x006A5200, whose turns it walks)
    /// and the movement with its root motion, and before the look-at (`UpdateLookAt` 0x0069EAF0, CALL 0x006BD575); and in no
    /// schedule of `Update` itself, where it would draw the CRT stream outside the rules' frame (#577).
    #[test]
    fn the_movement_sounds_turns_run_in_the_client_pass_before_the_look_at() {
        let mut app = App::new();
        app.add_plugins((
            crate::frame::FrameOrderPlugin,
            CreatureSoundPlugin,
            crate::creature::root_motion::RootMotionPlugin,
            crate::creature::lookat::LookAtPlugin,
            crate::creature::update_gate::UpdateGatePlugin,
        ));
        let order = app
            .world_mut()
            .schedule_scope(crate::scripting::world_pass::ClientPass, |world, pass| {
                pass.initialize(world).unwrap();
                let key = |set: bevy::ecs::schedule::InternedSystemSet| {
                    *pass
                        .graph()
                        .systems_in_set(set)
                        .unwrap()
                        .iter()
                        .next()
                        .expect("in the pass")
                };
                let turns = key(movement_sound_turns.into_system_set().intern());
                let look = key(crate::creature::lookat::update_look_at.into_system_set().intern());
                let gate = key(crate::creature::update_gate::UpdateGateSet.intern());
                let roots = key(crate::creature::root_motion::RootMotionSet.intern());
                // The built pass's systems in their run order.
                let order: Vec<_> = pass.systems().unwrap().map(|(k, _)| k).collect();
                let at = |k| order.iter().position(|&o| o == k).unwrap();
                (at(gate), at(roots), at(turns), at(look))
            });
        let (gate, roots, turns, look) = order;
        assert!(gate < turns, "after the gate: {order:?}");
        assert!(roots < turns, "after the root motion: {order:?}");
        assert!(turns < look, "before the look-at: {order:?}");
        let turns_type = IntoSystem::into_system(movement_sound_turns).system_type();
        let in_update = app.world_mut().schedule_scope(Update, |world, schedule| {
            schedule.initialize(world).unwrap();
            schedule
                .systems()
                .is_ok_and(|mut systems| systems.any(|(_, system)| system.system_type() == turns_type))
        });
        assert!(!in_update, "not in Update");
    }

    /// Runs one update of `update_sound_emitters` a frame on.
    fn step(app: &mut App) {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_millis(16));
        app.update();
    }

    /// Where a voice is heard from.
    fn heard_at(app: &App, v: VoiceId) -> Vec3 {
        let (at, _) = app.world().resource::<Mixer>().place_and_preset(v).expect("alive");
        at.expect("3-D")
    }

    /// `SoundEmitter::FlushTransformToInstances` (0x005B7710): each instance the emitter holds is put at the emitter's place
    /// (`Set3DPosition` 0x005B67D0, CALL 0x005B7761). A 3-D voice is moved; a voice heard as it is has no place to take
    /// (`Set3DPosition` returns on an instance with no 3-D event, 0x005B67D4), and an instance that has ended is not there to
    /// move (the null skip, 0x005B7753).
    #[test]
    fn flush_transform_to_instances_0x005b7710_moves_a_3d_sound_and_no_other() {
        use crate::audio::soundbank::Wave;
        let mut mixer = test_mixer();
        let held = test_voice(&mut mixer, Vec3::ZERO);
        let flat = mixer.play(VoiceSpec::new(
            "flat",
            Wave {
                bank: "none".into(),
                index: 0,
            },
            1.0,
        ));
        let to = Vec3::new(1.0, 2.0, 3.0);
        mixer.set_at(held, to);
        mixer.set_at(flat, to);
        let ended: VoiceId = 9999;
        mixer.set_at(ended, to);
        assert_eq!(mixer.place_and_preset(held).expect("alive").0, Some(to));
        assert_eq!(mixer.place_and_preset(flat).expect("alive").0, None);
        assert!(mixer.place_and_preset(ended).is_none());
    }

    /// 0x005B7730..0x005B7781: every instance an emitter holds is moved with it, none left out: the body's emitter holds the
    /// two feet's and the two foley slots' (attached at `InitMembers` 0x006B4070) and the sounds played on it, the weapon's
    /// the sounds played on it. The creature moves and the next update moves them all to its new places.
    #[test]
    fn flush_transform_to_instances_0x005b7710_every_sound_an_emitter_holds_follows_it() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let (mut app, entity) = emitter_app(install, false);
        let mut mixer = app.world_mut().resource_mut::<Mixer>();
        let [left, right, foley_a, foley_b, body, weapon] = std::array::from_fn(|_| test_voice(&mut mixer, Vec3::ZERO));
        let mut voices = app.world_mut().resource_mut::<Voices>();
        let state = voices.0.entry(entity).or_default();
        state.feet[0].push(left);
        state.feet[1].push(right);
        state.foley[0].push(foley_a);
        state.foley[1].push(foley_b);
        state.body.push(body);
        state.weapon.push(weapon);
        step(&mut app);
        app.world_mut()
            .entity_mut(entity)
            .insert(Transform::from_translation(crate::coords::to_bevy(Vec3::new(
                30.0, 40.0, 0.0,
            ))));
        step(&mut app);
        let (at_body, at_weapon) = app.world().resource::<Voices>().0[&entity].places.expect("placed");
        assert!(
            (at_body.x - 30.0).abs() < 1e-4 && (at_body.y - 40.0).abs() < 1e-4,
            "{at_body:?}"
        );
        for v in [left, right, foley_a, foley_b, body] {
            assert_eq!(heard_at(&app, v), at_body, "{v}");
        }
        assert_eq!(heard_at(&app, weapon), at_weapon);
    }

    /// 0x005B7755 and 0x005B7784: an emitter that has not moved since its last flush leaves its instances where the last one
    /// put them; they are at its place all the same.
    #[test]
    fn flush_transform_to_instances_0x005b7710_an_unmoved_emitter_leaves_its_sounds_at_its_place() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let (mut app, entity) = emitter_app(install, false);
        let mut mixer = app.world_mut().resource_mut::<Mixer>();
        let body = test_voice(&mut mixer, Vec3::ZERO);
        app.world_mut()
            .resource_mut::<Voices>()
            .0
            .entry(entity)
            .or_default()
            .body
            .push(body);
        step(&mut app);
        let first = heard_at(&app, body);
        step(&mut app);
        assert_eq!(heard_at(&app, body), first);
        let places = app.world().resource::<Voices>().0[&entity].places.expect("placed");
        assert_eq!(heard_at(&app, body), places.0);
    }

    /// 0x005B772C: an emitter holding no instance moves none and is placed all the same.
    #[test]
    fn flush_transform_to_instances_0x005b7710_an_emitter_holding_nothing_is_still_placed() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let (mut app, entity) = emitter_app(install, false);
        step(&mut app);
        let state = &app.world().resource::<Voices>().0[&entity];
        assert!(state.places.is_some());
        assert!(state.body.is_empty() && state.weapon.is_empty());
    }

    /// An instance that has ended: an id the mixer does not hold.
    const ENDED: VoiceId = 9999;

    /// `SoundManager::UnregisterInstance` (0x005B7AC0, CALL 0x005B7B9D in the loop over every emitter, 0x005B7B14): the ended
    /// instance leaves every emitter that holds it, the body's and the weapon's alike.
    #[test]
    fn unregister_instance_0x005b7ac0_every_emitter_drops_the_ended_instance() {
        let mut mixer = test_mixer();
        let [body, weapon] = std::array::from_fn(|_| test_voice(&mut mixer, Vec3::ZERO));
        assert!(!mixer.alive(ENDED));
        let mut voice = Voice::default();
        voice.body.extend([body, ENDED]);
        voice.weapon.extend([ENDED, weapon]);
        voice.unregister_ended(&mixer);
        assert_eq!(voice.body, vec![body]);
        assert_eq!(voice.weapon, vec![weapon]);
    }

    /// `VectorRemoveValue` (0x004E9640, `std::remove` then `erase`): every copy of the instance leaves the list, and the
    /// others stay in their order.
    #[test]
    fn unregister_instance_0x005b7ac0_drops_every_copy_and_keeps_the_others_in_order() {
        let mut mixer = test_mixer();
        let [a, b, c] = std::array::from_fn(|_| test_voice(&mut mixer, Vec3::ZERO));
        let mut voice = Voice::default();
        voice.body.extend([a, ENDED, b, ENDED, c]);
        voice.unregister_ended(&mixer);
        assert_eq!(voice.body, vec![a, b, c]);
    }

    /// 0x005B7B8C and 0x005B7B53: an emitter that does not hold the instance keeps what it holds, and one holding nothing
    /// stays empty.
    #[test]
    fn unregister_instance_0x005b7ac0_leaves_an_emitter_without_it_as_it_is() {
        let mut mixer = test_mixer();
        let [a, b] = std::array::from_fn(|_| test_voice(&mut mixer, Vec3::ZERO));
        let mut voice = Voice::default();
        voice.body.extend([b, a]);
        voice.unregister_ended(&mixer);
        assert_eq!(voice.body, vec![b, a]);
        assert!(voice.weapon.is_empty());
    }

    /// Once dropped, the ended instance is not reached by the emitters' later work: `SetReverbPresetName` (0x005B76B0) gives
    /// the name to the instances still held, and the dropped one is not in the mixer to take it.
    #[test]
    fn unregister_instance_0x005b7ac0_a_dropped_instance_takes_no_later_name() {
        let mut mixer = test_mixer();
        let held = test_voice(&mut mixer, Vec3::ZERO);
        let mut voice = Voice::default();
        voice.body.extend([ENDED, held]);
        voice.unregister_ended(&mixer);
        voice.set_reverb_preset_name(&mut mixer, "cave");
        assert_eq!(voice.body, vec![held]);
        assert_eq!(mixer.place_and_preset(held).expect("alive").1, "cave");
        assert!(mixer.place_and_preset(ENDED).is_none());
    }
}
