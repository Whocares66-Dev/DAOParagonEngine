use super::curve::curves;
use super::{Curve, NO_ACTOR, UNCHANGED, list_structs, slot_float, slot_floats, text};
use crate::gff4;
use crate::plot::{LocalisedString, slot_byte, slot_word};

const TAG: u32 = 1;
pub(super) const TEXT: u32 = 22;
pub(super) const FOG_ENABLED: u32 = 3168;
pub(super) const ACTION_TYPE: u32 = 5300;
pub(super) const ACTION_START: u32 = 5301;
pub(super) const ACTION_STOP: u32 = 5302;
pub(super) const ACTION_CURVES: u32 = 5303;
pub(super) const ACTION_CATEGORY: u32 = 5304;
pub(super) const ANIMATION: u32 = 5400;
pub(super) const ANIMATION_SPEED: u32 = 5402;
pub(super) const ANIMATION_START_OFFSET: u32 = 5403;
pub(super) const ANIMATION_PLAY_GAD: u32 = 5405;
pub(super) const ANIMATION_LINK_TO_MOVEMENT: u32 = 5407;
pub(super) const ANIMATION_GAD_KEYS_POS: u32 = 5408;
pub(super) const ANIMATION_GAD_KEYS_ORI: u32 = 5409;
pub(super) const ANIMATION_BLEND_GAD: u32 = 5410;
pub(super) const ANIMATION_EXTEND_GAD: u32 = 5411;
pub(super) const ANIMATION_LINK_TO_MOVE_DIST: u32 = 5412;
pub(super) const ANIMATION_APPLY_FUTURE_GADS: u32 = 5413;
pub(super) const EFFECT_NAME: u32 = 5521;
pub(super) const EFFECT_PARAMETERS: u32 = 5522;
pub(super) const PARAMETER_NAME: u32 = 5523;
pub(super) const PARAMETER_VALUE: u32 = 5524;
pub(super) const PARAMETER_CURVE: u32 = 5525;
pub(super) const PARAMETER_ELEMENT: u32 = 5526;
pub(super) const LINE_LIPSYNC: u32 = 5562;
pub(super) const LINE_VO_BANK: u32 = 5563;
pub(super) const LINE_FACE_LEVEL: u32 = 5564;
pub(super) const LINE_NO_VO_IN_GAME: u32 = 5565;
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
pub(super) const HEADTRACK_TARGET: u32 = 5620;
pub(super) const HEADTRACK_SPEED: u32 = 5621;
pub(super) const HEADTRACK_REALIGN_START: u32 = 5628;
pub(super) const HEADTRACK_REALIGN_CONTINUE: u32 = 5629;
pub(super) const LINK_TARGET: u32 = 5630;
pub(super) const LINK_NODE: u32 = 5631;
pub(super) const LINK_IS_TARGET_CRUST: u32 = 5636;
pub(super) const LINK_USE_OFFSET: u32 = 5637;
const SOUND: u32 = 5670;
const VISIBLE: u32 = 5680;
const TOGGLE_PHYSICS: u32 = 5700;
const DRAW_MAIN: u32 = 5730;
const DRAW_OFF: u32 = 5731;
const PLAY_MOVIE: u32 = 5740;
const GORE: u32 = 5750;
pub(super) const FOG_COLOR: u32 = 22529;
pub(super) const FOG_INTENSITY: u32 = 22530;
pub(super) const FOG_CAP: u32 = 22531;
pub(super) const FOG_ZENITH: u32 = 22532;
/// An action's category where the file gives none (`Action::Action` 0x007DA530).
pub const NO_CATEGORY: u8 = 0xFF;
/// The type `Action::Action` and `CreateAction` take for an action that has none; no constructor takes it.
const NO_TYPE: u8 = 0;
/// The floats of a GAD position key (a time, then x, y, z) and of an orientation key (a time, then x, y, z, w): the exe
/// counts a list's keys as its floats over these, a part key at the end left out (`ActionPlayAnimation::ApplyGadStep`
/// 0x007D92E0: `count >> 2` and `count / 5`).
const POSITION_KEY: usize = 4;
const ORIENTATION_KEY: usize = 5;

/// The cutscene types `CreateAction` (0x007DDAA0) makes an action of, by its switch.
pub(super) const PLAY_ANIMATION: u8 = 4;
const MAKE_ACTIVE_CAMERA: u8 = 11;
const CAMERA_FOV: u8 = 13;
const MOVE_SPLINE: u8 = 17;
const ROTATE: u8 = 18;
pub(super) const FRAME_BUFFER_EFFECT: u8 = 19;
const SHAKE: u8 = 20;
pub(super) const SPEAK_LINE: u8 = 23;
const JUMP_TO_CAMERA: u8 = 24;
const JUMP_TO_PLACE: u8 = 25;
pub(super) const LINK_TO_ACTOR: u8 = 27;
pub(super) const HEADTRACKING: u8 = 28;
const PLAY_SOUND: u8 = 31;
const CHANGE_VISIBILITY: u8 = 32;
const LIGHT_RADIUS: u8 = 33;
const LIGHT_INTENSITY: u8 = 34;
const LIGHT_COLOR: u8 = 35;
const TOGGLE_CLOTH_PHYSICS: u8 = 36;
pub(super) const SNAP_TO_WALKMESH: u8 = 38;
const ORIENTATION_FOLLOWS_CURVE: u8 = 39;
const DRAW_WEAPON: u8 = 41;
const PLAY_MOVIE_TYPE: u8 = 42;
const AUTO_ADJUST_HEIGHT: u8 = 43;
const ANIMATE_FACE: u8 = 44;
const SET_GORE: u8 = 45;
pub(super) const SET_FOG: u8 = 46;
const SKIP_MARKER: u8 = 47;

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
                parameters: list_structs(s.list(EFFECT_PARAMETERS).as_ref())
                    .map(|p| EffectParameter {
                        name: text(&p, PARAMETER_NAME),
                        value: slot_float(bytes, &p, PARAMETER_VALUE).unwrap_or(0.0),
                        curve: slot_byte(bytes, &p, PARAMETER_CURVE).unwrap_or(0) as i8,
                        element: slot_byte(bytes, &p, PARAMETER_ELEMENT).unwrap_or(0) as i8,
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
            gad_positions: gad_keys::<POSITION_KEY>(s, ANIMATION_GAD_KEYS_POS)
                .map(|[time, x, y, z]| PositionKey {
                    time,
                    position: [x, y, z],
                })
                .collect(),
            gad_orientations: gad_keys::<ORIENTATION_KEY>(s, ANIMATION_GAD_KEYS_ORI)
                .map(|[time, x, y, z, w]| OrientationKey {
                    time,
                    orientation: [x, y, z, w],
                })
                .collect(),
        }
    }
}

fn gad_keys<'f, const N: usize>(s: &gff4::Struct<'f>, label: u32) -> impl Iterator<Item = [f32; N]> + use<'f, N> {
    let words = s
        .list_bytes(label, gff4::Type::F32)
        .unwrap_or_default()
        .as_chunks::<4>()
        .0;
    words.as_chunks::<N>().0.iter().map(|key| key.map(f32::from_le_bytes))
}

/// A generic list of actions, those of a type the exe makes nothing of left out.
pub(super) fn actions(bytes: &[u8], s: &gff4::Struct<'_>, label: u32) -> Vec<Action> {
    list_structs(s.list(label).as_ref())
        .filter_map(|a| Action::of(bytes, &a))
        .collect()
}
