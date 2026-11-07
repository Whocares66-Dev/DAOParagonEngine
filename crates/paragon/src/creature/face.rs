//! A speaker's face moved with its voice, as the engine's FaceFX player does (issue #88; DAOLib #206 reads the files,
//! dev/ANIMATION.md "The face" the engine: PlayVO 0x00A5DA60, the face player 0x0084EEF0, the bone update 0x0084F550).
//!
//! A line's face is `<strref>_m.fxe` (or `_f`) of the install, an animation of the same name; the actor is the
//! `.fxa` the head's model names (MMHFacialAnimationBlueprintName, 6248; a head that names none has no lip-sync, and a
//! line with no `.fxe` plays its voice alone: there is no default flap). The animation's curves drive the actor's face
//! graph, whose bone targets give each master bone its difference from the reference pose (a turn and a move). The
//! clock is the voice's position, the frame clock without a sound. A line cut's face begins with its speak-line action (the
//! probe of #361 has the face player playing from there), on the frame clock until its voice is heard
//! (the face's first key's lead later: `voice_lead_in`, read in `FxActorInstance::Tick` 0x00A0BAF0, which the player's
//! `Update` 0x00850FB0 passes the sound's position, or -1 until FMOD has one) and on the voice's position from then.
//! INFERRED (#169), as DAOLib dev/ANIMATION.md has it: that a position replaces FaceFX's clock.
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

use crate::audio::{CancelFadeOut, Hush, Speak, Speaking, VoiceSlot};
use crate::creature::figure::{FigureOf, HasFigure};
use crate::scripting::ScriptObject;
use bevy::app::AnimationSystems;
use bevy::audio::{AudioSink, AudioSinkPlayback};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use daolib_sys::{Face, FaceActor, FaceSet, Gff4, Index};
use paragon_core::animation::face::{
    Tick, bind_levels, bone_takes, clock_position, face_duration, face_time, face_weight, fade_done, fade_started,
    line_of, step, tick_of, voice_start_after,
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
                (begin, clock).chain(),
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
    /// When it began on the frame clock, for a face with no sound to follow.
    started: f32,
    end: f32,
    /// The player's bone level (+0x80): `PlayVO` plays at 0, every bound bone; a cut's face at its `FaHeadMove` byte.
    level: i32,
    /// When its fade to rest began on the frame clock (+0x68): when it ran its length (`ApplyPose`'s tail, 0x008507A0), if
    /// not stopped before.
    fade: Option<f32>,
    /// `PlayAnimation`'s loop argument (+0x7C): `PlayVO` passes 0, so a voice's face never loops.
    looping: bool,
    face: Option<Face>,
    /// The player's instance is in state 2, finished (`FacialAnimationPlayer::IsPlaying` 0x0084E890 false): its time reached its end.
    done: bool,
    /// Seconds into the animation as last evaluated.
    pub at: f32,
}

impl FacePlay {
    /// Whether it is a conversation's voice and still playing: what `AnimBase::IsVoiceFinished` (0x00A5D440) asks of the speaker's
    /// face player.
    pub fn plays_conversation_voice(&self) -> bool {
        self.slot == Some(VoiceSlot::Conversation) && !self.done
    }

    /// Whether a cut's action plays it, not a voice.
    pub fn is_cut(&self) -> bool {
        self.slot.is_none()
    }

    /// `SeekAnimation` (0x00850BB0): the face moved to `to` seconds into the animation at frame time `now`, as a cut
    /// seeks. A face that had finished plays again from there.
    pub fn seek(&mut self, now: f32, to: f32) {
        self.started = now - to;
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

/// How long after a line's face begins its voice is started: the face player starts the voice on the face's first tick
/// past time 0, which is the lead of its first key (`voice_start_after`, `FxActorInstance::Tick` 0x00A0BAF0). None when
/// the line has no `.fxe`.
pub fn voice_lead_in(install: &Index, voice: &str) -> Option<f32> {
    let name = line_of(voice);
    let set = set_of(install, name)?;
    let anim = set.find(name).or((set.anim_count() > 0).then_some(0))?;
    Some(voice_start_after(set.anim_start(anim)))
}

/// What a speaker's face player will do with a line's voice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceTiming {
    /// The seconds after the face begins that the face player starts the voice (`voice_start_after`).
    pub lead: f32,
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
    /// no `.fxe` animation of its name (the voice then sounds at once and is the line's length).
    pub fn timing(&self, speaker: u32, clip_name: &str) -> Option<FaceTiming> {
        self.speakers
            .iter()
            .find(|(o, figure)| o.0 == speaker && self.rigs.contains(figure.entity()))?;
        let line = line_of(clip_name);
        let set = set_of(&self.install.0, line)?;
        let anim = set.find(line)?;
        let start = set.anim_start(anim);
        Some(FaceTiming {
            lead: voice_start_after(start),
            duration: face_duration(start, set.anim_end(anim)),
        })
    }
}

/// A face animation by the name of its `.fxe`, begun at `started` on the frame clock, at the player's `level`: a cut's
/// ActionAnimateFace (its name is the line's, cutscene.rs's ANIMATE_FACE; its level the `FaHeadMove` byte, 0 or 1; it
/// never loops); with no such `.fxe` nothing plays.
pub fn named(install: &Index, name: &str, started: f32, level: i32) -> Option<FacePlay> {
    let name = name.strip_suffix(".fxe").unwrap_or(name);
    let set = set_of(install, name)?;
    let anim = set.find(name).or((set.anim_count() > 0).then_some(0))?;
    Some(FacePlay {
        end: set.anim_end(anim),
        set,
        anim,
        slot: None,
        started,
        level,
        fade: None,
        looping: false,
        face: None,
        done: false,
        at: 0.0,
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
        if let Some(face) = p.face.clone() {
            entity.insert(FaceFade {
                face,
                // One already fading goes on from its start, not back to full weight.
                since: p.fade.unwrap_or(now),
                level: p.level,
            });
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
        let Some(speaker) = s.speaker else { continue };
        let Some((entity, ..)) = speakers
            .iter()
            .find(|(_, o, figure)| o.0 == speaker && rigs.contains(figure.entity()))
        else {
            let drawn = speakers.iter().any(|(_, o, _)| o.0 == speaker);
            debug!("face: speaker {speaker} has no face rig (drawn with a figure: {drawn})");
            continue;
        };
        let line = line_of(&s.clip.name);
        let Some(set) = set_of(&install.0, line) else {
            debug!("face {line}: no animation, the voice alone");
            continue;
        };
        let Some(anim) = set.find(line) else { continue };
        info!("face {line}: {:.1} s", set.anim_end(anim));
        commands.entity(entity).remove::<FaceFade>().insert(FacePlay {
            end: set.anim_end(anim),
            set,
            anim,
            slot: Some(s.slot),
            started: time.elapsed_secs(),
            level: 0,
            fade: None,
            looping: false,
            face: None,
            done: false,
            at: 0.0,
        });
    }
}

/// Each face at its time: the voice's position, else the frame clock; past its end, its last pose held until its voice
/// is stopped (`begin`). A fade run out is taken away.
fn clock(
    mut commands: Commands,
    time: Res<Time>,
    fades: Query<(Entity, &FaceFade)>,
    voices: Query<(&Speaking, Option<&AudioSink>)>,
    rigs: crate::creature::figure::Figured<&FaceRig>,
    mut playing: Query<(Entity, &mut FacePlay)>,
) {
    for (entity, mut play) in &mut playing {
        let Some(rig) = rigs.of(entity) else { continue };
        let heard = play
            .slot
            .and_then(|slot| voices.iter().find(|(s, _)| s.0 == slot))
            .and_then(|(_, sink)| sink.map(|s| s.position().as_secs_f32()));
        // The voice's position is the clock unless the manager's ignore flag (0x0084D370) is set, which only the
        // `capturemovie` option does: never here.
        let heard = clock_position(heard, false);
        let now = time.elapsed_secs();
        let t = face_time(heard, now, play.started, play.end);
        play.at = t;
        // A finished face with the loop flag plays again (the player's Update 0x00850FB0). The voice it stops there is
        // not restarted: a voice's face never loops, so only a cut's face does. PARTIAL: the face does not start the voice
        // (it follows the voice, `audio::VOICE_START_UP`).
        let tick = tick_of(true, heard.unwrap_or(now - play.started), play.end);
        play.done = tick == Tick::Finished;
        if tick == Tick::Finished && step(tick, true, play.looping, false).restart {
            play.started = now;
            play.fade = None;
        } else {
            // A face that ran its length begins its fade (ApplyPose's tail, 0x008507A0, with tick == 2).
            play.fade = fade_started(play.fade, tick, now);
        }
        play.face = rig.actor.evaluate(&play.set, play.anim, t);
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
            (None, Ok(fade)) => (&fade.face, face_weight(now, Some(fade.since)), fade.level),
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
