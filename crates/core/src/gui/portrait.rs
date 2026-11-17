//! The portraits' and the paperdoll's rules: which portrait is a picture of the install and which is drawn, the expression
//! a portrait holds, and how the paperdoll's camera frames its subject. The app's ui/portrait.rs and ui/paperdoll.rs keep the
//! cameras, the render targets and the tables' reads.

use super::tree::Tree;
use crate::math::angle::degrees_to_radians;
use crate::math::{Quat, Vec3};

/// The camera's vertical view in degrees outside character creation (`s_fovOutsideChargen` 0x00C0FD78).
pub const FOV: f32 = 40.0;

/// The near plane `UpdateCamera` (0x007B38A0) gives its scene's camera in the paperdoll's mode 0, metres (the float at
/// 0x00AE7BD8, the first of the two handed to the camera's slot +0x18 at 0x007B41A8).
pub const NEAR: f32 = 0.1;

/// The far plane given with [`NEAR`], metres (the float at 0x00B219B4, `FLD` at 0x007B418D).
pub const FAR: f32 = 200.0;

/// The margin over the distance that fits the subject (`s_fitMargin` 0x00C0FD64).
pub const FIT_MARGIN: f32 = 1.1;

/// The subject's height is the appearance's `Height` times this (`UpdateCamera` 0x007B38A0, the double at 0x00AFEDB0, FMUL at 0x007B3C36).
pub const SUBJECT_SCALE: f32 = 1.1;

/// Shale's subject height (`s_shaleSubjectHeight` 0x00B219C0).
pub const SHALE_SUBJECT_HEIGHT: f32 = 2.1;

/// The offset the look point takes for Shale (0x00B0839C).
pub const SHALE_OFFSET: f32 = -0.1;

/// The subject height of appearance type 0xE (0x00B219BC).
pub const TYPE_E_SUBJECT_HEIGHT: f32 = 3.8;

/// What `GUIPaperdoll::UpdateCamera` (0x007B38A0, preset 0, outside creation) works out of the subject: half its height (the look
/// point's height over the feet), the look point's own offset, and the camera's distance from it: half the height over the
/// tangent of half the field of view, times the fit margin. The model's bounding box (`GetWorldBoundingBoxCorners`
/// 0x00543010, whose half width the engine adds to the distance) is not used: a character's gives none, as the running game's
/// inventory shows (the figure fills 85% of the window, which the formula without the box gives).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Framing {
    pub half: f32,
    pub offset: f32,
    pub distance: f32,
}

pub fn framing(appearance_height: f32, shale: bool, type_e: bool) -> Framing {
    let (subject, offset) = if shale {
        (SHALE_SUBJECT_HEIGHT, SHALE_OFFSET)
    } else if type_e {
        (TYPE_E_SUBJECT_HEIGHT, 0.0)
    } else {
        (appearance_height * SUBJECT_SCALE, 0.0)
    };
    let half = subject * 0.5;
    Framing {
        half,
        offset,
        distance: fit_distance(half, FOV),
    }
}

/// The distance that fits half a subject's height in a vertical view of `fov` degrees (`UpdateCamera` 0x007B38A0): the
/// view is made radians there, by the double at 0x00AF14C0 (`FMUL` at 0x007B3CB5), and halved (the double 0.5 at
/// 0x00AE70F8); the half height over that angle's tangent, times the fit margin (`FMUL` by `s_fitMargin` at 0x007B3CE5).
pub fn fit_distance(half: f32, fov: f32) -> f32 {
    half / (degrees_to_radians(fov) * 0.5).tan() * FIT_MARGIN
}

/// The paper creature's portrait settings the appearance page's portrait sliders have moved (0x32 to 0x39): the values the
/// movie wrote, as `GUIPaperdoll::SetPortrait*` store them in the creature's +0x598 record (LookUpDown 0x007FF310, TurnLeftRight
/// 0x007FF350, CameraDistance 0x007FF390, MoveLeftRight 0x007FF3D0, MoveUpDown 0x007FF410, Background 0x007FF450, Expression
/// 0x007FF4E0), each ending in `CCCreature::RenderPortrait`. The Background setter also writes the party hero's own
/// record (0x007FF450): [`background_set`].
pub fn paper_moves(tree: &Tree) -> Vec<(u8, f32)> {
    super::panels::appearance::moved(&tree.appearance.sliders, &tree.written)
        .into_iter()
        .filter(|(id, _)| (FIRST_PORTRAIT_SLIDER..=LAST_PORTRAIT_SLIDER).contains(id))
        .collect()
}

/// The first and the last of the appearance page's portrait sliders' ids (Look Up / Down, 0x32, to Expression, 0x39).
const FIRST_PORTRAIT_SLIDER: u8 = 0x32;
const LAST_PORTRAIT_SLIDER: u8 = 0x39;

/// The message a set of the Background slider sends the world, with the value: there
/// `GUIPaperdoll::SetPortraitBackground` (0x007FF450) puts it in the party hero's record
/// ([`crate::game_modes::chargen::gui_paperdoll::set_portrait_background`]), the paper creature's being the slider's own value.
pub const BACKGROUND_SET: &str = "GUICharGen.PortraitBackground";

/// The value the movie sets at `path` where that is the Background slider's (`GUICharGen.AppearanceSliders.<n>.Value` of
/// the slider 0x38): what its setter, `GUIPaperdoll::SetPortraitBackground` (0x007FF450), is called with, at each set and
/// not only a changed one.
pub fn background_set(tree: &Tree, path: &str, value: &str) -> Option<f32> {
    let at: usize = path
        .strip_prefix("GUICharGen.AppearanceSliders.")?
        .strip_suffix(".Value")?
        .parse()
        .ok()?;
    (tree.appearance.sliders.get(at)?.id == BACKGROUND_SLIDER)
        .then(|| value.parse().ok())
        .flatten()
}

/// The backdrop a party member's portrait shows (`PortraitProperties.PortraitTint`, its record's +0x6C): what
/// `SetPortraitBackground` (0x007FF450) wrote the hero's record, else its row's (`ReadPortraitRow` 0x007F3740).
pub fn member_tint(background: Option<f32>, row: impl FnOnce() -> i32) -> i32 {
    background.map_or_else(row, |b| b.round() as i32)
}

/// The row index Render's static-portrait search starts at: `MOV EBP, 0x1` (0x007F47A7), so row 0 is never examined.
pub const OVERRIDE_START_INDEX: usize = 1;

/// A creature's static portrait, the override check of `PortraitRenderer::Render` (0x007F46E0, 0x007F4775-0x007F4803): the
/// first of the table's rows from index 1 (`EBP = 1`, 0x007F47A7) whose Appearance is the creature's appearance type (+0x58,
/// 0x007F47D4) gives its Override (0x007F47FC), and a non-empty one is the portrait (0x007F47FE). The search stops at that
/// row whatever its Override, and no appearance type is left out.
pub fn static_portrait<R: Copy>(
    rows: &[R],
    appearance_of: impl Fn(R) -> Option<i32>,
    override_of: impl Fn(R) -> Option<String>,
    appearance: i32,
) -> Option<String> {
    rows.iter()
        .skip(OVERRIDE_START_INDEX)
        .copied()
        .find(|&r| appearance_of(r) == Some(appearance))
        .and_then(override_of)
        .filter(|o| !o.is_empty())
}

/// The hero's tag (`g_TagPlayer` 0x00C39060).
pub const TAG_PLAYER: &str = "player";

/// The paper creature's tag (`g_TagPaperdoll` 0x00C3907C).
pub const TAG_PAPERDOLL: &str = "paperdoll";

/// The portraits row a renderer starts with, and where `ReadPortraitRow` (0x007F3740) and PlaceCamera's appearance search
/// (0x007F31DC) start: the constructor (0x007F3D80) sets +0xD48 to 1, and both searches count from `EBX`/`EDI` = 1, so row 0
/// is never examined.
pub const RENDERER_START_INDEX: usize = 1;

/// The value PlaceCamera's callers pass where the row is to give it: 65505.0 (0x477FE100: Render 0x007F46E0 passes it for
/// every value of a creature framed by its row, and for the lights of the hero and the paper creature; PlaceCamera compares
/// each parameter with the double at 0x00B1D9C8, 0x007F3234).
pub const UNSET: f32 = 65505.0;

/// The appearance type PlaceCamera never searches the table for when the renderer's row is the start row: 15, Human
/// (apr_base; `CMP word ptr [EAX + 0x58], 0xf`, 0x007F31A9).
pub const APPEARANCE_HUMAN: i32 = 15;

/// The renderer's row (+0xD48), as `ReadPortraitRow` (0x007F3740) sets it when the renderer is made: the first row index from
/// 1 whose Tag, lower-cased (`String::ToLowerAscii`), is the creature's tag lower-cased; else the start row. The hero's tag
/// (the tags differ, 0x004C0E50, is false) skips the search: its row is the start row whatever the table has.
pub fn renderer_row(row_count: usize, tag_of: impl Fn(usize) -> Option<String>, tag: &str) -> usize {
    if tag == TAG_PLAYER {
        return RENDERER_START_INDEX;
    }
    let tag = tag.to_ascii_lowercase();
    (RENDERER_START_INDEX..row_count)
        .find(|&i| tag_of(i).is_some_and(|t| t.to_ascii_lowercase() == tag))
        .unwrap_or(RENDERER_START_INDEX)
}

/// The Label of the portraits row character creation copies the paper creature's camera from (the narrow string at
/// 0x00AEA918, `PUSH 0xaea918` at 0x00739EE4).
pub const DEFAULT_LABEL: &str = "default";

/// The row index `GUICharGen::HandleMessage_CharGenStartAppearanceSceneMessage` (0x00739D20) copies the paper creature's
/// portrait record from: the first, from index 0 (`XOR EBX,EBX` at 0x00739EB9), whose Label (the column of hash
/// 0xB49CA166, 0x00739EDA; not the Tag) is [`DEFAULT_LABEL`] without regard to case (`EqualsNoCase` 0x004C0A50 at
/// 0x00739EFF; `MOV EBP,EBX` at 0x00739F2B); with none, [`DEFAULT_ROW_ELSE`].
pub fn default_row(row_count: usize, label_of: impl Fn(usize) -> Option<String>) -> usize {
    (0..row_count)
        .find(|&i| label_of(i).is_some_and(|l| l.eq_ignore_ascii_case(DEFAULT_LABEL)))
        .unwrap_or(DEFAULT_ROW_ELSE)
}

/// The row index [`default_row`] gives where no Label is [`DEFAULT_LABEL`]: EBP, still the 1 of 0x00739DA5 at the reads
/// (`PUSH EBP`, 0x00739F52 on).
pub const DEFAULT_ROW_ELSE: usize = 1;

/// PlaceCamera's forcing flag (0x007F3130, 0x007F3175-0x007F31D1): never for the paper creature (0x007F317A); otherwise set
/// when the appearance type (+0x58) is not the original type (+0x5A, `SETNZ` at 0x007F319B), or when the renderer's row is
/// still the start row (0x007F31A0), the type is not Human (0x007F31A9) and the tag is not the hero's (0x007F31BB). The tags
/// are compared exactly (`std::wstring::compare`, 0x004C0E50).
pub fn camera_forced(tag: &str, renderer_row: usize, appearance: i32, original: i32) -> bool {
    if tag == TAG_PAPERDOLL {
        return false;
    }
    let changed = appearance != original;
    let untagged = renderer_row == RENDERER_START_INDEX && appearance != APPEARANCE_HUMAN && tag != TAG_PLAYER;
    changed || untagged
}

/// The row PlaceCamera reads (0x007F3130): the renderer's, but where the flag is set, the first row index from 1 whose
/// Appearance cell (`0x052BEA01`, read at 0x007F3202; a failed read is passed over, 0x007F3204) is the appearance type
/// (0x007F3218; 0x007F3229 takes the index), else still the renderer's (0x007F322D).
pub fn camera_row(
    renderer_row: usize,
    forced: bool,
    row_count: usize,
    appearance_of: impl Fn(usize) -> Option<i32>,
    appearance: i32,
) -> usize {
    if !forced {
        return renderer_row;
    }
    (RENDERER_START_INDEX..row_count)
        .find(|&i| appearance_of(i) == Some(appearance))
        .unwrap_or(renderer_row)
}

/// One of PlaceCamera's eight values (pitch, turn, distance, up, sideways, the lights' X, Y, Z; 0x007F3231-0x007F3381): the
/// row's where it was passed [`UNSET`] or the flag is set, else the value passed. A cell that cannot be read leaves the
/// value passed (the read writes nothing).
pub fn camera_value(passed: f32, forced: bool, row: impl FnOnce() -> Option<f32>) -> f32 {
    if passed == UNSET || forced {
        row().unwrap_or(passed)
    } else {
        passed
    }
}

/// The bias PlaceCamera adds to the camera's distance before scaling it (`s_cameraDistanceBias` 0x00C39054, `FLD` at
/// 0x007F3393): 0.0.
pub const PORTRAIT_DISTANCE_BIAS: f32 = 0.0;

/// What PlaceCamera scales the biased distance by before dividing it by the view (the double 30.0 at 0x00AF7068, `FMUL` at
/// 0x007F33A0), so the camera stands 30 / [`PORTRAIT_FOV`] times the row's distance off the head.
pub const PORTRAIT_DISTANCE_SCALE: f64 = 30.0;

/// The portrait camera's view in degrees (`s_fovDegrees` 0x00C11C4C): the distance is divided by it (`FDIV` at 0x007F33A6)
/// and the camera is given it in radians (0x007F36A6-0x007F36C5).
pub const PORTRAIT_FOV: f32 = 10.0;

/// The portrait camera's near plane (the float at 0x00ADEEA8, the first argument of the camera's slot +0x18, 0x007F36F7).
pub const PORTRAIT_NEAR: f32 = 0.15;

/// The portrait camera's far plane (the float at 0x00AE7534, the second argument of the camera's slot +0x18, 0x007F36F7).
pub const PORTRAIT_FAR: f32 = 40.0;

/// Where `PortraitRenderer::PlaceCamera` (0x007F3130) puts the camera, in the portrait scene's frame (the game's axes, the
/// figure at its origin).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraPlace {
    /// The eye.
    pub eye: Vec3,
    /// The quaternion PlaceCamera hands the camera (slot +0x4, 0x007F36C5): the conjugate (0x007F353C) of the camera's
    /// turn, whose -Z is the way it looks and whose +Y is its up.
    pub view: Quat,
}

/// `PortraitRenderer::PlaceCamera` (0x007F3130), the camera, for a pose and the place of the figure's `head` node
/// (`CCCreature::HeadTransform` 0x006A1EF0), taken after the figure is turned ([`figure_facing`], 0x007F35CD before
/// 0x007F35D9); a figure with no such node leaves the buffer as PlaceCamera set it, the origin (0x007F356C-0x007F357C), so
/// `None` is the figure's own place. The distance D = ((bias + distance) * 30) / view (0x007F3393-
/// 0x007F33B2) as a float; R = (0, D, 0) turned by `FromYawPitchRoll(0, pitch, 0)` (0x004EE200, `RotateVector` 0x004CB6D0);
/// the camera's axes A = `FromYawPitchRoll(ToAngle(-R), -pitch, 0)` (0x004EE570, 0x007F3424); the eye R, plus A's X axis
/// normalised times the sideways adjust (`GetXAxis` 0x004CBCE0, 0x007F3429-0x007F3495), plus A's Z axis normalised times the
/// up adjust (`GetZAxis` 0x004CBD80, 0x007F348B-0x007F34E7), plus the head (0x007F35F9-0x007F3632); the camera's turn A
/// times `FromYawPitchRoll(0, 90, 0)` (`Multiply` 0x004CB640 at 0x007F350D), handed over conjugated (0x007F353C).
///
/// Left to the app or out: the row's reads are [`Pose::of_rows`]; the lights' two nodes take the pose's `light` (0x007F3650-
/// 0x007F3699), their own places read first (0x007F363C, 0x007F364E) and overwritten whole; the view and the planes are
/// [`PORTRAIT_FOV`], [`PORTRAIT_NEAR`] and [`PORTRAIT_FAR`]; the viewport (0x007F3732) is the render target's size, which
/// Bevy's camera takes from its target. Not ported, as shipped play does not reach them: a missing portraits table
/// (0x007F3154; Render 0x007F46E0 reads the same table first), a head transform whose w is not 1 (0x007F35E4; a node's
/// place has w 1) and a renderer with no camera (0x007F36A0; Setup 0x007F3E20 makes it before Render).
pub fn place_camera(pose: &Pose, head: Option<Vec3>) -> CameraPlace {
    let distance = ((f64::from(PORTRAIT_DISTANCE_BIAS) + f64::from(pose.distance)) * PORTRAIT_DISTANCE_SCALE
        / f64::from(PORTRAIT_FOV)) as f32;
    let back = Quat::from_yaw_pitch_roll(0.0, pose.pitch, 0.0).rotate(Vec3::new(0.0, distance, 0.0));
    let axes = Quat::from_yaw_pitch_roll((-back).to_angle(), -pose.pitch, 0.0);
    let mut eye = back;
    eye += axes.x_axis().normalized() * pose.x;
    eye += axes.z_axis().normalized() * pose.z;
    eye += head.unwrap_or(Vec3::ZERO);
    let turn = axes * Quat::from_yaw_pitch_roll(0.0, 90.0, 0.0);
    CameraPlace {
        eye,
        view: turn.conjugate(),
    }
}

/// The way PlaceCamera turns the portrait's figure (`CCObject::SetOrientation` 0x00694CE0 at 0x007F35CD): (sin(-r), cos(-r), 0)
/// of the rotation r in degrees, made radians by the double at 0x00AF14C0 and stored as a float (0x007F358B) before
/// `FSINCOS` (0x007F3593): `Vector3::FromAngle` (0x004EAE30) written out in place, the vector whose bearing is r.
pub fn figure_facing(rotation: f32) -> Vec3 {
    Vec3::from_angle(rotation)
}

/// What `PortraitRenderer::Setup` names a renderer's target by before the creature's tag (`Setup::s_namePrefix`, the pointer
/// at 0x00C11C48 to the wide string at 0x00B246B4, pushed at 0x007F3F30).
pub const PORTRAIT_NAME_PREFIX: &str = "portrait_";

/// The side of a portrait in pixels: `PUSH 0x92` twice for the driver's viewport (0x007F3E91, 0x007F3E96, from the corner
/// (0, 0) with depths 0.0 to 1.0) and twice for the target `CreateRenderTarget` (0x00847330) makes (0x007F3F8A, 0x007F3F8F).
pub const PORTRAIT_SIZE: u32 = 0x92;

/// The colour the portrait's off-screen renderer clears its target to: the four floats `Setup` gives
/// `Renderer::SetClearColor` (0x004597B0), all `FLDZ` (0x007F4165-0x007F4189): black, and transparent.
pub const PORTRAIT_CLEAR_COLOR: [f32; 4] = [0.0; 4];

/// The portrait scene's flag at +0x8C, which `Setup` sets (`MOV byte ptr [ECX + 0x8c], 0x1`, 0x007F41A4): the scene keeps
/// its target's alpha, each blended pass leaving the larger of the pixel's and the target's.
pub const PORTRAIT_SCENE_KEEPS_ALPHA: bool = true;

/// The model the portrait scene's light rig (`portrait_lightrig`, renderer +0x10) is loaded from: the wide string at
/// 0x00B21D6C (`PUSH` at 0x007F404A), given to the graphics' slot +0x80 at 0x007F4082.
pub const PORTRAIT_LIGHT_RIG: &str = "el_lr_new_day2";

/// The model the portrait scene's light probe (`portrait_lightprobe`, renderer +0x14) is loaded from: the wide string at
/// 0x00B21D1C (`PUSH` at 0x007F40AF), given to the graphics' slot +0x80 at 0x007F40EB.
pub const PORTRAIT_LIGHT_PROBE: &str = "el_lp_outside_day";

/// What `PortraitRenderer::Setup` (0x007F3E20) settles of a new renderer from its creature.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setup {
    /// The render target's name (+0xD4C), which is also the creature's `Portrait` token (creature +0x4C0, slot +0x54 at
    /// 0x007F3FD5): what the portraits movie asks `img://` for.
    pub name: String,
    /// The appearance type the clone's movement controller (+0xA50) is given (`SetAppearanceType` 0x00A63D10 at
    /// 0x007F3FF4): the creature's own as it stands (+0x58 of its appearance, 0x007F3FE3), not its original one.
    pub appearance: i32,
    /// The gender given with it (`CCCreature::GetGender` 0x006A3650 at 0x007F3FE7): the creature's.
    pub gender: i32,
}

/// `PortraitRenderer::Setup` (0x007F3E20), what it settles that is no device's: the target's name, [`PORTRAIT_NAME_PREFIX`],
/// the creature's tag as it stands (+0xB8, `FUN_004c35f0` at 0x007F3F36; no case change) and the count of the renderers
/// set up before it (`Setup::s_counter` 0x00C3905C, read at 0x007F3F0F and raised at 0x007F3F1C whatever follows,
/// appended in decimal by `FUN_004c3580` at 0x007F3F4F); and the clone's appearance type and gender, the creature's own.
/// The name is handed over as the creature's `Portrait` token at once (0x007F3FD5).
///
/// The rest of Setup is the app's, by the consts here: a target and a viewport of [`PORTRAIT_SIZE`], cleared to
/// [`PORTRAIT_CLEAR_COLOR`], in a scene of its own that keeps its alpha ([`PORTRAIT_SCENE_KEEPS_ALPHA`]) with the rig
/// [`PORTRAIT_LIGHT_RIG`], the probe [`PORTRAIT_LIGHT_PROBE`] and the scene's camera (`SetCamera` 0x00537C60 at
/// 0x007F4132), the clone in it (its slot +0x104 at 0x007F414C) drawing its level 0 alone
/// ([`crate::rendering::model_node::CLONE_UNAVAILABLE_LEVELS`], 0x007F4009).
///
/// Left: the run-once flag (+0xD44, 0x007F3E4F-0x007F3E5B). The exe sets a creature's renderer up once and renders into
/// the one target after, which the movie shows live under the one name; the app's picture is a copy of the target the
/// movie loads by name, so each picture is set up anew and takes a new name, or the movie would keep the old copy. The
/// clone's animation base (`CCObject::CreateAnimBase` 0x00694DB0 with kind 8, 0x007F4000) is the engine's player of the
/// expression clip: the app's figure plays nothing, its bones are put where the clip has them. The clone kept from the AI
/// (slot +0x144 with 0 at 0x007F401A, `AIMaster::ClearAILevel` 0x0064B240) and its fade reset (`ResetFade` 0x006951D0):
/// the app's figure is no object of the world and nothing fades it. Not ported, as shipped play does not reach them: a
/// camera `operator new` could not make (0x007F3EAF), a scene the graphics did not give (0x007F402D) and a target the
/// device did not give (0x007F414E).
pub fn setup(counter: &mut u32, tag: &str, appearance: i32, gender: i32) -> Setup {
    let count = *counter;
    *counter = count.wrapping_add(1);
    Setup {
        name: format!("{PORTRAIT_NAME_PREFIX}{tag}{count}"),
        appearance,
        gender,
    }
}

/// The portrait expression clip of a male figure: anim_base 677 (`MOV EBP, 0x2A5`, 0x007F48D3).
pub const EXPRESSION_CLIP_MALE: i32 = 0x2A5;

/// The portrait expression clip of a female figure (gender 2): anim_base 678 (`MOV EBP, 0x2A6`, 0x007F48E1).
pub const EXPRESSION_CLIP_FEMALE: i32 = 0x2A6;

/// The gender byte that takes the female clip (`CMP AL, 0x2`, 0x007F48DD).
pub const GENDER_FEMALE: i32 = 2;

/// The expression clip Render (0x007F46E0) poses a figure of `gender` by (0x007F48D3-0x007F48E1): the female one for gender 2,
/// the male one for any other.
pub fn expression_clip(gender: i32) -> i32 {
    if gender == GENDER_FEMALE {
        EXPRESSION_CLIP_FEMALE
    } else {
        EXPRESSION_CLIP_MALE
    }
}

/// The appearance slots `PortraitRenderer::RefreshClone` (0x007F4440) empties in the clone's copy of the creature's
/// appearance, in its order: the `PUSH 0x5`, `PUSH 0x3` and `PUSH 0x4` at 0x007F44B7, 0x007F44DE and 0x007F44FE, each
/// handed to `CAppearance::SetSlotBaseItem` (0x00747D10) with 0xFFFF, no base item, and to `SetSlotVariation`
/// (0x00747D50) with 0xFF, no variation. They are the head's, the main hand's and the off hand's
/// ([`crate::animation::character::slot_of_inventory_slot`]).
pub const CLONE_BARE_SLOTS: [u8; 3] = [5, 3, 4];

/// What `PortraitRenderer::RefreshClone` (0x007F4440) makes of the renderer's clone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefreshClone<T> {
    /// What the clone wears: the creature's items but those drawn in [`CLONE_BARE_SLOTS`].
    pub wears: Vec<T>,
    /// The expression clip the clone is held in, none where it is held in none.
    pub clip: Option<i32>,
}

/// `PortraitRenderer::RefreshClone` (0x007F4440): the renderer's clone (+0x20) dressed anew from a copy of the creature's
/// appearance and posed for the picture.
///
/// - `worn` is what the creature wears, each item's inventory slot given by `inventory_slot`. The items drawn in the
///   appearance slots [`CLONE_BARE_SLOTS`] are taken off the copy (0x007F44B2-0x007F4514) before it is loaded
///   (`CCCreature::LoadAppearance` 0x006C1E00 at 0x007F45A3): the clone holds no weapon and is bare-headed with the hair
///   its helmet hides; every other item stays.
/// - The clone is posed only where the creature's appearance type (+0x58, `appearance`) is its original one (+0x5A,
///   `original`; `CMP CX, AX` at 0x007F45F0) and it is a humanoid (`ForScript_IsHumanoid` 0x006A25A0 at 0x007F45FF,
///   `humanoid`); the clip is then [`expression_clip`] of its `gender` (0x007F4612-0x007F4623), played from its start
///   (slot +0xB0 at 0x007F464E) and pinned at the record's expression time (+0x7C at 0x007F4681, [`Pose::expression`];
///   `AnimBase::SetAnimationTimeById` 0x00A5C980). A creature changed into another shape, or no humanoid, is given no clip.
///
/// The clone's appearance type and gender for its clips (`SetAppearanceType` 0x00A63D10 at 0x007F4536) and its level 0
/// alone (`SetUnavailableLevels` with 0xE at 0x007F454B) are as [`setup`] gives them. Its model's gore threshold is put
/// at 0 (`SetModelGoreThreshold` 0x006B1BC0 at 0x007F45CD), so the picture shows no blood: the host's figure is no
/// creature of the world and is given no gore.
///
/// Left: the appearance given in place of the creature's own (0x007F449E), which the host hands over as `worn`, the
/// creature's own untouched; the return for a renderer with no creature or no scene (0x007F448D-0x007F4498), which
/// Render (0x007F46E0) rules out by calling Setup first; the clone's script local 0xB set to 1 (`ForScript_SetLocalInt`
/// 0x00703DB0 at 0x007F457A), the clone kept out of the AI (slot +0x144 with 0 at 0x007F455B), its animation base made
/// anew (`CreateAnimBase` 0x00694DB0 with 8) and its fade reset (`ResetFade` 0x006951D0 at 0x007F45D7): the host's figure
/// is no object of the world, runs no script, plays nothing (its bones are put where the clip has them at that time) and
/// is faded by nothing. The texture manager's byte +0xA8 cleared for the load and put back (0x007F4584-0x007F45AF): the
/// host reads the picture once the figure's materials have settled. And the developer's time `s_expressionTimeOverride`
/// (0x00C39058, 0x007F4652), which stands in for the record's only where it is not zero: nothing shipped writes it.
pub fn refresh_clone<T>(
    worn: Vec<T>,
    inventory_slot: impl Fn(&T) -> i32,
    appearance: i32,
    original: i32,
    humanoid: bool,
    gender: i32,
) -> RefreshClone<T> {
    use crate::animation::character::slot_of_inventory_slot;
    RefreshClone {
        wears: worn
            .into_iter()
            .filter(|item| !CLONE_BARE_SLOTS.contains(&slot_of_inventory_slot(inventory_slot(item))))
            .collect(),
        clip: (appearance == original && humanoid).then(|| expression_clip(gender)),
    }
}

/// The Background slider's id, as `CharGenStartAppearanceScene` adds it to the screen (`PUSH 0x38`, 0x0073A438).
pub const BACKGROUND_SLIDER: u8 = 0x38;

/// Of the paper moves, those whose setters end in `CCCreature::RenderPortrait` (0x0069ED50), so the paper creature's
/// portrait is made again when they change: every portrait slider's but the Background's, whose setter
/// (`SetPortraitBackground` 0x007FF450) calls no render.
pub fn rendering_moves(mut moves: Vec<(u8, f32)>) -> Vec<(u8, f32)> {
    moves.retain(|(id, _)| *id != BACKGROUND_SLIDER);
    moves
}

/// The height `SizeFromAprBase` (0x00748A40) starts from where the apr_base row has none: 0x3FE66666.
pub const DEFAULT_APPEARANCE_HEIGHT: f32 = 1.8;

/// A portrait's pose: its portraits-table row's camera (pitch, rotation in degrees, distance in metres, up and sideways
/// offsets), its lights' place, its expression and its backdrop's tint, as PlaceCamera (0x007F3130) and the renderer's row
/// (`ReadPortraitRow` 0x007F3740) give them, the record's where the portrait sliders moved them ([`Pose::apply_moves`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub pitch: f32,
    pub rotation: f32,
    pub distance: f32,
    pub z: f32,
    pub x: f32,
    /// LightXAdjust, LightYAdjust, LightZAdjust: where the lights' rig and the probe stand in the scene's frame (`PlaceCamera`
    /// gives both nodes, +0x10 and +0x14, the position of its last three parameters whatever the camera does).
    pub light: Vec3,
    /// The Expression column: the time, in seconds, the portrait expression clip is held at.
    pub expression: f32,
    /// The PortraitTint column: the backdrop's tint (`PortraitProperties.PortraitTint`).
    pub tint: i32,
}

impl Pose {
    /// The shipped portraits table's Default row, which stands in for a value the table has no cell for.
    pub const DEFAULT: Pose = Pose {
        pitch: -7.5,
        rotation: 23.5,
        distance: 0.675,
        z: 0.038,
        x: 0.007,
        light: Vec3::new(-5.0, 80.0, 5.0),
        expression: 0.0,
        tint: 1,
    };

    /// A creature's portrait pose (`row_count` rows of the portraits table, read by index through `text` and `number`): the
    /// camera and lights PlaceCamera (0x007F3130) gives it, the tint and expression its renderer's row gives it
    /// (`ReadPortraitRow` 0x007F3740).
    ///
    /// Two rows, picked apart. The renderer's (+0xD48) is its Tag's, else the start row (index 1), and the hero's is always the
    /// start row ([`renderer_row`]); the tint and the expression are that row's, but the hero keeps tint 1 and expression 0.0
    /// with no read (0x007F379B). PlaceCamera's own starts as the renderer's and is forced to the appearance type's row
    /// ([`camera_forced`], [`camera_row`]): every value is read from it where forced, else only those passed unset
    /// ([`camera_value`]). Render (0x007F46E0) passes the hero's and the paper creature's camera from their record (`record`,
    /// the save's: pitch, turn, distance, up and sideways as Render gives them; else the Default row's, as character creation
    /// copies it, 0x00739D20), X the other way, and every other value unset. `appearance` is the creature's appearance type
    /// (+0x58) and `original` its original one (+0x5A).
    pub fn of_rows(
        row_count: usize,
        text: impl Fn(usize, &str) -> Option<String>,
        number: impl Fn(usize, &str) -> Option<f32>,
        tag: &str,
        (appearance, original): (i32, i32),
        record: Option<(f32, f32, f32, f32, f32)>,
    ) -> Pose {
        let renderer = renderer_row(row_count, |i| text(i, "Tag"), tag);
        let forced = camera_forced(tag, renderer, appearance, original);
        let camera = camera_row(
            renderer,
            forced,
            row_count,
            |i| number(i, "Appearance").map(|a| a as i32),
            appearance,
        );
        let d = Pose::DEFAULT;
        // The values Render passes PlaceCamera: the record's camera for the hero and the paper creature, X given the other way
        // (the record's H times -1.0, the double at 0x00AF0E48), and the unset marker for the rest.
        let passed = if framed_by_record(tag) {
            record.unwrap_or_else(|| {
                // The record character creation copies from the Default row ([`default_row`]; 0x00739FDB to 0x0073A042).
                let default = default_row(row_count, |i| text(i, "Label"));
                let copied = |column: &str, fallback: f32| number(default, column).unwrap_or(fallback);
                (
                    copied("CameraPitch", d.pitch),
                    copied("CameraRotation", d.rotation),
                    copied("CameraDistance", d.distance),
                    copied("CameraZAdjust", d.z),
                    -copied("CameraXAdjust", d.x),
                )
            })
        } else {
            (UNSET, UNSET, UNSET, UNSET, UNSET)
        };
        // A value still unset is one the table has no cell for, where the game would place the camera at the marker: the
        // Default row's values ([`Pose::DEFAULT`]) stand in.
        let value = |passed: f32, column: &str, fallback: f32| {
            let v = camera_value(passed, forced, || number(camera, column));
            if v == UNSET { fallback } else { v }
        };
        let hero = tag == TAG_PLAYER;
        let renderer_value = |column: &str, fallback: f32| number(renderer, column).unwrap_or(fallback);
        Pose {
            pitch: value(passed.0, "CameraPitch", d.pitch),
            rotation: value(passed.1, "CameraRotation", d.rotation),
            distance: value(passed.2, "CameraDistance", d.distance),
            z: value(passed.3, "CameraZAdjust", d.z),
            x: value(passed.4, "CameraXAdjust", d.x),
            light: Vec3::new(
                value(UNSET, "LightXAdjust", d.light.x),
                value(UNSET, "LightYAdjust", d.light.y),
                value(UNSET, "LightZAdjust", d.light.z),
            ),
            expression: if hero {
                d.expression
            } else {
                renderer_value("Expression", d.expression)
            },
            // The record's PortraitTint (+0x6C), set by 0x007F3740 from the renderer's row; for the hero the table step is
            // skipped (0x004C0E50 on `g_TagPlayer`) and the record takes the tint's starting value, 1.
            tint: if hero {
                d.tint
            } else {
                renderer_value("PortraitTint", d.tint as f32) as i32
            },
        }
    }

    /// The record's fields the sliders write, as the setters and getters have them (0x007FE900 to 0x007FE9C0): the pitch (Look
    /// Up / Down, +0x58), the turn (+0x5C), the camera's distance (+0x60), the move left / right (+0x64, which Render gives the
    /// camera the other way: `x`), the move up / down (+0x68, `z`), the backdrop (+0x6C, `PortraitTint`) and the expression
    /// (+0x7C).
    pub fn apply_moves(&mut self, moves: &[(u8, f32)]) {
        for &(id, v) in moves {
            match id {
                0x32 => self.pitch = v,
                0x33 => self.rotation = v,
                0x34 => self.distance = v,
                0x35 => self.x = -v,
                0x36 => self.z = v,
                0x38 => self.tint = v.round() as i32,
                0x39 => self.expression = v,
                _ => {}
            }
        }
    }

    /// A portrait slider's value as the record holds it, the inverse of [`Pose::apply_moves`]: the getters 0x007FE900 (pitch),
    /// 0x007FE920 (turn), 0x007FE940 (distance), 0x007FE960 (left / right), 0x007FE980 (up / down), 0x007FE9A0 (background),
    /// 0x007FE9C0 (expression).
    pub fn slider_value(&self, id: u8) -> Option<f32> {
        Some(match id {
            0x32 => self.pitch,
            0x33 => self.rotation,
            0x34 => self.distance,
            0x35 => -self.x,
            0x36 => self.z,
            0x38 => self.tint as f32,
            0x39 => self.expression,
            _ => return None,
        })
    }
}

/// Whether Render (0x007F46E0) frames a creature of `tag` by its own record: the paperdoll's (`g_TagPaperdoll` 0x00C3907C,
/// 0x007F494F) and the hero's (`g_TagPlayer` 0x00C39060, 0x007F4969); any other is framed by its row (every parameter the
/// unset marker, 0x007F4977).
pub fn framed_by_record(tag: &str) -> bool {
    tag.eq_ignore_ascii_case(TAG_PLAYER) || tag.eq_ignore_ascii_case(TAG_PAPERDOLL)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slider(id: u8, value: f32) -> crate::gui::panels::appearance::Slider {
        crate::gui::panels::appearance::Slider {
            id,
            name: String::new(),
            group: 8,
            value,
            stored: value,
            min: 1.0,
            max: 20.0,
            integral: true,
        }
    }

    /// The Background slider's setter (0x007FF450) runs at each set of that slider's value, with the value set, and for no
    /// other slider or path: the slider is the one added with id 0x38 (0x0073A438), wherever it stands in the list.
    #[test]
    fn a_set_of_the_background_slider_is_its_setters_call() {
        let mut tree = Tree::default();
        tree.appearance.sliders = vec![slider(0x39, 0.0), slider(BACKGROUND_SLIDER, 1.0)];
        assert_eq!(
            background_set(&tree, "GUICharGen.AppearanceSliders.1.Value", "4"),
            Some(4.0)
        );
        assert_eq!(
            background_set(&tree, "GUICharGen.AppearanceSliders.1.Value", "1"),
            Some(1.0),
            "a set of the value it stands at is a call too"
        );
        assert_eq!(background_set(&tree, "GUICharGen.AppearanceSliders.0.Value", "4"), None);
        assert_eq!(background_set(&tree, "GUICharGen.AppearanceSliders.2.Value", "4"), None);
        assert_eq!(background_set(&tree, "GUICharGen.AppearanceSliders.1.Min", "4"), None);
        assert_eq!(background_set(&tree, "GUI.TooltipText", "4"), None);
    }

    /// The hero's portrait shows the backdrop SetPortraitBackground (0x007FF450) wrote its record (0x007FF4D5) in place of
    /// its row's; a creature whose record the setter never wrote shows its row's (ReadPortraitRow 0x007F3740).
    #[test]
    fn a_written_backdrop_is_the_one_the_portrait_shows() {
        assert_eq!(member_tint(Some(12.0), || 1), 12);
        assert_eq!(member_tint(Some(1.0), || 17), 1);
        assert_eq!(member_tint(None, || 17), 17);
    }

    /// `UpdateCamera` (0x007B38A0) makes the view radians by the double at 0x00AF14C0 (0x007B3CB5) and halves it: the
    /// distance is the half height over that tangent, times the fit margin.
    #[test]
    fn the_fit_distance_is_the_half_height_over_the_half_views_tangent_times_the_margin() {
        let half_view = (f64::from(FOV) * crate::math::angle::RADIANS_PER_DEGREE * 0.5).tan() as f32;
        let d = fit_distance(1.0, FOV);
        assert!((d - FIT_MARGIN / half_view).abs() < 1e-5, "{d}");
        assert_eq!(framing(2.0, false, false).distance, fit_distance(1.1, FOV));
    }

    /// `UpdateCamera` 0x007B38A0: the camera stands back by half the subject over the tangent of half the field of view, times the fit.
    #[test]
    fn the_distance_fits_half_the_subject_in_half_the_view() {
        let f = framing(DEFAULT_APPEARANCE_HEIGHT, false, false);
        assert_eq!(f.half, DEFAULT_APPEARANCE_HEIGHT * SUBJECT_SCALE * 0.5);
        // Half the view's angle seen from the distance spans half the subject over the fit.
        assert!(((FOV.to_radians() * 0.5).tan() * f.distance - f.half * FIT_MARGIN).abs() < TOLERANCE);
        assert_eq!(f.offset, 0.0);
    }

    /// Shale and appearance type 0xE have subject heights of their own, and Shale's look point is lowered.
    #[test]
    fn shale_and_the_tall_type_take_their_own_subjects() {
        let shale = framing(DEFAULT_APPEARANCE_HEIGHT, true, false);
        assert_eq!((shale.half, shale.offset), (SHALE_SUBJECT_HEIGHT * 0.5, SHALE_OFFSET));
        let tall = framing(DEFAULT_APPEARANCE_HEIGHT, false, true);
        assert_eq!((tall.half, tall.offset), (TYPE_E_SUBJECT_HEIGHT * 0.5, 0.0));
        assert!(tall.distance > shale.distance);
    }

    /// `UpdateCamera` 0x007B38A0 in mode 0 hands the scene's camera 0.1 and 200 as its near and far planes (0x007B41A8:
    /// the floats 0x3DCCCCCD and 0x43480000), and a 40 degree view outside creation (0x007B3920).
    #[test]
    fn update_camera_0x007b38a0_gives_the_scene_camera_its_near_and_far_planes() {
        assert_eq!(NEAR.to_bits(), 0x3DCC_CCCD);
        assert_eq!(FAR.to_bits(), 0x4348_0000);
        assert_eq!(FOV, 40.0);
    }

    /// Render (0x007F46E0) searches the portraits table from row index 1 (0x007F47A7): row 0 is never examined, even when its
    /// Appearance is the creature's.
    #[test]
    fn the_static_portrait_search_never_reads_row_0() {
        let (rows, app, over) = table(&[(Some(30), "portrait_bear"), (None, ""), (Some(31), "portrait_wolf")]);
        assert_eq!(static_portrait(&rows, &app, &over, 30), None);
        assert_eq!(
            static_portrait(&rows, &app, &over, 31).as_deref(),
            Some("portrait_wolf")
        );
        // A table of one row has nothing from index 1 on (`CMP EBX, EBP`, `JLE`, 0x007F47AC).
        let (rows, app, over) = table(&[(Some(30), "portrait_bear")]);
        assert_eq!(static_portrait(&rows, &app, &over, 30), None);
    }

    /// Render stops at the first row whose Appearance matches (0x007F47DF), and reads only that row's Override: a later
    /// matching row with an Override is not reached when the first match's is empty.
    #[test]
    fn the_first_matching_row_settles_the_static_portrait() {
        let (rows, app, over) = table(&[(None, ""), (Some(30), "first"), (Some(30), "second")]);
        assert_eq!(static_portrait(&rows, &app, &over, 30).as_deref(), Some("first"));
        let (rows, app, over) = table(&[(None, ""), (Some(30), ""), (Some(30), "second")]);
        assert_eq!(static_portrait(&rows, &app, &over, 30), None);
    }

    /// A non-empty Override is the creature's portrait and nothing is rendered (0x007F47FE-0x007F4847).
    #[test]
    fn a_non_empty_override_is_the_portrait() {
        let (rows, app, over) = table(&[(None, ""), (Some(12), "portrait_09")]);
        assert_eq!(static_portrait(&rows, &app, &over, 12).as_deref(), Some("portrait_09"));
    }

    /// No row of the appearance, or a matching row's empty Override, leaves the creature to be rendered (0x007F4803 to
    /// 0x007F485D).
    #[test]
    fn no_override_falls_through_to_the_render() {
        let (rows, app, over) = table(&[(None, ""), (Some(12), ""), (Some(13), "portrait_09")]);
        assert_eq!(static_portrait(&rows, &app, &over, 12), None);
        assert_eq!(static_portrait(&rows, &app, &over, 14), None);
        let none: Vec<usize> = Vec::new();
        assert_eq!(static_portrait(&none, &app, &over, 12), None);
    }

    /// Appearance type 0 is searched like any other (0x007F47D4-0x007F47DB compare the cell with the type alone).
    #[test]
    fn appearance_0_is_searched_like_any_other() {
        let (rows, app, over) = table(&[(None, ""), (Some(0), "portrait_00")]);
        assert_eq!(static_portrait(&rows, &app, &over, 0).as_deref(), Some("portrait_00"));
    }

    /// A row whose Appearance cell read (slot +0x48, 0x007F47C2) does not return 1 is passed over (`CMP AL, 0x1`, `JNZ`,
    /// 0x007F47C4), and the search goes on to the next row.
    #[test]
    fn a_row_with_no_appearance_never_matches() {
        let (rows, app, over) = table(&[(None, ""), (None, "portrait_x"), (Some(5), "portrait_05")]);
        assert_eq!(static_portrait(&rows, &app, &over, 5).as_deref(), Some("portrait_05"));
    }

    /// Render poses a figure by anim_base 678 for gender 2 and 677 for any other (0x007F48D3-0x007F48E1).
    #[test]
    fn the_expression_clip_follows_the_gender() {
        assert_eq!(expression_clip(GENDER_FEMALE), EXPRESSION_CLIP_FEMALE);
        assert_eq!(EXPRESSION_CLIP_FEMALE, 678);
        assert_eq!(expression_clip(1), EXPRESSION_CLIP_MALE);
        assert_eq!(EXPRESSION_CLIP_MALE, 677);
        assert_eq!(expression_clip(0), EXPRESSION_CLIP_MALE);
        assert_eq!(expression_clip(3), EXPRESSION_CLIP_MALE);
    }

    /// A portraits table as the shipped portraits.gda lays it out where it matters: row 0 blank, row 1 the Default row, then a
    /// companion's Tag row and rows keyed by appearance only (bear 9, spider 57; a Human row to show it is not searched).
    fn portraits() -> Vec<(&'static str, Option<i32>)> {
        vec![
            ("", Some(0)),
            ("default", Some(0)),
            ("gen00fl_morrigan", Some(0)),
            ("", Some(9)),
            ("", Some(57)),
            ("", Some(APPEARANCE_HUMAN)),
        ]
    }

    /// The row PlaceCamera reads for a creature (`ReadPortraitRow` 0x007F3740, then 0x007F3175-0x007F322D).
    fn place_camera_row(tag: &str, appearance: i32, original: i32) -> (usize, usize, bool) {
        let rows = portraits();
        let renderer = renderer_row(rows.len(), |i| Some(rows[i].0.to_owned()), tag);
        let forced = camera_forced(tag, renderer, appearance, original);
        let camera = camera_row(renderer, forced, rows.len(), |i| rows[i].1, appearance);
        (renderer, camera, forced)
    }

    /// ReadPortraitRow (0x007F3740) searches from index 1, so the row at index 1 is examined, and compares the tags lower-cased.
    #[test]
    fn the_renderers_row_is_the_first_tag_match_from_index_1() {
        let rows = [("x", Some(0)), ("first", Some(0)), ("first", Some(0))];
        let tag = |i: usize| Some(rows[i].0.to_owned());
        assert_eq!(renderer_row(rows.len(), tag, "first"), 1);
        assert_eq!(renderer_row(rows.len(), tag, "FIRST"), 1, "the tags are lower-cased");
        assert_eq!(
            renderer_row(rows.len(), tag, "x"),
            RENDERER_START_INDEX,
            "row 0 is never examined"
        );
        assert_eq!(renderer_row(rows.len(), tag, "none"), RENDERER_START_INDEX);
    }

    /// The hero's renderer never searches the table (0x004C0E50 on `g_TagPlayer`): a `player` row (Darkspawn Chronicles'
    /// portraits_drk has one) is not its row.
    #[test]
    fn the_heros_renderer_row_is_the_start_row_whatever_the_table() {
        let rows = [("", Some(0)), ("default", Some(0)), (TAG_PLAYER, Some(0))];
        assert_eq!(
            renderer_row(rows.len(), |i| Some(rows[i].0.to_owned()), TAG_PLAYER),
            RENDERER_START_INDEX
        );
    }

    /// A tagged companion in its own shape is framed by its Tag row: the renderer's row is not the start row, and the
    /// appearance has not changed.
    #[test]
    fn a_tagged_companion_is_framed_by_its_tag_row() {
        assert_eq!(place_camera_row("gen00fl_morrigan", 3, 3), (2, 2, false));
    }

    /// A shapechanged companion (+0x58 not +0x5A) is forced to its shape's row (0x007F319B): Morrigan as a spider is framed by
    /// the spider's row, while her tint and expression stay her Tag row's (the renderer's).
    #[test]
    fn a_shapechanged_companion_is_framed_by_its_shapes_row() {
        assert_eq!(place_camera_row("gen00fl_morrigan", 57, 3), (2, 4, true));
    }

    /// A shapechanged hero is forced too, and so takes its camera from its shape's row rather than its record; with no row of
    /// that shape it is framed by the start row.
    #[test]
    fn a_shapechanged_hero_is_framed_by_its_shapes_row() {
        assert_eq!(place_camera_row(TAG_PLAYER, 9, 3), (1, 3, true));
        assert_eq!(place_camera_row(TAG_PLAYER, 77, 3), (1, 1, true));
        assert_eq!(
            place_camera_row(TAG_PLAYER, 3, 3),
            (1, 1, false),
            "the hero in its own shape is not forced"
        );
    }

    /// A creature with no Tag row is forced to its appearance's row, but a Human (15) is not (0x007F31A9) and keeps the start row.
    #[test]
    fn an_untagged_creature_takes_its_appearances_row_but_a_human() {
        assert_eq!(place_camera_row("bhm600cr_wolf", 9, 9), (1, 3, true));
        assert_eq!(
            place_camera_row("bhm600cr_guard", APPEARANCE_HUMAN, APPEARANCE_HUMAN),
            (1, 1, false)
        );
        assert_eq!(
            place_camera_row("bhm600cr_thing", 77, 77),
            (1, 1, true),
            "no row of the type: the start row"
        );
    }

    /// The paper creature is never forced (0x007F317A), whatever its appearance.
    #[test]
    fn the_paper_creature_is_never_forced() {
        assert_eq!(place_camera_row(TAG_PAPERDOLL, 57, 3), (1, 1, false));
        assert_eq!(place_camera_row(TAG_PAPERDOLL, 9, 9), (1, 1, false));
    }

    /// Each value is the row's where passed unset or forced, else the value passed; a cell that cannot be read leaves it.
    #[test]
    fn a_value_is_the_rows_where_unset_or_forced() {
        assert_eq!(camera_value(UNSET, false, || Some(0.6)), 0.6);
        assert_eq!(camera_value(-7.5, false, || Some(0.6)), -7.5);
        assert_eq!(camera_value(-7.5, true, || Some(0.6)), 0.6);
        assert_eq!(camera_value(-7.5, true, || None), -7.5);
        assert_eq!(camera_value(UNSET, false, || None), UNSET);
    }

    /// A portraits table of (Tag, PortraitTint, Expression) rows, any cell possibly missing, and the tint and expression
    /// `ReadPortraitRow` (0x007F3740) gives a creature of `tag` from it.
    fn tint_and_expression(rows: &[(Option<&str>, Option<f32>, Option<f32>)], tag: &str) -> (i32, f32) {
        let pose = Pose::of_rows(
            rows.len(),
            |i, column| (column == "Tag").then(|| rows[i].0.map(str::to_owned)).flatten(),
            |i, column| match column {
                "PortraitTint" => rows[i].1,
                "Expression" => rows[i].2,
                _ => None,
            },
            tag,
            (3, 3),
            None,
        );
        (pose.tint, pose.expression)
    }

    /// The hero (the tags compared exactly, 0x007F3794) reads nothing: tint 1 and expression 0.0 (0x007F3772-0x007F3790),
    /// even where a row is tagged `player` or the start row has values.
    #[test]
    fn the_hero_keeps_tint_1_and_expression_0_with_no_read() {
        let rows = [
            (Some(""), Some(7.0), Some(7.0)),
            (Some("default"), Some(4.0), Some(0.5)),
            (Some(TAG_PLAYER), Some(5.0), Some(0.25)),
        ];
        assert_eq!(tint_and_expression(&rows, TAG_PLAYER), (1, 0.0));
        assert_eq!((Pose::DEFAULT.tint, Pose::DEFAULT.expression), (1, 0.0));
    }

    /// The tint and the expression are the renderer's row's: its Tag's, matched lower-cased (0x007F381A-0x007F3842), from
    /// index 1 (0x007F38A3-0x007F38C6).
    #[test]
    fn the_tint_and_expression_are_the_tag_rows() {
        let rows = [
            (Some("Gen00fl_Morrigan"), Some(7.0), Some(7.0)),
            (Some("default"), Some(4.0), Some(0.5)),
            (Some("GEN00FL_MORRIGAN"), Some(2.0), Some(1.5)),
        ];
        assert_eq!(tint_and_expression(&rows, "gen00fl_morrigan"), (2, 1.5));
        assert_eq!(
            tint_and_expression(&rows, "bhm600cr_wolf"),
            (4, 0.5),
            "no Tag row: the start row's"
        );
    }

    /// The constructor (0x007F3D80) starts the renderer's row at 1 (0x007F3DEF): a creature with no Tag row, and the hero
    /// (whose read is skipped), keep index 1, never row 0.
    #[test]
    fn a_new_renderer_starts_at_row_1() {
        assert_eq!(RENDERER_START_INDEX, 1);
        let rows = [Some("zero"), Some("default"), Some("other")];
        let tag = |i: usize| rows[i].map(str::to_owned);
        assert_eq!(renderer_row(rows.len(), tag, "none"), RENDERER_START_INDEX);
        assert_eq!(
            renderer_row(rows.len(), tag, "zero"),
            RENDERER_START_INDEX,
            "row 0 is never taken"
        );
        assert_eq!(renderer_row(rows.len(), tag, TAG_PLAYER), RENDERER_START_INDEX);
        assert_eq!(
            renderer_row(0, tag, "none"),
            RENDERER_START_INDEX,
            "an empty table leaves the start row"
        );
    }

    /// A row whose Tag cannot be read is passed over (0x007F3805), and the first match is kept (0x007F3888).
    #[test]
    fn an_unreadable_tag_is_passed_over_and_the_first_match_kept() {
        let rows = [
            (None, None, None),
            (None, Some(4.0), Some(0.5)),
            (Some("x"), Some(2.0), Some(1.0)),
            (Some("x"), Some(3.0), Some(2.0)),
        ];
        assert_eq!(tint_and_expression(&rows, "x"), (2, 1.0));
        assert_eq!(renderer_row(rows.len(), |i| rows[i].0.map(str::to_owned), "x"), 2);
    }

    /// A tint or expression cell that cannot be read leaves the starting value, 1 or 0.0 (the reads at 0x007F38AB and
    /// 0x007F38C6 write nothing on failure).
    #[test]
    fn an_unreadable_tint_or_expression_keeps_its_starting_value() {
        let rows = [
            (Some(""), None, None),
            (Some("default"), None, Some(0.5)),
            (Some("y"), Some(3.0), None),
        ];
        assert_eq!(tint_and_expression(&rows, "z"), (1, 0.5));
        assert_eq!(tint_and_expression(&rows, "y"), (3, 0.0));
    }

    /// A creature whose appearance type is not its original one is forced (`SETNZ` at 0x007F319B), whatever its row, its
    /// type or its tag, the hero's too; one whose type is its original one, on its own Tag row, is not.
    #[test]
    fn a_changed_appearance_type_forces_the_row_read() {
        assert!(camera_forced("gen00fl_morrigan", 2, 57, 3));
        assert!(camera_forced(TAG_PLAYER, RENDERER_START_INDEX, APPEARANCE_HUMAN, 3));
        assert!(camera_forced("bhm600cr_guard", 2, APPEARANCE_HUMAN, 3));
        assert!(!camera_forced("gen00fl_morrigan", 2, 57, 57));
    }

    /// On the start row a type other than Human forces the read for any tag but the hero's (0x007F31A0-0x007F31C2); off the
    /// start row it does not.
    #[test]
    fn the_start_row_forces_a_non_human_but_not_the_hero() {
        assert!(camera_forced("bhm600cr_wolf", RENDERER_START_INDEX, 9, 9));
        assert!(!camera_forced(TAG_PLAYER, RENDERER_START_INDEX, 9, 9));
        assert!(!camera_forced(
            "bhm600cr_guard",
            RENDERER_START_INDEX,
            APPEARANCE_HUMAN,
            APPEARANCE_HUMAN
        ));
        assert!(!camera_forced("bhm600cr_wolf", 2, 9, 9));
    }

    /// The forced search starts at index 1 (0x007F31DC), passes over a row whose Appearance cannot be read (0x007F3204),
    /// and takes the first match (0x007F3229); with none it keeps the renderer's row (0x007F322D), and unforced it reads none.
    #[test]
    fn the_forced_search_takes_the_first_readable_match_from_index_1() {
        let cells = [Some(9), None, Some(9), Some(9)];
        let of = |i: usize| cells[i];
        assert_eq!(
            camera_row(2, true, cells.len(), of, 9),
            2,
            "row 0 is not examined, row 1 unreadable"
        );
        assert_eq!(
            camera_row(3, true, cells.len(), of, 4),
            3,
            "no match: the renderer's row"
        );
        assert_eq!(camera_row(3, false, cells.len(), |_| panic!("no read"), 9), 3);
    }

    /// The pose with this camera and nothing else.
    fn camera(pitch: f32, distance: f32, x: f32, z: f32) -> Pose {
        Pose {
            pitch,
            distance,
            x,
            z,
            ..Pose::DEFAULT
        }
    }

    fn near(a: Vec3, b: Vec3) -> bool {
        (a - b).length_squared() < 1e-10
    }

    /// The camera stands ((s_cameraDistanceBias + distance) * 30) / s_fovDegrees off the head along +Y with no pitch
    /// (0x007F3393-0x007F33B2): three times the row's distance.
    #[test]
    fn the_camera_stands_thirty_over_the_view_times_the_distance_off_the_head() {
        let d = ((f64::from(PORTRAIT_DISTANCE_BIAS) + 0.5) * PORTRAIT_DISTANCE_SCALE / f64::from(PORTRAIT_FOV)) as f32;
        assert_eq!(d, 1.5);
        let place = place_camera(&camera(0.0, 0.5, 0.0, 0.0), Some(Vec3::ZERO));
        assert!(near(place.eye, Vec3::new(0.0, d, 0.0)), "{:?}", place.eye);
    }

    /// The offset (0, D, 0) is turned by `FromYawPitchRoll(0, pitch, 0)`, a turn about X (0x007F33C5, 0x007F33D6).
    #[test]
    fn the_pitch_turns_the_offset_about_x() {
        let place = place_camera(&camera(30.0, 1.0, 0.0, 0.0), Some(Vec3::ZERO));
        let r = 30f32.to_radians();
        assert!(
            near(place.eye, Vec3::new(0.0, 3.0 * r.cos(), 3.0 * r.sin())),
            "{:?}",
            place.eye
        );
        let place = place_camera(&camera(-30.0, 1.0, 0.0, 0.0), Some(Vec3::ZERO));
        assert!(
            near(place.eye, Vec3::new(0.0, 3.0 * r.cos(), -3.0 * r.sin())),
            "{:?}",
            place.eye
        );
    }

    /// The camera looks back along the offset at the head: the turn it is handed, conjugated back, takes -Z to -offset
    /// and +Y to its axes' Z, the camera's up (0x007F3417-0x007F353C).
    #[test]
    fn the_camera_looks_back_at_the_head_with_its_up_square_to_the_look() {
        let pitch = 20.0;
        let place = place_camera(&camera(pitch, 1.0, 0.0, 0.0), Some(Vec3::ZERO));
        let turn = place.view.conjugate();
        let look = turn.rotate(-Vec3::Z);
        assert!(near(look, (-place.eye).normalized()), "{look:?}");
        let up = turn.rotate(Vec3::Y);
        let r = f32::to_radians(pitch);
        assert!(near(up, Vec3::new(0.0, -r.sin(), r.cos())), "{up:?}");
        assert!(look.dot(up).abs() < 1e-6);
    }

    /// The view handed over is the conjugate (0x007F353C) of the axes times `FromYawPitchRoll(0, 90, 0)` (0x007F350D).
    #[test]
    fn the_view_is_the_conjugate_of_the_axes_turned_a_quarter_about_x() {
        let place = place_camera(&camera(0.0, 1.0, 0.0, 0.0), Some(Vec3::ZERO));
        let axes = Quat::from_yaw_pitch_roll(180.0, 0.0, 0.0);
        let expected = (axes * Quat::from_yaw_pitch_roll(0.0, 90.0, 0.0)).conjugate();
        let same = |a: Quat, b: Quat| a.dot(b).abs() > 1.0 - 1e-6;
        assert!(same(place.view, expected), "{:?}", place.view);
    }

    /// The head's place is added to the eye last (0x007F35F9-0x007F3632): it moves the eye whole and leaves the turn alone.
    #[test]
    fn the_heads_place_is_added_to_the_eye() {
        let head = Vec3::new(1.0, 2.0, 3.0);
        let pose = camera(30.0, 1.0, 0.2, 0.1);
        let at_head = place_camera(&pose, Some(head));
        let at_origin = place_camera(&pose, Some(Vec3::ZERO));
        assert!(near(at_head.eye - at_origin.eye, head), "{:?}", at_head.eye);
        assert_eq!(at_head.view, at_origin.view);
    }

    /// A figure with no head node: `HeadTransform` (0x006A1EF0) writes nothing, and the head's place stays the origin
    /// PlaceCamera set (0x007F356C-0x007F357C).
    #[test]
    fn a_figure_with_no_head_node_is_framed_from_its_origin() {
        let pose = camera(30.0, 1.0, 0.2, 0.1);
        assert_eq!(place_camera(&pose, None), place_camera(&pose, Some(Vec3::ZERO)));
        let place = place_camera(&camera(0.0, 1.0, 0.0, 0.0), None);
        assert!(near(place.eye, Vec3::new(0.0, 3.0, 0.0)), "{:?}", place.eye);
    }

    /// The X adjust moves the eye along the camera's own right (its axes' X, normalised), the Z adjust along its up (its
    /// axes' Z) (0x007F3429-0x007F34E7). Facing back along -Y, its right is -X.
    #[test]
    fn the_adjusts_move_the_eye_along_the_cameras_right_and_up() {
        let place = place_camera(&camera(0.0, 1.0, 0.2, 0.1), Some(Vec3::ZERO));
        assert!(near(place.eye, Vec3::new(-0.2, 3.0, 0.1)), "{:?}", place.eye);
        let pitched = place_camera(&camera(30.0, 1.0, 0.0, 0.1), Some(Vec3::ZERO));
        let unmoved = place_camera(&camera(30.0, 1.0, 0.0, 0.0), Some(Vec3::ZERO));
        let r = 30f32.to_radians();
        assert!(
            near(pitched.eye - unmoved.eye, Vec3::new(0.0, -0.1 * r.sin(), 0.1 * r.cos())),
            "the up adjust follows the pitched up"
        );
    }

    /// The figure faces (sin(-r), cos(-r), 0) for the rotation r in degrees (0x007F3580-0x007F35CD): its bearing is r.
    #[test]
    fn the_figure_faces_the_rotation_turned_the_other_way() {
        assert!(near(figure_facing(0.0), Vec3::Y));
        assert!(near(figure_facing(90.0), Vec3::new(-1.0, 0.0, 0.0)));
        let r = 23.5f32.to_radians();
        assert!(near(figure_facing(23.5), Vec3::new(-r.sin(), r.cos(), 0.0)));
        assert!((figure_facing(23.5).to_angle() - 23.5).abs() < 1e-4);
    }

    /// 0x00739EB9-0x00739F2B: the row character creation copies is the first, from index 0, whose Label is "default"
    /// whatever its case; row 0 is looked at too, and a later match is not taken.
    #[test]
    fn default_row_is_the_first_label_default_from_index_0_whatever_the_case() {
        assert_eq!(DEFAULT_LABEL, "default");
        let label = |labels: &'static [&'static str]| move |i: usize| Some(labels[i].to_owned());
        assert_eq!(default_row(3, label(&["a", "b", "Default"])), 2);
        assert_eq!(default_row(3, label(&["DEFAULT", "b", "default"])), 0);
        assert_eq!(default_row(4, label(&["a", "b", "dEfAuLt", "default"])), 2);
        // The whole Label is compared (the lengths first, 0x004C0A50): a longer one is no match.
        assert_eq!(default_row(3, label(&["defaults", "a", "default"])), 2);
    }

    /// 0x00739DA5 / 0x00739F52: with no Label "default" the copy is from row index 1, and a Label that cannot be read is
    /// passed over.
    #[test]
    fn default_row_is_index_1_where_no_label_is_default() {
        assert_eq!(DEFAULT_ROW_ELSE, 1);
        assert_eq!(default_row(3, |_| Some("other".to_owned())), 1);
        assert_eq!(default_row(3, |_| None), 1);
        assert_eq!(default_row(0, |_| None), 1);
        assert_eq!(default_row(3, |i| (i == 2).then(|| "default".to_owned())), 2);
    }

    /// 0x00739EDA: the column read is the Label, not the Tag. The paper creature's camera, with no record of a save, is the
    /// Label "Default" row's (0x00739F61-0x00739FD9), though another row's Tag is "default"; X is given the other way.
    #[test]
    fn the_paper_creatures_camera_is_the_label_default_rows_not_the_tags() {
        let rows = [("", ""), ("x", "default"), ("Default", "")];
        let pose = Pose::of_rows(
            rows.len(),
            |i, column| match column {
                "Label" => Some(rows[i].0.to_owned()),
                "Tag" => Some(rows[i].1.to_owned()),
                _ => None,
            },
            |i, column| match (i, column) {
                (2, "CameraPitch") => Some(-3.0),
                (2, "CameraRotation") => Some(12.0),
                (2, "CameraDistance") => Some(0.5),
                (2, "CameraZAdjust") => Some(0.25),
                (2, "CameraXAdjust") => Some(0.125),
                (1, _) => Some(9.0),
                _ => None,
            },
            TAG_PAPERDOLL,
            (APPEARANCE_HUMAN, APPEARANCE_HUMAN),
            None,
        );
        assert_eq!(
            (pose.pitch, pose.rotation, pose.distance, pose.z, pose.x),
            (-3.0, 12.0, 0.5, 0.25, -0.125)
        );
    }

    /// The lights are placed at the row's LightX/Y/Z (0x007F3650-0x007F3699): Render passes them unset even for the hero,
    /// whose camera is its record's.
    #[test]
    fn the_lights_are_the_rows_even_where_the_camera_is_the_records() {
        let tags = ["", "default"];
        let pose = Pose::of_rows(
            tags.len(),
            |i, column| (column == "Tag").then(|| tags[i].to_owned()),
            |i, column| match (i, column) {
                (1, "LightXAdjust") => Some(1.0),
                (1, "LightYAdjust") => Some(2.0),
                (1, "LightZAdjust") => Some(3.0),
                (1, _) => Some(9.0),
                _ => None,
            },
            TAG_PLAYER,
            (APPEARANCE_HUMAN, APPEARANCE_HUMAN),
            Some((-5.0, 10.0, 0.4, 0.02, 0.01)),
        );
        assert_eq!(pose.light, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!((pose.pitch, pose.rotation, pose.distance), (-5.0, 10.0, 0.4));
    }

    /// The camera's planes are 0.15 and 40 (0x007F36DC-0x007F36F7).
    #[test]
    fn the_portrait_camera_has_near_0_15_and_far_40() {
        assert_eq!((PORTRAIT_NEAR, PORTRAIT_FAR), (0.15, 40.0));
    }

    /// The camera's view is s_fovDegrees (0x00C11C4C), 10 degrees (0x007F36A6-0x007F36D7), the view also the divisor of the
    /// distance.
    #[test]
    fn the_portrait_camera_has_ten_degrees_of_view() {
        assert_eq!(PORTRAIT_FOV, 10.0);
        let a = place_camera(&camera(0.0, 1.0, 0.0, 0.0), Some(Vec3::ZERO));
        assert!(near(
            a.eye,
            Vec3::new(0.0, (PORTRAIT_DISTANCE_SCALE / f64::from(PORTRAIT_FOV)) as f32, 0.0)
        ));
    }

    /// Setup (0x007F3E20) names the target the prefix `portrait_` (0x00C11C48, pushed at 0x007F3F30), the creature's tag
    /// (+0xB8) and the count in decimal (0x007F3F4F).
    #[test]
    fn setup_names_the_target_by_the_prefix_the_tag_and_the_count() {
        assert_eq!(PORTRAIT_NAME_PREFIX, "portrait_");
        let mut counter = 12;
        assert_eq!(
            setup(&mut counter, "gen00fl_alistair", 1, 1).name,
            "portrait_gen00fl_alistair12"
        );
        let mut counter = 0;
        assert_eq!(setup(&mut counter, TAG_PLAYER, 1, 1).name, "portrait_player0");
        let mut counter = 0;
        assert_eq!(
            setup(&mut counter, "", 1, 1).name,
            "portrait_0",
            "an empty tag adds nothing"
        );
    }

    /// Setup's concatenation (FUN_004c35f0 at 0x007F3F36) changes no case: the tag is in the name as it stands.
    #[test]
    fn setup_puts_the_tag_in_the_name_as_it_stands() {
        let mut counter = 3;
        assert_eq!(setup(&mut counter, "Gen00FL_Dog", 1, 1).name, "portrait_Gen00FL_Dog3");
    }

    /// Setup takes the global count as it was for the name and raises it by one (0x007F3F0F-0x007F3F1F): the first
    /// renderer takes 0, each later one the next number, whatever the tag, the same creature's too.
    #[test]
    fn setup_takes_the_count_and_raises_it_by_one() {
        let mut counter = 0;
        assert_eq!(setup(&mut counter, "a", 1, 1).name, "portrait_a0");
        assert_eq!(counter, 1);
        assert_eq!(setup(&mut counter, "b", 1, 1).name, "portrait_b1");
        assert_eq!(setup(&mut counter, "a", 1, 1).name, "portrait_a2");
        assert_eq!(counter, 3);
    }

    /// Setup hands the target's name over as the creature's Portrait token (slot +0x54 with +0xD4C at 0x007F3FD5): the
    /// token is the name itself, so the movie's `img://<token>` asks for the target.
    #[test]
    fn setup_gives_one_name_for_the_target_and_the_token() {
        let mut counter = 7;
        let made = setup(&mut counter, TAG_PAPERDOLL, 1, 1);
        assert_eq!(made.name, format!("{PORTRAIT_NAME_PREFIX}{TAG_PAPERDOLL}7"));
        assert!(!made.name.contains('.'), "a bare name, no extension");
    }

    /// Setup gives the clone the creature's appearance type as it stands (+0x58, 0x007F3FE3) and its gender (0x007F3FE7),
    /// as they are (`SetAppearanceType` 0x00A63D10 at 0x007F3FF4), and neither enters the name.
    #[test]
    fn setup_gives_the_clone_the_creatures_type_and_gender() {
        let mut counter = 0;
        let made = setup(&mut counter, "x", 57, GENDER_FEMALE);
        assert_eq!((made.appearance, made.gender), (57, GENDER_FEMALE));
        assert_eq!(made.name, "portrait_x0");
        let made = setup(&mut counter, "x", APPEARANCE_HUMAN, 1);
        assert_eq!((made.appearance, made.gender), (APPEARANCE_HUMAN, 1));
    }

    /// Setup's viewport and target are 0x92 a side (0x007F3E91, 0x007F3E96, 0x007F3F8A, 0x007F3F8F): 146 pixels square.
    #[test]
    fn the_portrait_is_146_pixels_square() {
        assert_eq!(PORTRAIT_SIZE, 146);
    }

    /// Setup clears the target to four zeros (0x007F4165-0x007F4189): black, with no alpha.
    #[test]
    fn the_portrait_is_cleared_to_transparent_black() {
        assert_eq!(PORTRAIT_CLEAR_COLOR, [0.0, 0.0, 0.0, 0.0]);
    }

    /// Setup loads the rig from `el_lr_new_day2` (0x007F404A) and the probe from `el_lp_outside_day` (0x007F40AF).
    #[test]
    fn the_portrait_scene_is_lit_by_the_day_rig_and_the_outside_probe() {
        assert_eq!(PORTRAIT_LIGHT_RIG, "el_lr_new_day2");
        assert_eq!(PORTRAIT_LIGHT_PROBE, "el_lp_outside_day");
    }

    /// Fixture: how far a float round trip may be from its value.
    const TOLERANCE: f32 = f32::EPSILON * 64.0;

    /// A table of rows (appearance, override), each row its own index.
    fn table(
        rows: &[(Option<i32>, &str)],
    ) -> (
        Vec<usize>,
        impl Fn(usize) -> Option<i32>,
        impl Fn(usize) -> Option<String>,
    ) {
        let appearances: Vec<Option<i32>> = rows.iter().map(|r| r.0).collect();
        let overrides: Vec<String> = rows.iter().map(|r| r.1.to_owned()).collect();
        (
            (0..rows.len()).collect(),
            move |r| appearances[r],
            move |r| Some(overrides[r].clone()),
        )
    }
}

#[cfg(test)]
mod pose_tests {
    use super::*;

    /// The appearance page's portrait sliders write the paper creature's portrait settings (SetPortrait*, 0x007FF310 to
    /// 0x007FF4E0): a slider moved changes its own field of the camera and no other, and the sideways one reaches the camera
    /// the other way (Render, 0x007F46E0).
    #[test]
    fn a_portrait_slider_moves_its_own_field() {
        let before = Pose::DEFAULT;
        let mut pose = Pose::DEFAULT;
        pose.apply_moves(&[(0x34, 0.7), (0x35, 0.01), (0x38, 4.0)]);
        assert_eq!(pose.distance, 0.7);
        assert_eq!(pose.x, -0.01);
        assert_eq!(pose.tint, 4);
        for id in [0x32, 0x33, 0x34, 0x35, 0x36, 0x38, 0x39] {
            assert!(pose.slider_value(id).is_some());
        }
        assert_eq!(
            pose.slider_value(0x35),
            Some(0.01),
            "a slider reads back what it was given"
        );
        assert_eq!(
            (pose.pitch, pose.rotation, pose.z, pose.expression),
            (before.pitch, before.rotation, before.z, before.expression)
        );
        // A head slider's id is not a portrait one.
        let mut pose = Pose::DEFAULT;
        pose.apply_moves(&[(0x22, 3.0), (0x37, 3.0)]);
        assert_eq!(pose.distance, before.distance);
    }

    /// GetPortraitLookUpDown (0x007FE900) returns the record's pitch (+0x58) as stored: no conversion, no clamp, no sign
    /// change (0x007FE915).
    #[test]
    fn the_look_up_down_slider_reads_the_pitch_as_stored() {
        for pitch in [-7.5, 0.0, 12.25, -400.0, 65505.0] {
            let mut pose = Pose::DEFAULT;
            pose.pitch = pitch;
            assert_eq!(pose.slider_value(0x32), Some(pitch));
        }
    }

    /// The Look Up / Down getter (0x007FE900) reads the +0x58 that its setter (0x007FF310) writes: a value moved in reads
    /// back unchanged, and moving any other portrait slider leaves it as it was.
    #[test]
    fn the_look_up_down_slider_reads_back_what_its_setter_wrote() {
        let mut pose = Pose::DEFAULT;
        pose.apply_moves(&[(0x32, 3.5)]);
        assert_eq!(pose.slider_value(0x32), Some(3.5));
        pose.apply_moves(&[
            (0x33, 9.0),
            (0x34, 1.0),
            (0x35, 2.0),
            (0x36, 4.0),
            (0x38, 5.0),
            (0x39, 6.0),
        ]);
        assert_eq!(pose.slider_value(0x32), Some(3.5));
        assert_eq!(pose.pitch, 3.5);
    }

    /// SetPortraitLookUpDown (0x007FF310) stores the value it is given as the record's pitch (+0x58) as it is (FLD at
    /// 0x007FF328, FSTP at 0x007FF330): no rounding, no clamp, no scale, no sign change.
    #[test]
    fn the_look_up_down_setter_stores_the_value_as_given() {
        for v in [-7.25, 0.0, 0.333, 12.5, -400.0, 65505.0] {
            let mut pose = Pose::DEFAULT;
            pose.apply_moves(&[(0x32, v)]);
            assert_eq!(pose.pitch, v);
        }
    }

    /// SetPortraitLookUpDown (0x007FF310) writes the pitch and nothing else of the record (its one store, 0x007FF330).
    #[test]
    fn the_look_up_down_setter_writes_only_the_pitch() {
        let before = Pose::DEFAULT;
        let mut pose = Pose::DEFAULT;
        pose.apply_moves(&[(0x32, before.pitch + 11.0)]);
        assert_eq!(pose.pitch, before.pitch + 11.0);
        assert_eq!(
            (
                pose.rotation,
                pose.distance,
                pose.x,
                pose.z,
                pose.tint,
                pose.expression,
                pose.light
            ),
            (
                before.rotation,
                before.distance,
                before.x,
                before.z,
                before.tint,
                before.expression,
                before.light
            )
        );
    }

    /// SetPortraitLookUpDown (0x007FF310) ends in CCCreature::RenderPortrait (0x007FF33A): the paper creature's portrait is
    /// made again whenever the movie moves the slider. The moves the portrait is made again for are the paper moves; the
    /// slider moved shows in them with its new value, and moved again it shows the next one.
    #[test]
    fn moving_the_look_up_down_slider_has_the_portrait_made_again() {
        let mut tree = Tree::default();
        tree.appearance.sliders = vec![crate::gui::panels::appearance::Slider {
            id: 0x32,
            name: String::new(),
            group: 0,
            value: 1.0,
            stored: 1.0,
            min: -10.0,
            max: 10.0,
            integral: false,
        }];
        assert!(paper_moves(&tree).is_empty(), "not moved: nothing to render again");
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "2.5".into());
        let first = paper_moves(&tree);
        assert_eq!(first, vec![(0x32, 2.5)]);
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "-3".into());
        let second = paper_moves(&tree);
        assert_ne!(first, second, "a new value is a new render");
        let mut pose = Pose::DEFAULT;
        pose.apply_moves(&second);
        assert_eq!(pose.pitch, -3.0);
    }

    /// GetPortraitTurnLeftRight (0x007FE920) returns the record's turn (+0x5C) as stored: no conversion, no wrap, no clamp,
    /// no sign change (0x007FE935).
    #[test]
    fn the_turn_left_right_slider_reads_the_turn_as_stored() {
        for turn in [23.5, 0.0, -90.0, 370.0, 65505.0] {
            let mut pose = Pose::DEFAULT;
            pose.rotation = turn;
            assert_eq!(pose.slider_value(0x33), Some(turn));
        }
    }

    /// The Turn Left / Right getter (0x007FE920) reads the +0x5C that its setter (0x007FF350) writes: a turn moved in reads
    /// back unchanged, and moving any other portrait slider leaves it as it was.
    #[test]
    fn the_turn_left_right_slider_reads_back_what_its_setter_wrote() {
        let mut pose = Pose::DEFAULT;
        pose.apply_moves(&[(0x33, 45.0)]);
        assert_eq!(pose.slider_value(0x33), Some(45.0));
        pose.apply_moves(&[
            (0x32, 9.0),
            (0x34, 1.0),
            (0x35, 2.0),
            (0x36, 4.0),
            (0x38, 5.0),
            (0x39, 6.0),
        ]);
        assert_eq!(pose.slider_value(0x33), Some(45.0));
        assert_eq!(pose.rotation, 45.0);
    }

    /// SetPortraitTurnLeftRight (0x007FF350) stores the value it is given as the record's turn (+0x5C) as it is (FLD at
    /// 0x007FF368, FSTP at 0x007FF370): no rounding, no wrap, no clamp, no scale, no sign change.
    #[test]
    fn the_turn_left_right_setter_stores_the_value_as_given() {
        for v in [-90.0, 0.0, 0.333, 359.5, 720.25, -1000.0, 65505.0] {
            let mut pose = Pose::DEFAULT;
            pose.apply_moves(&[(0x33, v)]);
            assert_eq!(pose.rotation, v);
        }
    }

    /// SetPortraitTurnLeftRight (0x007FF350) writes the turn and nothing else of the record (its one store, 0x007FF370).
    #[test]
    fn the_turn_left_right_setter_writes_only_the_turn() {
        let before = Pose::DEFAULT;
        let mut pose = Pose::DEFAULT;
        pose.apply_moves(&[(0x33, before.rotation + 30.0)]);
        assert_eq!(pose.rotation, before.rotation + 30.0);
        assert_eq!(
            (
                pose.pitch,
                pose.distance,
                pose.x,
                pose.z,
                pose.tint,
                pose.expression,
                pose.light
            ),
            (
                before.pitch,
                before.distance,
                before.x,
                before.z,
                before.tint,
                before.expression,
                before.light
            )
        );
    }

    /// SetPortraitTurnLeftRight (0x007FF350) ends in CCCreature::RenderPortrait (0x007FF37A): the paper creature's portrait
    /// is made again whenever the movie moves the slider. The moves the portrait is made again for are the paper moves; the
    /// slider moved shows in them with its new value, and moved again it shows the next one.
    #[test]
    fn moving_the_turn_left_right_slider_has_the_portrait_made_again() {
        let mut tree = Tree::default();
        tree.appearance.sliders = vec![crate::gui::panels::appearance::Slider {
            id: 0x33,
            name: String::new(),
            group: 0,
            value: 0.0,
            stored: 0.0,
            min: -180.0,
            max: 180.0,
            integral: false,
        }];
        assert!(paper_moves(&tree).is_empty(), "not moved: nothing to render again");
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "30".into());
        let first = paper_moves(&tree);
        assert_eq!(first, vec![(0x33, 30.0)]);
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "-45.5".into());
        let second = paper_moves(&tree);
        assert_ne!(first, second, "a new value is a new render");
        let mut pose = Pose::DEFAULT;
        pose.apply_moves(&second);
        assert_eq!(pose.rotation, -45.5);
    }

    /// GetPortraitCameraDistance (0x007FE940) returns the record's distance (+0x60) as stored: no clamp, no sign change, not
    /// PlaceCamera's scaled distance (0x007FE955).
    #[test]
    fn the_camera_distance_slider_reads_the_distance_as_stored() {
        for distance in [0.675, 0.0, -1.5, 30.0, 65505.0] {
            let mut pose = Pose::DEFAULT;
            pose.distance = distance;
            assert_eq!(pose.slider_value(0x34), Some(distance));
        }
    }

    /// The Camera Distance getter (0x007FE940) reads the +0x60 that its setter (0x007FF390) writes: a distance moved in
    /// reads back unchanged, and moving any other portrait slider leaves it as it was.
    #[test]
    fn the_camera_distance_slider_reads_back_what_its_setter_wrote() {
        let mut pose = Pose::DEFAULT;
        pose.apply_moves(&[(0x34, 1.25)]);
        assert_eq!(pose.slider_value(0x34), Some(1.25));
        pose.apply_moves(&[
            (0x32, 9.0),
            (0x33, 1.0),
            (0x35, 2.0),
            (0x36, 4.0),
            (0x38, 5.0),
            (0x39, 6.0),
        ]);
        assert_eq!(pose.slider_value(0x34), Some(1.25));
        assert_eq!(pose.distance, 1.25);
    }

    /// SetPortraitCameraDistance (0x007FF390) stores the value it is given as the record's distance (+0x60) as it is (FLD
    /// at 0x007FF3A8, FSTP at 0x007FF3B0): no rounding, no clamp, no scale, no sign change.
    #[test]
    fn the_camera_distance_setter_stores_the_value_as_given() {
        for v in [-0.5, 0.0, 0.333, 1.75, 40.0, 65505.0] {
            let mut pose = Pose::DEFAULT;
            pose.apply_moves(&[(0x34, v)]);
            assert_eq!(pose.distance, v);
        }
    }

    /// SetPortraitCameraDistance (0x007FF390) writes the distance and nothing else of the record (its one store,
    /// 0x007FF3B0).
    #[test]
    fn the_camera_distance_setter_writes_only_the_distance() {
        let before = Pose::DEFAULT;
        let mut pose = Pose::DEFAULT;
        pose.apply_moves(&[(0x34, before.distance + 2.0)]);
        assert_eq!(pose.distance, before.distance + 2.0);
        assert_eq!(
            (
                pose.pitch,
                pose.rotation,
                pose.x,
                pose.z,
                pose.tint,
                pose.expression,
                pose.light
            ),
            (
                before.pitch,
                before.rotation,
                before.x,
                before.z,
                before.tint,
                before.expression,
                before.light
            )
        );
    }

    /// SetPortraitCameraDistance (0x007FF390) ends in CCCreature::RenderPortrait (0x007FF3BA): the paper creature's portrait
    /// is made again whenever the movie moves the slider. The moves the portrait is made again for are the paper moves; the
    /// slider moved shows in them with its new value, and moved again it shows the next one.
    #[test]
    fn moving_the_camera_distance_slider_has_the_portrait_made_again() {
        let mut tree = Tree::default();
        tree.appearance.sliders = vec![crate::gui::panels::appearance::Slider {
            id: 0x34,
            name: String::new(),
            group: 0,
            value: 1.0,
            stored: 1.0,
            min: 0.0,
            max: 5.0,
            integral: false,
        }];
        assert!(paper_moves(&tree).is_empty(), "not moved: nothing to render again");
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "1.5".into());
        let first = paper_moves(&tree);
        assert_eq!(first, vec![(0x34, 1.5)]);
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "2.25".into());
        let second = paper_moves(&tree);
        assert_ne!(first, second, "a new value is a new render");
        let mut pose = Pose::DEFAULT;
        pose.apply_moves(&second);
        assert_eq!(pose.distance, 2.25);
    }

    /// The Move Left / Right getter (0x007FE960) reads the +0x64 that its setter (0x007FF3D0) writes: a value moved in reads
    /// back unchanged with its sign, and moving any other portrait slider leaves it as it was.
    #[test]
    fn the_move_left_right_slider_reads_back_what_its_setter_wrote() {
        let mut pose = Pose::DEFAULT;
        pose.apply_moves(&[(0x35, -0.03)]);
        assert_eq!(pose.slider_value(0x35), Some(-0.03));
        pose.apply_moves(&[
            (0x32, 9.0),
            (0x33, 1.0),
            (0x34, 2.0),
            (0x36, 4.0),
            (0x38, 5.0),
            (0x39, 6.0),
        ]);
        assert_eq!(pose.slider_value(0x35), Some(-0.03));
    }

    /// SetPortraitMoveLeftRight (0x007FF3D0) stores the value it is given as the record's left / right move (+0x64) as it is
    /// (FLD at 0x007FF3E8, FSTP at 0x007FF3F0): no rounding, no clamp, no scale, no sign change. The camera takes that move
    /// the other way (Render, 0x007F49C9), so `x` holds it negated.
    #[test]
    fn the_move_left_right_setter_stores_the_value_as_given() {
        for v in [-0.036, -0.001, 0.0, 0.0123, 0.036, 65505.0] {
            let mut pose = Pose::DEFAULT;
            pose.apply_moves(&[(0x35, v)]);
            assert_eq!(pose.slider_value(0x35), Some(v));
            assert_eq!(pose.x, -v);
        }
    }

    /// SetPortraitMoveLeftRight (0x007FF3D0) writes the left / right move and nothing else of the record (its one store,
    /// 0x007FF3F0).
    #[test]
    fn the_move_left_right_setter_writes_only_the_left_right_move() {
        let before = Pose::DEFAULT;
        let mut pose = Pose::DEFAULT;
        pose.apply_moves(&[(0x35, -before.x + 0.02)]);
        assert_eq!(pose.slider_value(0x35), Some(-before.x + 0.02));
        assert_eq!(
            (
                pose.pitch,
                pose.rotation,
                pose.distance,
                pose.z,
                pose.tint,
                pose.expression,
                pose.light
            ),
            (
                before.pitch,
                before.rotation,
                before.distance,
                before.z,
                before.tint,
                before.expression,
                before.light
            )
        );
    }

    /// SetPortraitMoveLeftRight (0x007FF3D0) ends in CCCreature::RenderPortrait (0x007FF3FA): the paper creature's portrait
    /// is made again whenever the movie moves the slider. The moves the portrait is made again for are the paper moves; the
    /// slider moved shows in them with its new value, and moved again it shows the next one.
    #[test]
    fn moving_the_move_left_right_slider_has_the_portrait_made_again() {
        let mut tree = Tree::default();
        tree.appearance.sliders = vec![crate::gui::panels::appearance::Slider {
            id: 0x35,
            name: String::new(),
            group: 0,
            value: 0.0,
            stored: 0.0,
            min: -0.036,
            max: 0.036,
            integral: false,
        }];
        assert!(paper_moves(&tree).is_empty(), "not moved: nothing to render again");
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "0.01".into());
        let first = paper_moves(&tree);
        assert_eq!(first, vec![(0x35, 0.01)]);
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "-0.02".into());
        let second = paper_moves(&tree);
        assert_ne!(first, second, "a new value is a new render");
        assert_eq!(second, vec![(0x35, -0.02)]);
        let mut pose = Pose::DEFAULT;
        pose.apply_moves(&second);
        assert_eq!(pose.slider_value(0x35), Some(-0.02));
    }

    /// The Move Up / Down getter (0x007FE980) reads the +0x68 that its setter writes: a value moved in reads back
    /// unchanged with its sign, and moving any other portrait slider leaves it as it was.
    #[test]
    fn the_move_up_down_slider_reads_back_what_its_setter_wrote() {
        let mut pose = Pose::DEFAULT;
        pose.apply_moves(&[(0x36, -0.04)]);
        assert_eq!(pose.slider_value(0x36), Some(-0.04));
        pose.apply_moves(&[
            (0x32, 9.0),
            (0x33, 1.0),
            (0x34, 2.0),
            (0x35, 3.0),
            (0x38, 5.0),
            (0x39, 6.0),
        ]);
        assert_eq!(pose.slider_value(0x36), Some(-0.04));
    }

    /// SetPortraitMoveUpDown (0x007FF410) stores the value it is given as the record's up / down move (+0x68) as it is (FLD
    /// at 0x007FF428, FSTP at 0x007FF430): no rounding, no clamp, no scale, and unlike left / right no sign change, so the
    /// camera's `z` holds it as given.
    #[test]
    fn the_move_up_down_setter_stores_the_value_as_given() {
        for v in [-0.038, -0.001, 0.0, 0.0123, 0.038, 65505.0] {
            let mut pose = Pose::DEFAULT;
            pose.apply_moves(&[(0x36, v)]);
            assert_eq!(pose.z, v);
            assert_eq!(pose.slider_value(0x36), Some(v));
        }
    }

    /// SetPortraitMoveUpDown (0x007FF410) writes the up / down move and nothing else of the record (its one store,
    /// 0x007FF430).
    #[test]
    fn the_move_up_down_setter_writes_only_the_up_down_move() {
        let before = Pose::DEFAULT;
        let mut pose = Pose::DEFAULT;
        pose.apply_moves(&[(0x36, before.z + 0.02)]);
        assert_eq!(pose.z, before.z + 0.02);
        assert_eq!(
            (
                pose.pitch,
                pose.rotation,
                pose.distance,
                pose.x,
                pose.tint,
                pose.expression,
                pose.light
            ),
            (
                before.pitch,
                before.rotation,
                before.distance,
                before.x,
                before.tint,
                before.expression,
                before.light
            )
        );
    }

    /// SetPortraitMoveUpDown (0x007FF410) ends in CCCreature::RenderPortrait (0x007FF43A): the paper creature's portrait is
    /// made again whenever the movie moves the slider. The moves the portrait is made again for are the paper moves; the
    /// slider moved shows in them with its new value, and moved again it shows the next one.
    #[test]
    fn moving_the_move_up_down_slider_has_the_portrait_made_again() {
        let mut tree = Tree::default();
        tree.appearance.sliders = vec![crate::gui::panels::appearance::Slider {
            id: 0x36,
            name: String::new(),
            group: 0,
            value: 0.0,
            stored: 0.0,
            min: -0.038,
            max: 0.038,
            integral: false,
        }];
        assert!(paper_moves(&tree).is_empty(), "not moved: nothing to render again");
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "0.01".into());
        let first = paper_moves(&tree);
        assert_eq!(first, vec![(0x36, 0.01)]);
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "-0.02".into());
        let second = paper_moves(&tree);
        assert_ne!(first, second, "a new value is a new render");
        assert_eq!(second, vec![(0x36, -0.02)]);
        let mut pose = Pose::DEFAULT;
        pose.apply_moves(&second);
        assert_eq!(pose.z, -0.02);
    }

    /// GetPortraitExpression (0x007FE9C0) returns the record's expression (+0x7C) as stored (0x007FE9D5): no rounding, no
    /// clamp, no scale, no sign change.
    #[test]
    fn the_expression_slider_reads_the_record_as_stored() {
        for e in [2.75, 0.0, -1.5, 65505.0] {
            let mut pose = Pose::DEFAULT;
            pose.expression = e;
            assert_eq!(pose.slider_value(0x39), Some(e));
        }
    }

    /// The Expression getter (0x007FE9C0) reads the +0x7C that its setter writes: a value moved in reads back unchanged, and
    /// moving any other portrait slider leaves it as it was.
    #[test]
    fn the_expression_slider_reads_back_what_its_setter_wrote() {
        let mut pose = Pose::DEFAULT;
        pose.apply_moves(&[(0x39, 3.25)]);
        assert_eq!(pose.slider_value(0x39), Some(3.25));
        pose.apply_moves(&[
            (0x32, 9.0),
            (0x33, 1.0),
            (0x34, 2.0),
            (0x35, 3.0),
            (0x36, 4.0),
            (0x38, 5.0),
        ]);
        assert_eq!(pose.slider_value(0x39), Some(3.25));
    }

    /// SetPortraitExpression (0x007FF4E0) stores the value it is given as the record's expression (+0x7C) as it is (FLD at
    /// 0x007FF4F8, FSTP at 0x007FF500): no rounding, no clamp, no scale, no sign change.
    #[test]
    fn the_expression_setter_stores_the_value_as_given() {
        for v in [-0.5, 0.0, 0.0333, 0.133_333, 2.75, 65505.0] {
            let mut pose = Pose::DEFAULT;
            pose.apply_moves(&[(0x39, v)]);
            assert_eq!(pose.expression, v);
            assert_eq!(pose.slider_value(0x39), Some(v));
        }
    }

    /// SetPortraitExpression (0x007FF4E0) writes the expression and nothing else of the record (its one store, 0x007FF500).
    #[test]
    fn the_expression_setter_writes_only_the_expression() {
        let before = Pose::DEFAULT;
        let mut pose = Pose::DEFAULT;
        pose.apply_moves(&[(0x39, before.expression + 0.1)]);
        assert_eq!(pose.expression, before.expression + 0.1);
        assert_eq!(
            (
                pose.pitch,
                pose.rotation,
                pose.distance,
                pose.x,
                pose.z,
                pose.tint,
                pose.light
            ),
            (
                before.pitch,
                before.rotation,
                before.distance,
                before.x,
                before.z,
                before.tint,
                before.light
            )
        );
    }

    /// SetPortraitExpression (0x007FF4E0) ends in CCCreature::RenderPortrait (0x007FF50A): the paper creature's portrait is
    /// made again whenever the movie moves the slider. The moves the portrait is made again for are the paper moves; the
    /// slider moved shows in them with its new value, and moved again it shows the next one.
    #[test]
    fn moving_the_expression_slider_has_the_portrait_made_again() {
        let mut tree = Tree::default();
        tree.appearance.sliders = vec![crate::gui::panels::appearance::Slider {
            id: 0x39,
            name: String::new(),
            group: 0,
            value: 0.0,
            stored: 0.0,
            min: 0.0,
            max: 0.133_333,
            integral: false,
        }];
        assert!(paper_moves(&tree).is_empty(), "not moved: nothing to render again");
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "0.05".into());
        let first = paper_moves(&tree);
        assert_eq!(first, vec![(0x39, 0.05)]);
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "0.1".into());
        let second = paper_moves(&tree);
        assert_ne!(first, second, "a new value is a new render");
        assert_eq!(second, vec![(0x39, 0.1)]);
        let mut pose = Pose::DEFAULT;
        pose.apply_moves(&second);
        assert_eq!(pose.expression, 0.1);
    }

    /// A slider of the appearance page with the id given, standing at `value`.
    fn slider(id: u8, value: f32) -> crate::gui::panels::appearance::Slider {
        crate::gui::panels::appearance::Slider {
            id,
            name: String::new(),
            group: 8,
            value,
            stored: value,
            min: 1.0,
            max: 20.0,
            integral: true,
        }
    }

    /// SetPortraitBackground (0x007FF450) stores the value it is given as the paper creature's backdrop (record +0x6C; FLD
    /// at 0x007FF465, the attribute's Set at 0x007FF477), which the Background slider's getter (0x007FE9A0) reads back.
    #[test]
    fn the_background_setter_stores_the_value_as_given() {
        for v in [1.0, 2.0, 7.0, 20.0] {
            let mut pose = Pose::DEFAULT;
            pose.apply_moves(&[(BACKGROUND_SLIDER, v)]);
            assert_eq!(pose.tint as f32, v);
            assert_eq!(pose.slider_value(BACKGROUND_SLIDER), Some(v));
        }
    }

    /// SetPortraitBackground (0x007FF450) writes the backdrop and nothing else of the paper creature's record (its one
    /// store on it, 0x007FF477).
    #[test]
    fn the_background_setter_writes_only_the_backdrop() {
        let before = Pose::DEFAULT;
        let mut pose = Pose::DEFAULT;
        pose.apply_moves(&[(BACKGROUND_SLIDER, 9.0)]);
        assert_eq!(pose.tint, 9);
        assert_eq!(
            (
                pose.pitch,
                pose.rotation,
                pose.distance,
                pose.x,
                pose.z,
                pose.expression,
                pose.light
            ),
            (
                before.pitch,
                before.rotation,
                before.distance,
                before.x,
                before.z,
                before.expression,
                before.light
            )
        );
    }

    /// SetPortraitBackground (0x007FF450) calls no CCCreature::RenderPortrait (0x0069ED50), unlike the six other portrait
    /// setters: the Background slider moved alone asks for no new picture, and moved with another only that other does.
    #[test]
    fn moving_the_background_slider_alone_does_not_render_the_portrait_again() {
        let mut tree = Tree::default();
        tree.appearance.sliders = vec![slider(BACKGROUND_SLIDER, 1.0), slider(0x39, 0.0)];
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "5".into());
        assert_eq!(
            paper_moves(&tree),
            vec![(BACKGROUND_SLIDER, 5.0)],
            "the backdrop is still a paper move"
        );
        assert!(rendering_moves(paper_moves(&tree)).is_empty());
        let before = rendering_moves(paper_moves(&tree));
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "6".into());
        assert_eq!(
            rendering_moves(paper_moves(&tree)),
            before,
            "another backdrop: still no render"
        );
        tree.written
            .insert("GUICharGen.AppearanceSliders.1.Value".into(), "0.1".into());
        assert_eq!(rendering_moves(paper_moves(&tree)), vec![(0x39, 0.1)]);
    }

    /// The paperdoll and the hero are framed by their own record (0x007F4954, 0x007F496E); every other creature by its row.
    #[test]
    fn the_paperdoll_and_the_hero_are_framed_by_their_record() {
        assert!(framed_by_record("paperdoll"));
        assert!(framed_by_record("player"));
        assert!(!framed_by_record("gen00fl_alistair"));
        assert!(!framed_by_record(""));
    }

    /// RefreshClone (0x007F4440) poses the clone where its appearance type (+0x58) is its original one (+0x5A, 0x007F45F0)
    /// and it is a humanoid (0x007F45FF): a creature in its own shape and humanoid is given the expression clip.
    #[test]
    fn refresh_clone_poses_a_humanoid_in_its_own_shape() {
        assert_eq!(clip_of(1, 1, true, 1), Some(EXPRESSION_CLIP_MALE));
        assert_eq!(clip_of(15, 15, true, GENDER_FEMALE), Some(EXPRESSION_CLIP_FEMALE));
    }

    /// RefreshClone (0x007F4440): a creature whose type is not its original one (a shapechanged mage) is given no clip
    /// (`JNZ 0x007F469D` at 0x007F45F3), even a humanoid one, either way round.
    #[test]
    fn refresh_clone_does_not_pose_a_changed_shape() {
        assert_eq!(clip_of(2, 1, true, 1), None);
        assert_eq!(clip_of(1, 2, true, GENDER_FEMALE), None);
    }

    /// RefreshClone (0x007F4440): a creature that is no humanoid is given no clip (`JZ 0x007F469D` at 0x007F4606), even
    /// in its own shape.
    #[test]
    fn refresh_clone_does_not_pose_a_creature_that_is_no_humanoid() {
        assert_eq!(clip_of(3, 3, false, 1), None);
        assert_eq!(clip_of(3, 3, false, GENDER_FEMALE), None);
    }

    /// RefreshClone (0x007F4440): the clip is 0x2A6 for gender 2 and 0x2A5 for any other (0x007F4612-0x007F4623), the
    /// gender read of the creature.
    #[test]
    fn refresh_clone_takes_the_female_clip_for_gender_2_alone() {
        assert_eq!(EXPRESSION_CLIP_FEMALE, 0x2A6);
        assert_eq!(EXPRESSION_CLIP_MALE, 0x2A5);
        assert_eq!(clip_of(1, 1, true, GENDER_FEMALE), Some(EXPRESSION_CLIP_FEMALE));
        for gender in [0, 1, 3] {
            assert_eq!(
                clip_of(1, 1, true, gender),
                Some(EXPRESSION_CLIP_MALE),
                "gender {gender}"
            );
        }
    }

    /// `refresh_clone` of a creature that wears nothing: the clip it is held in.
    fn clip_of(appearance: i32, original: i32, humanoid: bool, gender: i32) -> Option<i32> {
        refresh_clone(Vec::<i32>::new(), |slot| *slot, appearance, original, humanoid, gender).clip
    }

    /// `refresh_clone` of a humanoid in its own shape wearing an item in each of `slots`: the slots it still wears.
    fn wears_of(slots: &[i32]) -> Vec<i32> {
        refresh_clone(slots.to_vec(), |slot| *slot, 1, 1, true, 1).wears
    }

    /// RefreshClone (0x007F4440) empties appearance slots 5, 3 and 4 of the copy (0x007F44B2-0x007F4514): the inventory's
    /// main hand (0), off hand (1), ranged ammunition (2) and head (5) are the items drawn there
    /// (`CAppearance::SlotOfInventorySlot` 0x007480D0), so the clone wears none of them.
    #[test]
    fn refresh_clone_takes_off_the_weapons_and_the_helmet() {
        assert_eq!(CLONE_BARE_SLOTS, [5, 3, 4]);
        assert_eq!(wears_of(&[0, 1, 2, 5]), Vec::<i32>::new());
        for slot in [0, 1, 2, 5] {
            assert_eq!(wears_of(&[slot]), Vec::<i32>::new(), "inventory slot {slot}");
        }
    }

    /// RefreshClone (0x007F4440) empties slots 5, 3 and 4 alone: the chest (4), the boots (6), the gloves (7) and the
    /// cloak (8) stay on the clone in the order given, and so does an item of an inventory slot drawn in no appearance
    /// slot (3, 9), which the three writes do not touch.
    #[test]
    fn refresh_clone_keeps_every_other_item_in_its_order() {
        assert_eq!(wears_of(&[8, 0, 4, 5, 7, 1, 6, 2]), [8, 4, 7, 6]);
        assert_eq!(wears_of(&[3, 5, 9]), [3, 9]);
    }

    /// RefreshClone (0x007F4440): the slots are emptied (0x007F44B2-0x007F4514) whatever the pose test at 0x007F45F0 then
    /// finds. A creature that wears nothing gives a clone that wears nothing and its clip all the same; a changed shape
    /// and a creature that is no humanoid lose their weapons and helmet as any other.
    #[test]
    fn refresh_clone_dresses_and_poses_apart() {
        let bare = refresh_clone(Vec::<i32>::new(), |slot| *slot, 1, 1, true, GENDER_FEMALE);
        assert_eq!(bare.wears, Vec::<i32>::new());
        assert_eq!(bare.clip, Some(EXPRESSION_CLIP_FEMALE));
        let changed = refresh_clone(vec![0, 4, 5], |slot| *slot, 2, 1, true, 1);
        assert_eq!(changed.wears, [4]);
        assert_eq!(changed.clip, None);
        let beast = refresh_clone(vec![0, 4, 5], |slot| *slot, 3, 3, false, 1);
        assert_eq!(beast.wears, [4]);
        assert_eq!(beast.clip, None);
    }
}
