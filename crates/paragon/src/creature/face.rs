//! A speaker's face moved with its voice, as the engine's FaceFX player does (issue #88; DAOLib #206 reads the files,
//! dev/ANIMATION.md "The face" the engine: PlayVO 0x00A5DA60, the face player 0x0084EEF0, the bone update 0x0084F550).
//!
//! A line's face is `<strref>_m.fxe` (or `_f`) of the install, an animation of the same name; the actor is the
//! `.fxa` the head's model names (MMHFacialAnimationBlueprintName, 6248; a head that names none has no lip-sync, and a
//! line with no `.fxe` plays its voice alone: there is no default flap). The animation's curves drive the actor's face
//! graph, whose bone targets give each master bone its difference from the reference pose (a turn and a move). The
//! clock is the voice's position, the frame clock without a sound.
//!
//! The output is bones: the node composes rotation = FaceFX x animated and translation = animated + FaceFX
//! (ObjectNode 0x0055E9D0), so it is written after the body's pose and the look-at (lookat.rs), not blended with them.
//! The pose is peeled off before the next frame's look-at, then put on again after it, so a bone nothing animates
//! (the jaw, the lips) does not gather it up.

use crate::audio::{Hush, Speak, Speaking, VoiceSlot};
use crate::creature::figure::{FigureOf, HasFigure};
use crate::scripting::ScriptObject;
use bevy::app::AnimationSystems;
use bevy::audio::{AudioSink, AudioSinkPlayback};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use daolib_sys::{Face, FaceActor, FaceSet, Gff4, Index};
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
    applied: HashMap<Entity, Applied>,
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
    face: Option<Face>,
    /// Seconds into the animation as last evaluated.
    pub at: f32,
}

impl FacePlay {
    /// Whether a cut's action plays it, not a voice.
    pub fn is_cut(&self) -> bool {
        self.slot.is_none()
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
pub fn rig(install: &Index, models: &[String], bones: &HashMap<String, Entity>) -> Option<FaceRig> {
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
    Some(FaceRig {
        actor,
        bones: found,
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

/// A face animation by the name of its `.fxe`, begun at `started` on the frame clock: a cut's ActionAnimateFace. The
/// action's arguments are inferred (the engine asks the face manager for the name); with no such `.fxe` nothing plays.
pub fn named(install: &Index, name: &str, started: f32) -> Option<FacePlay> {
    let name = name.strip_suffix(".fxe").unwrap_or(name);
    let set = set_of(install, name)?;
    let anim = set.find(name).or((set.anim_count() > 0).then_some(0))?;
    Some(FacePlay {
        end: set.anim_end(anim),
        set,
        anim,
        slot: None,
        started,
        face: None,
        at: 0.0,
    })
}

/// The face's name of a voice clip: its sample's, `36667_m` of `bhm100_jowan/36667_m.wav`.
fn line_of(clip_name: &str) -> &str {
    let tail = clip_name.rsplit('/').next().unwrap_or(clip_name);
    tail.split(['.', ' ']).next().unwrap_or(tail)
}

/// A voice begun starts its speaker's face; a voice stopped stops it (PlayVO and StopVO).
fn begin(
    mut commands: Commands,
    time: Res<Time>,
    install: Res<crate::world::level::Install>,
    mut speaks: MessageReader<Speak>,
    mut hushes: MessageReader<Hush>,
    speakers: Query<(Entity, &ScriptObject, &HasFigure)>,
    rigs: Query<(), With<FaceRig>>,
    playing: Query<(Entity, &FacePlay)>,
) {
    for Hush(slot) in hushes.read() {
        for (e, p) in &playing {
            if p.slot == Some(*slot) {
                commands.entity(e).remove::<FacePlay>();
            }
        }
    }
    for s in speaks.read() {
        for (e, p) in &playing {
            if p.slot == Some(s.slot) {
                commands.entity(e).remove::<FacePlay>();
            }
        }
        let Some(speaker) = s.speaker else { continue };
        let Some((entity, ..)) = speakers
            .iter()
            .find(|(_, o, figure)| o.0 == speaker && rigs.contains(figure.entity()))
        else {
            continue;
        };
        let line = line_of(&s.clip.name);
        let Some(set) = set_of(&install.0, line) else {
            debug!("face {line}: no animation, the voice alone");
            continue;
        };
        let Some(anim) = set.find(line) else { continue };
        info!("face {line}: {:.1} s", set.anim_end(anim));
        commands.entity(entity).insert(FacePlay {
            end: set.anim_end(anim),
            set,
            anim,
            slot: Some(s.slot),
            started: time.elapsed_secs(),
            face: None,
            at: 0.0,
        });
    }
}

/// Each face at its time: the voice's position, else the frame clock; ended when the animation is.
fn clock(
    mut commands: Commands,
    time: Res<Time>,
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
        let t = heard.unwrap_or(time.elapsed_secs() - play.started);
        // The voice ends a little after the face (the line's timer is the voice's less 0.3 s).
        // A cut's face ends with its action (cutscene.rs), holding where it ended till then.
        if t > play.end + 0.5 && play.slot.is_some() {
            commands.entity(entity).remove::<FacePlay>();
            continue;
        }
        let t = if play.slot.is_some() { t } else { t.min(play.end) };
        play.at = t;
        play.face = rig.actor.evaluate(&play.set, play.anim, t);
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
    mut rigs: Query<(&FigureOf, &mut FaceRig)>,
    plays: Query<&FacePlay>,
    mut bones: Query<&mut Transform, Without<FaceRig>>,
) {
    for (of, mut rig) in &mut rigs {
        let Some(face) = plays.get(of.0).ok().and_then(|play| play.face.as_ref()) else {
            continue;
        };
        let mut applied = Vec::new();
        for (bone, f) in rig.bones.iter().zip(&face.bones) {
            let Some(bone) = *bone else { continue };
            let Ok(mut t) = bones.get_mut(bone) else { continue };
            let base = (t.translation, t.rotation);
            // As the engine hands it to the node (the turn from the reference, {x, z, y, -w}): the model's nodes
            // take it as they are. The turn in the actor's own axes (`rotation_delta`) turned the head about the
            // wrong axis when tried (Jowan's head swung sideways, its mouth hardly opened).
            let r = f.node_rotation;
            let turn = Quat::from_xyzw(r[0], r[1], r[2], r[3]).normalize();
            let out = (base.0 + Vec3::from_array(f.position_delta), turn * base.1);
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

    #[test]
    fn a_voice_names_its_face() {
        assert_eq!(line_of("bhm100_jowan/36667_m.wav"), "36667_m");
        assert_eq!(line_of("36658_m (tone)"), "36658_m");
        assert_eq!(line_of("179932_f.wav"), "179932_f");
    }

    /// The install's own files, where this machine has them: Jowan's line moves the face of the head's actor, and its
    /// jaw goes down (a turn about the jaw bone's own axis, not a swing).
    #[test]
    fn a_line_of_the_mage_origin_moves_the_jaw() {
        let game = std::env::var("PARAGON_GAME")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| {
                std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins")
            });
        if !game.join("bin_ship").exists() {
            return;
        }
        let install = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).expect("index");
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
