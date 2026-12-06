//! A cutscene (`.cut`), and the cutscene a conversation's line holds in its own file: its length and clock, the script
//! run at its end, its area, stage, movie and blend tree, the player's LOD path, the henchman's actions, the resources
//! it preloads, and its actors, each with its queue of actions on the cutscene's clock and the curves that move them.
//!
//! Sources: the game's files (3,708 copies of `.cut` in the install's readable archives, every one GFF `V4.0` of type
//! `CUT ` `V1.0`, and the 32,288 `CUT` structs the lines of the 1,718 conversations hold); DAOLib's reading
//! (`src/dao/core/Cutscene.cpp`, `Cutscene.h` at daa5266); and the exe's own constructors, which this follows where they
//! differ: `CutscenePlayer::Load` (0x007E1910), `EC::Cutscene::Actor::Actor` (0x007DFC60), `Actor::Action::Action`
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
//! mapping tag (5216) and whether the mapping is required (5220, U8), the actor its camera aims at (5209, S32), its pose
//! (5211, S32) and the pose's speed (5212, F32), humanoid (5213, U8), transition delay (5218, F32) and previous pose
//! (5219, S32), its origin and final placement (5214, 5215, 5221, 5222), its inventory mask (5217, U8), master (5223,
//! U8), LOD (5224, S32), ambient pattern (5225, S32), scale (5226, F32), the actor it is a crust of (5640, S32) and its
//! actions (5206, a generic list by reference).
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

use crate::bytes::{self, ReadError};
use crate::conversation;
use crate::gff4;
use crate::plot::{LocalisedString, slot_byte, slot_word};

const TAG: u32 = 1;
const NAME: u32 = 2;
const TEXT: u32 = 22;
const AREA: u32 = 3010;
const FOG_ENABLED: u32 = 3168;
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

const ACTION_TYPE: u32 = 5300;
const ACTION_START: u32 = 5301;
const ACTION_STOP: u32 = 5302;
const ACTION_CURVES: u32 = 5303;
const ACTION_CATEGORY: u32 = 5304;

const CURVE_BASE: u32 = 5350;
const CURVE_VERTICES: u32 = 5351;
const CURVE_TRANSITIONS: u32 = 5352;
const VERTEX_TIME: u32 = 5370;
const VERTEX_VALUE: u32 = 5371;
const TRANSITION_KIND: u32 = 5380;
const TRANSITION_CONTROL1: u32 = 5381;
const TRANSITION_CONTROL2: u32 = 5382;

const ANIMATION: u32 = 5400;
const ANIMATION_SPEED: u32 = 5402;
const ANIMATION_START_OFFSET: u32 = 5403;
const ANIMATION_PLAY_GAD: u32 = 5405;
const ANIMATION_LINK_TO_MOVEMENT: u32 = 5407;
const ANIMATION_GAD_KEYS_POS: u32 = 5408;
const ANIMATION_GAD_KEYS_ORI: u32 = 5409;
const ANIMATION_BLEND_GAD: u32 = 5410;
const ANIMATION_EXTEND_GAD: u32 = 5411;
const ANIMATION_LINK_TO_MOVE_DIST: u32 = 5412;
const ANIMATION_APPLY_FUTURE_GADS: u32 = 5413;
const EFFECT_NAME: u32 = 5521;
const EFFECT_PARAMETERS: u32 = 5522;
const PARAMETER_NAME: u32 = 5523;
const PARAMETER_VALUE: u32 = 5524;
const PARAMETER_CURVE: u32 = 5525;
const PARAMETER_ELEMENT: u32 = 5526;
const LINE_LIPSYNC: u32 = 5562;
const LINE_VO_BANK: u32 = 5563;
const LINE_FACE_LEVEL: u32 = 5564;
const LINE_NO_VO_IN_GAME: u32 = 5565;
const STAGE_CAMERA_DEFAULT: u32 = 5570;
const STAGE_CAMERA_HENCHMAN: u32 = 5571;
const PLACE_LOOK_AT: u32 = 5580;
const SHAKE_TYPE: u32 = 5600;
const SHAKE_SEED: u32 = 5603;
const SHAKE_FREQUENCY: u32 = 5604;
const SHAKE_NOISE_TYPE: u32 = 5605;
const SHAKE_CORRELATED: u32 = 5606;
const SHAKE_ROUGHNESS: u32 = 5607;
const SHAKE_RAMP_IN: u32 = 5608;
const SHAKE_RAMP_OUT: u32 = 5609;
const ACTIVE_CAMERA: u32 = 5610;
const HEADTRACK_TARGET: u32 = 5620;
const HEADTRACK_SPEED: u32 = 5621;
const HEADTRACK_REALIGN_START: u32 = 5628;
const HEADTRACK_REALIGN_CONTINUE: u32 = 5629;
const LINK_TARGET: u32 = 5630;
const LINK_NODE: u32 = 5631;
const LINK_IS_TARGET_CRUST: u32 = 5636;
const LINK_USE_OFFSET: u32 = 5637;
const SOUND: u32 = 5670;
const VISIBLE: u32 = 5680;
const TOGGLE_PHYSICS: u32 = 5700;
const DRAW_MAIN: u32 = 5730;
const DRAW_OFF: u32 = 5731;
const PLAY_MOVIE: u32 = 5740;
const GORE: u32 = 5750;
const FOG_COLOR: u32 = 22529;
const FOG_INTENSITY: u32 = 22530;
const FOG_CAP: u32 = 22531;
const FOG_ZENITH: u32 = 22532;

/// The frames a second `CutscenePlayer::Load` takes for a cutscene that names none (0x007E1AEB); a written 0 is kept.
pub const DEFAULT_FPS: u32 = 30;
/// The shadows' range `Load` takes for a cutscene that names none: the float 30.0 at 0x00ADEBCC.
pub const DEFAULT_SHADOW_RADIUS: f32 = 30.0;
/// The id that names no actor: the -1 the exe's readers take where a field of an actor's id is absent.
pub const NO_ACTOR: u32 = u32::MAX;
/// The inventory mask that keeps every slot, `Actor::Actor`'s default (0x007E020F).
pub const EVERY_SLOT: u8 = 0xFF;
/// An action's category where the file gives none (`Action::Action` 0x007DA530).
pub const NO_CATEGORY: u8 = 0xFF;
/// A transition's kinds as `Curve::ValueAt` (0x007D2440) reads them: a cubic Bezier whose two controls are absolute
/// (time, value) points, a straight line, and the first vertex's value held to the next. Any other is the curve's base.
pub const BEZIER: u8 = 0;
pub const LINEAR: u8 = 1;
pub const STEP: u8 = 2;

/// A pose, previous pose or ambient pattern that is none: the -1 the exe tests for (`usesPose = pose != -1`).
const NONE: i32 = -1;
/// The quaternion (x, y, z, w) that turns nothing: the default of every orientation the exe reads here.
const IDENTITY: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
/// The type `Action::Action` and `CreateAction` take for an action that has none; no constructor takes it.
const NO_TYPE: u8 = 0;
/// The pose's speed, a scale and a look's speed where the file has none: 1, unchanged.
const UNCHANGED: f32 = 1.0;
/// The floats of a GAD position key (a time, then x, y, z) and of an orientation key (a time, then x, y, z, w): the exe
/// counts a list's keys as its floats over these, a part key at the end left out (`ActionPlayAnimation::ApplyGadStep`
/// 0x007D92E0: `count >> 2` and `count / 5`).
const POSITION_KEY: usize = 4;
const ORIENTATION_KEY: usize = 5;

/// The cutscene types `CreateAction` (0x007DDAA0) makes an action of, by its switch.
const PLAY_ANIMATION: u8 = 4;
const MAKE_ACTIVE_CAMERA: u8 = 11;
const CAMERA_FOV: u8 = 13;
const MOVE_SPLINE: u8 = 17;
const ROTATE: u8 = 18;
const FRAME_BUFFER_EFFECT: u8 = 19;
const SHAKE: u8 = 20;
const SPEAK_LINE: u8 = 23;
const JUMP_TO_CAMERA: u8 = 24;
const JUMP_TO_PLACE: u8 = 25;
const LINK_TO_ACTOR: u8 = 27;
const HEADTRACKING: u8 = 28;
const PLAY_SOUND: u8 = 31;
const CHANGE_VISIBILITY: u8 = 32;
const LIGHT_RADIUS: u8 = 33;
const LIGHT_INTENSITY: u8 = 34;
const LIGHT_COLOR: u8 = 35;
const TOGGLE_CLOTH_PHYSICS: u8 = 36;
const SNAP_TO_WALKMESH: u8 = 38;
const ORIENTATION_FOLLOWS_CURVE: u8 = 39;
const DRAW_WEAPON: u8 = 41;
const PLAY_MOVIE_TYPE: u8 = 42;
const AUTO_ADJUST_HEIGHT: u8 = 43;
const ANIMATE_FACE: u8 = 44;
const SET_GORE: u8 = 45;
const SET_FOG: u8 = 46;
const SKIP_MARKER: u8 = 47;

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
    /// CutsceneLodCurves (5011): the player's LOD position by time, x, y and z in the frame below (the exe reads them as
    /// such only where there are three, `ReadAreaTagAndLodPosition` 0x007D2E70).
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

/// One action of an actor's queue.
#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    /// Its struct's template, `"AANI"`, `"TRAK"`: the exe goes by the type ([`Kind`]), this names the struct.
    pub template: String,
    /// 5301: seconds into the cutscene.
    pub start: f32,
    /// 5302: as the file has it; 1e10 is the cutscene's end.
    pub stop: f32,
    /// 5304: [`NO_CATEGORY`] where it names none.
    pub category: u8,
    /// 5303: the values it moves over time, by index.
    pub curves: Vec<Curve>,
    /// 5300: its type, and its type's own fields.
    pub kind: Kind,
}

/// An action's type (5300) as `CreateAction` (0x007DDAA0) makes its class, with the fields its constructor reads. A
/// type of no fields of its own moves what its curves say: a field of view (13), a position (17, x, y, z), an
/// orientation (18, yaw, pitch, roll in degrees), a light's radius, intensity or colour (33 to 35).
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// 4, `ActionPlayAnimation` (0x007DAD20).
    PlayAnimation(PlayAnimation),
    /// 11, `ActionMakeActiveCamera` (0x007DC940): the actor whose camera becomes the cutscene's (5610); none for -1.
    MakeActiveCamera { camera: Option<u32> },
    /// 13, `ActionCameraFOV`.
    CameraFov,
    /// 17, `ActionMoveSpline`.
    MoveSpline,
    /// 18, `ActionRotate`.
    Rotate,
    /// 19, `ActionFrameBufferEffect` (0x007DBB60).
    FrameBufferEffect(FrameBufferEffect),
    /// 20, `ActionShake` (0x007DA990).
    Shake(Shake),
    /// 23, `ActionSpeakLine` (0x007DC0D0).
    SpeakLine(SpeakLine),
    /// 24, `ActionJumpToCamera` (0x007DC450).
    JumpToCamera(JumpToCamera),
    /// 25, `ActionJumpToPlace` (0x007DC580).
    JumpToPlace(JumpToPlace),
    /// 27, `ActionLinkToActor` (0x007DB900).
    LinkToActor(LinkToActor),
    /// 28, `ActionHeadtracking` (0x007DA820).
    Headtracking(Headtracking),
    /// 31, `ActionSound` (0x007DA670): the sound event (5670), `"<project>/<event>"`.
    Sound { event: String },
    /// 32, `ActionChangeVisibility` (0x007DBA50): whether the actor is shown (5680).
    ChangeVisibility { visible: bool },
    /// 33, `ActionLightRadius`.
    LightRadius,
    /// 34, `ActionLightIntensity`.
    LightIntensity,
    /// 35, `ActionLightColor`.
    LightColor,
    /// 36, `ActionTogglePhysics` (0x007DC9D0): the cloth physics switch (5700).
    TogglePhysics { cloth_physics: bool },
    /// 38, `ActionSnapToWalkmesh`.
    SnapToWalkmesh,
    /// 39, `ActionOrientationFollowsCurve`.
    OrientationFollowsCurve,
    /// 41, `ActionDrawWeapon` (0x007DCE50): the main hand's weapon drawn (5730), and the off hand's (5731).
    DrawWeapon { main: bool, off: bool },
    /// 42, `ActionPlayMovie` (0x007DCF20): the movie (5740) as the file has it; the exe adds `.bik` to a name with no
    /// extension.
    PlayMovie { movie: String },
    /// 43, `ActionAutoAdjustHeight`.
    AutoAdjustHeight,
    /// 44, `ActionAnimateFace` (0x007DD1B0).
    AnimateFace(AnimateFace),
    /// 45, `ActionSetGore` (0x007DCA60): the gore level (5750).
    SetGore { gore: f32 },
    /// 46, `ActionSetFog` (0x007DCAF0).
    SetFog(Fog),
    /// 47, `ActionSkipMarker` (0x007DCC60): a place a skip jumps to, at its start.
    SkipMarker,
}

/// An animation (type 4): a clip of the cutscene's blend tree, and how far its travel carries its actor.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayAnimation {
    /// 5400: the clip's entry in the blend tree.
    pub animation: String,
    /// 5402: the clip's time scale.
    pub speed: f32,
    /// 5403: the clip's time offset.
    pub start_offset: f32,
    /// 5405: the clip's travel (the keys below) is applied.
    pub play_gad: bool,
    /// 5410: the travel is blended by the action's first curve.
    pub blend_gad: bool,
    /// 5411: the last key stays when the clip ends.
    pub extend_gad: bool,
    /// 5413: the clip's turn counts in the extended travel's.
    pub apply_future_gads: bool,
    /// 5407: above 0, the clip's time follows [`PlayAnimation::link_distances`] and not the clock; 0 where the travel
    /// is played, as the constructor keeps it (0x007DB058 to 0x007DB072).
    pub link_to_movement: f32,
    /// 5412: a key each 1/30 s, in the file's order.
    pub link_distances: Vec<f32>,
    /// GadKeysPos (5408): where the clip's root has gone, cumulative from its start.
    pub gad_positions: Vec<PositionKey>,
    /// GadKeysOri (5409): and how far it has turned.
    pub gad_orientations: Vec<OrientationKey>,
}

/// A key of a clip's travel: a time into the clip and a position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PositionKey {
    pub time: f32,
    pub position: [f32; 3],
}

/// A key of a clip's turn: a time into the clip and a quaternion (x, y, z, w).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OrientationKey {
    pub time: f32,
    pub orientation: [f32; 4],
}

/// A frame-buffer effect (type 19).
#[derive(Clone, Debug, PartialEq)]
pub struct FrameBufferEffect {
    /// 5521: the effect, `"da_dof"`, `"da_colorfade"`.
    pub effect: String,
    /// 5522: its parameters, in the file's order; the exe keeps those its effect has a resource of.
    pub parameters: Vec<EffectParameter>,
}

/// A frame-buffer effect's parameter.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectParameter {
    /// 5523: the effect's resource it sets.
    pub name: String,
    /// 5524: its value.
    pub value: f32,
    /// 5525: the action's curve that moves it, the byte as the file has it (S8); 0 where it names none, as the
    /// constructor reads it (DAOLib takes -1).
    pub curve: i8,
    /// 5526: the element of a vector resource it sets, 0 to 3; 0 where it names none (DAOLib takes -1).
    pub element: i8,
}

/// A shake (type 20).
#[derive(Clone, Debug, PartialEq)]
pub struct Shake {
    /// 5600: 1 turns the actor, 2 moves it, any other does nothing.
    pub kind: u8,
    /// 5603: the noise's seed.
    pub seed: u32,
    /// 5604.
    pub frequency: f32,
    /// 5605: 0 white, 1 smooth, 2 fractal.
    pub noise: u8,
    /// 5606.
    pub correlated: bool,
    /// 5607.
    pub roughness: f32,
    /// 5608, 5609: seconds.
    pub ramp_in: f32,
    pub ramp_out: f32,
}

/// A spoken line (type 23).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpeakLine {
    /// Text (22): the line; none where the action has no such field, which builds no voice's name.
    pub text: Option<LocalisedString>,
    /// 5562: the face's set, which the voice's name then replaces.
    pub lipsync: String,
    /// 5563: the voice's FMOD project.
    pub vo_bank: String,
    /// CutsceneActionSpeakLineFaHeadMove (5564): the face player's level, the byte as the file has it.
    pub face_level: u8,
    /// CutsceneActionSpeakLineNoVOIngame (5565): no voice is played in the game.
    pub no_vo_in_game: bool,
}

/// A cut to one of the stage's cameras (type 24).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JumpToCamera {
    /// Tag (1): the camera's, or with `place_default` a place's.
    pub tag: String,
    /// 5570: the tag is a place's, whose default camera is the camera.
    pub place_default: bool,
    /// 5571: the camera is the henchman's place's default.
    pub henchman: bool,
}

/// A move to one of the stage's places (type 25).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JumpToPlace {
    /// Tag (1): the place's.
    pub tag: String,
    /// 5580: a place the actor is turned to face; empty for none.
    pub look_at: String,
}

/// A link to another actor (type 27).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkToActor {
    /// 5630: the target's id; 0 where it names none, as the constructor reads it.
    pub target: u32,
    /// 5631: the target's weaponparts.gda row linked to; 0 where it names none.
    pub node: i32,
    /// 5636: the target is a crust hook of its model.
    pub target_is_crust: bool,
    /// 5637: the actor's pose in its origin's frame is applied.
    pub use_offset: bool,
}

/// A look at another actor (type 28).
#[derive(Clone, Debug, PartialEq)]
pub struct Headtracking {
    /// 5620: the actor looked at, the signed id the action holds (+0x28): -1 for none, as where the action names none.
    pub target: i32,
    /// 5621: the look-at multiplier set on its first frame; 1 where it names none.
    pub speed: f32,
    /// 5628: the creature's facing refreshed on its first frame.
    pub realign_start: bool,
    /// 5629: and on each step while it runs.
    pub realign_continue: bool,
}

/// A face played without a spoken line (type 44).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnimateFace {
    /// Text (22): the line whose face plays, `<strref>_m`; none where the action has no such field.
    pub text: Option<LocalisedString>,
    /// 5564: the face player's level, the byte as the file has it.
    pub face_level: u8,
}

/// A fog setting (type 46).
#[derive(Clone, Debug, PartialEq)]
pub struct Fog {
    /// 3168.
    pub enabled: bool,
    /// 22529: red, green and blue.
    pub color: [f32; 3],
    /// 22530, 22531, 22532.
    pub intensity: f32,
    pub cap: f32,
    pub zenith: f32,
}

/// A value an action moves over time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Curve {
    /// 5350: the value with no vertices.
    pub base: f32,
    /// 5351: its keys, on the cutscene's clock.
    pub vertices: Vec<Vertex>,
    /// 5352: how it goes from each vertex to the next, the i-th from vertex i.
    pub transitions: Vec<Transition>,
}

/// A curve's key, or a transition's control: a time and a value.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vertex {
    /// 5370 (`Curve::GetVertexTime` 0x007D02C0); 0 where it names none.
    pub time: f32,
    /// 5371 (`GetVertexValue` 0x007D0310).
    pub value: f32,
}

/// How a curve goes from one vertex to the next.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Transition {
    /// 5380: [`BEZIER`], [`LINEAR`] or [`STEP`]; [`BEZIER`] where it names none.
    pub kind: u8,
    /// 5381, 5382: a Bezier's controls.
    pub control1: Vertex,
    pub control2: Vertex,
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
            actors: cut
                .structs(ACTORS)
                .iter()
                .filter_map(|actor| Actor::of(bytes, actor))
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

impl Action {
    /// An action as `Action::Action` (0x007DA530) and its type's constructor read it; none for a type `CreateAction`
    /// (0x007DDAA0) makes nothing of.
    fn of(bytes: &[u8], s: &gff4::Struct<'_>) -> Option<Self> {
        let kind = Kind::of(bytes, s, slot_byte(bytes, s, ACTION_TYPE).unwrap_or(NO_TYPE))?;
        Some(Self {
            template: s.label().to_owned(),
            start: slot_float(bytes, s, ACTION_START).unwrap_or(0.0),
            stop: slot_float(bytes, s, ACTION_STOP).unwrap_or(0.0),
            category: slot_byte(bytes, s, ACTION_CATEGORY).unwrap_or(NO_CATEGORY),
            curves: curves(bytes, s, ACTION_CURVES),
            kind,
        })
    }
}

impl Kind {
    /// The type's number, as the file's field 5300 holds it.
    pub fn number(&self) -> u8 {
        match self {
            Self::PlayAnimation(_) => PLAY_ANIMATION,
            Self::MakeActiveCamera { .. } => MAKE_ACTIVE_CAMERA,
            Self::CameraFov => CAMERA_FOV,
            Self::MoveSpline => MOVE_SPLINE,
            Self::Rotate => ROTATE,
            Self::FrameBufferEffect(_) => FRAME_BUFFER_EFFECT,
            Self::Shake(_) => SHAKE,
            Self::SpeakLine(_) => SPEAK_LINE,
            Self::JumpToCamera(_) => JUMP_TO_CAMERA,
            Self::JumpToPlace(_) => JUMP_TO_PLACE,
            Self::LinkToActor(_) => LINK_TO_ACTOR,
            Self::Headtracking(_) => HEADTRACKING,
            Self::Sound { .. } => PLAY_SOUND,
            Self::ChangeVisibility { .. } => CHANGE_VISIBILITY,
            Self::LightRadius => LIGHT_RADIUS,
            Self::LightIntensity => LIGHT_INTENSITY,
            Self::LightColor => LIGHT_COLOR,
            Self::TogglePhysics { .. } => TOGGLE_CLOTH_PHYSICS,
            Self::SnapToWalkmesh => SNAP_TO_WALKMESH,
            Self::OrientationFollowsCurve => ORIENTATION_FOLLOWS_CURVE,
            Self::DrawWeapon { .. } => DRAW_WEAPON,
            Self::PlayMovie { .. } => PLAY_MOVIE_TYPE,
            Self::AutoAdjustHeight => AUTO_ADJUST_HEIGHT,
            Self::AnimateFace(_) => ANIMATE_FACE,
            Self::SetGore { .. } => SET_GORE,
            Self::SetFog(_) => SET_FOG,
            Self::SkipMarker => SKIP_MARKER,
        }
    }

    /// The kind of a type's number with its constructor's fields read from `s`; none for a number `CreateAction`'s
    /// switch has no case of.
    fn of(bytes: &[u8], s: &gff4::Struct<'_>, number: u8) -> Option<Self> {
        let float = |label, default| slot_float(bytes, s, label).unwrap_or(default);
        let flag = |label| slot_byte(bytes, s, label).is_some_and(|b| b != 0);
        let byte = |label| slot_byte(bytes, s, label).unwrap_or(0);
        Some(match number {
            PLAY_ANIMATION => Self::PlayAnimation(PlayAnimation::of(bytes, s)),
            MAKE_ACTIVE_CAMERA => Self::MakeActiveCamera {
                camera: slot_word(bytes, s, ACTIVE_CAMERA).filter(|&c| c != NO_ACTOR),
            },
            CAMERA_FOV => Self::CameraFov,
            MOVE_SPLINE => Self::MoveSpline,
            ROTATE => Self::Rotate,
            FRAME_BUFFER_EFFECT => Self::FrameBufferEffect(FrameBufferEffect {
                effect: text(s, EFFECT_NAME),
                parameters: s
                    .structs(EFFECT_PARAMETERS)
                    .iter()
                    .map(|p| EffectParameter {
                        name: text(p, PARAMETER_NAME),
                        value: slot_float(bytes, p, PARAMETER_VALUE).unwrap_or(0.0),
                        curve: slot_byte(bytes, p, PARAMETER_CURVE).unwrap_or(0) as i8,
                        element: slot_byte(bytes, p, PARAMETER_ELEMENT).unwrap_or(0) as i8,
                    })
                    .collect(),
            }),
            SHAKE => Self::Shake(Shake {
                kind: byte(SHAKE_TYPE),
                seed: slot_word(bytes, s, SHAKE_SEED).unwrap_or(0),
                frequency: float(SHAKE_FREQUENCY, 0.0),
                noise: byte(SHAKE_NOISE_TYPE),
                correlated: flag(SHAKE_CORRELATED),
                roughness: float(SHAKE_ROUGHNESS, 0.0),
                ramp_in: float(SHAKE_RAMP_IN, 0.0),
                ramp_out: float(SHAKE_RAMP_OUT, 0.0),
            }),
            SPEAK_LINE => Self::SpeakLine(SpeakLine {
                text: LocalisedString::of(s, TEXT),
                lipsync: text(s, LINE_LIPSYNC),
                vo_bank: text(s, LINE_VO_BANK),
                face_level: byte(LINE_FACE_LEVEL),
                no_vo_in_game: flag(LINE_NO_VO_IN_GAME),
            }),
            JUMP_TO_CAMERA => Self::JumpToCamera(JumpToCamera {
                tag: text(s, TAG),
                place_default: flag(STAGE_CAMERA_DEFAULT),
                henchman: flag(STAGE_CAMERA_HENCHMAN),
            }),
            JUMP_TO_PLACE => Self::JumpToPlace(JumpToPlace {
                tag: text(s, TAG),
                look_at: text(s, PLACE_LOOK_AT),
            }),
            LINK_TO_ACTOR => Self::LinkToActor(LinkToActor {
                target: slot_word(bytes, s, LINK_TARGET).unwrap_or(0),
                node: slot_word(bytes, s, LINK_NODE).map_or(0, |w| w as i32),
                target_is_crust: flag(LINK_IS_TARGET_CRUST),
                use_offset: flag(LINK_USE_OFFSET),
            }),
            HEADTRACKING => Self::Headtracking(Headtracking {
                target: slot_word(bytes, s, HEADTRACK_TARGET).unwrap_or(NO_ACTOR).cast_signed(),
                speed: float(HEADTRACK_SPEED, UNCHANGED),
                realign_start: flag(HEADTRACK_REALIGN_START),
                realign_continue: flag(HEADTRACK_REALIGN_CONTINUE),
            }),
            PLAY_SOUND => Self::Sound { event: text(s, SOUND) },
            CHANGE_VISIBILITY => Self::ChangeVisibility { visible: flag(VISIBLE) },
            LIGHT_RADIUS => Self::LightRadius,
            LIGHT_INTENSITY => Self::LightIntensity,
            LIGHT_COLOR => Self::LightColor,
            TOGGLE_CLOTH_PHYSICS => Self::TogglePhysics {
                cloth_physics: flag(TOGGLE_PHYSICS),
            },
            SNAP_TO_WALKMESH => Self::SnapToWalkmesh,
            ORIENTATION_FOLLOWS_CURVE => Self::OrientationFollowsCurve,
            DRAW_WEAPON => Self::DrawWeapon {
                main: flag(DRAW_MAIN),
                off: flag(DRAW_OFF),
            },
            PLAY_MOVIE_TYPE => Self::PlayMovie {
                movie: text(s, PLAY_MOVIE),
            },
            AUTO_ADJUST_HEIGHT => Self::AutoAdjustHeight,
            ANIMATE_FACE => Self::AnimateFace(AnimateFace {
                text: LocalisedString::of(s, TEXT),
                face_level: byte(LINE_FACE_LEVEL),
            }),
            SET_GORE => Self::SetGore { gore: float(GORE, 0.0) },
            SET_FOG => Self::SetFog(Fog {
                enabled: flag(FOG_ENABLED),
                color: slot_floats(bytes, s, FOG_COLOR).unwrap_or_default(),
                intensity: float(FOG_INTENSITY, 0.0),
                cap: float(FOG_CAP, 0.0),
                zenith: float(FOG_ZENITH, 0.0),
            }),
            SKIP_MARKER => Self::SkipMarker,
            _ => return None,
        })
    }
}

impl PlayAnimation {
    fn of(bytes: &[u8], s: &gff4::Struct<'_>) -> Self {
        let flag = |label| slot_byte(bytes, s, label).is_some_and(|b| b != 0);
        let float = |label| slot_float(bytes, s, label).unwrap_or(0.0);
        let play_gad = flag(ANIMATION_PLAY_GAD);
        let link_to_movement = float(ANIMATION_LINK_TO_MOVEMENT);
        let positions = s.float_list(ANIMATION_GAD_KEYS_POS);
        let orientations = s.float_list(ANIMATION_GAD_KEYS_ORI);
        Self {
            animation: text(s, ANIMATION),
            speed: float(ANIMATION_SPEED),
            start_offset: float(ANIMATION_START_OFFSET),
            play_gad,
            blend_gad: flag(ANIMATION_BLEND_GAD),
            extend_gad: flag(ANIMATION_EXTEND_GAD),
            apply_future_gads: flag(ANIMATION_APPLY_FUTURE_GADS),
            link_to_movement: if play_gad && link_to_movement > 0.0 {
                0.0
            } else {
                link_to_movement
            },
            link_distances: s.float_list(ANIMATION_LINK_TO_MOVE_DIST),
            gad_positions: positions
                .as_chunks::<POSITION_KEY>()
                .0
                .iter()
                .map(|&[time, x, y, z]| PositionKey {
                    time,
                    position: [x, y, z],
                })
                .collect(),
            gad_orientations: orientations
                .as_chunks::<ORIENTATION_KEY>()
                .0
                .iter()
                .map(|&[time, x, y, z, w]| OrientationKey {
                    time,
                    orientation: [x, y, z, w],
                })
                .collect(),
        }
    }
}

impl Curve {
    /// A curve as `Curve::Curve` (0x007D2350) and its readers read it.
    fn of(bytes: &[u8], s: &gff4::Struct<'_>) -> Self {
        Self {
            base: slot_float(bytes, s, CURVE_BASE).unwrap_or(0.0),
            vertices: s.structs(CURVE_VERTICES).iter().map(|v| Vertex::of(bytes, v)).collect(),
            transitions: s
                .structs(CURVE_TRANSITIONS)
                .iter()
                .map(|t| Transition {
                    kind: slot_byte(bytes, t, TRANSITION_KIND).unwrap_or(BEZIER),
                    control1: t
                        .child(TRANSITION_CONTROL1)
                        .map(|c| Vertex::of(bytes, &c))
                        .unwrap_or_default(),
                    control2: t
                        .child(TRANSITION_CONTROL2)
                        .map(|c| Vertex::of(bytes, &c))
                        .unwrap_or_default(),
                })
                .collect(),
        }
    }
}

impl Vertex {
    /// A vertex as `GetVertexTime` and `GetVertexValue` read one.
    fn of(bytes: &[u8], s: &gff4::Struct<'_>) -> Self {
        Self {
            time: slot_float(bytes, s, VERTEX_TIME).unwrap_or(0.0),
            value: slot_float(bytes, s, VERTEX_VALUE).unwrap_or(0.0),
        }
    }
}

/// A list of curves.
fn curves(bytes: &[u8], s: &gff4::Struct<'_>, label: u32) -> Vec<Curve> {
    s.structs(label).iter().map(|c| Curve::of(bytes, c)).collect()
}

/// A generic list of actions, those of a type the exe makes nothing of left out.
fn actions(bytes: &[u8], s: &gff4::Struct<'_>, label: u32) -> Vec<Action> {
    s.structs(label).iter().filter_map(|a| Action::of(bytes, a)).collect()
}

/// A string field's text; empty where the struct has none, as the exe's readers take `""`.
fn text(s: &gff4::Struct<'_>, label: u32) -> String {
    s.string(label).unwrap_or_default()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gff4::{GENERIC, LIST, REFERENCE, STRUCT, Type};
    use crate::plot::tests::{At, Builder, GENERIC_REFS, S32, STRING, STRUCT_REFS, TLK, U8, U32};

    const F32: u16 = Type::F32 as u16;
    const S8: u16 = Type::S8 as u16;
    const VECTOR3: u16 = Type::Vector3 as u16;
    const QUATERNION: u16 = Type::Quaternion as u16;

    // The templates of the full test file, numbered in the order they are added: the top's and the actor's fields
    // name the curve's and the actor's, the curve's the vertex's and the transition's.
    const CURVE_T: u16 = 1;
    const VERTEX_T: u16 = 2;
    const TRANSITION_T: u16 = 3;
    const ACTOR_T: u16 = 4;
    const PARAMETER_T: u16 = 5;

    /// The type the full test file's unknown action has: a number `CreateAction`'s switch has no case of.
    const UNKNOWN_TYPE: u8 = 99;

    /// An action's template: the base fields every action has (`Action::Action` 0x007DA530), then its own.
    fn action_template(b: &mut Builder, label: [u8; 4], own: &[(u32, u16, u16)]) -> u16 {
        let mut fields = vec![
            (ACTION_TYPE, U8, 0),
            (ACTION_START, F32, 0),
            (ACTION_STOP, F32, 0),
            (ACTION_CURVES, CURVE_T, STRUCT_REFS),
            (ACTION_CATEGORY, U8, 0),
        ];
        fields.extend_from_slice(own);
        b.template(label, &fields)
    }

    /// An action of a template with its base fields set, no curves.
    fn action(b: &mut Builder, template: u16, kind: u8, start: f32, stop: f32) -> At {
        let at = b.add(template);
        b.u8(at, ACTION_TYPE, kind);
        b.floats(at, ACTION_START, &[start]);
        b.floats(at, ACTION_STOP, &[stop]);
        b.list(at, ACTION_CURVES, &[]);
        b.u8(at, ACTION_CATEGORY, 2);
        at
    }

    /// A vertex of the test file.
    fn vertex(b: &mut Builder, time: f32, value: f32) -> At {
        let at = b.add(VERTEX_T);
        b.floats(at, VERTEX_TIME, &[time]);
        b.floats(at, VERTEX_VALUE, &[value]);
        at
    }

    /// A cutscene with every top field, a LOD curve, the henchman's spoken line, and two actors: the first with an
    /// animation, a link, a frame effect, a fog, a look, a snap and an action of a type the exe makes nothing of; the
    /// second of id -1.
    fn full() -> Vec<u8> {
        let mut b = Builder::new(*b"CUT ", *b"V1.0");
        let top = b.template(
            *b"CUT ",
            &[
                (AREA, STRING, 0),
                (RUN_TIME, F32, 0),
                (END_SCRIPT, STRING, 0),
                (BLEND_TREE, STRING, 0),
                (MOVIE, STRING, 0),
                (LOD_CURVES, CURVE_T, STRUCT_REFS),
                (CLIP_EVENTS, U8, 0),
                (ENABLE_LEVEL_FBES, U8, 0),
                (LOD_ORIGIN_POSITION, VECTOR3, 0),
                (LOD_ORIGIN_ORIENTATION, QUATERNION, 0),
                (FPS, U32, 0),
                (STAGE, STRING, 0),
                (PLAY_UNTIL_VO_COMPLETES, U8, 0),
                (AREA_REQUIRED, U8, 0),
                (SHADOW_RADIUS, F32, 0),
                (LIGHT_OCCLUSION, U8, 0),
                (HENCHMAN_TAG, STRING, 0),
                (HENCHMAN_ACTIONS, GENERIC, GENERIC_REFS),
                (RESOURCES, STRING, LIST),
                (ACTORS, ACTOR_T, STRUCT_REFS),
            ],
        );
        let curve = b.template(
            *b"CURV",
            &[
                (CURVE_BASE, F32, 0),
                (CURVE_VERTICES, VERTEX_T, STRUCT_REFS),
                (CURVE_TRANSITIONS, TRANSITION_T, STRUCT_REFS),
            ],
        );
        let vertex_t = b.template(*b"VERT", &[(VERTEX_TIME, F32, 0), (VERTEX_VALUE, F32, 0)]);
        let transition = b.template(
            *b"TRAN",
            &[
                (TRANSITION_KIND, U8, 0),
                (TRANSITION_CONTROL1, VERTEX_T, STRUCT | REFERENCE),
                (TRANSITION_CONTROL2, VERTEX_T, STRUCT | REFERENCE),
            ],
        );
        let actor = b.template(
            *b"ACTR",
            &[
                (NAME, STRING, 0),
                (ACTOR_ID, U32, 0),
                (ACTOR_MODEL, STRING, 0),
                (ACTOR_ACTIONS, GENERIC, GENERIC_REFS),
                (ACTOR_CREATURE, STRING, 0),
                (ACTOR_CAMERA_TARGET, S32, 0),
                (ACTOR_POSE, S32, 0),
                (ACTOR_POSE_SPEED, F32, 0),
                (ACTOR_POSE_HUMANOID, U8, 0),
                (ACTOR_ORIGIN_POSITION, VECTOR3, 0),
                (ACTOR_ORIGIN_ORIENTATION, QUATERNION, 0),
                (ACTOR_MAPPING_TAG, STRING, 0),
                (ACTOR_INVENTORY, U8, 0),
                (ACTOR_TRANSITION_DELAY, F32, 0),
                (ACTOR_PREVIOUS_POSE, S32, 0),
                (ACTOR_MAPPING_REQUIRED, U8, 0),
                (ACTOR_FINAL_POSITION, VECTOR3, 0),
                (ACTOR_FINAL_ORIENTATION, QUATERNION, 0),
                (ACTOR_MASTER, U8, 0),
                (ACTOR_LOD, S32, 0),
                (ACTOR_AMBIENT_ANIM, S32, 0),
                (ACTOR_SCALE, F32, 0),
                (ACTOR_CRUST_TARGET, S32, 0),
            ],
        );
        let parameter = b.template(
            *b"FBEP",
            &[
                (PARAMETER_NAME, STRING, 0),
                (PARAMETER_VALUE, F32, 0),
                (PARAMETER_CURVE, S8, 0),
                (PARAMETER_ELEMENT, S8, 0),
            ],
        );
        assert_eq!(
            (top, curve, vertex_t, transition, actor, parameter),
            (0, CURVE_T, VERTEX_T, TRANSITION_T, ACTOR_T, PARAMETER_T)
        );
        let animation_t = action_template(
            &mut b,
            *b"AANI",
            &[
                (ANIMATION, STRING, 0),
                (ANIMATION_SPEED, F32, 0),
                (ANIMATION_START_OFFSET, F32, 0),
                (ANIMATION_PLAY_GAD, U8, 0),
                (ANIMATION_LINK_TO_MOVEMENT, F32, 0),
                (ANIMATION_GAD_KEYS_POS, F32, LIST),
                (ANIMATION_GAD_KEYS_ORI, F32, LIST),
                (ANIMATION_BLEND_GAD, U8, 0),
                (ANIMATION_EXTEND_GAD, U8, 0),
                (ANIMATION_LINK_TO_MOVE_DIST, F32, LIST),
                (ANIMATION_APPLY_FUTURE_GADS, U8, 0),
            ],
        );
        let line_t = action_template(
            &mut b,
            *b"ASLN",
            &[
                (TEXT, TLK, 0),
                (LINE_LIPSYNC, STRING, 0),
                (LINE_VO_BANK, STRING, 0),
                (LINE_FACE_LEVEL, U8, 0),
                (LINE_NO_VO_IN_GAME, U8, 0),
            ],
        );
        let link_t = action_template(
            &mut b,
            *b"ALNK",
            &[
                (LINK_TARGET, S32, 0),
                (LINK_NODE, S32, 0),
                (LINK_IS_TARGET_CRUST, U8, 0),
                (LINK_USE_OFFSET, U8, 0),
            ],
        );
        let effect_t = action_template(
            &mut b,
            *b"AFBE",
            &[(EFFECT_NAME, STRING, 0), (EFFECT_PARAMETERS, PARAMETER_T, STRUCT_REFS)],
        );
        let fog_t = action_template(
            &mut b,
            *b"AFOG",
            &[
                (FOG_ENABLED, U8, 0),
                (FOG_COLOR, VECTOR3, 0),
                (FOG_INTENSITY, F32, 0),
                (FOG_CAP, F32, 0),
                (FOG_ZENITH, F32, 0),
            ],
        );
        let look_t = action_template(
            &mut b,
            *b"ACHT",
            &[
                (HEADTRACK_TARGET, U32, 0),
                (HEADTRACK_SPEED, F32, 0),
                (HEADTRACK_REALIGN_START, U8, 0),
                (HEADTRACK_REALIGN_CONTINUE, U8, 0),
            ],
        );
        let plain_t = action_template(&mut b, *b"ACTN", &[]);

        let root = b.add(top);
        b.string(root, AREA, "bhm500ar_tower_harrowing");
        b.floats(root, RUN_TIME, &[12.5]);
        b.string(root, END_SCRIPT, "gen00cs_cutscene_end");
        b.string(root, BLEND_TREE, "bhmcs_intro.cub");
        b.string(root, MOVIE, "bhm_intro");
        b.u8(root, CLIP_EVENTS, 0);
        b.u8(root, ENABLE_LEVEL_FBES, 0);
        b.floats(root, LOD_ORIGIN_POSITION, &[1.0, 2.0, 3.0]);
        b.floats(root, LOD_ORIGIN_ORIENTATION, &[0.0, 0.0, 0.6, 0.8]);
        b.u32(root, FPS, 100);
        b.string(root, STAGE, "jowan_attack");
        b.u8(root, PLAY_UNTIL_VO_COMPLETES, 255);
        b.u8(root, AREA_REQUIRED, 0);
        b.floats(root, SHADOW_RADIUS, &[12.0]);
        b.u8(root, LIGHT_OCCLUSION, 1);
        b.string(root, HENCHMAN_TAG, "gen00fl_alistair");
        let resources = [b.text("bhmcs_intro.cub"), b.text("da_dof.ffx.xml")];
        b.list(root, RESOURCES, &resources);

        // A curve from (0, 0) to (1, 100), straight, with controls a Bezier would use.
        let weight = b.add(curve);
        b.floats(weight, CURVE_BASE, &[5.0]);
        let (v0, v1) = (vertex(&mut b, 0.0, 0.0), vertex(&mut b, 1.0, 100.0));
        b.list(weight, CURVE_VERTICES, &[v0.offset, v1.offset]);
        let segment = b.add(transition);
        b.u8(segment, TRANSITION_KIND, LINEAR);
        let (c1, c2) = (vertex(&mut b, 0.25, 10.0), vertex(&mut b, 0.75, 90.0));
        b.u32(segment, TRANSITION_CONTROL1, c1.offset);
        b.u32(segment, TRANSITION_CONTROL2, c2.offset);
        b.list(weight, CURVE_TRANSITIONS, &[segment.offset]);
        b.list(root, LOD_CURVES, &[weight.offset]);

        let line = action(&mut b, line_t, SPEAK_LINE, 1.0, 4.0);
        b.tlk(line, TEXT, 390_762);
        b.string(line, LINE_LIPSYNC, "");
        b.string(line, LINE_VO_BANK, "bhm100_jowan");
        b.u8(line, LINE_FACE_LEVEL, 1);
        b.u8(line, LINE_NO_VO_IN_GAME, 0);
        b.generic_list(root, HENCHMAN_ACTIONS, &[line]);

        let animation = action(&mut b, animation_t, PLAY_ANIMATION, 0.0, 2.0);
        b.list(animation, ACTION_CURVES, &[weight.offset]);
        b.string(animation, ANIMATION, "bhm_cs_jowan");
        b.floats(animation, ANIMATION_SPEED, &[1.0]);
        b.floats(animation, ANIMATION_START_OFFSET, &[0.25]);
        b.u8(animation, ANIMATION_PLAY_GAD, 1);
        b.floats(animation, ANIMATION_LINK_TO_MOVEMENT, &[0.5]);
        // Two whole position keys and one float of a third; two whole orientation keys.
        let positions = [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 2.0, 3.0, 9.0].map(f32::to_bits);
        b.list(animation, ANIMATION_GAD_KEYS_POS, &positions);
        let orientations = [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.6, 0.8].map(f32::to_bits);
        b.list(animation, ANIMATION_GAD_KEYS_ORI, &orientations);
        b.u8(animation, ANIMATION_BLEND_GAD, 0);
        b.u8(animation, ANIMATION_EXTEND_GAD, 1);
        b.list(animation, ANIMATION_LINK_TO_MOVE_DIST, &[0.0f32, 0.1].map(f32::to_bits));
        b.u8(animation, ANIMATION_APPLY_FUTURE_GADS, 1);

        let link = action(&mut b, link_t, LINK_TO_ACTOR, 0.5, 1.5);
        b.u32(link, LINK_TARGET, 3);
        b.u32(link, LINK_NODE, 12);
        b.u8(link, LINK_IS_TARGET_CRUST, 1);
        b.u8(link, LINK_USE_OFFSET, 0);

        let effect = action(&mut b, effect_t, FRAME_BUFFER_EFFECT, 0.0, 1e10);
        b.string(effect, EFFECT_NAME, "da_dof");
        let focus = b.add(parameter);
        b.string(focus, PARAMETER_NAME, "FocalDistance");
        b.floats(focus, PARAMETER_VALUE, &[4.0]);
        b.u8(focus, PARAMETER_CURVE, 0);
        b.u8(focus, PARAMETER_ELEMENT, 0xFF);
        b.list(effect, EFFECT_PARAMETERS, &[focus.offset]);

        let fog = action(&mut b, fog_t, SET_FOG, 3.0, 3.0);
        b.u8(fog, FOG_ENABLED, 1);
        b.floats(fog, FOG_COLOR, &[0.25, 0.5, 0.75]);
        b.floats(fog, FOG_INTENSITY, &[0.5]);
        b.floats(fog, FOG_CAP, &[0.75]);
        b.floats(fog, FOG_ZENITH, &[0.125]);

        let look = action(&mut b, look_t, HEADTRACKING, 0.0, 5.0);
        b.u32(look, HEADTRACK_TARGET, NO_ACTOR);
        b.floats(look, HEADTRACK_SPEED, &[2.0]);
        b.u8(look, HEADTRACK_REALIGN_START, 1);
        b.u8(look, HEADTRACK_REALIGN_CONTINUE, 0);

        let snap = action(&mut b, plain_t, SNAP_TO_WALKMESH, 6.0, 6.0);
        let unknown = action(&mut b, plain_t, UNKNOWN_TYPE, 7.0, 7.0);

        let camera = b.add(actor);
        b.string(camera, NAME, "Camera 4");
        b.u32(camera, ACTOR_ID, 7);
        b.string(camera, ACTOR_MODEL, "tools_null");
        b.generic_list(
            camera,
            ACTOR_ACTIONS,
            &[animation, link, effect, fog, look, snap, unknown],
        );
        b.string(camera, ACTOR_CREATURE, "bhm100cr_jowan");
        b.u32(camera, ACTOR_CAMERA_TARGET, NO_ACTOR);
        b.u32(camera, ACTOR_POSE, 3);
        b.floats(camera, ACTOR_POSE_SPEED, &[0.5]);
        b.u8(camera, ACTOR_POSE_HUMANOID, 0);
        b.floats(camera, ACTOR_ORIGIN_POSITION, &[4.0, 5.0, 6.0]);
        b.floats(camera, ACTOR_ORIGIN_ORIENTATION, &[0.0, 0.0, 0.0, 1.0]);
        b.string(camera, ACTOR_MAPPING_TAG, "jowan");
        b.u8(camera, ACTOR_INVENTORY, 0x0F);
        b.floats(camera, ACTOR_TRANSITION_DELAY, &[1.5]);
        b.u32(camera, ACTOR_PREVIOUS_POSE, 2);
        b.u8(camera, ACTOR_MAPPING_REQUIRED, 255);
        b.floats(camera, ACTOR_FINAL_POSITION, &[7.0, 8.0, 9.0]);
        b.floats(camera, ACTOR_FINAL_ORIENTATION, &[0.0, 0.0, 0.6, 0.8]);
        b.u8(camera, ACTOR_MASTER, 255);
        b.u32(camera, ACTOR_LOD, NO_ACTOR);
        b.u32(camera, ACTOR_AMBIENT_ANIM, 5);
        b.floats(camera, ACTOR_SCALE, &[1.25]);
        b.u32(camera, ACTOR_CRUST_TARGET, NO_ACTOR);

        let nobody = b.add(actor);
        b.u32(nobody, ACTOR_ID, NO_ACTOR);
        for label in [NAME, ACTOR_MODEL, ACTOR_CREATURE, ACTOR_MAPPING_TAG, ACTOR_ACTIONS] {
            b.u32(nobody, label, gff4::NULL);
        }
        b.list(root, ACTORS, &[camera.offset, nobody.offset]);
        b.bytes()
    }

    fn read(bytes: &[u8]) -> Cutscene {
        Cutscene::parse(bytes).expect("a cutscene")
    }

    /// A cutscene's top struct shall give each field as the file holds it: its area, length, end script, blend tree,
    /// movie, frames a second, stage, flags, shadow radius, LOD curves and their frame, the henchman's tag and actions,
    /// and the resources it preloads in the file's order.
    #[test]
    fn the_top_struct_gives_each_field_as_written() {
        let c = read(&full());
        assert_eq!(
            (
                c.area.as_str(),
                c.run_time,
                c.end_script.as_str(),
                c.blend_tree.as_str(),
                c.movie.as_str()
            ),
            (
                "bhm500ar_tower_harrowing",
                12.5,
                "gen00cs_cutscene_end",
                "bhmcs_intro.cub",
                "bhm_intro"
            )
        );
        assert_eq!((c.fps, c.stage.as_str(), c.shadow_radius), (100, "jowan_attack", 12.0));
        assert_eq!(
            (
                c.area_required,
                c.play_until_vo_completes,
                c.clip_events,
                c.enable_level_fbes,
                c.light_occlusion
            ),
            (false, true, false, false, true)
        );
        assert_eq!(
            (c.lod_curves.len(), c.lod_origin_position, c.lod_origin_orientation),
            (1, [1.0, 2.0, 3.0], [0.0, 0.0, 0.6, 0.8])
        );
        assert_eq!(c.henchman_tag, "gen00fl_alistair");
        assert_eq!(c.resources, ["bhmcs_intro.cub", "da_dof.ffx.xml"]);
        let [line] = c.henchman_actions.as_slice() else {
            panic!("one henchman action: {:?}", c.henchman_actions)
        };
        assert_eq!(
            (line.template.as_str(), line.start, line.stop, line.category),
            ("ASLN", 1.0, 4.0, 2)
        );
        assert_eq!(
            line.kind,
            Kind::SpeakLine(SpeakLine {
                text: Some(LocalisedString {
                    strref: 390_762,
                    text: String::new()
                }),
                lipsync: String::new(),
                vo_bank: "bhm100_jowan".into(),
                face_level: 1,
                no_vo_in_game: false,
            })
        );
    }

    /// A curve shall give its base, its vertices in order and the transition from each vertex to the next, a
    /// transition's controls as vertices (`Curve::Curve` 0x007D2350, `Curve::ValueAt` 0x007D2440).
    #[test]
    fn a_curve_gives_its_base_vertices_and_transitions() {
        let c = read(&full());
        assert_eq!(
            c.lod_curves[0],
            Curve {
                base: 5.0,
                vertices: vec![
                    Vertex { time: 0.0, value: 0.0 },
                    Vertex {
                        time: 1.0,
                        value: 100.0
                    }
                ],
                transitions: vec![Transition {
                    kind: LINEAR,
                    control1: Vertex {
                        time: 0.25,
                        value: 10.0
                    },
                    control2: Vertex {
                        time: 0.75,
                        value: 90.0
                    },
                }],
            }
        );
    }

    /// An actor shall give its fields as written; one whose id is -1 shall be left out, as `CutscenePlayer::AddActor`
    /// (0x007E0D20) deletes it; its camera target, crust target and pose of -1 shall be none.
    #[test]
    fn an_actor_gives_its_fields_and_one_of_no_id_is_left_out() {
        let c = read(&full());
        let [a] = c.actors.as_slice() else {
            panic!("the actor of id -1 left out: {:?}", c.actors)
        };
        assert_eq!(
            (
                a.name.as_str(),
                a.id,
                a.model.as_str(),
                a.creature.as_str(),
                a.mapping_tag.as_str()
            ),
            ("Camera 4", 7, "tools_null", "bhm100cr_jowan", "jowan")
        );
        assert_eq!((a.master, a.mapping_required, a.pose_humanoid), (true, true, false));
        assert_eq!((a.camera_target, a.crust_target), (None, None));
        assert_eq!(
            (a.pose, a.previous_pose, a.ambient_anim, a.lod),
            (Some(3), Some(2), 5, -1)
        );
        assert_eq!(
            (a.pose_speed, a.transition_delay, a.scale, a.inventory),
            (0.5, 1.5, 1.25, 0x0F)
        );
        assert_eq!(
            (
                a.origin_position,
                a.origin_orientation,
                a.final_position,
                a.final_orientation
            ),
            ([4.0, 5.0, 6.0], IDENTITY, [7.0, 8.0, 9.0], [0.0, 0.0, 0.6, 0.8])
        );
    }

    /// An actor's actions shall be given in the file's order, each with its type's own fields; an action of a type
    /// `CreateAction` (0x007DDAA0) makes nothing of shall be left out.
    #[test]
    fn actions_give_their_types_fields_and_an_unknown_type_is_left_out() {
        let c = read(&full());
        let actions = &c.actors[0].actions;
        let numbers: Vec<u8> = actions.iter().map(|a| a.kind.number()).collect();
        assert_eq!(
            numbers,
            [
                PLAY_ANIMATION,
                LINK_TO_ACTOR,
                FRAME_BUFFER_EFFECT,
                SET_FOG,
                HEADTRACKING,
                SNAP_TO_WALKMESH
            ]
        );
        assert_eq!(
            actions[1].kind,
            Kind::LinkToActor(LinkToActor {
                target: 3,
                node: 12,
                target_is_crust: true,
                use_offset: false
            })
        );
        assert_eq!(
            actions[2].kind,
            Kind::FrameBufferEffect(FrameBufferEffect {
                effect: "da_dof".into(),
                parameters: vec![EffectParameter {
                    name: "FocalDistance".into(),
                    value: 4.0,
                    curve: 0,
                    element: -1
                }],
            })
        );
        assert_eq!(
            actions[3].kind,
            Kind::SetFog(Fog {
                enabled: true,
                color: [0.25, 0.5, 0.75],
                intensity: 0.5,
                cap: 0.75,
                zenith: 0.125
            })
        );
        assert_eq!(
            actions[4].kind,
            Kind::Headtracking(Headtracking {
                target: -1,
                speed: 2.0,
                realign_start: true,
                realign_continue: false
            })
        );
        assert_eq!(
            (actions[5].kind.clone(), actions[5].template.as_str()),
            (Kind::SnapToWalkmesh, "ACTN")
        );
    }

    /// An animation shall give its clip, scale, offset and travel flags; its link to movement shall be 0 where its
    /// travel is played (`ActionPlayAnimation` 0x007DAD20, 0x007DB058); its travel's keys shall be whole keys, a part
    /// key at the end left out, and its curves read.
    #[test]
    fn an_animation_keeps_whole_keys_and_no_link_under_its_travel() {
        let c = read(&full());
        let animation = &c.actors[0].actions[0];
        assert_eq!(animation.curves, c.lod_curves);
        let Kind::PlayAnimation(a) = &animation.kind else {
            panic!("an animation: {animation:?}")
        };
        assert_eq!(
            (a.animation.as_str(), a.speed, a.start_offset, a.link_to_movement),
            ("bhm_cs_jowan", 1.0, 0.25, 0.0)
        );
        assert_eq!(
            (a.play_gad, a.blend_gad, a.extend_gad, a.apply_future_gads),
            (true, false, true, true)
        );
        assert_eq!(a.link_distances, [0.0, 0.1]);
        assert_eq!(
            a.gad_positions,
            [
                PositionKey {
                    time: 0.0,
                    position: [0.0; 3]
                },
                PositionKey {
                    time: 1.0,
                    position: [1.0, 2.0, 3.0]
                }
            ]
        );
        assert_eq!(
            a.gad_orientations,
            [
                OrientationKey {
                    time: 0.0,
                    orientation: IDENTITY
                },
                OrientationKey {
                    time: 1.0,
                    orientation: [0.0, 0.0, 0.6, 0.8]
                }
            ]
        );
    }

    /// `CutscenePlayer::Load` (0x007E1910) reads field 5012's byte with `SETNZ` (0x007E20DB): any byte but 0 shall fire the
    /// clips' events, not 1 alone, and a byte of 0 shall clear the flag the constructor set (0x007E20D0).
    #[test]
    fn the_clip_events_byte_fires_for_any_byte_but_0() {
        for (byte, fires) in [(0, false), (1, true), (2, true), (255, true)] {
            let mut b = Builder::new(*b"CUT ", *b"V1.0");
            let top = b.template(*b"CUT ", &[(CLIP_EVENTS, U8, 0)]);
            let root = b.add(top);
            b.u8(root, CLIP_EVENTS, byte);
            assert_eq!(read(&b.bytes()).clip_events, fires, "byte {byte}");
        }
    }

    /// A field the file lacks shall be what the exe's constructors take: 30 frames a second and a shadow radius of 30,
    /// an area required, clip events and the area's effects on (`CutscenePlayer::Load` 0x007E1910); an actor's pose,
    /// previous pose, camera and crust targets none, its ambient pattern -1, pose speed and scale 1, humanoid set, every
    /// inventory slot kept and its orientations the identity (`Actor::Actor` 0x007DFC60); an action's category 0xFF
    /// (`Action::Action` 0x007DA530) and a look's speed 1 (`ActionHeadtracking` 0x007DA820).
    #[test]
    fn a_field_the_file_lacks_is_the_constructors_default() {
        let mut b = Builder::new(*b"CUT ", *b"V1.0");
        let top = b.template(*b"CUT ", &[(ACTORS, 1, STRUCT_REFS)]);
        let actor = b.template(*b"ACTR", &[(ACTOR_ID, U32, 0), (ACTOR_ACTIONS, GENERIC, GENERIC_REFS)]);
        let look = b.template(*b"ACHT", &[(ACTION_TYPE, U8, 0)]);
        let root = b.add(top);
        let a = b.add(actor);
        b.u32(a, ACTOR_ID, 0);
        let l = b.add(look);
        b.u8(l, ACTION_TYPE, HEADTRACKING);
        b.generic_list(a, ACTOR_ACTIONS, &[l]);
        b.list(root, ACTORS, &[a.offset]);
        let c = read(&b.bytes());

        assert_eq!(
            (c.area.as_str(), c.run_time, c.fps, c.shadow_radius),
            ("", 0.0, DEFAULT_FPS, DEFAULT_SHADOW_RADIUS)
        );
        assert_eq!(
            (
                c.area_required,
                c.clip_events,
                c.enable_level_fbes,
                c.play_until_vo_completes,
                c.light_occlusion
            ),
            (true, true, true, false, false)
        );
        assert_eq!((c.lod_origin_position, c.lod_origin_orientation), ([0.0; 3], IDENTITY));
        assert!(c.lod_curves.is_empty() && c.henchman_actions.is_empty() && c.resources.is_empty());
        let a = &c.actors[0];
        assert_eq!(
            (a.id, a.name.as_str(), a.master, a.mapping_required),
            (0, "", false, false)
        );
        assert_eq!(
            (
                a.pose,
                a.previous_pose,
                a.camera_target,
                a.crust_target,
                a.ambient_anim,
                a.lod
            ),
            (None, None, None, None, -1, 0)
        );
        assert_eq!(
            (a.pose_speed, a.scale, a.pose_humanoid, a.inventory),
            (1.0, 1.0, true, EVERY_SLOT)
        );
        assert_eq!((a.origin_orientation, a.final_orientation), (IDENTITY, IDENTITY));
        let action = &a.actions[0];
        assert_eq!(
            (action.start, action.stop, action.category, action.curves.len()),
            (0.0, 0.0, NO_CATEGORY, 0)
        );
        assert_eq!(
            action.kind,
            Kind::Headtracking(Headtracking {
                target: -1,
                speed: 1.0,
                realign_start: false,
                realign_continue: false
            })
        );
    }

    /// An actor with no id field shall be left out, and an action with no type field (the type 0 no constructor
    /// takes).
    #[test]
    fn an_actor_with_no_id_and_an_action_with_no_type_are_left_out() {
        let mut b = Builder::new(*b"CUT ", *b"V1.0");
        let top = b.template(
            *b"CUT ",
            &[(ACTORS, 1, STRUCT_REFS), (HENCHMAN_ACTIONS, GENERIC, GENERIC_REFS)],
        );
        let actor = b.template(*b"ACTR", &[(NAME, STRING, 0)]);
        let plain = b.template(*b"ACTN", &[(ACTION_START, F32, 0)]);
        let root = b.add(top);
        let a = b.add(actor);
        b.string(a, NAME, "nobody");
        let p = b.add(plain);
        b.list(root, ACTORS, &[a.offset]);
        b.generic_list(root, HENCHMAN_ACTIONS, &[p]);
        let c = read(&b.bytes());
        assert!(c.actors.is_empty() && c.henchman_actions.is_empty());
    }

    /// The cutscene a conversation's line holds shall read as a `.cut`'s top struct does; a line whose cut is no `CUT`,
    /// and a line past the last, shall have none.
    #[test]
    fn a_lines_own_cut_reads_as_a_files() {
        /// ConversationLineList and ConversationLineCut ([`crate::conversation`]).
        const LINE_LIST: u32 = 12002;
        const LINE_CUT: u32 = 12211;
        let mut b = Builder::new(*b"CONV", *b"V0.1");
        let top = b.template(*b"CONV", &[(LINE_LIST, GENERIC, GENERIC_REFS)]);
        let line = b.template(*b"NTRY", &[(LINE_CUT, GENERIC, REFERENCE)]);
        let cut = b.template(*b"CUT ", &[(RUN_TIME, F32, 0), (FPS, U32, 0)]);
        let named = b.template(*b"CUTR", &[(RUN_TIME, F32, 0)]);
        let root = b.add(top);
        let (first, second) = (b.add(line), b.add(line));
        let own = b.add(cut);
        b.floats(own, RUN_TIME, &[3.5]);
        b.u32(own, FPS, 0);
        b.generic(first, LINE_CUT, own);
        let other = b.add(named);
        b.floats(other, RUN_TIME, &[1.0]);
        b.generic(second, LINE_CUT, other);
        b.generic_list(root, LINE_LIST, &[first, second]);
        let bytes = b.bytes();
        let file = gff4::File::parse(&bytes).expect("a GFF4");
        let c = Cutscene::of_line(&file, 0).expect("line 0's cut");
        assert_eq!((c.run_time, c.fps, c.shadow_radius), (3.5, 0, DEFAULT_SHADOW_RADIUS));
        assert!(Cutscene::of_line(&file, 1).is_none() && Cutscene::of_line(&file, 2).is_none());
    }

    /// A GFF of another version than `V4.0` shall be refused, as the exe refuses it; a file cut short anywhere shall be
    /// refused or read without panicking.
    #[test]
    fn another_version_is_refused_and_a_file_cut_short_does_not_panic() {
        let good = full();
        let mut other = good.clone();
        other[4..8].copy_from_slice(b"V4.1");
        assert!(Cutscene::parse(&other).is_err());
        for cut in 0..good.len() {
            let _ = Cutscene::parse(&good[..cut]);
        }
    }
}
