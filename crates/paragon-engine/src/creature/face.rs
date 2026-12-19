//! A speaker's face moved with its voice, as the engine's FaceFX player does (issue #88; DAOLib #206 reads the files,
//! dev/ANIMATION.md "The face" the engine: PlayVO 0x00A5DA60, the face player 0x0084EEF0, the bone update 0x0084F550).
//!
//! A line's face is `<strref>_m.fxe` (or `_f`) of the install, an animation of the same name; the actor is the `.fxa`
//! the head's model names (MMHFacialAnimationBlueprintName, 6248; a head that names none has no lip-sync, and a line
//! with no `.fxe` plays its voice alone: there is no default flap). The animation's curves drive the actor's face
//! graph, whose bone targets give each master bone its difference from the reference pose (a turn and a move). The
//! clock is the voice's position, the frame clock without a sound. A line cut's face begins with its speak-line action
//! (the probe of #361 has the face player playing from there), on the frame clock until its voice is heard and on the
//! voice's position from then (`FxActorInstance::Tick` 0x00A0BAF0, which the player's `Update` 0x00850FB0 passes the
//! sound's position, or -1 until FMOD has one: [`Instance`]). The face starts the voice: its first tick whose time has
//! reached 0, a lead after the face began where the animation's first key is before 0, makes `Update` call
//! `SoundEventInstance::Start` on the sound attached (the `StartVoice` this system writes, which `audio::speak`
//! answers), and a looping face that finishes stops it and plays again. A speaker with no face to make starts its voice
//! at once (`PlayVoice` 0x00A5DA60's tail).
//!
//! The end (#353, #470; StopAnimation 0x0084EC40, the player's Update 0x00850FB0 and ApplyPose 0x0084F550; DAOLib
//! 69d990e, ANIMATION.md "The face"): the player ([`FaceRig`]'s core `FacePose`, one a figure) keeps what each bone was
//! last handed and a snapshot. The fade's start (+0x68) is written by a stop of a playing face (the last update's time,
//! the snapshot what the bones were last handed) and by `ApplyPose`'s tail when the face ran its length (0x008507A0),
//! so a face that ends on its own and one that is stopped both ease out linearly over 2 s, w = 1 - 0.5 d. StopVO
//! (0x00A5D360: the next line's, or the conversation's end) stops the face; a stop of one that has run its length
//! changes nothing, so its fade goes on from its start. A new face (`PlayAnimation` 0x0084EEF0, which stops the player
//! first) does not end a fade: the new face and the snapshot at the fade's weight go on the bones together, and what
//! the bones are handed then is the next stop's snapshot. A cancelled fade (StopVO's resetFace, `CancelFadeOut`
//! 0x0084E790) puts nothing more on, and a node keeps what it was last handed (`ObjectNode::SetFaceFXTransform`
//! 0x0055E000).
//!
//! The bind levels (`Object::SetFacialAnimationPlayer` 0x0054BCC0): the descendants of `Neck` at level 0, the
//! `headBase` under it and below at 1, the `mouthBase` under that and below at 2, those two named exactly
//! ([`bind_levels`]); a face plays at its player's level and moves the bones bound at or above it: a line's (PlayVO) at
//! 0, a cut's at its `FaHeadMove` byte, never looping (`ActionAnimateFace::Update` 0x007CE9A0, `PlayAnimation(..,
//! level, loop 0)`), and seeking with the cut (`SeekAnimation` 0x00850BB0).
//!
//! The output is bones: the node composes rotation = FaceFX x animated and translation = animated + FaceFX (ObjectNode
//! 0x0055E9D0), so it is written after the body's pose and the look-at (lookat.rs), not blended with them. The pose is
//! peeled off before the next frame's look-at, then put on again after it, so a bone nothing animates (the jaw, the
//! lips) does not gather it up.

use crate::audio::{CancelFadeOut, Hush, RestartVoice, Speaking, StartVoice, VoiceAnswered, VoiceSlot};
use crate::creature::figure::{FigureOf, HasFigure};
use crate::vector::ToGlam;
use bevy::app::AnimationSystems;
use bevy::audio::{AudioSink, AudioSinkPlayback};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use paragon_assets::{FaceActor, FaceSet, Index};
use paragon_core::animation::face::{
    FaceFrame, FacePose, HandedBone, Instance, Tick, Update as PlayerUpdate, bind_levels, clock_position,
    face_duration, head_base_subtree, step,
};
use paragon_formats::gff4;
use std::sync::{Arc, Mutex};

/// MMHFacialAnimationBlueprintName on a head's model.
const BLUEPRINT: u32 = 6248;

pub(crate) fn register(app: &mut App) {
    app.add_systems(
        PostUpdate,
        (
            (begin, clock)
                .chain()
                .after(crate::audio::VoiceDecideSet)
                .before(crate::audio::SpeakSet),
            restore.after(AnimationSystems).before(crate::creature::lookat::look_at),
            apply
                .after(crate::creature::lookat::look_at)
                .after(clock)
                .before(TransformSystems::Propagate),
        ),
    );
}

/// What a bone was given last: its transform before and as left.
#[derive(Clone, Copy)]
struct Applied {
    base: (Vec3, Quat),
    out: (Vec3, Quat),
}

/// A creature whose head has a face actor: the master bones' entities in the actor's order. A component of the
/// creature's figure (figure.rs).
#[derive(Component, Clone)]
pub struct FaceRig {
    actor: Arc<FaceActor>,
    bones: Vec<Option<Entity>>,
    /// The face player's pose: each actor bone's bind level (`BindBone` 0x0084EA30 by `SetFacialAnimationPlayer`'s
    /// three passes; None for a bone no pass reaches), what it was last handed, the snapshot and the fade.
    pose: FacePose,
    /// Of each actor bone, whether its node is the skeleton's `headBase` or under it (core's `head_base_subtree`): the
    /// nodes `Object::ResetHeadBaseNodeToRest` (0x00543410) puts at rest.
    head_base: Vec<bool>,
    applied: Vec<(Entity, Applied)>,
}

impl FaceRig {
    /// The emotion weights last written to the face's material (mml_fEmotionsMapWeight's slots), which it keeps while
    /// nothing is put on.
    pub fn emotions(&self) -> [f32; 8] {
        self.pose.emotions()
    }
}

/// A face animation playing on a creature, for the voice of a slot (or none: a cut's). Its pose is its figure's
/// [`FaceRig`]'s, which a fade outlives it in.
#[derive(Component)]
pub struct FacePlay {
    set: Arc<FaceSet>,
    anim: u32,
    slot: Option<VoiceSlot>,
    /// The face's instance (`FxActorInstance`): its clock, lead and local time.
    instance: Instance,
    /// The animation's end, where the local time is held once it has run its length.
    end: f32,
    /// A sound is attached and not yet started (+0x10): the face's first tick past local time 0 starts it.
    voice_pending: bool,
    /// `PlayAnimation`'s loop argument (+0x7C): `PlayVO` passes 0, so a voice's face never loops.
    looping: bool,
}

impl FacePlay {
    /// Whether it is a conversation's voice and still playing: what `AnimBase::IsVoiceFinished` (0x00A5D440) asks of
    /// the speaker's face player.
    pub fn plays_conversation_voice(&self) -> bool {
        self.slot == Some(VoiceSlot::Conversation) && self.instance.is_playing()
    }

    /// Whether it plays a voice's face, what `AnimBase::IsVoiceFinished` (0x00A5D440) asks of the face player.
    pub fn plays_voice(&self) -> bool {
        self.slot.is_some() && self.instance.is_playing()
    }

    /// The voice slot attached to this face playback, if any.
    pub(crate) fn slot(&self) -> Option<VoiceSlot> {
        self.slot
    }

    // `SeekAnimation` (0x00850BB0) is reached only through `ActionAnimateFace`'s seek path (the call at 0x007CEAA9),
    // which acts only in the cut player's state 5, never entered (conversation/cutscene.rs); so no face is ever sought,
    // and neither core nor the app has a seek (`PlayAnimAt` 0x00A0C370 is not ported).
}

/// The face player of a creature: its figure's [`FaceRig`]'s pose, given to `f`; nothing for a creature with none.
fn with_player(creature: &mut EntityWorldMut, f: impl FnOnce(&mut FacePose)) {
    let Some(figure) = creature.get::<HasFigure>().map(HasFigure::entity) else {
        return;
    };
    creature.world_scope(|world| {
        if let Some(mut rig) = world.get_mut::<FaceRig>(figure) {
            f(&mut rig.pose);
        }
    });
}

/// Whether the creature's face is playing: its instance there and not in state 2.
fn instance_playing(creature: &EntityWorldMut) -> bool {
    creature.get::<FacePlay>().is_some_and(|p| p.instance.is_playing())
}

/// Part of `FacialAnimationPlayer::PlayAnimation` (0x0084EEF0): the pose's half (core's `FacePose::play_animation`) on
/// a creature, and the voice and face the host holds: the player stopped first (`StopAnimation(0, 1)`, which snapshots
/// a face still playing and leaves a fade running), then `face` played at the player's bone level `level` (+0x80:
/// `PlayVO` plays at 0, every bound bone; a cut's face at its `FaHeadMove` byte). The stop's second argument is set, so
/// the voice attached to a face still playing (+0x10) is stopped (`SoundEventInstance::Stop` at 0x0084EE21): a cut's
/// face, or another slot's voice, played over a voice's face silences that voice. A face of the same slot was stopped
/// by its new line's `Speak` already ([`begin`]), its voice with it. With no `face` (its set has no such animation:
/// `PlayAnim` fails, 0x0084F02D, which leaves the instance in state 2) the stop and the level still stand, and the
/// player's face is left stopped: so for a cut's face ([`named`]) and for a line's (`begin`).
///
/// Left: the empty names (0x0084EF2C, 0x0084EF39), which no caller passes (`PlayVoice` tests both at 0x00A5DC5B and
/// 0x00A5DC69, `ActionAnimateFace::Update` at 0x007CE9E6 and 0x007CE9F0); a player with no actor instance (0x0084EF72),
/// a figure with no [`FaceRig`], which [`with_player`] does nothing for.
pub fn play_animation(creature: &mut EntityWorldMut, face: Option<FacePlay>, level: i32) {
    let playing = instance_playing(creature);
    let slot = creature.get::<FacePlay>().and_then(|p| p.slot);
    let mut stopped = false;
    with_player(creature, |pose| stopped = pose.play_animation(playing, level));
    if let Some(slot) = slot.filter(|_| stopped) {
        creature.world_scope(|world| {
            world.write_message(Hush(slot));
        });
    }
    match face {
        Some(face) => {
            creature.insert(face);
        }
        None => {
            creature.remove::<FacePlay>();
        }
    }
}

/// Part of `FacialAnimationPlayer::StopAnimation` (0x0084EC40): the pose's stop (core's `FacePose::stop_animation`) on
/// a creature, and the voice and instance the host holds; `rest` its first argument (+0x7D), then `CancelFadeOut`
/// (0x0084E790) where `cancel_fade`: a face still playing is snapshotted to ease out from the last update; one that has
/// run its length keeps the fade it began. With `stop_voice` (its second argument) the voice of a face still playing is
/// stopped (`SoundEventInstance::Stop` at 0x0084EE21). The face is taken away.
pub fn stop_animation(creature: &mut EntityWorldMut, rest: bool, stop_voice: bool, cancel_fade: bool) {
    let playing = instance_playing(creature);
    let slot = creature.get::<FacePlay>().and_then(|p| p.slot);
    let mut stopped = false;
    with_player(creature, |pose| {
        stopped = pose.stop_animation(playing, rest);
        if cancel_fade {
            pose.cancel_fade_out();
        }
    });
    if let Some(slot) = slot.filter(|_| stopped && stop_voice) {
        creature.world_scope(|world| {
            world.write_message(Hush(slot));
        });
    }
    creature.remove::<FacePlay>();
}

/// Part of `GraphicsStructures::Object::ResetHeadBaseNodeToRest` (0x00543410): the creature's figure's face rig handed
/// to the pose's reset: the FaceFX turn and move
/// of its `headBase` node and of every node under it made none (core's `FacePose::reset_head_base_node_to_rest`), so
/// those bones are as their animation has them until a face is handed to them again. Nothing for a figure with no
/// [`FaceRig`].
pub fn reset_head_base_node_to_rest(creature: &mut EntityWorldMut) {
    let Some(figure) = creature.get::<HasFigure>().map(HasFigure::entity) else {
        return;
    };
    creature.world_scope(|world| {
        if let Some(mut rig) = world.get_mut::<FaceRig>(figure) {
            let rig = &mut *rig;
            rig.pose.reset_head_base_node_to_rest(&rig.head_base);
        }
    });
}

struct FaceActorsCache(Mutex<paragon_assets::cache::LruCache<String, Option<Arc<FaceActor>>>>);
struct FaceBlueprintCache(Mutex<paragon_assets::cache::LruCache<String, Option<String>>>);
struct FaceSetsCache(Mutex<paragon_assets::cache::LruCache<String, Option<Arc<FaceSet>>>>);

fn new_lru<T>(max_entries: usize) -> Mutex<paragon_assets::cache::LruCache<String, Option<T>>> {
    Mutex::new(paragon_assets::cache::LruCache::with_max_entries(
        paragon_assets::cache::ram_scaled_entries(max_entries),
    ))
}

/// A value of the install cached in a per-install bounded LRU, by a name without case.
fn cached<T: Clone>(
    store: &Mutex<paragon_assets::cache::LruCache<String, Option<T>>>,
    name: &str,
    read: impl FnOnce() -> Option<T>,
) -> Option<T> {
    let key = if name.bytes().any(|b| b.is_ascii_uppercase()) {
        std::borrow::Cow::Owned(name.to_ascii_lowercase())
    } else {
        std::borrow::Cow::Borrowed(name)
    };
    if let Some(hit) = store.lock().ok().and_then(|mut map| map.get(key.as_ref()).cloned()) {
        return hit;
    }
    let value = read();
    if let Ok(mut map) = store.lock() {
        map.insert(key.into_owned(), value.clone(), 0);
    }
    value
}

/// An actor of the install by its file name.
fn actor(install: &Index, name: &str) -> Option<Arc<FaceActor>> {
    let cache = install.kept(|| FaceActorsCache(new_lru(64)));
    cached(&cache.0, name, || {
        let file = if name.contains('.') {
            name.to_owned()
        } else {
            format!("{name}.fxa")
        };
        let read = install.read(&file).and_then(|b| FaceActor::parse(&b));
        read.map_err(|e| warn!("{file}: {e}")).ok().map(Arc::new)
    })
}

/// The actor a head model names, where it names one.
fn blueprint(install: &Index, model: &str) -> Option<String> {
    let cache = install.kept(|| FaceBlueprintCache(new_lru(512)));
    cached(&cache.0, model, || {
        let bytes = install.read(&format!("{model}.mmh")).ok()?;
        let file = gff4::File::parse(&bytes).ok()?;
        file.root()?.string(BLUEPRINT).filter(|n| !n.is_empty())
    })
}

/// The face rig of a creature drawn with these models and bones (by name in lower case), where one of its models names
/// an actor: the first model whose blueprint has one (`ModelHierarchyReader::ReadObjectBlueprint` 0x00595E90 reads
/// `MMHFacialAnimationBlueprintName` of every model; `ObjectBlueprint::Instantiate` 0x00568590 makes the face player
/// for the first that has an actor, whatever the model's name).
pub fn rig(
    install: &Index,
    models: &[String],
    bones: &HashMap<String, Entity>,
    parent_of: &HashMap<String, String>,
    written: &HashMap<String, String>,
) -> Option<FaceRig> {
    let name = models.iter().find_map(|m| blueprint(install, m))?;
    let actor = actor(install, &name)?;
    // The skeleton's nodes (lower case) and their parents, for the three bind passes, which take the names as written.
    let names: Vec<&String> = bones.keys().collect();
    let index: HashMap<&str, usize> = names.iter().enumerate().map(|(i, n)| (n.as_str(), i)).collect();
    let parents: Vec<Option<usize>> = names
        .iter()
        .map(|n| parent_of.get(*n).and_then(|p| index.get(p.as_str()).copied()))
        .collect();
    let as_written: Vec<&String> = names.iter().map(|n| written.get(*n).unwrap_or(n)).collect();
    let Some(node_levels) = bind_levels(&as_written, &parents) else {
        debug!("face {name}: no Neck node, the face player is not bound");
        return None;
    };
    let node_under_head_base = head_base_subtree(&as_written, &parents);
    let actor_bones = actor.bone_names();
    let mut found = Vec::with_capacity(actor_bones.len());
    let mut levels = Vec::with_capacity(actor_bones.len());
    let mut head_base = Vec::with_capacity(actor_bones.len());
    let mut found_count = 0usize;
    for b in actor_bones {
        let lower = b.to_ascii_lowercase();
        let key = lower.strip_prefix("default_").unwrap_or(&lower);
        let entity = bones.get(key).copied();
        if entity.is_some() {
            found_count += 1;
        }
        found.push(entity);
        let node = index.get(key).copied();
        levels.push(node.and_then(|n| node_levels[n]));
        head_base.push(node.is_some_and(|n| node_under_head_base[n]));
    }
    debug!("face {name}: {found_count} of {} bones found", found.len());
    Some(FaceRig {
        actor,
        bones: found,
        pose: FacePose::new(levels),
        head_base,
        applied: Vec::new(),
    })
}

/// A line's animation set of the install: `<line>.fxe`.
fn set_of(install: &Index, line: &str) -> Option<Arc<FaceSet>> {
    let cache = install.kept(|| FaceSetsCache(new_lru(256)));
    cached(&cache.0, line, || {
        let file = format!("{line}.fxe");
        let bytes = install.read(&file).ok()?;
        FaceSet::parse(&bytes)
            .map_err(|e| warn!("{file}: {e}"))
            .ok()
            .map(Arc::new)
    })
}

/// What a speaker's face player will do with a line's voice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceTiming {
    /// The face animation's duration (`FacialAnimationPlayer::GetAnimDuration` 0x0084E8B0), the line's length while it
    /// plays.
    pub duration: f32,
}

/// The speakers' face rigs and the install, for the dialogue to ask what a line's face will be.
#[derive(bevy::ecs::system::SystemParam)]
pub struct FaceLookup<'w, 's> {
    install: Res<'w, crate::world::level::Install>,
    speakers: Query<'w, 's, &'static HasFigure>,
    objects: crate::scripting::ObjectDrawings<'w, 's>,
    rigs: Query<'w, 's, (), With<FaceRig>>,
}

impl FaceLookup<'_, '_> {
    /// The face a voice clip of this speaker gets, as `begin` would start it: none for a speaker with no face rig or a
    /// line with no `.fxe` animation of its exact name (the voice then sounds at once and is the line's length).
    pub fn timing(&self, speaker: u32, line: &str) -> Option<FaceTiming> {
        let figure = self.speakers.get(self.objects.entity(speaker)?).ok()?;
        if !self.rigs.contains(figure.entity()) {
            return None;
        }
        let set = set_of(&self.install.0, line)?;
        let anim = set.find(line)?;
        Some(FaceTiming {
            duration: face_duration(set.anim_start(anim), set.anim_end(anim)),
        })
    }
}

/// A face animation by the name of its `.fxe`: a cut's ActionAnimateFace (its name is the line's, cutscene.rs's
/// ANIMATE_FACE; played with [`play_animation`] at its `FaHeadMove` byte, 0 or 1; it never loops), whose clock is its
/// first update's; with no such `.fxe` none (the manager's set load, slot 0x20 at 0x007CEA0A, fails and the player is
/// not asked). A set with no animation of that exact name (`PlayAnim` 0x00A0C0A0 compares the names as they are,
/// 0x00A0C304) is `Some(None)`: the player's `PlayAnimation` runs, which stops its face, and nothing plays.
pub fn named(install: &Index, name: &str) -> Option<Option<FacePlay>> {
    let name = name.strip_suffix(".fxe").unwrap_or(name);
    let set = set_of(install, name)?;
    let Some(anim) = set.find(name) else {
        return Some(None);
    };
    Some(Some(FacePlay {
        instance: Instance::play(set.anim_start(anim), set.anim_end(anim)),
        end: set.anim_end(anim),
        voice_pending: false,
        set,
        anim,
        slot: None,
        looping: false,
    }))
}

/// Part of `AnimBase::PlayVoice` (0x00A5DA60) and `StopVoice` (0x00A5D360): a voice `PlayVoice` let through
/// (`audio::speak`'s answer, [`VoiceAnswered`]) starts its speaker's face; a voice stopped stops it. A cut line's voice
/// (`ActionSpeakLine::Update` 0x007CF840, which hands it to its actor's own player at the line's `faHeadMove`) is
/// answered the same way and begins here too: the face is the one of the drawing the voice names
/// ([`crate::audio::SpeakerEntities::face_owner`]) at the voice's level.
#[allow(clippy::too_many_arguments)]
fn begin(
    mut commands: Commands,
    install: Res<crate::world::level::Install>,
    mut answered: MessageReader<VoiceAnswered>,
    mut hushes: MessageReader<Hush>,
    mut stops: MessageReader<paragon_core::animation::play::StopVoice>,
    mut cancels: MessageReader<CancelFadeOut>,
    mut cancelled: Local<Vec<VoiceSlot>>,
    mut starts: MessageWriter<StartVoice>,
    speakers: Query<(Entity, &HasFigure)>,
    entities: crate::audio::SpeakerEntities,
    rigs: Query<(), With<FaceRig>>,
    playing: Query<(Entity, &FacePlay)>,
) {
    if cancels.is_empty() && hushes.is_empty() && answered.is_empty() && stops.is_empty() {
        return;
    }
    let resolve_speaker = |who: u32| entities.entity(who);
    // StopVO: `StopAnimation(0, 1)` (slot 0x1C, CALL EAX at 0x00A5D396), then `CancelFadeOut` (slot 0x20) where its
    // resetFace is set (0x00A5D39D to 0x00A5D3AB), which ends the fade: the face is left as it was last put on.
    cancelled.clear();
    cancelled.extend(cancels.read().map(|c| c.0));
    let cancelled = cancelled.as_slice();
    let stop = |commands: &mut Commands, e: Entity, p: &FacePlay, rest: bool| {
        let cancel_fade = p.slot.is_some_and(|slot| cancelled.contains(&slot));
        // The stop's voice argument is set, but the voice is the one this Hush already stops.
        commands.entity(e).queue_silenced(move |mut creature: EntityWorldMut| {
            stop_animation(&mut creature, rest, false, cancel_fade);
        });
    };
    for Hush(slot) in hushes.read() {
        // A cutscene slot's Hush without fade cancellation comes from a skip-marker jump
        // (`ActionSpeakLine::Stop` 0x007CE660: `StopAnimation(true, true)`), snapping the face to rest.
        let rest = slot.is_cutscene() && !cancelled.contains(slot);
        for (e, p) in &playing {
            if p.slot == Some(*slot) {
                stop(&mut commands, e, p, rest);
            }
        }
    }
    // `AnimBase::StopVoice` (0x00A5D360) asked of an object: its face stopped, reset at once where its cancelFade is set.
    for &paragon_core::animation::play::StopVoice { object, cancel_fade } in stops.read() {
        if let Some(e) = resolve_speaker(object).filter(|&e| playing.contains(e)) {
            commands.entity(e).queue_silenced(move |mut creature: EntityWorldMut| {
                stop_animation(&mut creature, false, false, cancel_fade);
            });
        }
    }
    for answer in answered.read().filter(|a| a.stopped_previous) {
        let s = &answer.speak;
        let speaker_entity = entities.face_owner(s);
        let level = s.face_level;
        for (e, p) in &playing {
            if p.slot == Some(s.slot) || speaker_entity == Some(e) {
                stop(&mut commands, e, p, false);
            }
        }
        // AnimBase::PlayVoice stops the old animation before a non-keeping
        // request tries Resolve. A failure leaves no new face to start.
        if !answer.started {
            continue;
        }
        // A speaker with no face to play starts its voice at once (`PlayVoice` 0x00A5DCFB, in the same call: its five
        // face tests each fall to `Start(0, 0)` at 0x00A5DCF1, so no jaw motion and no generic talk clip; `ShowLine`
        // still plays the line's `ConversationLineAnimation` 0x0068E96E and the look-at). One that names neither a
        // drawing nor a script object was started by `audio::speak` already.
        if !s.has_face_owner() {
            continue;
        }
        let line = s.clip.line.as_str();
        let face = speaker_entity
            .and_then(|e| speakers.get(e).ok())
            .filter(|(_, figure)| rigs.contains(figure.entity()))
            .and_then(|(entity, ..)| {
                let set = set_of(&install.0, line)?;
                let Some(anim) = set.find(line) else {
                    // The set loaded (slot 0x20 at 0x00A5DCA0), so the player's `PlayAnimation` runs (0x00A5DCD4): it
                    // stops the face the player has, then its `PlayAnim` fails and the voice starts at once.
                    commands
                        .entity(entity)
                        .queue_silenced(move |mut creature: EntityWorldMut| {
                            play_animation(&mut creature, None, level);
                        });
                    return None;
                };
                Some((entity, set, anim))
            });
        // faceSync is set in play: `EclipseGame` +0x254, the frame rate only the `capturemovie` option sets, is 0
        // (0x0068E8D2).
        let voice = match paragon_core::audio::voice_play::play_voice_start(face.is_some(), true) {
            paragon_core::audio::voice_play::VoiceStart::Face { voice } => voice,
            paragon_core::audio::voice_play::VoiceStart::Now => {
                debug!(
                    "face {line}: speaker {:?} has no face or the line no animation, the voice alone",
                    s.speaker
                );
                starts.write(StartVoice { slot: s.slot });
                continue;
            }
        };
        let Some((entity, set, anim)) = face else { continue };
        debug!("face {line}: {:.1} s", set.anim_end(anim));
        let face = FacePlay {
            instance: Instance::play(set.anim_start(anim), set.anim_end(anim)),
            end: set.anim_end(anim),
            voice_pending: voice,
            set,
            anim,
            slot: Some(s.slot),
            looping: false,
        };
        commands
            .entity(entity)
            .queue_silenced(move |mut creature: EntityWorldMut| play_animation(&mut creature, Some(face), level));
    }
}

/// The face's pose of a bone as `ApplyPose` hands it to the node: the turn from the reference {x, z, y, -w} and the
/// move (DAOLib's `nodeRotation` and `positionDelta`).
fn handed(bone: &paragon_assets::FaceBone) -> HandedBone {
    HandedBone {
        turn: paragon_core::math::Quat::from_array(bone.node_rotation),
        moved: paragon_core::math::Vec3::from_array(bone.position_delta),
    }
}

/// Each face player's update (`FacialAnimationPlayer::Update` 0x00850FB0, driven by
/// `IGraphicsInternal::TickScene` 0x0052A090 with `g_graphics->sceneTime` = `Time<Real>`): a face playing is ticked at
/// its time (the voice's position once it is heard, else the real clock less the lead), its first tick past 0 starts
/// the voice, and its pose is put on with the fade's snapshot; one that has run its length is held until its voice is
/// stopped (`begin`) while its fade eases out; with no face playing, the fade alone.
#[allow(clippy::too_many_arguments)]
fn clock(
    time: Res<Time<Real>>,
    voices: Query<(Entity, &Speaking, Option<&crate::audio::MixerVoice>)>,
    sinks: Query<&AudioSink>,
    mixer: Option<Res<crate::audio::mixer::Mixer>>,
    figures: Query<&HasFigure>,
    shown: Query<&Visibility>,
    mut rigs: Query<(&FigureOf, &mut FaceRig)>,
    mut playing: Query<(Entity, &mut FacePlay)>,
    mut starts: MessageWriter<StartVoice>,
    mut restarts: MessageWriter<RestartVoice>,
    mut bones_scratch: Local<Vec<HandedBone>>,
) {
    let now = time.elapsed_secs_f64();
    for (of, mut rig) in &mut rigs {
        let mut play = playing.get_mut(of.0).ok().map(|(_, play)| play);
        let instance_playing = play.as_ref().is_some_and(|p| p.instance.is_playing());
        let (what, w) = rig.bypass_change_detection().pose.update(now, instance_playing);
        if what == PlayerUpdate::Nothing {
            continue;
        }
        let rig = &mut *rig;
        // `ApplyPose`'s gate (0x0084F56D, `Object::MarkDirtyIfShown` 0x00542980: the object shown and not suppressed):
        // the creature's own `Visibility`, which `show_active` and a cut's ChangeVisibility hide it by. Paragon keeps
        // no flag word of the object: a creature hidden is one whose nodes `OnFlagsChanged` (0x005489A0) hides, flag 1
        // clear or flag 2 set.
        let shown = !matches!(shown.get(of.0), Ok(Visibility::Hidden));
        match what {
            // `ApplyPose(0, w, 1, 0)` at 0x0085106E: the rest pose once, its time unused.
            PlayerUpdate::Rest => rig.pose.apply_pose(shown, 0.0, w, None, false),
            PlayerUpdate::Fade => rig.pose.apply_pose(shown, now, w, None, false),
            PlayerUpdate::Nothing => {}
            PlayerUpdate::Face => {
                let Some(play) = play.as_mut() else { continue };
                let heard = play.slot.and_then(|slot| {
                    let (entity, _, mv) = voices.iter().find(|(_, s, _)| s.0 == slot)?;
                    if let Some(mv) = mv {
                        let mixer = mixer.as_deref()?;
                        mv.voices.iter().find_map(|&id| {
                            mixer
                                .live_entity(id)
                                .and_then(|e| sinks.get(e).ok())
                                .map(|s| s.position().as_secs_f32())
                                .or_else(|| mixer.position_ms(id).map(|ms| ms as f32 * 0.001))
                        })
                    } else {
                        sinks.get(entity).ok().map(|s| s.position().as_secs_f32())
                    }
                });
                // The voice's position is the clock unless the manager's ignore flag (0x0084D370) is set, which only
                // the `capturemovie` option does: never here. The position is the face's own sound's (the player's
                // +0x10, 0x008510DE): while that waits for this face to start it, the voice sounding in its slot is
                // the line's before, which `speak` stops only after this system.
                let position = clock_position(heard, !play.voice_pending, false).unwrap_or(-1.0);
                let tick = play.instance.tick(now, position);
                let acts = step(tick, true, play.looping, play.voice_pending);
                if acts.voice_start
                    && let Some(slot) = play.slot
                {
                    play.voice_pending = false;
                    starts.write(StartVoice { slot });
                }
                // The pose at the tick's time, the finishing tick's included (`Tick` 0x00A0BAF0 evaluates before it
                // checks the end), with the snapshot; a face that ran its length takes the snapshot and begins its
                // fade (`ApplyPose`'s last argument, `tick == 2` at 0x0085119B). An animation the set has always
                // evaluates.
                if let Some(face) = rig.actor.evaluate(&play.set, play.anim, play.instance.local_time()) {
                    bones_scratch.clear();
                    bones_scratch.extend(face.bones.iter().map(handed));
                    let frame = FaceFrame {
                        bones: &bones_scratch,
                        emotions: &face.emotions,
                    };
                    rig.pose.apply_pose(shown, now, w, Some(frame), tick == Tick::Finished);
                }
                if acts.restart {
                    // 0x008511D2: the voice stopped and the animation played again (`PlayAnim`, not `PlayAnimation`:
                    // the player is not stopped, so the fade the finish began goes on under the face played again),
                    // which starts the voice anew.
                    if let Some(slot) = play.slot {
                        restarts.write(RestartVoice(slot));
                    }
                    play.instance = Instance::play(play.set.anim_start(play.anim), play.end);
                    play.voice_pending = play.slot.is_some();
                }
            }
        }
    }
    for (entity, mut play) in &mut playing {
        if figures.get(entity).is_ok_and(|figure| rigs.contains(figure.entity())) {
            continue;
        }
        // No face player to start the voice it waits for.
        if let (true, Some(slot)) = (play.voice_pending, play.slot) {
            play.voice_pending = false;
            starts.write(StartVoice { slot });
        }
    }
}

/// Last frame's face taken off the bones the animation did not write anew.
fn restore(mut rigs: Query<&mut FaceRig>, mut bones: Query<&mut Transform, Without<FaceRig>>) {
    for mut rig in &mut rigs {
        if rig.applied.is_empty() {
            continue;
        }
        for (bone, applied) in rig.bypass_change_detection().applied.drain(..).rev() {
            let Ok(mut t) = bones.get_mut(bone) else { continue };
            if applied.out.1 != applied.base.1 && t.rotation == applied.out.1 {
                t.rotation = applied.base.1;
            }
            if applied.out.0 != applied.base.0 && t.translation == applied.out.0 {
                t.translation = applied.base.0;
            }
        }
    }
}

/// Each node's FaceFX turn and move put on its bone (`ObjectNode::UpdateWorldTransform` 0x0055E9D0): rotation = FaceFX
/// x animated, translation = animated + FaceFX. A node keeps what it was handed, so this goes on every frame, a face
/// playing or not; a bone with none (never handed a face, or put at rest since: no turn, no move) is left as it is.
pub(crate) fn apply(
    mut rigs: Query<(&mut FaceRig, Option<&crate::creature::pose_gate::PoseGate>)>,
    mut bones: Query<&mut Transform, Without<FaceRig>>,
) {
    for (mut rig, gate) in &mut rigs {
        if gate.is_some_and(crate::creature::pose_gate::PoseGate::is_held) {
            continue;
        }
        let rig = rig.bypass_change_detection();
        for (bone, entry) in rig.bones.iter().zip(rig.pose.bones()) {
            let Some(bone) = *bone else { continue };
            if entry.node == HandedBone::UNSET || entry.node == HandedBone::REST {
                continue;
            }
            let Ok(mut t) = bones.get_mut(bone) else { continue };
            let base = (t.translation, t.rotation);
            // As the engine hands it to the node (the turn from the reference, {x, z, y, -w}): the model's nodes
            // take it as they are. The turn in the actor's own axes (`rotation_delta`) turned the head about the
            // wrong axis when tried (Jowan's head swung sideways, its mouth hardly opened).
            let out = (base.0 + entry.node.moved.glam(), entry.node.turn.glam() * base.1);
            let same_rot = out.1 == base.1 || out.1 == -base.1;
            if out.0 == base.0 && same_rot {
                continue;
            }
            if out.0 != base.0 {
                t.translation = out.0;
            }
            if !same_rot {
                t.rotation = out.1;
            }
            rig.applied.push((bone, Applied { base, out }));
        }
    }
}

#[cfg(test)]
pub(crate) fn attach_synthetic_face(world: &mut World, creature: Entity, slot: Option<VoiceSlot>) -> Entity {
    struct Buf(Vec<u8>);
    impl Buf {
        fn new(magic: [u8; 4]) -> Self {
            Self(magic.to_vec())
        }
        fn u16(&mut self, v: u16) {
            self.0.extend_from_slice(&v.to_le_bytes());
        }
        fn u32(&mut self, v: u32) {
            self.0.extend_from_slice(&v.to_le_bytes());
        }
        fn f32(&mut self, v: f32) {
            self.0.extend_from_slice(&v.to_le_bytes());
        }
        fn string(&mut self, s: &str) {
            self.u32(s.len() as u32);
            self.0.extend_from_slice(s.as_bytes());
        }
        fn header(&mut self, versions: &[(&str, u16)], names: &[&str]) {
            self.u32(1710);
            self.string("Bioware Edmonton");
            self.string("Dragon Age");
            self.u32(1);
            self.u16(1);
            self.u32(1);
            self.u32(0);
            self.u32(versions.len() as u32);
            for &(class, ver) in versions {
                self.string(class);
                self.u16(ver);
            }
            self.u32(names.len() as u32);
            for &name in names {
                self.string(name);
            }
        }
    }

    let mut fxa = Buf::new(*b"FACE");
    fxa.header(
        &[
            ("FxActor", 3),
            ("FxMasterBoneList", 2),
            ("FxBone", 0),
            ("FxCompiledFaceGraph", 0),
            ("FxAnimGroup", 0),
            ("FxName", 1),
            ("FxLinkFnParameters", 1),
        ],
        &[
            "synth",
            "Jaw",
            "open",
            "jaw_bone",
            "emo",
            "Material parameter index",
            "Default",
        ],
    );
    fxa.u32(0);
    fxa.u32(0);
    fxa.u32(1);
    fxa.u32(1);
    for f in [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0] {
        fxa.f32(f);
    }
    for f in [1.0, 0.0, 0.0, 0.0] {
        fxa.f32(f);
    }
    fxa.u32(0);
    fxa.f32(1.0);
    fxa.u32(1);
    fxa.u32(1);
    fxa.u32(1);
    for f in [10.0, 20.0, 30.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] {
        fxa.f32(f);
    }
    fxa.u32(3);
    // node 0: open
    fxa.u32(0);
    fxa.u32(2);
    for f in [0.0, 0.0, 1.0, 1.0] {
        fxa.f32(f);
    }
    for _ in 0..3 {
        fxa.u32(0);
    }
    // node 1: jaw_bone <- linear(2.0) from open
    fxa.u32(4);
    fxa.u32(3);
    for f in [0.0, 0.0, 1.0, 1.0] {
        fxa.f32(f);
    }
    fxa.u32(0);
    fxa.u32(1);
    fxa.u32(0);
    fxa.u32(1);
    fxa.u32(1);
    fxa.f32(2.0);
    fxa.u32(0);
    // node 2: emo <- linear(1.0) from open, slot 3
    fxa.u32(8);
    fxa.u32(4);
    for f in [0.0, 0.0, 1.0, 1.0] {
        fxa.f32(f);
    }
    fxa.u32(0);
    fxa.u32(1);
    fxa.u32(0);
    fxa.u32(1);
    fxa.u32(0);
    fxa.u32(1);
    fxa.u32(5);
    fxa.u32(0);
    fxa.u32(3);
    fxa.f32(0.0);
    fxa.u32(0);
    // node map
    fxa.u32(1);
    fxa.u32(0);
    fxa.u32(1);
    fxa.string("open");
    fxa.u32(0);
    // default group, groups, phonemes
    fxa.u32(6);
    fxa.u32(0);
    fxa.u32(0);
    fxa.u32(0);
    fxa.u32(0);

    let mut fxe = Buf::new(*b"BIOE");
    fxe.header(
        &[
            ("FxAnimSet", 0),
            ("FxAnim", 6),
            ("FxAnimCurve", 1),
            ("FxAnimGroup", 0),
            ("FxName", 1),
        ],
        &["synth_line", "Default", "open"],
    );
    fxe.u32(0);
    fxe.u32(0);
    fxe.u32(1);
    fxe.u32(1);
    fxe.u32(1);
    fxe.u32(0);
    fxe.u32(1);
    fxe.u32(2);
    fxe.u32(paragon_formats::face_fx::Interpolation::Linear as u32);
    fxe.u32(2);
    for (t, v) in [(0.0f32, 0.5f32), (2.0, 1.0)] {
        fxe.f32(t);
        fxe.f32(v);
        fxe.f32(0.0);
        fxe.f32(0.0);
    }
    fxe.u32(1);
    fxe.u32(2);
    fxe.f32(0.0);
    fxe.f32(0.0);
    fxe.u32(0);
    fxe.string("");
    fxe.string("");
    fxe.u32(0xFFFF_FFFF);

    let actor = Arc::new(FaceActor::parse(&fxa.0).expect("synthetic actor"));
    let set = Arc::new(FaceSet::parse(&fxe.0).expect("synthetic set"));
    let bone_count = actor.bone_names().len();
    let mut pose = FacePose::new(vec![Some(0); bone_count]);
    pose.play_animation(false, 0);
    let figure = world
        .spawn((
            FigureOf(creature),
            FaceRig {
                actor,
                bones: vec![None; bone_count],
                pose,
                head_base: vec![false; bone_count],
                applied: Vec::new(),
            },
        ))
        .id();
    world.entity_mut(creature).insert((
        Visibility::Inherited,
        FacePlay {
            instance: Instance::play(0.0, set.anim_end(0)),
            end: set.anim_end(0),
            voice_pending: false,
            set,
            anim: 0,
            slot,
            looping: false,
        },
    ));
    figure
}

#[cfg(test)]
impl FaceRig {
    pub(crate) fn is_at_rest(&self) -> bool {
        self.pose.bones().iter().all(|b| b.node == HandedBone::REST) && self.pose.emotions() == [0.0; 8]
    }
}

#[cfg(test)]
pub(crate) fn tick_face_clock(world: &mut World) {
    world.init_resource::<Time<Real>>();
    world.init_resource::<Messages<StartVoice>>();
    world.init_resource::<Messages<RestartVoice>>();
    world.run_system_cached(clock).expect("face clock");
}

#[cfg(test)]
pub(crate) fn attach_line_face(world: &mut World, creature: Entity, install: &Index) {
    let actor = actor(install, "humanmale.fxa").expect("actor");
    let set = set_of(install, "36454_m").expect("line");
    let anim = set.find("36454_m").expect("animation");
    let bone_count = actor.bone_names().len();
    world.spawn((
        FigureOf(creature),
        FaceRig {
            actor,
            bones: vec![None; bone_count],
            pose: FacePose::new(vec![Some(0); bone_count]),
            head_base: vec![false; bone_count],
            applied: Vec::new(),
        },
    ));
    world.entity_mut(creature).insert(FacePlay {
        instance: Instance::play(-0.15, set.anim_end(anim)),
        end: set.anim_end(anim),
        voice_pending: true,
        set,
        anim,
        slot: Some(VoiceSlot::Conversation),
        looping: false,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ReadObjectBlueprint 0x00595E90 and Instantiate 0x00568590 take the actor from
    /// field 6248 regardless of the resource name. Both models carry the same MMH.
    #[test]
    fn clip_sites_actor_does_not_require_a_head_filename() {
        let Some(game) = crate::test_support::install() else {
            return;
        };
        let index = Index::build(&std::env::temp_dir().join("paragon-clip-sites-face"), None, None).unwrap();
        let mmh = game.read("hm_uhm_basa_0.mmh").unwrap();
        index.add_virtual_file("test", "a_uhm_actor.mmh", mmh.clone());
        index.add_virtual_file("test", "actor.mmh", mmh);
        index.add_virtual_file("test", "humanmale.fxa", game.read("humanmale.fxa").unwrap());
        let mut bones = HashMap::default();
        bones.insert("neck".to_owned(), Entity::PLACEHOLDER);
        bones.insert("jawbone".to_owned(), Entity::PLACEHOLDER);
        let mut parents = HashMap::default();
        parents.insert("jawbone".to_owned(), "neck".to_owned());
        let mut written = HashMap::default();
        written.insert("neck".to_owned(), "Neck".to_owned());
        let make = |model: &str| rig(&index, &[model.to_owned()], &bones, &parents, &written);
        assert!(make("a_uhm_actor").is_some());
        assert!(make("actor").is_some());
    }

    /// The install's own files, where this machine has them: Jowan's line moves the face of the head's actor, and its
    /// jaw goes down (a turn about the jaw bone's own axis, not a swing).
    #[test]
    fn a_line_of_the_mage_origin_moves_the_jaw() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        assert_eq!(blueprint(&install, "hm_uhm_basa_0").as_deref(), Some("humanmale.fxa"));
        assert!(blueprint(&install, "hm_hed_dcpa_0").is_none());
        let actor = actor(&install, "humanmale.fxa").expect("actor");
        let set = set_of(&install, "36454_m").expect("line");
        let anim = set.find("36454_m").expect("animation");
        assert!(set.anim_end(anim) > 3.0);
        let jaw = actor
            .bone_names()
            .iter()
            .position(|b| b.eq_ignore_ascii_case("default_jawBone"))
            .expect("jaw");
        let moved = (0..30)
            .filter_map(|i| actor.evaluate(&set, anim, i as f32 * 0.1))
            .any(|f| f.bones[jaw].node_rotation[..3].iter().any(|v| v.abs() > 0.01));
        assert!(moved, "the jaw never turned");
    }

    /// Idle face rigs must not be spuriously marked changed by `clock`, `restore`, or `apply`.
    #[test]
    fn idle_face_rig_is_not_dirtied_each_frame() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let actor = actor(&install, "humanmale.fxa").expect("actor");
        let bone_count = actor.bone_names().len();
        let mut app = App::new();
        app.init_resource::<Time<Real>>()
            .add_message::<StartVoice>()
            .add_message::<RestartVoice>()
            .add_systems(Update, (clock, restore, apply).chain());
        let bone = app.world_mut().spawn(Transform::IDENTITY).id();
        let creature = app.world_mut().spawn(Visibility::Inherited).id();
        let mut bones = vec![None; bone_count];
        if !bones.is_empty() {
            bones[0] = Some(bone);
        }
        let figure = app
            .world_mut()
            .spawn((
                FigureOf(creature),
                FaceRig {
                    actor,
                    bones,
                    pose: FacePose::new(vec![Some(0); bone_count]),
                    head_base: vec![false; bone_count],
                    applied: Vec::new(),
                },
            ))
            .id();
        app.update();
        let rig_tick = app.world().entity(figure).get_ref::<FaceRig>().unwrap().last_changed();
        let bone_tick = app.world().entity(bone).get_ref::<Transform>().unwrap().last_changed();
        app.update();
        assert_eq!(
            app.world().entity(figure).get_ref::<FaceRig>().unwrap().last_changed(),
            rig_tick
        );
        assert_eq!(
            app.world().entity(bone).get_ref::<Transform>().unwrap().last_changed(),
            bone_tick
        );
    }

    /// `IGraphicsInternal::TickScene` (0x0052A090:1350) drives every `FacialAnimationPlayer` on `g_graphics->sceneTime`
    /// (`Time<Real>`), so world and dialogue faces continue ticking and emitting `StartVoice` even while
    /// `Time<Virtual>` is paused.
    #[test]
    fn world_creature_face_ticks_on_real_time_while_virtual_clock_is_paused() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut app = App::new();
        app.init_resource::<Time<Virtual>>()
            .init_resource::<Time<Real>>()
            .add_message::<StartVoice>()
            .add_message::<RestartVoice>()
            .add_systems(Update, clock);
        app.world_mut().resource_mut::<Time<Virtual>>().pause();
        let creature = app.world_mut().spawn(Visibility::Inherited).id();
        attach_line_face(app.world_mut(), creature, &install);
        app.update();
        assert!(app.world().resource::<Messages<StartVoice>>().is_empty());
        app.world_mut()
            .resource_mut::<Time<Real>>()
            .advance_by(std::time::Duration::from_millis(250));
        app.update();
        let starts: Vec<VoiceSlot> = app
            .world()
            .resource::<Messages<StartVoice>>()
            .iter_current_update_messages()
            .map(|m| m.slot)
            .collect();
        assert_eq!(starts, vec![VoiceSlot::Conversation]);
    }

    /// Party picker clones must tick their face player on `Time<Real>` and emit `StartVoice` even while
    /// `Time<Virtual>` is frozen.
    #[cfg(feature = "gui")]
    #[test]
    fn picker_clone_face_starts_voice_while_virtual_clock_is_frozen() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let actor = actor(&install, "humanmale.fxa").expect("actor");
        let set = set_of(&install, "36454_m").expect("line");
        let anim = set.find("36454_m").expect("animation");
        let bone_count = actor.bone_names().len();
        let mut app = App::new();
        app.init_resource::<Time<Virtual>>()
            .init_resource::<Time<Real>>()
            .add_message::<StartVoice>()
            .add_message::<RestartVoice>()
            .add_systems(Update, clock);
        let clone = app
            .world_mut()
            .spawn((Visibility::Inherited, crate::ui::picker_stage::PickerClone(42)))
            .id();
        let slot = VoiceSlot::Bark(clone);
        app.world_mut().spawn((
            FigureOf(clone),
            FaceRig {
                actor,
                bones: vec![None; bone_count],
                pose: FacePose::new(vec![Some(0); bone_count]),
                head_base: vec![false; bone_count],
                applied: Vec::new(),
            },
        ));
        app.world_mut().entity_mut(clone).insert(FacePlay {
            instance: Instance::play(-0.15, set.anim_end(anim)),
            end: set.anim_end(anim),
            voice_pending: true,
            set,
            anim,
            slot: Some(slot),
            looping: false,
        });
        // Virtual clock stays at 0.0; only Time<Real> advances past the 0.15 s lead-in.
        app.update();
        assert!(app.world().resource::<Messages<StartVoice>>().is_empty());
        app.world_mut()
            .resource_mut::<Time<Real>>()
            .advance_by(std::time::Duration::from_millis(250));
        app.update();
        let starts: Vec<VoiceSlot> = app
            .world()
            .resource::<Messages<StartVoice>>()
            .iter_current_update_messages()
            .map(|m| m.slot)
            .collect();
        assert_eq!(starts, vec![slot]);
    }

    /// A line's face begun while the line before still sounds in its slot (a cut's speak-line actions follow one
    /// another faster than the voices end) runs on its own clock until it has started its own voice
    /// (`FacialAnimationPlayer::Update` 0x00850FB0 reads its own sound's position, +0x10): its lead runs first, and
    /// the tick that reaches 0 starts the voice. Ticked at the other voice's position it began, or finished, at once.
    #[test]
    fn a_face_waiting_to_start_its_voice_is_not_ticked_at_the_voice_before() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut app = App::new();
        app.init_resource::<Time<Virtual>>()
            .init_resource::<Time<Real>>()
            .add_message::<StartVoice>()
            .add_message::<RestartVoice>()
            .add_systems(Update, clock);
        let creature = app.world_mut().spawn(Visibility::Inherited).id();
        let slot = VoiceSlot::Conversation;
        // The line before, still sounding in the slot: a sink gives it a position (0 s, which is not none).
        let (player, _queue) = rodio::Player::new();
        app.world_mut().spawn((Speaking(slot), AudioSink::new(player)));
        attach_line_face(app.world_mut(), creature, &install);
        app.update();
        assert!(
            app.world().resource::<Messages<StartVoice>>().is_empty(),
            "the lead runs first"
        );
        let play = app.world().get::<FacePlay>(creature).expect("face");
        assert_eq!(play.instance.local_time(), -0.15);
        assert!(play.voice_pending);
        app.world_mut()
            .resource_mut::<Time<Real>>()
            .advance_by(std::time::Duration::from_millis(250));
        app.update();
        let starts: Vec<VoiceSlot> = app
            .world()
            .resource::<Messages<StartVoice>>()
            .iter_current_update_messages()
            .map(|m| m.slot)
            .collect();
        assert_eq!(starts, vec![slot]);
        assert!(!app.world().get::<FacePlay>(creature).expect("face").voice_pending);
    }

    #[test]
    fn face_clock_ignores_temporary_animation_time() {
        use crate::creature::clipset;
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let actor = actor(&install, "humanmale.fxa").unwrap();
        let set = set_of(&install, "36454_m").unwrap();
        let anim = set.find("36454_m").unwrap();
        let count = actor.bone_names().len();
        let mut app = App::new();
        app.add_plugins(crate::frame::FrameOrderPlugin)
            .init_resource::<Time<Real>>()
            .add_message::<StartVoice>()
            .add_message::<RestartVoice>()
            // These sets bracket the clip systems' temporary generic clock in FrameOrderPlugin.
            .add_systems(PostUpdate, clock.after(clipset::advance).before(clipset::expire));
        app.world_mut().resource_mut::<Time<Virtual>>().pause();
        let creature = app
            .world_mut()
            .spawn(FacePlay {
                instance: Instance::play(0.0, set.anim_end(anim)),
                end: set.anim_end(anim),
                voice_pending: false,
                set,
                anim,
                slot: None,
                looping: false,
            })
            .id();
        app.world_mut().spawn((
            FigureOf(creature),
            FaceRig {
                actor,
                bones: vec![None; count],
                pose: FacePose::new(vec![Some(0); count]),
                head_base: vec![false; count],
                applied: Vec::new(),
            },
        ));
        for ms in [10, 90] {
            app.world_mut()
                .resource_mut::<Time<crate::frame::Animation>>()
                .advance_by(std::time::Duration::from_millis(ms));
            app.world_mut().run_schedule(PostUpdate);
            assert_eq!(
                app.world().get::<FacePlay>(creature).unwrap().instance.local_time(),
                0.0
            );
        }
    }

    /// `FacialAnimationPlayer::Update` (0x00850FB0) ticks a face on the position of the sound attached to its own
    /// player (+0x10), which has none until the face has started it. A face begun while another speaker's voice still
    /// sounds in its slot (a cut's line spoken over the line before it) shall run on the frame clock and start its own
    /// voice, however far the other voice has played: ticked on that voice's position it would be past its end at once
    /// and never start its voice.
    #[test]
    fn a_face_waiting_to_start_its_voice_is_not_ticked_on_another_voice_of_its_slot() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let actor = actor(&install, "humanmale.fxa").expect("actor");
        let set = set_of(&install, "36454_m").expect("line");
        let anim = set.find("36454_m").expect("animation");
        let (start, end) = (set.anim_start(anim), set.anim_end(anim));
        let bone_count = actor.bone_names().len();
        let mut app = App::new();
        app.init_resource::<Time<Real>>()
            .insert_resource(crate::audio::mixer::tests::test_mixer())
            .add_message::<StartVoice>()
            .add_message::<RestartVoice>()
            .add_systems(Update, clock);
        // The line before's voice, another speaker's, in the same slot: further in than the new face is long.
        let slot = VoiceSlot::Conversation;
        let other = app.world_mut().spawn_empty().id();
        let (wave, position) = (end + end, end + 1.0);
        let voice = crate::audio::mixer::tests::test_voice_sounding(
            &mut app.world_mut().resource_mut::<crate::audio::mixer::Mixer>(),
            other,
            wave,
            position,
        );
        app.world_mut().entity_mut(other).insert((
            Speaking(slot),
            crate::audio::MixerVoice {
                voices: vec![voice],
                speaker: None,
                at_listener: false,
            },
        ));
        let creature = app
            .world_mut()
            .spawn((
                Visibility::Inherited,
                FacePlay {
                    instance: Instance::play(start, end),
                    end,
                    voice_pending: true,
                    set,
                    anim,
                    slot: Some(slot),
                    looping: false,
                },
            ))
            .id();
        app.world_mut().spawn((
            FigureOf(creature),
            FaceRig {
                actor,
                bones: vec![None; bone_count],
                pose: FacePose::new(vec![Some(0); bone_count]),
                head_base: vec![false; bone_count],
                applied: Vec::new(),
            },
        ));
        // The frame the face begins in, then one half way through it, its lead run out.
        let lead = (-start).max(0.0);
        let mut starts = Vec::new();
        for seconds in [0.0, lead + end / 2.0] {
            app.world_mut()
                .resource_mut::<Time<Real>>()
                .advance_by(std::time::Duration::from_secs_f32(seconds));
            app.update();
            starts.extend(
                app.world_mut()
                    .resource_mut::<Messages<StartVoice>>()
                    .drain()
                    .map(|m| m.slot),
            );
        }
        assert_eq!(starts, vec![slot], "the face starts its own voice, once");
        let face = app.world().get::<FacePlay>(creature).unwrap();
        assert!(
            face.plays_conversation_voice(),
            "and is not finished by the other voice"
        );
        assert!(!face.voice_pending);
    }

    /// `ActionSpeakLine::Stop` (0x007CE660) calls `StopAnimation(true, true)` on a skip-marker jump:
    /// a cutscene `Hush` without `CancelFadeOut` snaps the face to rest on the same tick (`PlayerUpdate::Rest`),
    /// whereas a bark `Hush` and a `Hush` paired with `CancelFadeOut` leave `rest = false`.
    #[test]
    fn cutscene_hush_without_cancel_fade_snaps_speaking_face_to_rest() {
        let mut app = App::new();
        app.insert_resource(crate::world::level::Install(crate::test_support::empty_install()))
            .init_resource::<Time<Real>>()
            .add_message::<VoiceAnswered>()
            .add_message::<Hush>()
            .add_message::<paragon_core::animation::play::StopVoice>()
            .add_message::<CancelFadeOut>()
            .add_message::<StartVoice>()
            .add_message::<RestartVoice>()
            .add_systems(Update, (begin, clock).chain());

        let cut_actor = app.world_mut().spawn_empty().id();
        let cut_fig = attach_synthetic_face(app.world_mut(), cut_actor, Some(VoiceSlot::Cutscene(0)));
        let bark_actor = app.world_mut().spawn_empty().id();
        let bark_fig = attach_synthetic_face(app.world_mut(), bark_actor, Some(VoiceSlot::Bark(bark_actor)));
        let cancelled_actor = app.world_mut().spawn_empty().id();
        let cancelled_fig = attach_synthetic_face(app.world_mut(), cancelled_actor, Some(VoiceSlot::Cutscene(1)));

        // First tick applies non-rest facial animation on all three figures.
        app.update();
        assert!(!app.world().get::<FaceRig>(cut_fig).unwrap().is_at_rest());
        assert!(!app.world().get::<FaceRig>(bark_fig).unwrap().is_at_rest());
        assert!(!app.world().get::<FaceRig>(cancelled_fig).unwrap().is_at_rest());

        // Same timestamp (dt == 0 -> fade weight 0): only `rest = true` snaps bones to rest immediately.
        app.world_mut().write_message(Hush(VoiceSlot::Cutscene(0)));
        app.world_mut().write_message(Hush(VoiceSlot::Bark(bark_actor)));
        app.world_mut().write_message(Hush(VoiceSlot::Cutscene(1)));
        app.world_mut().write_message(CancelFadeOut(VoiceSlot::Cutscene(1)));
        app.update();

        assert!(app.world().get::<FacePlay>(cut_actor).is_none());
        assert!(app.world().get::<FacePlay>(bark_actor).is_none());
        assert!(app.world().get::<FacePlay>(cancelled_actor).is_none());
        assert!(
            app.world().get::<FaceRig>(cut_fig).unwrap().is_at_rest(),
            "cutscene Hush without CancelFadeOut must snap to rest"
        );
        assert!(
            !app.world().get::<FaceRig>(bark_fig).unwrap().is_at_rest(),
            "bark Hush must keep rest = false"
        );
        assert!(
            !app.world().get::<FaceRig>(cancelled_fig).unwrap().is_at_rest(),
            "cutscene Hush with CancelFadeOut must keep rest = false"
        );
    }
}
