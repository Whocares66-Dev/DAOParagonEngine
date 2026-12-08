//! A cutscene (`.cut`), and the cutscene a conversation's line holds in its own file: its length and clock, the script
//! run at its end, its area, stage, movie and blend tree, the player's LOD path, the henchman's actions, the resources
//! it preloads, and its actors, each with its queue of actions on the cutscene's clock and the curves that move them.
//!
//! Sources: the game's files (3,708 copies of `.cut` in the install's readable archives, every one GFF `V4.0` of type
//! `CUT ` `V1.0`, and the 32,288 `CUT` structs the lines of the 1,718 conversations hold); DAOLib's reading
//! (`src/dao/core/Cutscene.cpp`, `Cutscene.h` at daa5266); and the exe's own constructors, which this follows where
//! they differ: `CutscenePlayer::Load` (0x007E1910), `EC::Cutscene::Actor::Actor` (0x007DFC60), `Actor::Action::Action`
//! (0x007DA530), the action constructors `Actor::CreateAction` (0x007DDAA0) picks between, and `Curve::Curve`
//! (0x007D2350) (DAODecomp `src/Conversation/Cutscene.cpp`, `CutscenePlayer.cpp`), named at each field.
//!
//! # The file
//!
//! A GFF4 ([`crate::gff4`]). The exe loads a cutscene from any GFF `V4.0` of more than 28 bytes, whatever its type
//! (`CutscenePlayer::CutscenePlayer` 0x007E26E0 tests `"GFF V4.0"` alone), from its top struct; a conversation's line
//! holds one as a `CUT` struct, which `CutscenePlayer::CutscenePlayer` (0x007E2A70) loads the same way. The top's
//! fields, with what the exe takes where the file has none:
//!
//! | Label | What | Type | None |
//! |---|---|---|---|
//! | 3010 | EnvArea: the area it plays in (`ReadAreaTagAndLodPosition` 0x007D2E70) | String | "" |
//! | 5000 | CutsceneRunTime: seconds | F32 | 0 |
//! | 5001 | the script run when it ends | String | "" |
//! | 5007 | its blend tree (`"bhmcs_intro.cub"`) | String | "" |
//! | 5008 | a movie played in its place, the name without its extension | String | "" |
//! | 5011 | the LOD position's curves, x, y and z | list of CURV | none |
//! | 5012 | whether its clips' sound events fire | U8 | 1 |
//! | 5013 | whether the area's own frame effects stay on | U8 | 1 |
//! | 5014, 5015 | the LOD curves' frame: a position and a quaternion | Vector3, Quaternion | 0, the identity |
//! | 5016 | its frames a second | U32 | 30 |
//! | 5017 | the stage it plays on (`.stg`) | String | "" |
//! | 5018 | whether it plays until its lines' voices end | U8 | 0 |
//! | 5019 | whether it needs an area to play | U8 | 1 |
//! | 5020 | the shadows' range while it plays | F32 | 30 |
//! | 5021 | whether the sun's shade falls under figures | U8 | 0 |
//! | 5050, 5051 | the henchman's tag, and actions put on its actor | String, generic list | "", none |
//! | 5100 | the resources it preloads | list of String | none |
//! | 5200 | its actors | list of ACTR | none |
//!
//! An actor (ACTR, `Actor::Actor` 0x007DFC60): Name (2), its id (5201, U32), model (5202), creature template (5208),
//! mapping tag (5216) and whether the mapping is required (5220, U8), the actor its camera aims at (5209, S32), its
//! pose (5211, S32) and the pose's speed (5212, F32), humanoid (5213, U8), transition delay (5218, F32) and previous
//! pose (5219, S32), its origin and final placement (5214, 5215, 5221, 5222), its inventory mask (5217, U8), master
//! (5223, U8), LOD (5224, S32), ambient pattern (5225, S32), scale (5226, F32), the actor it is a crust of (5640, S32)
//! and its actions (5206, a generic list by reference).
//!
//! An action (`Action::Action` 0x007DA530): its type (5300, U8, the `CutsceneActionType` the exe makes its class by),
//! start and stop (5301, 5302, F32, seconds on the cutscene's clock; a stop of 1e10 is its end), category (5304, U8)
//! and curves (5303, a list of CURV), then its type's own fields ([`Kind`]). A curve (CURV, `Curve::Curve` 0x007D2350):
//! its base (5350, F32), its vertices (5351, VERT: a time 5370 and a value 5371, F32) and the transitions between them
//! (5352, TRAN: a kind 5380, U8, and two controls 5381 and 5382, each a VERT).
//!
//! # Reading
//!
//! The exe reads a number by its field's slot whatever the field's type (`Gff4::StructReader::ReadDword` 0x004E4300,
//! `ReadByte` 0x004EBFC0, `ReadFloat` 0x004EBF70, `ReadFloatVector4ById` 0x00589D70), each with a default where the
//! struct's template has no such field, and so does this reader: every value below is the one the exe's constructor
//! keeps, its default where the file has none. On the game's files every template has every one of its fields, of the
//! types above, so the defaults never show there; they are what a mod's file without them gets.
//!
//! Where the exe makes nothing, neither does this: an actor whose id is -1 or absent (`CutscenePlayer::AddActor`
//! 0x007E0D20 deletes it), and an action of a type no constructor takes (`CreateAction` returns none and `AddAction`
//! 0x007DEAC0 keeps none). DAOLib keeps both; the game's files have neither.
//!
//! What the constructors do beyond keeping a field is not this reader's: a spoken line's and a face's stop made 1e10
//! (0x007DC3EC, 0x007DD1B0), a skip marker kept only where the run time is 0 or past its start (`ActionSkipMarker`
//! 0x007DCC60), a movie's extension added, sounds and faces loaded. The file's own values are given for those. The one
//! value kept otherwise than read is an animation's link to movement, which its constructor keeps as 0 under the
//! clip's travel ([`PlayAnimation::link_to_movement`]). The fields no constructor reads are not given: an animation's
//! blend tree (5401), which DAOLib reads.

mod action;
mod curve;

#[cfg(test)]
mod tests;

pub use action::{
    Action, AnimateFace, EffectParameter, Fog, FrameBufferEffect, Headtracking, JumpToCamera, JumpToPlace, Kind,
    LinkToActor, NO_CATEGORY, OrientationKey, PlayAnimation, PositionKey, Shake, SpeakLine,
};
pub use curve::{BEZIER, Curve, LINEAR, STEP, Transition, Vertex};

use action::actions;
use curve::curves;

use crate::bytes::{self, ReadError};
use crate::conversation;
use crate::gff4;
use crate::plot::{slot_byte, slot_word};

const NAME: u32 = 2;
const AREA: u32 = 3010;
const RUN_TIME: u32 = 5000;
const END_SCRIPT: u32 = 5001;
const BLEND_TREE: u32 = 5007;
const MOVIE: u32 = 5008;
const LOD_CURVES: u32 = 5011;
const CLIP_EVENTS: u32 = 5012;
const ENABLE_LEVEL_FBES: u32 = 5013;
const LOD_ORIGIN_POSITION: u32 = 5014;
const LOD_ORIGIN_ORIENTATION: u32 = 5015;
const FPS: u32 = 5016;
const STAGE: u32 = 5017;
const PLAY_UNTIL_VO_COMPLETES: u32 = 5018;
const AREA_REQUIRED: u32 = 5019;
const SHADOW_RADIUS: u32 = 5020;
const LIGHT_OCCLUSION: u32 = 5021;
const HENCHMAN_TAG: u32 = 5050;
const HENCHMAN_ACTIONS: u32 = 5051;
const RESOURCES: u32 = 5100;
const ACTORS: u32 = 5200;

const ACTOR_ID: u32 = 5201;
const ACTOR_MODEL: u32 = 5202;
const ACTOR_ACTIONS: u32 = 5206;
const ACTOR_CREATURE: u32 = 5208;
const ACTOR_CAMERA_TARGET: u32 = 5209;
const ACTOR_POSE: u32 = 5211;
const ACTOR_POSE_SPEED: u32 = 5212;
const ACTOR_POSE_HUMANOID: u32 = 5213;
const ACTOR_ORIGIN_POSITION: u32 = 5214;
const ACTOR_ORIGIN_ORIENTATION: u32 = 5215;
const ACTOR_MAPPING_TAG: u32 = 5216;
const ACTOR_INVENTORY: u32 = 5217;
const ACTOR_TRANSITION_DELAY: u32 = 5218;
const ACTOR_PREVIOUS_POSE: u32 = 5219;
const ACTOR_MAPPING_REQUIRED: u32 = 5220;
const ACTOR_FINAL_POSITION: u32 = 5221;
const ACTOR_FINAL_ORIENTATION: u32 = 5222;
const ACTOR_MASTER: u32 = 5223;
const ACTOR_LOD: u32 = 5224;
const ACTOR_AMBIENT_ANIM: u32 = 5225;
const ACTOR_SCALE: u32 = 5226;
const ACTOR_CRUST_TARGET: u32 = 5640;

/// The frames a second `CutscenePlayer::Load` takes for a cutscene that names none (0x007E1AEB); a written 0 is kept.
pub const DEFAULT_FPS: u32 = 30;
/// The shadows' range `Load` takes for a cutscene that names none: the float 30.0 at 0x00ADEBCC.
pub const DEFAULT_SHADOW_RADIUS: f32 = 30.0;
/// The id that names no actor: the -1 the exe's readers take where a field of an actor's id is absent.
pub const NO_ACTOR: u32 = u32::MAX;
/// The inventory mask that keeps every slot, `Actor::Actor`'s default (0x007E020F).
pub const EVERY_SLOT: u8 = 0xFF;

/// A pose, previous pose or ambient pattern that is none: the -1 the exe tests for (`usesPose = pose != -1`).
const NONE: i32 = -1;
/// The quaternion (x, y, z, w) that turns nothing: the default of every orientation the exe reads here.
const IDENTITY: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
/// The pose's speed, a scale and a look's speed where the file has none: 1, unchanged.
const UNCHANGED: f32 = 1.0;

/// A cutscene: the top struct of a `.cut`, or a `CUT` struct a conversation's line holds.
#[derive(Clone, Debug, PartialEq)]
pub struct Cutscene {
    /// EnvArea (3010): the area it plays in (`"bhm500ar_tower_harrowing"`).
    pub area: String,
    /// CutsceneRunTime (5000): seconds.
    pub run_time: f32,
    /// 5001: the script run when a script's cutscene ends, skipped or not.
    pub end_script: String,
    /// 5007: the blend tree its clips are in (`"bhmcs_intro.cub"`).
    pub blend_tree: String,
    /// 5008: a movie played in its place (`CutscenePlayer::Update` 0x007E3D30), its name without the extension.
    pub movie: String,
    /// 5016: its frames a second, [`DEFAULT_FPS`] where it names none.
    pub fps: u32,
    /// CutsceneStageResRef (5017): the stage it plays on.
    pub stage: String,
    /// 5019: whether it plays only in an area; true where it names none.
    pub area_required: bool,
    /// 5018: whether it plays until its lines' voices end.
    pub play_until_vo_completes: bool,
    /// 5012: whether its clips' sound events fire (the player's +0x11B); true where it names none.
    pub clip_events: bool,
    /// CutsceneEnableLevelFBEs (5013): whether the area's frame effects stay on; true where it names none.
    pub enable_level_fbes: bool,
    /// CutsceneShadowRadius (5020): the shadows' range while it plays, above 0; [`DEFAULT_SHADOW_RADIUS`] where it
    /// names none.
    pub shadow_radius: f32,
    /// CutsceneLightOcclusion (5021): whether the sun's shade falls under figures while it plays.
    pub light_occlusion: bool,
    /// CutsceneLodCurves (5011): the player's LOD position by time, x, y and z in the frame below (the exe reads them
    /// as such only where there are three, `ReadAreaTagAndLodPosition` 0x007D2E70).
    pub lod_curves: Vec<Curve>,
    /// 5014: the LOD curves' frame's position.
    pub lod_origin_position: [f32; 3],
    /// 5015: and its turn, a quaternion (x, y, z, w).
    pub lod_origin_orientation: [f32; 4],
    /// CutsceneHenchmanTag (5050).
    pub henchman_tag: String,
    /// CutsceneHenchmanActions (5051): actions `CutscenePlayer::ApplyHenchmanActions` (0x007DF120) puts on the
    /// henchman's actor, made as an actor's are.
    pub henchman_actions: Vec<Action>,
    /// 5100: the resources it preloads (`"da_dof.ffx.xml"`), in the file's order.
    pub resources: Vec<String>,
    /// 5200: its actors, in the file's order, those with no id left out.
    pub actors: Vec<Actor>,
}

/// One of a cutscene's actors: a camera, the master, or a figure a mapping tag binds to the area's creature.
#[derive(Clone, Debug, PartialEq)]
pub struct Actor {
    /// Name (2): the toolset's, `"MASTER"`, `"Camera 4"`.
    pub name: String,
    /// 5201: what other actors' actions name it by; never [`NO_ACTOR`].
    pub id: u32,
    /// 5223: the master actor.
    pub master: bool,
    /// 5202: its model, `"tools_null"` for a camera or the master.
    pub model: String,
    /// 5208: the template it is made from; empty for none.
    pub creature: String,
    /// 5216: the tag of the area's creature that plays it; empty for none.
    pub mapping_tag: String,
    /// 5220: whether that creature must be found.
    pub mapping_required: bool,
    /// 5214, 5215: its origin, a position and a quaternion (x, y, z, w).
    pub origin_position: [f32; 3],
    pub origin_orientation: [f32; 4],
    /// 5221, 5222: where it ends.
    pub final_position: [f32; 3],
    pub final_orientation: [f32; 4],
    /// 5209: the actor its camera aims at; none for -1.
    pub camera_target: Option<u32>,
    /// 5217: the inventory slots it keeps, by bit; [`EVERY_SLOT`] where it names none.
    pub inventory: u8,
    /// CutsceneActorPose (5211): its pose clip, `pose_<n>`; none for -1.
    pub pose: Option<i32>,
    /// 5212: the pose loop's rate; 1 where it names none.
    pub pose_speed: f32,
    /// 5213: set where it names none (the exe's default 1, 0x007E02A3; DAOLib takes 0).
    pub pose_humanoid: bool,
    /// 5218: seconds into the cut its pose starts.
    pub transition_delay: f32,
    /// 5219: the pose it stood in before the cut; none for -1.
    pub previous_pose: Option<i32>,
    /// 5225: the ambient pattern its creature takes back when the cut releases it, where above 0; -1 where it names
    /// none.
    pub ambient_anim: i32,
    /// 5640: the id of the actor it is a crust of; none for -1.
    pub crust_target: Option<u32>,
    /// 5224: the model level it is held at while bound.
    pub lod: i32,
    /// 5226: its model's scale; 1 where it names none.
    pub scale: f32,
    /// 5206: its actions, in the file's order, those of a type the exe makes nothing of left out.
    pub actions: Vec<Action>,
}

impl Cutscene {
    /// The cutscene of a `.cut` file's bytes. An error for bytes that are no GFF4, for a GFF4 the exe would not load
    /// one from (another version than `V4.0`; its type is not asked), and for one with no top struct.
    pub fn parse(bytes: &[u8]) -> Result<Self, ReadError> {
        let file = gff4::File::parse(bytes)?;
        if file.version() != gff4::Version::V40 {
            return Err(ReadError {
                at: 4,
                what: "not a cutscene: the exe loads one only from GFF V4.0",
            });
        }
        let root = file.root().ok_or(ReadError {
            at: 20,
            what: "a cutscene with no struct template",
        })?;
        Ok(Self::of(&file, &root))
    }

    /// The cutscene a conversation's line holds in its own file ([`conversation::Cut::InLine`]); none for a line past
    /// the last and one whose cut is no `CUT`.
    pub fn of_line<'f>(file: &'f gff4::File<'f>, line: usize) -> Option<Self> {
        let cut = conversation::line_cut(file, line)?;
        Some(Self::of(file, &cut))
    }

    /// The cutscene a struct of `file` holds: a `.cut`'s top struct or a line's `CUT`, read as `CutscenePlayer::Load`
    /// (0x007E1910) reads it.
    pub fn of(file: &gff4::File<'_>, cut: &gff4::Struct<'_>) -> Self {
        let bytes = file.bytes();
        let float = |label| slot_float(bytes, cut, label);
        let flag = |label| slot_byte(bytes, cut, label).map(|b| b != 0);
        Self {
            area: text(cut, AREA),
            run_time: float(RUN_TIME).unwrap_or(0.0),
            end_script: text(cut, END_SCRIPT),
            blend_tree: text(cut, BLEND_TREE),
            movie: text(cut, MOVIE),
            fps: slot_word(bytes, cut, FPS).unwrap_or(DEFAULT_FPS),
            stage: text(cut, STAGE),
            area_required: flag(AREA_REQUIRED).unwrap_or(true),
            play_until_vo_completes: flag(PLAY_UNTIL_VO_COMPLETES).unwrap_or(false),
            clip_events: flag(CLIP_EVENTS).unwrap_or(true),
            enable_level_fbes: flag(ENABLE_LEVEL_FBES).unwrap_or(true),
            shadow_radius: float(SHADOW_RADIUS).unwrap_or(DEFAULT_SHADOW_RADIUS),
            light_occlusion: flag(LIGHT_OCCLUSION).unwrap_or(false),
            lod_curves: curves(bytes, cut, LOD_CURVES),
            lod_origin_position: slot_floats(bytes, cut, LOD_ORIGIN_POSITION).unwrap_or_default(),
            lod_origin_orientation: slot_floats(bytes, cut, LOD_ORIGIN_ORIENTATION).unwrap_or(IDENTITY),
            henchman_tag: text(cut, HENCHMAN_TAG),
            henchman_actions: actions(bytes, cut, HENCHMAN_ACTIONS),
            resources: cut.strings(RESOURCES),
            actors: list_structs(cut.list(ACTORS).as_ref())
                .filter_map(|actor| Actor::of(bytes, &actor))
                .collect(),
        }
    }
}

impl Actor {
    /// An actor as `Actor::Actor` (0x007DFC60) reads it; none for one whose id is -1 or absent (0x007DFF83), which
    /// `CutscenePlayer::AddActor` (0x007E0D20) deletes.
    fn of(bytes: &[u8], s: &gff4::Struct<'_>) -> Option<Self> {
        let id = slot_word(bytes, s, ACTOR_ID).unwrap_or(NO_ACTOR);
        if id == NO_ACTOR {
            return None;
        }
        let word = |label| slot_word(bytes, s, label);
        let signed = |label| word(label).map(|w| w as i32);
        let float = |label| slot_float(bytes, s, label);
        let flag = |label| slot_byte(bytes, s, label).map(|b| b != 0);
        Some(Self {
            name: text(s, NAME),
            id,
            master: flag(ACTOR_MASTER).unwrap_or(false),
            model: text(s, ACTOR_MODEL),
            creature: text(s, ACTOR_CREATURE),
            mapping_tag: text(s, ACTOR_MAPPING_TAG),
            mapping_required: flag(ACTOR_MAPPING_REQUIRED).unwrap_or(false),
            origin_position: slot_floats(bytes, s, ACTOR_ORIGIN_POSITION).unwrap_or_default(),
            origin_orientation: slot_floats(bytes, s, ACTOR_ORIGIN_ORIENTATION).unwrap_or(IDENTITY),
            final_position: slot_floats(bytes, s, ACTOR_FINAL_POSITION).unwrap_or_default(),
            final_orientation: slot_floats(bytes, s, ACTOR_FINAL_ORIENTATION).unwrap_or(IDENTITY),
            camera_target: word(ACTOR_CAMERA_TARGET).filter(|&t| t != NO_ACTOR),
            inventory: slot_byte(bytes, s, ACTOR_INVENTORY).unwrap_or(EVERY_SLOT),
            pose: signed(ACTOR_POSE).filter(|&p| p != NONE),
            pose_speed: float(ACTOR_POSE_SPEED).unwrap_or(UNCHANGED),
            pose_humanoid: flag(ACTOR_POSE_HUMANOID).unwrap_or(true),
            transition_delay: float(ACTOR_TRANSITION_DELAY).unwrap_or(0.0),
            previous_pose: signed(ACTOR_PREVIOUS_POSE).filter(|&p| p != NONE),
            ambient_anim: signed(ACTOR_AMBIENT_ANIM).unwrap_or(NONE),
            crust_target: word(ACTOR_CRUST_TARGET).filter(|&t| t != NO_ACTOR),
            lod: signed(ACTOR_LOD).unwrap_or(0),
            scale: float(ACTOR_SCALE).unwrap_or(UNCHANGED),
            actions: actions(bytes, s, ACTOR_ACTIONS),
        })
    }
}

/// A string field's text; empty where the struct has none, as the exe's readers take `""`.
fn text(s: &gff4::Struct<'_>, label: u32) -> String {
    s.string(label).unwrap_or_default()
}

fn list_structs<'f>(list: Option<&gff4::List<'f>>) -> impl Iterator<Item = gff4::Struct<'f>> {
    list.into_iter().flat_map(gff4::List::structs)
}

/// A field's slot read as a float whatever its type, as `Gff4::StructReader::ReadFloat` (0x004EBF70) reads it. None
/// where the struct has no such field or the slot is out of the bytes.
pub(crate) fn slot_float(bytes: &[u8], s: &gff4::Struct<'_>, label: u32) -> Option<f32> {
    slot_word(bytes, s, label).map(f32::from_bits)
}

/// A field's slot read as `N` floats whatever its type, as `ReadFloatVector3` and `ReadFloatVector4ById` (0x00589D70)
/// read a vector or a quaternion. None as for [`slot_float`].
pub(crate) fn slot_floats<const N: usize>(bytes: &[u8], s: &gff4::Struct<'_>, label: u32) -> Option<[f32; N]> {
    let at = s.offset().checked_add(s.field(label)?.offset as usize)?;
    let raw = bytes::slice(bytes, at, N * size_of::<f32>(), "GFF4 floats").ok()?;
    let mut out = [0.0; N];
    for (value, four) in out.iter_mut().zip(raw.as_chunks::<4>().0) {
        *value = f32::from_le_bytes(*four);
    }
    Some(out)
}
