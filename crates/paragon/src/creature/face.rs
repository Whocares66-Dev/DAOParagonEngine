//! A speaker's face moved with its voice, as the engine's FaceFX player does (issue #88; DAOLib #206 reads the files,
//! dev/ANIMATION.md "The face" the engine: PlayVO 0x00A5DA60, the face player 0x0084EEF0, the bone update 0x0084F550).
//!
//! A line's face is `<strref>_m.fxe` (or `_f`) of the install, an animation of the same name; the actor is the
//! `.fxa` the head's model names (MMHFacialAnimationBlueprintName, 6248; a head that names none has no lip-sync, and a
//! line with no `.fxe` plays its voice alone: there is no default flap). The animation's curves drive the actor's face
//! graph, whose bone targets give each master bone its difference from the reference pose (a turn and a move). The
//! clock is the voice's position, the frame clock without a sound. A line cut's face begins with its speak-line action (the
//! probe of #361 has the face player playing from there), on the frame clock until its voice is heard and on the voice's
//! position from then (`FxActorInstance::Tick` 0x00A0BAF0, which the player's `Update` 0x00850FB0 passes the sound's position, or
//! -1 until FMOD has one: [`Instance`]). The face starts the voice: its first tick whose time has reached 0, a lead after the
//! face began where the animation's first key is before 0, makes `Update` call `SoundEventInstance::Start` on the sound attached
//! (the `StartVoice` this system writes, which `audio::speak` answers), and a looping face that finishes stops it and plays again.
//! A speaker with no face to make starts its voice at once (`PlayVoice` 0x00A5DA60's tail).
//!
//! The end (#353; StopAnimation 0x0084EC40, the player's Update 0x00850FB0; DAOLib 69d990e, ANIMATION.md "The face"): the
//! fade's start (+0x68) is written by a stop (the last frame's time) and by `ApplyPose`'s tail when the face ran its length
//! (0x008507A0), so a face that ends on its own and one that is stopped both ease their last pose to rest linearly over 2 s,
//! w = 1 - 0.5 d (0x00B2B56C = 2.0, 0x00AE70F8 = 0.5; [`FacePlay::fade`], [`FaceFade`]). StopVO (0x00A5D360: the next
//! line's, or the conversation's end) snapshots the pose and fades it from the stop; one already fading keeps its start.
//! INFERRED (#169): a skipped line's StopVO resets the face at once (its resetFace, the skip's +0x2C9) where Paragon
//! fades it; a new face on the same creature ends the fade; a stop of a face already fading goes on from its start.
//!
//! The bind levels (`Object::SetFacialAnimationPlayer` 0x0054BCC0): the descendants of `Neck` at level 0, `headBase` and
//! below at 1, `mouthBase` and below at 2 ([`bind_levels`]); a face plays at its player's level and moves the bones bound
//! at or above it: a line's (PlayVO) at 0, a cut's at its `FaHeadMove` byte, never looping (`ActionAnimateFace::Update`
//! 0x007CE9A0, `PlayAnimation(.., level, loop 0)`), and seeking with the cut (`SeekAnimation` 0x00850BB0).
//!
//! The output is bones: the node composes rotation = FaceFX x animated and translation = animated + FaceFX
//! (ObjectNode 0x0055E9D0), so it is written after the body's pose and the look-at (lookat.rs), not blended with them.
//! The pose is peeled off before the next frame's look-at, then put on again after it, so a bone nothing animates
//! (the jaw, the lips) does not gather it up.

use crate::audio::{CancelFadeOut, Hush, RestartVoice, Speak, Speaking, StartVoice, VoiceSlot};
use crate::creature::figure::{FigureOf, HasFigure};
use crate::scripting::ScriptObject;
use bevy::app::AnimationSystems;
use bevy::audio::{AudioSink, AudioSinkPlayback};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use daolib_sys::{Face, FaceActor, FaceSet, Gff4, Index};
use paragon_core::animation::face::{
    Instance, bind_levels, bone_takes, clock_position, face_duration, face_time, face_weight, fade_done, fade_started,
    fade_weight, line_of, step,
};
use std::sync::{Arc, Mutex, OnceLock};

/// MMHFacialAnimationBlueprintName on a head's model.
const BLUEPRINT: u32 = 6248;

pub struct FacePlugin;

impl Plugin for FacePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            (
                (begin, clock).chain().before(crate::audio::speak),
                restore.after(AnimationSystems).before(crate::creature::lookat::look_at),
                apply
                    .after(crate::creature::lookat::look_at)
                    .after(clock)
                    .before(TransformSystems::Propagate),
            ),
        );
    }
}

/// What a bone was given last: its transform before and as left.
#[derive(Clone, Copy)]
struct Applied {
    base: (Vec3, Quat),
    out: (Vec3, Quat),
}

/// A creature whose head has a face actor: the master bones' entities in the actor's order. A component of the creature's
/// figure (figure.rs).
#[derive(Component, Clone)]
pub struct FaceRig {
    actor: Arc<FaceActor>,
    bones: Vec<Option<Entity>>,
    /// Each actor bone's bind level (`BindBone` 0x0084EA30 by `SetFacialAnimationPlayer`'s three passes); None for a bone
    /// no pass reaches.
    levels: Vec<Option<i32>>,
    applied: HashMap<Entity, Applied>,
}

/// A stopped face's last pose easing to rest (StopAnimation's snapshot, faded by the player's update).
#[derive(Component)]
pub struct FaceFade {
    face: Face,
    /// When the voice was stopped, on the frame clock.
    since: f32,
    /// The player's level it was playing at.
    level: i32,
}

/// A face animation playing on a creature, for the voice of a slot (or none: a cut's).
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
    /// The frame time of the last update (+0x70), which a stop's fade begins from.
    last: f32,
    /// The player's bone level (+0x80): `PlayVO` plays at 0, every bound bone; a cut's face at its `FaHeadMove` byte.
    level: i32,
    /// When its fade to rest began on the frame clock (+0x68): when it ran its length (`ApplyPose`'s tail, 0x008507A0), if
    /// not stopped before.
    fade: Option<f32>,
    /// `PlayAnimation`'s loop argument (+0x7C): `PlayVO` passes 0, so a voice's face never loops.
    looping: bool,
    face: Option<Face>,
}

impl FacePlay {
    /// Whether it is a conversation's voice and still playing: what `AnimBase::IsVoiceFinished` (0x00A5D440) asks of the speaker's
    /// face player.
    pub fn plays_conversation_voice(&self) -> bool {
        self.slot == Some(VoiceSlot::Conversation) && self.instance.is_playing()
    }

    /// Whether a cut's action plays it, not a voice.
    pub fn is_cut(&self) -> bool {
        self.slot.is_none()
    }

    /// `FacialAnimationPlayer::StopAnimation` (0x0084EC40): the face stopped, its last pose snapshotted to ease to rest from
    /// the frame it was last updated (one already fading goes on from its start, not back to full weight). None where it
    /// had no pose.
    pub fn stop_animation(&self) -> Option<FaceFade> {
        self.face.clone().map(|face| FaceFade {
            face,
            since: self.fade.unwrap_or(self.last),
            level: self.level,
        })
    }

    /// `SeekAnimation` (0x00850BB0) for the cut's action: the player stopped, the voice cleared (+0x10, so neither a voice's
    /// clock nor its start follows), the loop byte cleared (+0x7C), and the animation, its group and the level chosen again
    /// from the arguments (the names are the `.fxe`'s, as `PlayAnimation` has them); then the animation plays again with its clock
    /// unset ([`Instance::seek`]), so it goes on from its start, not from `to`. An empty name, or one with no animation, leaves
    /// the instance stopped (0x00850BB0's early return, `PlayAnimAt` 0x00A0C56E). The pose at `to` plus the animation's start,
    /// which `ApplyPose(0, 0, 0, 0)` puts on the bones, is over-written in the same frame by the face's own update (the cut's
    /// update runs before the scene's tick, ANIMATION.md "Order in a frame"), so it is not drawn.
    pub fn seek_animation(&mut self, install: &Index, name: &str, level: i32, to: f32) {
        let name = name.strip_suffix(".fxe").unwrap_or(name);
        let found = (!name.is_empty())
            .then(|| set_of(install, name).and_then(|set| set.find(name).map(|anim| (set, anim))))
            .flatten();
        let times = found
            .as_ref()
            .map(|(set, anim)| (set.anim_start(*anim), set.anim_end(*anim)));
        (self.instance, _) = Instance::seek_animation_instance(times, to);
        if let Some((set, anim)) = found {
            self.end = set.anim_end(anim);
            self.set = set;
            self.anim = anim;
        }
        self.slot = None;
        self.voice_pending = false;
        self.looping = false;
        self.level = level;
        self.fade = None;
    }

    /// The face's emotion weights now (mml_fEmotionsMapWeight's slots).
    pub fn emotions(&self) -> [f32; 8] {
        self.face.as_ref().map_or([0.0; 8], |f| f.emotions)
    }
}

type Cache<T> = OnceLock<Mutex<std::collections::HashMap<String, Option<T>>>>;

/// A value of the install read once a run, by a name without case.
fn cached<T: Clone>(cache: &'static Cache<T>, name: &str, read: impl FnOnce() -> Option<T>) -> Option<T> {
    let mut map = cache.get_or_init(Default::default).lock().ok()?;
    map.entry(name.to_ascii_lowercase()).or_insert_with(read).clone()
}

/// An actor of the install by its file name.
fn actor(install: &Index, name: &str) -> Option<Arc<FaceActor>> {
    static ACTORS: Cache<Arc<FaceActor>> = OnceLock::new();
    cached(&ACTORS, name, || {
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
    static NAMES: Cache<String> = OnceLock::new();
    cached(&NAMES, model, || {
        let file = Gff4::parse(&install.read(&format!("{model}.mmh")).ok()?).ok()?;
        file.root()?.string(BLUEPRINT).filter(|n| !n.is_empty())
    })
}

/// The face rig of a creature drawn with these models and bones (by name in lower case), where one of its head's models
/// names an actor.
pub fn rig(
    install: &Index,
    models: &[String],
    bones: &HashMap<String, Entity>,
    parent_of: &HashMap<String, String>,
) -> Option<FaceRig> {
    let name = models
        .iter()
        .filter(|m| {
            let m = m.to_ascii_lowercase();
            m.contains("_hed_") || m.contains("_uhm_")
        })
        .find_map(|m| blueprint(install, m))?;
    let actor = actor(install, &name)?;
    let found: Vec<Option<Entity>> = actor
        .bone_names()
        .iter()
        .map(|b| {
            let b = b.to_ascii_lowercase();
            bones.get(b.strip_prefix("default_").unwrap_or(&b)).copied()
        })
        .collect();
    info!(
        "face {name}: {} of {} bones found",
        found.iter().flatten().count(),
        found.len()
    );
    // The skeleton's nodes (lower case) and their parents, for the three bind passes.
    let names: Vec<&String> = bones.keys().collect();
    let index: HashMap<&String, usize> = names.iter().enumerate().map(|(i, n)| (*n, i)).collect();
    let parents: Vec<Option<usize>> = names
        .iter()
        .map(|n| parent_of.get(*n).and_then(|p| index.get(p).copied()))
        .collect();
    let Some(node_levels) = bind_levels(&names, &parents) else {
        debug!("face {name}: no Neck node, the face player is not bound");
        return None;
    };
    let levels = actor
        .bone_names()
        .iter()
        .map(|b| {
            let b = b.to_ascii_lowercase();
            let node = index.get(&b.strip_prefix("default_").unwrap_or(&b).to_owned())?;
            node_levels[*node]
        })
        .collect();
    Some(FaceRig {
        actor,
        bones: found,
        levels,
        applied: HashMap::default(),
    })
}

/// A line's animation set of the install: `<line>.fxe`.
fn set_of(install: &Index, line: &str) -> Option<Arc<FaceSet>> {
    static SETS: Cache<Arc<FaceSet>> = OnceLock::new();
    cached(&SETS, line, || {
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
    /// The face animation's duration (`FacialAnimationPlayer::GetAnimDuration` 0x0084E8B0), the line's length while it plays.
    pub duration: f32,
}

/// The speakers' face rigs and the install, for the dialogue to ask what a line's face will be.
#[derive(bevy::ecs::system::SystemParam)]
pub struct FaceLookup<'w, 's> {
    install: Res<'w, crate::world::level::Install>,
    speakers: Query<'w, 's, (&'static ScriptObject, &'static HasFigure)>,
    rigs: Query<'w, 's, (), With<FaceRig>>,
}

impl FaceLookup<'_, '_> {
    /// The face a voice clip of this speaker gets, as `begin` would start it: none for a speaker with no face rig or a line with
    /// no `.fxe` animation of its exact name (the voice then sounds at once and is the line's length).
    pub fn timing(&self, speaker: u32, clip_name: &str) -> Option<FaceTiming> {
        self.speakers
            .iter()
            .find(|(o, figure)| o.0 == speaker && self.rigs.contains(figure.entity()))?;
        let line = line_of(clip_name);
        let set = set_of(&self.install.0, line)?;
        let anim = set.find(line)?;
        Some(FaceTiming {
            duration: face_duration(set.anim_start(anim), set.anim_end(anim)),
        })
    }
}

/// A face animation by the name of its `.fxe`, at the player's `level`: a cut's ActionAnimateFace (its name is the line's,
/// cutscene.rs's ANIMATE_FACE; its level the `FaHeadMove` byte, 0 or 1; it never loops), whose clock is its first update's; with no
/// such `.fxe`, or none of that exact name (`PlayAnim` 0x00A0C0A0 compares the names as they are, 0x00A0C304), nothing plays.
pub fn named(install: &Index, name: &str, level: i32) -> Option<FacePlay> {
    let name = name.strip_suffix(".fxe").unwrap_or(name);
    let set = set_of(install, name)?;
    let anim = set.find(name)?;
    Some(FacePlay {
        instance: Instance::play(set.anim_start(anim), set.anim_end(anim)),
        end: set.anim_end(anim),
        voice_pending: false,
        last: 0.0,
        set,
        anim,
        slot: None,
        level,
        fade: None,
        looping: false,
        face: None,
    })
}

/// A voice begun starts its speaker's face; a voice stopped stops it (PlayVO and StopVO).
fn begin(
    mut commands: Commands,
    time: Res<Time>,
    install: Res<crate::world::level::Install>,
    mut speaks: MessageReader<Speak>,
    mut hushes: MessageReader<Hush>,
    mut cancels: MessageReader<CancelFadeOut>,
    mut starts: MessageWriter<StartVoice>,
    speakers: Query<(Entity, &ScriptObject, &HasFigure)>,
    rigs: Query<(), With<FaceRig>>,
    playing: Query<(Entity, &FacePlay)>,
) {
    // StopVO: the face's last pose snapshotted to fade (StopAnimation).
    let now = time.elapsed_secs();
    // A stop with its fade cancelled (`CancelFadeOut` 0x0084E790) leaves no pose to ease out: the face is at rest at once.
    let cancelled: Vec<VoiceSlot> = cancels.read().map(|c| c.0).collect();
    let stop = |commands: &mut Commands, e: Entity, p: &FacePlay| {
        let mut entity = commands.entity(e);
        entity.remove::<FacePlay>();
        if p.slot.is_some_and(|slot| cancelled.contains(&slot)) {
            return;
        }
        let fade = p.stop_animation(); // StopVO's slot 0x1C, CALL EAX at 0x00A5D396
        if let Some(fade) = fade {
            entity.insert(fade);
        }
    };
    for Hush(slot) in hushes.read() {
        for (e, p) in &playing {
            if p.slot == Some(*slot) {
                stop(&mut commands, e, p);
            }
        }
    }
    for s in speaks.read() {
        for (e, p) in &playing {
            if p.slot == Some(s.slot) {
                stop(&mut commands, e, p);
            }
        }
        // A speaker with no face to play starts its voice at once (`PlayVoice` 0x00A5DCFB, in the same call: its five face tests each fall to `Start(0, 0)` at 0x00A5DCF1, so no jaw motion and no generic talk clip; `ShowLine` still plays the line's `ConversationLineAnimation` 0x0068E96E and the look-at).
        let Some(speaker) = s.speaker else { continue };
        let line = line_of(&s.clip.name);
        let face = speakers
            .iter()
            .find(|(_, o, figure)| o.0 == speaker && rigs.contains(figure.entity()))
            .and_then(|(entity, ..)| {
                let set = set_of(&install.0, line)?;
                let anim = set.find(line)?;
                Some((entity, set, anim))
            });
        let Some((entity, set, anim)) = face else {
            debug!("face {line}: speaker {speaker} has no face or the line no animation, the voice alone");
            starts.write(StartVoice { slot: s.slot });
            continue;
        };
        info!("face {line}: {:.1} s", set.anim_end(anim));
        commands.entity(entity).remove::<FaceFade>().insert(FacePlay {
            instance: Instance::play(set.anim_start(anim), set.anim_end(anim)),
            end: set.anim_end(anim),
            voice_pending: true,
            last: now,
            set,
            anim,
            slot: Some(s.slot),
            level: 0,
            fade: None,
            looping: false,
            face: None,
        });
    }
}

/// Each face at its time (`FacialAnimationPlayer::Update` 0x00850FB0): the voice's position once it is heard, else the frame clock
/// less the lead; its first tick past 0 starts the voice; past its end, its last pose held until its voice is stopped
/// (`begin`). A fade run out is taken away.
fn clock(
    mut commands: Commands,
    time: Res<Time>,
    fades: Query<(Entity, &FaceFade)>,
    voices: Query<(&Speaking, Option<&AudioSink>)>,
    rigs: crate::creature::figure::Figured<&FaceRig>,
    mut playing: Query<(Entity, &mut FacePlay)>,
    mut starts: MessageWriter<StartVoice>,
    mut restarts: MessageWriter<RestartVoice>,
) {
    let now = time.elapsed_secs();
    for (entity, mut play) in &mut playing {
        let Some(rig) = rigs.of(entity) else {
            // No face player to start the voice it waits for.
            if let (true, Some(slot)) = (play.voice_pending, play.slot) {
                play.voice_pending = false;
                starts.write(StartVoice { slot });
            }
            continue;
        };
        // The tick of an instance still playing; a finished one is only faded (0x008510AA).
        let was_playing = play.instance.is_playing();
        if was_playing {
            let heard = play
                .slot
                .and_then(|slot| voices.iter().find(|(s, _)| s.0 == slot))
                .and_then(|(_, sink)| sink.map(|s| s.position().as_secs_f32()));
            // The voice's position is the clock unless the manager's ignore flag (0x0084D370) is set, which only the
            // `capturemovie` option does: never here.
            let position = clock_position(heard, false).unwrap_or(-1.0);
            let tick = play.instance.tick(time.elapsed_secs_f64(), position);
            let acts = step(tick, true, play.looping, play.voice_pending);
            if acts.voice_start
                && let Some(slot) = play.slot
            {
                play.voice_pending = false;
                starts.write(StartVoice { slot });
            }
            if acts.restart {
                // 0x008511D2: the voice stopped and the animation played again (PlayAnim), which starts the voice anew.
                if let Some(slot) = play.slot {
                    restarts.write(RestartVoice(slot));
                }
                play.instance = Instance::play(play.set.anim_start(play.anim), play.end);
                play.voice_pending = play.slot.is_some();
                play.fade = None;
            } else {
                // A face that ran its length begins its fade (ApplyPose's tail, 0x008507A0, with tick == 2).
                play.fade = fade_started(play.fade, tick, now);
            }
        }
        let t = face_time(play.instance.local_time(), play.end);
        play.face = rig.actor.evaluate(&play.set, play.anim, t);
        play.last = now;
    }
    for (entity, fade) in &fades {
        if fade_done(time.elapsed_secs(), fade.since) {
            commands.entity(entity).remove::<FaceFade>();
        }
    }
}

/// Last frame's face taken off the bones the animation did not write anew.
fn restore(mut rigs: Query<&mut FaceRig>, mut bones: Query<&mut Transform, Without<FaceRig>>) {
    for mut rig in &mut rigs {
        for (bone, applied) in rig.applied.drain() {
            let Ok(mut t) = bones.get_mut(bone) else { continue };
            if t.rotation == applied.out.1 {
                t.rotation = applied.base.1;
            }
            if t.translation == applied.out.0 {
                t.translation = applied.base.0;
            }
        }
    }
}

/// The face put on the bones: rotation = FaceFX x animated, translation = animated + FaceFX.
fn apply(
    time: Res<Time>,
    mut rigs: Query<(&FigureOf, &mut FaceRig)>,
    plays: Query<&FacePlay>,
    fades: Query<&FaceFade>,
    mut bones: Query<&mut Transform, Without<FaceRig>>,
) {
    for (of, mut rig) in &mut rigs {
        // A face playing at full weight, else a stopped one's snapshot at w = 1 - 0.5 d.
        let now = time.elapsed_secs();
        let playing = plays
            .get(of.0)
            .ok()
            .and_then(|p| p.face.as_ref().map(|f| (f, p.level, face_weight(now, p.fade))));
        let (face, weight, level) = match (playing, fades.get(of.0)) {
            (Some((face, level, weight)), _) => (face, weight, level),
            (None, Ok(fade)) => (&fade.face, fade_weight(now, fade.since), fade.level),
            _ => continue,
        };
        let mut applied = Vec::new();
        for ((bone, f), &bound) in rig.bones.iter().zip(&face.bones).zip(&rig.levels) {
            let Some(bone) = *bone else { continue };
            if !bound.is_some_and(|bound| bone_takes(bound, level)) || weight <= 0.0 {
                continue;
            }
            let Ok(mut t) = bones.get_mut(bone) else { continue };
            let base = (t.translation, t.rotation);
            // As the engine hands it to the node (the turn from the reference, {x, z, y, -w}): the model's nodes
            // take it as they are. The turn in the actor's own axes (`rotation_delta`) turned the head about the
            // wrong axis when tried (Jowan's head swung sideways, its mouth hardly opened).
            let r = f.node_rotation;
            let turn = Quat::IDENTITY.slerp(Quat::from_xyzw(r[0], r[1], r[2], r[3]).normalize(), weight);
            let out = (base.0 + Vec3::from_array(f.position_delta) * weight, turn * base.1);
            t.translation = out.0;
            t.rotation = out.1;
            applied.push((bone, Applied { base, out }));
        }
        rig.applied.extend(applied);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
