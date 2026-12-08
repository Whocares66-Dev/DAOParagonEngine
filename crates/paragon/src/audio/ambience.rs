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
//! +0x460), and is wet into the reverb that holds that preset among the area's three (reverb.rs). A voice whose object
//! is `Occludable` is tested against the geometry (occlusion.rs).
//!
//! Not done: cones, the reverb's sound, priorities (the engine never gives them to FMOD).

use crate::audio::mixer::{Listener, Mixer, Spatial, VoiceId, VoiceSpec};
use crate::audio::soundbank::{EventRef, Part, parts, rand};
use crate::vector::{ToCore, ToGlam};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_assets::AreaSound;
use paragon_core::audio::event::Repeat;
use paragon_core::audio::event::{MODE_CUSTOM_ROLLOFF, MODE_HEAD_RELATIVE};
use paragon_core::audio::event_properties::EventProperties;
use paragon_core::audio::event_properties::SoundObjectFields;
use paragon_core::audio::reverb_regions::{AreaReverb, ReverbRegion, ReverbRegionKind};
use paragon_core::audio::sound_object::InWorldOrder;
use paragon_core::audio::sound_object::SoundObjectState;
use paragon_core::audio::sound_object_pannable::Pannable;
use paragon_core::audio::sound_object_pannable::PannableOrder;
use paragon_core::audio::sound_object_pannable::PannableRegion;
use paragon_core::audio::sound_object_pannable::audio_volume_radius;
use paragon_core::gui::GameMode;
use paragon_core::math::Vec2 as CoreVec2;
use paragon_core::world::interact::contains_point;
use std::cell::RefCell;
use std::sync::Arc;

thread_local! {
    // Point queries can run before the listener's area state is available.
    static REVERB_OUTLINE: RefCell<Vec<CoreVec2>> = const { RefCell::new(Vec::new()) };
}

struct Run {
    part: Part,
    voice: Option<VoiceId>,
    next_at: Option<f32>,
    last_entry: Option<usize>,
    done: bool,
}

/// The sounds region a pannable object belongs to (`CCTriggerAudioVolume`, the object's +0x4B8).
struct Region {
    /// Its outline on the ground, in the coordinates the containment test reads.
    outline: Vec<CoreVec2>,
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
    region: Option<Arc<Region>>,
    pannable: Pannable,
    /// Where its event is heard from, the game's space (Z up): its own place (`CreateEventInstance` 0x007C23D0 sets
    /// +0x120) until a pannable's tick moves it.
    heard: Vec3,
    /// The reverb preset of its place.
    reverb: String,
    runs: Vec<Run>,
    /// The sounds region (its index among the area's triggers) that holds it, none for an object of the area's own
    /// list.
    trigger: Option<usize>,
    /// An object of the area's own list: its object in the script world (the area's load made it, level.rs), once
    /// linked ([`Ambience::link`]). Its Active and playing flags are that object's (core's `Sound`), which the
    /// scripts' sound commands change: [`Ambience::follow`] takes them each tick and [`Ambience::give_back`] returns
    /// the tick's changes.
    object: Option<u32>,
    /// The sound object's in-world flag (+0x4A2; core's `Sound::in_world`): the area shown puts its objects in, and an
    /// object of the own list follows its object in the script world, which a script's SetObjectActive takes out
    /// (`CCSoundObject::SetActive(unsigned char)` 0x007C2090). Out of the world it has no event instance: it is stopped
    /// and not started.
    in_world: bool,
    /// The sound object's playing flag (+0x4A1; core's `SoundObjectState::playing`): set where the event is started
    /// (the tick's, a script's `PlaySoundObject`, `SetActive`) and cleared only by a stop (`StopSoundObject`,
    /// `SetActive` false), never by the event ending or by the listener going out of earshot, which is FMOD's. So an
    /// object that is out of earshot and comes back resumes without the tick's tests (a load's wait), and one a script
    /// stopped is started again by the tick while it is active (DAOLib dev/script_commands/sounds.md).
    started: bool,
}

impl Object {
    fn playing(&self) -> bool {
        !self.runs.is_empty()
    }

    /// Ends its runs, giving the voices they had sounding.
    fn take_voices(&mut self) -> impl Iterator<Item = VoiceId> + '_ {
        self.runs.drain(..).filter_map(|r| r.voice)
    }

    /// The flags core's rules read (an instance is there while the object is in the world: the host makes the event
    /// with the object).
    fn state(&self) -> SoundObjectState {
        state_of(&self.sound, self.started, self.in_world)
    }

    /// Writes the flags core's rules changed back.
    fn keep(&mut self, state: SoundObjectState) {
        self.sound.active = state.active;
        self.started = state.playing;
        self.in_world = state.in_world;
    }

    /// Its object in the script world, while it is a sound object of the area it was linked in (core's
    /// `World::sound_object_mut`).
    #[cfg(test)]
    fn world_object<'w>(
        &self,
        world: &'w mut paragon_core::world::World,
        area: u32,
    ) -> Option<&'w mut paragon_core::world::objects::sound::Sound> {
        world.sound_object_mut(self.object?, area)
    }

    /// A sounds region's object's tick (`CCSoundObjectPannable::AIUpdate` 0x007C2EE0, core's `Pannable::ai_update`):
    /// moves where its event is heard from. Its `Set3DOrientation` has nothing to turn: the pannable's cone never
    /// attenuates (outside volume 1, 0x007C2750) and the mixer has no cones.
    fn pannable_ai_update(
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
            Some(PannableOrder::Position(at) | PannableOrder::Panned { position: at, .. }) => {
                self.heard = at.glam();
            }
            None => {}
        }
    }

    /// The farthest the event is heard, metres.
    fn range(&self, event: &EventRef) -> f32 {
        let mult = if self.sound.max_distance_mult > 0.0 {
            self.sound.max_distance_mult
        } else {
            1.0
        };
        event.event().max_distance * mult
    }
}

/// A sound object's flags as `play_sounds` knows them, with an instance while it is in the world.
fn state_of(s: &AreaSound, playing: bool, in_world: bool) -> SoundObjectState {
    SoundObjectState {
        active: s.active,
        playing,
        in_world,
        has_instance: in_world,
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

/// The reverb preset of a point (`CCArea::GetReverbPresetAtPoint` 0x0067DCB0, core's `reverb_preset_at_point`), over
/// the area's triggers as its file gives them: each (Type, outline, preset).
pub fn reverb_preset_at<'a>(
    own: &'a str,
    triggers: impl IntoIterator<Item = (i32, &'a [Vec2], &'a str)>,
    point: Vec2,
) -> &'a str {
    let point = point.core();
    paragon_core::audio::reverb_regions::reverb_preset_at(
        own,
        triggers.into_iter().filter_map(|(kind, outline, preset)| {
            ReverbRegionKind::of_type(kind)?;
            REVERB_OUTLINE.with_borrow_mut(|scratch| {
                scratch.clear();
                let (mut min, mut max) = (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN));
                for &vertex in outline {
                    scratch.push(vertex.core());
                    min = Vec2::new(min.x.min(vertex.x), min.y.min(vertex.y));
                    max = Vec2::new(max.x.max(vertex.x), max.y.max(vertex.y));
                }
                let holds = contains_point(point, scratch);
                Some((preset, holds, max.x - min.x, max.y - min.y))
            })
        }),
    )
}

/// [`reverb_preset_at`] over an area shown: its own preset and its triggers.
pub fn area_reverb_preset_at(area: &crate::world::area::Area, point: Vec2) -> &str {
    reverb_preset_at(
        &area.reverb_preset,
        area.triggers
            .iter()
            .map(|t| (t.kind, t.outline.as_slice(), t.reverb.as_str())),
        point,
    )
}

/// An area's sound objects and what they play.
#[derive(Resource, Default)]
pub struct Ambience {
    objects: Vec<Object>,
    clock: f32,
    /// Objects with active runs, including those waiting to respawn a voice.
    playing: usize,
    /// The area the objects are of.
    area: String,
    /// The area object the own list's objects were linked under ([`Ambience::link`]), none before.
    linked: Option<u32>,
}

impl Ambience {
    pub fn playing(&self) -> usize {
        self.playing
    }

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

    /// Links the area's own objects to the objects the area's load made of them in the script world (level.rs, in the
    /// list's order, `KeptArea::sounds`), once the area object `area` of the area shown is made: `objects` must be as
    /// many as the own list, else nothing is linked (the load has not made them yet). Whether they are linked. A new
    /// link is the load's end for them: the area's sound objects put in the world
    /// (`CCArea::SetSoundsAndMusicActive(true)` 0x0067C160, core's `set_area_sounds_in_world`).
    #[cfg(test)]
    pub fn link(&mut self, world: &mut paragon_core::world::World, area: u32, tag: &str, objects: &[u32]) -> bool {
        if self.linked.is_some() {
            return true;
        }
        if !self.link_objects(area, tag, objects) {
            return false;
        }
        world.set_area_sounds_in_world(area, true);
        true
    }

    fn link_objects(&mut self, area: u32, tag: &str, objects: &[u32]) -> bool {
        if self.linked.is_some() {
            return true;
        }
        if !self.area.eq_ignore_ascii_case(tag) {
            return false;
        }
        // Area loading appends region sounds after the area's own list.
        let own = self.objects.partition_point(|o| o.trigger.is_none());
        if own != objects.len() {
            return false;
        }
        for (o, &id) in self.objects[..own].iter_mut().zip(objects) {
            o.object = Some(id);
        }
        self.linked = Some(area);
        true
    }

    /// The flags of the own list's objects as their objects in the script world hold them (the scripts'
    /// `ActivateSoundByTag`, `PlaySoundObject` and `StopSoundObject` change them there), before the tick reads them.
    #[cfg(test)]
    pub fn follow(&mut self, world: &mut paragon_core::world::World) {
        let Some(area) = self.linked else { return };
        for o in &mut self.objects {
            let Some(w) = o.world_object(world, area) else { continue };
            o.sound.active = w.active;
            o.started = w.playing;
            o.in_world = w.in_world;
        }
    }

    /// The flags the tick changed (its start sets the playing flag, `AIUpdate` 0x007C2150 calling `PlaySoundObject`)
    /// given back to the objects in the script world.
    #[cfg(test)]
    pub fn give_back(&self, world: &mut paragon_core::world::World) {
        let Some(area) = self.linked else { return };
        for o in &self.objects {
            if let Some(w) = o.world_object(world, area) {
                (w.active, w.playing) = (o.sound.active, o.started);
            }
        }
    }

    /// ActivateSoundByTag (`SoundRequest::ActivateObject`): `CCSoundObject::SetActive` (0x007C2190), core's
    /// `SoundObjectState::set_active`, on the object: a changed Active is kept and plays or stops the object (its
    /// playing flag with it); the same value does nothing. Only an object of the area's own list is one
    /// (`CCArea::ActivateSoundByTag` 0x0067C230 walks the area's list).
    pub fn set_active(&mut self, object: u32, active: bool) -> usize {
        self.each(object, |s| {
            s.set_active(active);
        })
    }

    /// PlaySoundObject (`SoundRequest::StartObject`, `ForScript_PlaySoundObject` 0x007C20F0): the playing flag set,
    /// Active left as it is. The object sounds while the listener is within its range, as FMOD's event does.
    pub fn play(&mut self, object: u32) -> usize {
        self.each(object, |s| {
            s.play_sound_object();
        })
    }

    /// StopSoundObject (`SoundRequest::StopObject`, `ForScript_StopSoundObject` 0x007C1FF0): the playing flag cleared
    /// and the event stopped; Active left, so the tick starts an active object again.
    pub fn stop(&mut self, object: u32) -> Vec<VoiceId> {
        let mut voices = Vec::new();
        for o in self.objects.iter_mut().filter(|o| o.object == Some(object)) {
            let mut state = o.state();
            state.stop_sound_object();
            o.keep(state);
            self.playing -= usize::from(o.playing());
            voices.extend(o.take_voices());
        }
        voices
    }

    fn each(&mut self, object: u32, mut f: impl FnMut(&mut SoundObjectState)) -> usize {
        let mut n = 0;
        for o in self.objects.iter_mut().filter(|o| o.object == Some(object)) {
            let mut state = o.state();
            f(&mut state);
            o.keep(state);
            n += 1;
        }
        n
    }
}

/// The listener's reverb: the renderer's three reverb groups with their fade, and the area shown's reverb (core's
/// [`AreaReverb`]: its regions at the listener's point, its three presets). The mixer's reverb buses sound it
/// (reverb.rs).
#[derive(Resource, Default)]
pub struct ListenerReverbState {
    pub groups: paragon_core::audio::reverb_groups::ReverbGroups,
    own: String,
    regions: Vec<ReverbRegion>,
    holding: Vec<bool>,
    stack: Vec<usize>,
    leaving: Vec<usize>,
}

pub struct AmbiencePlugin;

impl Plugin for AmbiencePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Ambience>()
            .init_resource::<ListenerReverbState>()
            // The area's sound objects follow the world pass that made or moved them (`UpdateSound`, after
            // `GameModeController::Update` in `FrameUpdate` 0x005D7560).
            .add_systems(
                Update,
                (area_sounds, play_sounds)
                    .chain()
                    .after(crate::frame::WorldPassSet)
                    .before(crate::frame::ModeUpdateSet),
            );
    }
}

/// The area shown sets its sound objects (and ends those of the one left).
///
/// The old area's sound components are taken out of the world after the new area's objects are set.
fn area_sounds(mut f: AreaSounds, mut sounds: SoundObjects) {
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
            for r in o.runs {
                if let Some(v) = r.voice {
                    // The area's teardown stops an object and deletes its instance at once, which cuts the fade
                    // (INFERRED, #169).
                    mixer.stop(v);
                }
            }
        }
        ambience.playing = 0;
        let objects = &mut ambience.objects;
        let mut add = |sound: &AreaSound, region: Option<(usize, Arc<Region>)>| {
            let event = (!sound.event.is_empty())
                .then(|| mixer.bank.event(&sound.event))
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
                reverb,
                runs: Vec::new(),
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
struct AreaSounds<'w> {
    shown: Res<'w, crate::world::level::AreaToShow>,
    ambience: ResMut<'w, Ambience>,
    mixer: ResMut<'w, Mixer>,
}

/// Links and updates the area's sound components, then plays them through the mixer.
fn play_sounds(
    frame: SoundsFrame,
    mut ambience: ResMut<Ambience>,
    mut mixer: ResMut<Mixer>,
    mode: Res<paragon_core::game_modes::game_mode_controller::GameModeController>,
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
            if let Some(w) = o.object.and_then(|id| sounds.get_mut(id, area)) {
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
        mode.mode(),
    );
    if let Some(area) = ambience.linked {
        for o in &ambience.objects {
            if let Some(mut w) = o.object.and_then(|id| sounds.get_mut(id, area)) {
                (w.active, w.playing) = (o.sound.active, o.started);
            }
        }
    }
}

/// Sound flags reached by object id, with the same kind and area gates as core's sound-object helpers.
#[derive(SystemParam)]
struct SoundObjects<'w, 's> {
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
    fn get_mut(&mut self, id: u32, area: u32) -> Option<Mut<'_, paragon_core::world::objects::sound::Sound>> {
        let entity = self.table.as_ref()?.entity(id)?;
        let (_, place, sound) = self.sounds.get_mut(entity).ok()?;
        (place.area == area).then_some(sound)
    }

    fn set_in_world(&mut self, area: u32, in_world: bool) {
        use paragon_core::world::state::object::ObjectType;
        let Some(entity) = self.table.as_ref().and_then(|t| t.entity(area)) else {
            return;
        };
        if !self.objects.get(entity).is_ok_and(|o| o.kind == ObjectType::Area) {
            return;
        }
        let Some(table) = &self.table else { return };
        for (_, entity) in table.iter() {
            let Ok((object, place, mut sound)) = self.sounds.get_mut(entity) else {
                continue;
            };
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
            (sound.playing, sound.in_world) = (state.playing, state.in_world);
        }
    }
}

/// What the ambience's frame reads of the app: the clock, the listener, the area shown and the areas' objects kept.
#[derive(SystemParam)]
struct SoundsFrame<'w> {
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
    ambience.clock += seconds;
    let now = ambience.clock;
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
        let near = (o.sound.active || o.started) && d < range;
        if !near {
            if o.playing() {
                for v in o.take_voices() {
                    mixer.stop_event(v);
                }
                playing -= 1;
            }
            continue;
        }
        if !o.playing() {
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
            let ps = parts(event, &[]);
            if ps.is_empty() {
                continue;
            }
            playing += 1;
            o.runs.extend(ps.into_iter().map(|part| Run {
                part,
                voice: None,
                next_at: None,
                last_entry: None,
                done: false,
            }));
        }
        for r in &mut o.runs {
            if let Some(v) = r.voice {
                if mixer.alive(v) {
                    mixer.set_at(v, at);
                    continue;
                }
                r.voice = None;
                if let Repeat::Spawn { min_ms, max_ms } = r.part.repeat {
                    r.next_at = Some(now + Repeat::spawn_wait(min_ms, max_ms, rand()));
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
            let mut spec = VoiceSpec::new(format!("ambient {} [{file}]", event.path()), wave.clone(), gain);
            spec.pitch = pitch;
            spec.reverb_path = event.path().to_owned();
            spec.reverb_preset = o.reverb.clone();
            spec.category = event.event().category.to_ascii_lowercase();
            spec.fade_out = paragon_core::audio::event::fade_out_seconds(props.fade_out_ms.max(0) as u32);
            spec.looping = r.part.repeat == Repeat::Loop;
            spec.fade_in = fade_in;
            spec.spatial = Some(Spatial {
                at,
                // SetEventProperties (0x005BEC30) writes the block's minimum only where it is 0 or more.
                min: props.min_distance_property(event.event().min_distance),
                max: range,
                envelope: r.part.distance_envelope().cloned(),
                occludable: o.sound.occludable,
                scale: 1.0,
                custom_rolloff: event.event().mode & MODE_CUSTOM_ROLLOFF != 0,
                relative: event.event().mode & MODE_HEAD_RELATIVE != 0,
            });
            let voice = mixer.play(spec);
            mixer.on_start(&[voice], event);
            r.voice = Some(voice);
            r.next_at = None;
        }
    }
    ambience.playing = playing;
}

/// The area's reverb each frame, after the listener is placed (`CClientExoApp::UpdateSound` 0x005D54B0 runs after
/// `UpdateSoundListener`): an area made current gives the player its three presets and the listener its own preset at
/// once (`CCArea::SetCurrent` 0x006880E0); then the regions at the listener's point are entered and left
/// (`CCArea::UpdateTriggersAtListener` 0x00682020), and the groups fade (0x005C09A0).
pub(crate) fn listener_reverb(
    shown: Res<crate::world::level::AreaToShow>,
    time: Res<Time>,
    listener: Res<Listener>,
    state: Option<ResMut<ListenerReverbState>>,
) {
    let Some(mut state) = state else { return };
    let state = &mut *state;
    if shown.is_changed() {
        let Some(area) = &shown.0 else { return };
        state.regions.clear();
        state
            .regions
            .extend(area.triggers.iter().enumerate().filter_map(|(i, t)| {
                Some(ReverbRegion {
                    id: i as u32,
                    kind: ReverbRegionKind::of_type(t.kind)?,
                    preset: t.reverb.clone(),
                    outline: t.outline.iter().map(|p| p.core()).collect(),
                })
            }));
        let reverb = AreaReverb::new(&area.reverb_preset, state.regions.clone());
        info!("reverb: area {} gives the presets {:?}", area.tag, reverb.presets());
        reverb.make_current(&mut state.groups);
        state.own.clone_from(&area.reverb_preset);
        state.holding.clear();
        state.holding.resize(state.regions.len(), false);
        state.stack.clear();
        state.stack.reserve(state.regions.len());
        state.leaving.reserve(state.regions.len());
    }
    state.groups.update_fade(time.delta_secs());
    if shown.0.is_none() {
        return;
    }
    state.update_at_listener(listener.at.truncate().core());
}

impl ListenerReverbState {
    fn update_at_listener(&mut self, point: CoreVec2) {
        const CROSS_FADE: f32 = -1.0;
        // Enter in area order first, then leave in the previous frame's area order.
        for (i, (region, held)) in self.regions.iter().zip(&mut self.holding).enumerate() {
            let holds = contains_point(point, &region.outline);
            match (std::mem::replace(held, holds), holds) {
                (false, true) => {
                    self.groups.set_reverb(&region.preset, CROSS_FADE);
                    self.stack.push(i);
                }
                (true, false) => self.leaving.push(i),
                _ => {}
            }
        }
        for i in self.leaving.drain(..) {
            self.stack.retain(|&j| j != i);
            let preset = self
                .stack
                .last()
                .map_or(self.own.as_str(), |&j| &self.regions[j].preset);
            self.groups.set_reverb(preset, CROSS_FADE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn listener_reverb_matches_core_when_regions_overlap_and_cross_in_one_step() {
        let region = |id, preset: &str, x| ReverbRegion {
            id,
            kind: ReverbRegionKind::Reverb,
            preset: preset.into(),
            outline: [(x, 0.0), (x + 2.0, 0.0), (x + 2.0, 2.0), (x, 2.0)]
                .map(|(x, y)| CoreVec2::new(x, y))
                .to_vec(),
        };
        let regions = vec![region(0, "hall", 0.0), region(2, "cave", 1.0), region(3, "room", 2.0)];
        let mut core = AreaReverb::new("outside", regions.clone());
        let mut expected = Default::default();
        core.make_current(&mut expected);
        let mut state = ListenerReverbState {
            groups: expected.clone(),
            own: "outside".into(),
            holding: vec![false; regions.len()],
            regions,
            ..Default::default()
        };
        for x in [0.5, 1.5, 2.5, 2.5, 4.5, 3.5, 0.5, -0.5] {
            let point = CoreVec2::new(x, 1.0);
            core.update_at_listener(point, &mut expected);
            state.update_at_listener(point);
            assert_eq!(state.groups, expected, "listener at x={x}");
            expected.update_fade(0.1);
            state.groups.update_fade(0.1);
        }
    }

    fn object(tag: &str, trigger: Option<usize>) -> Object {
        Object {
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
            object: None,
            in_world: true,
        }
    }

    /// A script's `ActivateSoundByTag` changes the area's own sound object in the script world (core's command over
    /// `CCArea::ActivateSoundByTag` 0x0067C230, which walks the area's list), and the audio host plays and saves the
    /// object as that object stands (the writer 0x007C2970 writes Active as it is): one object, not two. A sounds
    /// region's object of the same tag is not on the area's list (0x0079A620 never adds it) and is left on. The tick's
    /// start (`AIUpdate` 0x007C2150 calling `PlaySoundObject`) goes back to the object's playing flag.
    #[test]
    fn the_areas_own_sound_objects_follow_their_objects_in_the_script_world() {
        let mut world = paragon_core::world::World::default();
        let module = world.module();
        let area = world.add(
            paragon_core::world::state::object::ObjectType::Area,
            "tst100ar_audio",
            "tst100ar_audio",
            module,
            paragon_core::math::Vec3::ZERO,
        );
        let amb = paragon_core::world::area::add_sound(
            &mut world,
            area,
            paragon_core::world::area::SoundObject {
                id: None,
                tag: "amb",
                at: paragon_core::math::Vec3::ZERO,
                turn: paragon_core::math::Quat::IDENTITY,
                active: true,
            },
        );
        let mut ambience = Ambience {
            objects: vec![object("amb", None), object("amb", Some(3))],
            clock: 0.0,
            playing: 0,
            area: "tst100ar_audio".into(),
            linked: None,
        };
        assert!(
            !ambience.link(&mut world, area, "another_area", &[amb]),
            "another area's objects"
        );
        assert!(
            !ambience.link(&mut world, area, "TST100AR_AUDIO", &[]),
            "not before the area's load made them"
        );
        assert!(ambience.link(&mut world, area, "TST100AR_AUDIO", &[amb]));
        assert!(
            world.sound(amb).unwrap().in_world,
            "the link puts the area's objects in the world"
        );
        // ActivateSoundByTag("amb", FALSE), as core keeps it on the object.
        world.sound_mut(amb).unwrap().active = false;
        ambience.follow(&mut world);
        let (own, regions) = ambience.saved("TST100AR_AUDIO").expect("the area's");
        assert!(!own[0].active, "the object a script switched off");
        assert_eq!((regions[0].0, regions[0].1[0].active), (3, true));
        assert!(ambience.saved("another_area").is_none());
        // The host's request by the object's id (`SoundRequest::ActivateObject`) reaches the own object alone.
        assert_eq!(ambience.set_active(amb, true), 1);
        assert!(ambience.objects[1].sound.active && !ambience.objects[1].started);
        ambience.give_back(&mut world);
        let sound = world.sound(amb).cloned().unwrap();
        assert_eq!((sound.active, sound.playing), (true, true));
        // Exercise the parallel system's component access against the same core-created objects.
        let mut app = App::new();
        crate::scripting::rules::rules_into(app.world_mut(), world);
        app.world_mut()
            .run_system_once(move |mut sounds: SoundObjects| {
                assert!(sounds.get_mut(amb, module).is_none(), "another area's sound is refused");
                sounds.set_in_world(module, false);
                assert!(sounds.get_mut(amb, area).unwrap().in_world, "a non-area is ignored");
                sounds.set_in_world(area, false);
                {
                    let sound = sounds.get_mut(amb, area).unwrap();
                    assert!(!sound.in_world && !sound.playing && sound.active);
                }
                sounds.set_in_world(area, true);
                let sound = sounds.get_mut(amb, area).unwrap();
                assert!(sound.in_world && !sound.playing && sound.active);
            })
            .unwrap();
    }
}
