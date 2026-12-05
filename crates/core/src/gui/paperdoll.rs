//! The paperdoll in its game-camera mode (`GUIPaperdoll` with +0x140 = 1: character creation's stage, where it drives the
//! game's camera over a real area rather than a scene of its own): the camera's two presets and its blend between them, the
//! drag's pitch, the figure's turn by the buttons and the drag, and its idle twitch. The app's ui/stage.rs keeps the figure,
//! the area, the bones and the systems.
//!
//! - The camera has two presets (`UpdateCamera` 0x007B38A0): 0, the whole body, and 1, the head
//!   (`Paperdoll.SetCameraPreset`). The first call puts it at its target; a later one begins the paperdoll's own blend, not
//!   the rig's eased one: `Update` (0x007B4BB0) moves the current place to the target each frame by `Vector3::Lerp` and
//!   `Quaternion::Slerp` at the fraction elapsed over the blend's seconds, from the current place, not the start, so the
//!   camera speeds up, and past those seconds it is the target. In the head preset the drag's second number pitches the
//!   camera about the head (0x007B2430).
//! - The figure's first turn is `Quaternion::FromYawPitchRoll` of its waypoint's orientation vector taken as degrees
//!   (Setup 0x007BB890, at 0x007BB9D6), so a waypoint turned 30 degrees, facing (-0.5, 0.866, 0), leaves the figure turned
//!   half a degree: it faces the camera. The buttons and the drag turn it from there, each by a quaternion multiplied on.

use super::full_screen::Screen;
use super::portrait::fit_distance;
use super::tree::Tree;
use crate::ai::ai_slice::SECONDS_PER_MS;
use crate::app::screenshot::{ImageFormat, Request};
use crate::camera::camera_rig::CameraRig;
use crate::gui::panels::saves::create_character_folder;
use crate::math::angle::degrees_to_radians;
use crate::math::{Quat, Vec3};
use std::path::Path;

/// The camera's vertical view in character creation, degrees (`s_fovChargen` 0x00C0FD7C, taken in game mode 0xB).
pub const FOV: f32 = 45.0;
/// The camera's pitch at each `UpdateCamera`, degrees (`s_pitchDegrees` 0x00C0FD80, stored to +0x164).
pub const PITCH: f32 = -10.0;
/// The camera's yaw, degrees (`s_yawDegrees` 0x00C0FD84).
const YAW: f32 = 180.0;
/// The subject's height in character creation, metres (the float at 0x00B219E0, `FLD` at 0x007B3AD0).
const SUBJECT_HEIGHT: f32 = 1.9;
/// How far the camera stands along its own x axis from the figure's middle in the whole-body preset, taken off the place
/// (`s_bodyShiftScale` 0x00C0FD68, mode 1 only): the camera 0.7 m to its right, the figure left of the middle.
const BODY_SHIFT: f32 = -0.7;
/// The head preset's distance from the head, metres (`s_headDistance` 0x00C0FD6C).
const HEAD_DISTANCE: f32 = 0.65;
/// The head preset's shift along the camera's x axis, taken off the place (`s_headSideOffset` 0x00C0FD70, mode 1 only).
const HEAD_SIDE_OFFSET: f32 = -0.19;
/// The head preset's height over the head's (`s_headHeightOffset` 0x00C0FD74).
const HEAD_HEIGHT_OFFSET: f32 = -0.05;
/// What the whole-body preset adds to the camera's height (`s_cameraHeightOffset` 0x00C38AF0: zeroed data that only
/// 0x007B3EDB reads).
const CAMERA_HEIGHT_OFFSET: f32 = 0.0;
/// A switch of preset blends over these seconds (the double at 0x00AF0C88, added to `s_cameraBlendExtraSeconds`
/// 0x00C38AEC, zeroed data nothing writes; `FADD` at 0x007B4CE5).
const BLEND_SECONDS: f32 = 4.0;
/// The blend does nothing once the current place is within this squared distance of the target (the float at 0x00B217F0,
/// `FCOMP` at 0x007B4CB4).
const ARRIVED_SQUARED: f32 = 1e-6;
/// The camera's pitch limits in the drag, degrees (the doubles at 0x00AFEE58 and 0x00AE7D48, 0x007B2523 and 0x007B2542).
const PITCH_MIN: f32 = -60.0;
const PITCH_MAX: f32 = 10.0;
/// The head's preset (`Paperdoll.CameraMode`, the attribute at +0x144).
const HEAD_PRESET: u8 = 1;
/// The turn buttons' speed, degrees a second (the paperdoll's +0x11C, which the buttons' handlers read): the float at
/// 0x00AE7528, stored by the constructor 0x007BFE10 at 0x007BFF7D and written nowhere else.
const TURN_SPEED: f32 = 25.0;
/// The figure's turn as the paperdoll is made, degrees about the vertical: the float at 0x00ADEBCC, the yaw the
/// constructor 0x007BFE10 hands `FromYawPitchRoll` for +0x120 (0x007BFF96). The book's paperdolls keep it until a
/// button or a drag turns them; creation's `Setup` replaces it with its waypoint's.
pub const CONSTRUCTED_YAW: f32 = 30.0;
/// The first of the idle twitch's animations, the id the figure is asked to play (0x007B4BB0: `rand() % 5 + 0x280`, the
/// `ADD EDI, 0x280` at 0x007B4C00).
const TWITCH_FIRST_ANIMATION: i32 = 0x280;
/// How many animations the twitch is drawn from (`MOV ECX, 0x5` at 0x007B4BF2).
const TWITCH_ANIMATIONS: u32 = 5;
/// The wait to the next twitch: a whole number of seconds below this (0x007B4BB0: `rand() % 0x28`), and
/// [`TWITCH_WAIT_LEAST`] more.
const TWITCH_WAIT_SPAN: u32 = 0x28;
/// The least wait between twitches, seconds (the double at 0x00AE7D48, `FADD` at 0x007B4C57 in `Update` and at
/// 0x007C009B in the constructor).
const TWITCH_WAIT_LEAST: f32 = 10.0;

/// The front end with character creation up ([`Tree::front_end`]).
const FRONT_END_CREATION: u8 = 1;
/// The front end in the game, where the book's screens show ([`Tree::front_end`]).
const FRONT_END_GAME: u8 = 2;

/// Whether `GUIPaperdoll::Update` (0x007B4BB0) runs this frame: only a screen that is shown and has a paperdoll calls it.
/// Creation's does (`GUICharGen::UpdatePaperdoll` 0x007343C0, from `GameModeCharGen::Update` 0x007193C0 and, for scene 1,
/// `GameModeGUI::Update` at 0x00718033), and the book's two with a paperdoll do, the inventory (scene 8, 0x0071800C) and
/// the character record (scene 0, 0x0071805A), both through 0x0073BF60, each only while its scene's shown byte (+0xBC)
/// is set and its paperdoll is made. With no such screen up there is no paperdoll: no wait runs down and `rand` is not
/// drawn.
///
/// What `Update` does beside the twitch ([`Paperdoll::twitch`]) and the camera's blend ([`PaperdollCamera::update`]):
/// - The twitch played (slot +0xB0 at 0x007B4C35) and the creature's animation events dispatched (0x0069A600 at
///   0x007B4C82) are the app's: creation's figure is a creature of the world, which plays the row (ui/stage.rs) and whose
///   events the world's own pass dispatches. The book's figure is a still copy of the member's (ui/paperdoll.rs,
///   `copy_of`), with no animation of its own: its wait runs down and its draws are taken, as with no creature
///   (0x007B4C0D), but no twitch is played on it. Left: it needs an animated paper creature in the book's scene.
/// - In mode 1 the module's area is updated (`CCArea::Update` 0x0068AF30 at 0x007B4E20): the stage is the world's
///   current area, updated by the world's frame. The effects' and the levels of detail's updates (0x0079EE20,
///   0x00619060) are the app's frame too.
/// - The queue of paperdoll commands (+0x2DC, the front one run each frame by its slot +4 and removed once its byte +4
///   is clear, 0x007B4E4B on) is not kept: the app builds the figure again from the hero's look whenever it changes
///   ([`crate::game_modes::chargen::gui_paperdoll::command_apply_morph_execute`]), which comes to the queue's end state.
pub fn update_runs(tree: &Tree) -> bool {
    match tree.front_end {
        FRONT_END_CREATION => true,
        FRONT_END_GAME => matches!(tree.full_screens.base(), Screen::Inventory | Screen::CharacterRecord),
        _ => false,
    }
}

/// The degrees a turn button turns the figure in a frame of `frame_ms` milliseconds (the graphics' +0x48, a double the
/// handler stores as a float, 0x007B231C): `HandleMessage_RotatePaperdollLeftMessage` (0x007B2310) multiplies it by the
/// speed [`TURN_SPEED`] (+0x11C, `FMUL float` at 0x007B2327) and by the double 0.001 at 0x00AE7118 ([`SECONDS_PER_MS`],
/// `FMUL double` at 0x007B233A) on the x87 stack, rounded to a float once (`FSTP float` at 0x007B2340). `Right`
/// (0x007B23A0) negates the time first (`FCHS` at 0x007B23B7): its turn is this of the negated time.
pub fn button_turn(frame_ms: f32) -> f32 {
    (f64::from(frame_ms) * f64::from(TURN_SPEED) * SECONDS_PER_MS) as f32
}

/// The wait to a twitch from a draw of the C runtime's `rand`: the draw modulo [`TWITCH_WAIT_SPAN`], whole seconds, and
/// [`TWITCH_WAIT_LEAST`] more (the constructor 0x007BFE10 at 0x007C0082..0x007C009B, `Update` 0x007B4BB0 at 0x007B4C57).
fn twitch_wait(draw: u32) -> f32 {
    (draw % TWITCH_WAIT_SPAN) as f32 + TWITCH_WAIT_LEAST
}

/// The paperdoll's first turn from its waypoint's (Setup 0x007BB890, at 0x007BB9D6): `Quaternion::FromYawPitchRoll`
/// (0x004EE200) of the waypoint's orientation vector (+0x130, +0x134, +0x138: its facing, the y axis of its turn), taken
/// as yaw, pitch and roll in degrees.
pub fn first_turn(waypoint: Vec3) -> Quat {
    Quat::from_yaw_pitch_roll(waypoint.x, waypoint.y, waypoint.z)
}

/// The appearance slots whose weapons `SetModelParts3And4Flag` (0x007B2D80) walks: from 3 (`MOV ESI,0x3` at 0x007B2DA7)
/// while below 5 (`CMP ESI,0x5` at 0x007B2DD9); `AnimBaseWield::GetWeapon` (0x00A66B40) gives none outside them.
pub const HIDDEN_SLOTS: std::ops::Range<i32> = 3..5;

/// `GUIPaperdoll::SetModelParts3And4Flag(false)` (0x007B2D80): the weapons wielded, given as their appearance slots,
/// that are hidden (the weapon model's slot +0xA0 called with 1 at 0x007B2DD4): those in slots 3 and 4, each on its own;
/// a slot with no weapon is passed over (0x007B2DBC) and the walk goes on. Its callers all pass false (`UpdateCamera`
/// pushes 0 at 0x007B3A66, `CommandApplyMorph::Execute` at 0x007C14B5): the weapons are shown again only by the figure
/// made anew.
pub fn set_model_parts_3_and_4_flag(slots: impl IntoIterator<Item = i32>) -> Vec<usize> {
    slots
        .into_iter()
        .enumerate()
        .filter(|(_, slot)| HIDDEN_SLOTS.contains(slot))
        .map(|(i, _)| i)
        .collect()
}

/// What `UpdateCamera` (0x007B38A0) works out for a preset: the place and the orientation the camera is going to
/// (+0x180, +0x1B0), and the point it turns about in the drag (+0x190: the head's place in preset 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub place: Vec3,
    pub orientation: Quat,
    pub pivot: Vec3,
}

/// The targets of a preset in mode 1 and character creation (`UpdateCamera` 0x007B38A0), from the paperdoll's place
/// (+0x130). The orientation is `FromYawPitchRoll` of the yaw and the pitch, which each call has just set back.
///
/// Preset 0: the pivot is the place raised by half the subject's height; the camera stands there, drawn back along the
/// orientation's y by the distance that fits the height ([`fit_distance`]) and shifted along its x.
///
/// Any other preset: the pivot is the head's place (`CCCreature::HeadTransform`); the camera has the paperdoll's own x and
/// y, not the head's, and the head's height with its offset, drawn back by the head's distance and shifted along x. With
/// no creature (`head` none) the exe leaves at once (the jump at the head of that branch): no target.
pub fn target_of(position: Vec3, preset: u8, head: Option<Vec3>) -> Option<Target> {
    if preset == 0 {
        return Some(body_target(position, BODY_SHIFT));
    }
    let pivot = head?;
    Some(drawn_back(
        position,
        pivot,
        pivot.z + HEAD_HEIGHT_OFFSET,
        HEAD_DISTANCE,
        HEAD_SIDE_OFFSET,
    ))
}

/// Preset 0's target in character creation (`UpdateCamera` 0x007B38A0), the camera shifted along its x by `side`:
/// `s_bodyShiftScale` ([`BODY_SHIFT`]) in the paperdoll's mode 1 and zero in any other (+0x140 against 1), where the
/// figure is in the middle of the view.
fn body_target(position: Vec3, side: f32) -> Target {
    let half = SUBJECT_HEIGHT * 0.5;
    let pivot = Vec3::new(position.x, position.y, half + position.z);
    let height = CAMERA_HEIGHT_OFFSET + half + position.z;
    drawn_back(position, pivot, height, fit_distance(half, FOV), side)
}

/// The camera at the paperdoll's x and y and at `height`, drawn back along the orientation's y by `back` and shifted
/// along its x by `side`, turning about `pivot`.
fn drawn_back(position: Vec3, pivot: Vec3, height: f32, back: f32, side: f32) -> Target {
    let orientation = Quat::from_yaw_pitch_roll(YAW, PITCH, 0.0);
    // `RotateVector` of (0, back, 0) taken off the place (0x004CB6D0), then `GetXAxis` times the shift (0x004CBCE0).
    let place = Vec3::new(position.x, position.y, height)
        - orientation.rotate(Vec3::new(0.0, back, 0.0))
        - orientation.x_axis() * side;
    Target {
        place,
        orientation,
        pivot,
    }
}

/// The paperdoll's camera: the rig (`CameraRig`) given the place and orientation the paperdoll computes, and the
/// paperdoll's own blend of them (GUIPaperdoll's fields +0x170/+0x1A0 current, +0x180/+0x1B0 target, +0x1C0 blending,
/// +0x1C8 seconds, +0x164 pitch).
#[derive(Clone, Debug, Default)]
pub struct PaperdollCamera {
    pub rig: CameraRig,
    /// The current place and orientation (what the paperdoll hands to the rig), once the first `UpdateCamera` has run.
    current: Option<(Vec3, Quat)>,
    target: Option<Target>,
    /// The seconds of the blend under way (None: not blending).
    blending: Option<f32>,
    /// The camera's pitch (degrees), [`PITCH`] at each `UpdateCamera`.
    pub pitch: f32,
}

impl PaperdollCamera {
    /// The rig is given a place and an orientation at once, as the paperdoll does (`SetPosition`, `SetOrientation` with 0
    /// seconds).
    fn put(&mut self, place: Vec3, orientation: Quat) {
        self.rig.set_position([place.x, place.y, place.z, 0.0], 0.0, 0);
        self.rig.set_orientation(orientation, 0.0, true);
    }

    /// The place the rig holds, and the direction it looks along (its orientation's y axis).
    pub fn view(&self) -> (Vec3, Vec3) {
        let p = self.rig.place;
        (Vec3::new(p[0], p[1], p[2]), self.rig.orientation.y_axis())
    }

    /// Whether a blend to a new preset is under way.
    pub fn blending(&self) -> bool {
        self.blending.is_some()
    }

    /// `UpdateCamera`'s end in the paperdoll's mode 1 (0x007B38A0): the field of view at once; the first call puts the
    /// camera at its target, a later one begins the blend to it (the current place stays); the pitch is back at [`PITCH`].
    pub fn set_camera_target(&mut self, target: Target) {
        self.pitch = PITCH;
        self.rig.set_fov(FOV, 0.0, 0);
        self.target = Some(target);
        if self.current.is_none() {
            self.current = Some((target.place, target.orientation));
            self.blending = None;
            self.put(target.place, target.orientation);
        } else {
            self.blending = Some(0.0);
        }
    }

    /// The first call's state again, as the creation screen opens.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// The blend's step (`Update`, 0x007B4BB0): nothing while the current place is within [`ARRIVED_SQUARED`] of the
    /// target; else the seconds gain `dt`, and up to [`BLEND_SECONDS`] the current place and orientation go to the
    /// fraction elapsed over those seconds of the way to the target from where they are (`Vector3::Lerp` 0x005B0DB0,
    /// `Quaternion::Slerp` 0x004CBC10); past it they are the target and the blend ends.
    pub fn update(&mut self, dt: f32) {
        let (Some(target), Some(elapsed), Some((place, orientation))) = (self.target, self.blending, self.current)
        else {
            return;
        };
        if target.place.distance_squared(place) < ARRIVED_SQUARED {
            return;
        }
        let elapsed = elapsed + dt;
        let next = if elapsed <= BLEND_SECONDS {
            let fraction = elapsed / BLEND_SECONDS;
            self.blending = Some(elapsed);
            (
                place.lerp(target.place, fraction),
                orientation.slerp(target.orientation, fraction),
            )
        } else {
            self.blending = None;
            (target.place, target.orientation)
        };
        self.current = Some(next);
        self.put(next.0, next.1);
    }

    /// The drag's pitch (`HandleMessage_RotatePaperdollCameraMessage`, 0x007B2430): a blend under way ends and the rig is
    /// given the target; in the head preset (and only there) the pitch changes by `delta` degrees held between
    /// [`PITCH_MIN`] and [`PITCH_MAX`], made radians by the double at 0x00AF14C0 (`FMUL` at 0x007B2584), and the current
    /// orientation turns by it about its own x axis normalized (`FromAxisAngle` 0x004CBC40), the current place about the
    /// pivot, and the rig is given those.
    pub fn rotate(&mut self, preset: u8, delta: f32) {
        if self.blending.take().is_some()
            && let Some(target) = self.target
        {
            self.put(target.place, target.orientation);
        }
        let (Some((place, orientation)), Some(target), HEAD_PRESET) = (self.current, self.target, preset) else {
            return;
        };
        let delta = delta.clamp(PITCH_MIN - self.pitch, PITCH_MAX - self.pitch);
        self.pitch += delta;
        let turn = Quat::from_axis_angle(orientation.x_axis().normalized(), degrees_to_radians(delta));
        let next = (target.pivot + turn.rotate(place - target.pivot), turn * orientation);
        self.current = Some(next);
        self.put(next.0, next.1);
    }
}

/// The paperdoll's own state in mode 1: its camera preset and camera, its figure's place and turn, its twitch's wait.
#[derive(Clone, Debug)]
pub struct Paperdoll {
    /// 0 the whole body, 1 the head (`Paperdoll.CameraMode`, +0x144).
    pub preset: u8,
    /// The camera over the stage.
    pub camera: PaperdollCamera,
    /// `UpdateCamera` is due: a `Paperdoll.SetCameraPreset` came, or the screen has just opened.
    pub recamera: bool,
    /// A `Paperdoll.UpdatePortrait` came (0x007BC6C0) and the portrait has not been rendered again yet.
    pub reportrait: bool,
    /// The figure's turn (+0x120): the constructor's ([`CONSTRUCTED_YAW`]) or, in creation, its waypoint's
    /// ([`first_turn`]), then the buttons' and the drag's multiplied on.
    pub orientation: Quat,
    /// The figure's place (+0x130): the origin, or in creation its waypoint's.
    pub position: Vec3,
    /// The seconds to the next twitch (+0x1CC).
    pub twitch_in: f32,
    /// The screenshot paperdoll (+0x30C): none as the paperdoll is made (0x007C0141), then the one
    /// [`Self::update_char_gen_screenshot`] makes.
    pub screenshot: Option<CharGenScreenshot>,
}

/// What `UpdateCharGenScreenshot` (0x007C0190) names its render target by before the count (the wide string at
/// 0x00B21F10, `PUSH` at 0x007C0213).
pub const CHAR_GEN_SCREENSHOT_NAME: &str = "CharGenScreenshot";

/// The screenshot's render target in pixels, across and down: `PUSH 0x100` at 0x007C0275 and `PUSH 0x200` at 0x007C0270,
/// the width and the height `CreateRenderTarget` (0x00847330) is given.
pub const CHAR_GEN_SCREENSHOT_SIZE: (u32, u32) = (0x100, 0x200);

/// The colour the screenshot paperdoll's renderer (+0x80) clears its target to: the four floats given
/// `Renderer::SetClearColor` (0x004597B0 at 0x007C0391), all the one `FLDZ` (0x007C034C to 0x007C036F), in place of the
/// opaque black its `Setup` had just set: black, and transparent.
pub const CHAR_GEN_SCREENSHOT_CLEAR_COLOR: [f32; 4] = [0.0; 4];

/// The screenshot paperdoll's scene's flag at +0x8C, set at 0x007C0379: the scene keeps its target's alpha, as the
/// portrait's does ([`super::portrait::PORTRAIT_SCENE_KEEPS_ALPHA`]).
pub const CHAR_GEN_SCREENSHOT_KEEPS_ALPHA: bool = true;

/// The paperdoll's screenshot paperdoll (+0x30C): a second `GUIPaperdoll` that `UpdateCharGenScreenshot` (0x007C0190)
/// makes, in mode 0, with a scene, a renderer and a render target of its own, holding a paper creature made from the
/// first paperdoll's. `UpdateCharacterPortrait` (0x007B2AF0, [`update_character_portrait`]) writes the hero's
/// `<folder>.jpg` from its renderer.
#[derive(Clone, Debug)]
pub struct CharGenScreenshot {
    /// The second paperdoll as its constructor leaves it (0x007BFE10 at 0x007C030B): its figure at the origin (+0x130)
    /// turned [`CONSTRUCTED_YAW`] (+0x120), which `RefreshPaperCreature` hands its paper creature's model (0x007B874E,
    /// 0x007B8762). Its `Setup` (0x007BB890) is mode 0's, which leaves both as they are.
    pub doll: Box<Paperdoll>,
    /// The render target's name: [`CHAR_GEN_SCREENSHOT_NAME`] and the count.
    pub target: String,
    /// The scene's draw flag (+0x11): the scene is drawn into its target at the next frame's end and no more.
    pub draw_once: bool,
}

impl CharGenScreenshot {
    /// `Graphics::ISceneInstance::IsActive` (0x00537F40) of the screenshot's scene, which `EndFrame` (0x00528BB0) asks
    /// of each off-screen scene before it draws it (0x00528C9F): the scene's byte +0x10 or its byte +0x11. The first is
    /// cleared as the screenshot is made (0x007C0362), so the scene is drawn only while its draw flag is up.
    pub fn is_active(&self) -> bool {
        self.draw_once
    }

    /// `Graphics::ISceneInstance::ClearDrawFlag` (0x00537F60), at the end of `RenderScene` (0x00527E10 at 0x00527E6D):
    /// the scene has been drawn, and is not drawn again until the flag is put up.
    pub fn clear_draw_flag(&mut self) {
        self.draw_once = false;
    }

    /// Where `UpdateCamera(0)` (0x007B38A0, from `SetCreature` 0x007BC110 at 0x007BC5B1) puts the screenshot's scene
    /// camera: the whole-body preset in character creation's game mode (its view [`FOV`], its subject 1.9 m high), in
    /// mode 0, so with no shift to the side: the figure in the middle of the picture. In mode 0 the camera is at its
    /// target at once (no blend), with [`super::portrait::NEAR`] and [`super::portrait::FAR`] and the view [`FOV`].
    ///
    /// Left: mode 0's widening of the distance by the model's box against the target's shape (the appearance's string
    /// against 0x00B219B8, then the renderer's surface's width over its height). The box is measured only outside
    /// creation's game mode, so here its measure is zero and the distance it gives is never the greater.
    pub fn camera(&self) -> Target {
        body_target(self.doll.position, 0.0)
    }
}

impl Paperdoll {
    /// `GUI::GUIPaperdoll::UpdateCharGenScreenshot` (0x007C0190): the picture of the paper creature's whole figure made
    /// again. True where it was. `paper_creature` is the paperdoll's (+0x5C): with none nothing is done (`JZ` at
    /// 0x007C01CB).
    ///
    /// The first time (+0x30C null, 0x007C01D3) the screenshot paperdoll is made and kept:
    /// - its target is named [`CHAR_GEN_SCREENSHOT_NAME`] and the count of those named before
    ///   (`s_screenshotIndex` 0x00C38BE4, `index`: read at 0x007C021E and raised at 0x007C022F, written in decimal at
    ///   0x007C0255), [`CHAR_GEN_SCREENSHOT_SIZE`] in pixels, and held by the first paperdoll (+0x310, 0x007C02A5);
    /// - the second paperdoll is constructed with sizes -1 and -1 (0x007C0305 to 0x007C030B), which draws the C
    ///   runtime's `rand` once for its twitch's wait ([`Paperdoll::new`]), is given the target (`SetTextureHandle`
    ///   0x007BBF80 at 0x007C033C) and set up (`Setup` 0x007BB890 at 0x007C0347: mode 0, a scene, a camera, the rig and
    ///   the probe of its own);
    /// - its scene is no longer drawn each frame (+0x10 cleared, 0x007C0362: [`CharGenScreenshot::is_active`]) and
    ///   keeps its alpha ([`CHAR_GEN_SCREENSHOT_KEEPS_ALPHA`]), and its renderer clears to
    ///   [`CHAR_GEN_SCREENSHOT_CLEAR_COLOR`].
    ///
    /// Every time, the screenshot paperdoll is given the paper creature (`SetCreature(creature, 0, 0, 0)` 0x007BC110 at
    /// 0x007C03FC: a creature of its own made from it, its figure built in the screenshot's scene and framed,
    /// [`CharGenScreenshot::camera`]), and its scene's draw flag is put up (+0x11, 0x007C0453): the figure is drawn into
    /// the target once, at the frame's end.
    ///
    /// The app's (ui/paperdoll.rs): the target, the camera, and the figure, a copy of the paper creature's as it is
    /// drawn. The exe lends the paper creature's appearance its model's head morph (the model's slot +0xE4 into
    /// +0x7B0's +0x1E4, 0x007C03DA to 0x007C03E3) for the making and takes it back (0x007C042E): its way to the head
    /// for a figure built from the creature, which a copy of the drawn figure has already.
    ///
    /// Left:
    /// - a target the device did not give (+0x310 still null, `JNZ` at 0x007C02CD not taken: the function leaves with
    ///   no paperdoll made) and a paperdoll `operator new` could not make (0x007C0303): the game does not reach them;
    /// - the second paperdoll's byte +0xD9 cleared (0x007C032B), which closes its `HandleMessage_UpdatePortraitMessage`
    ///   (0x007BC6C0): no message is sent to the second paperdoll here, so nothing reads it;
    /// - the flags `CreateRenderTarget` is given after the size (1, 3, 0, 1, 0: 0x007C0268 to 0x007C026E), the device's:
    ///   the app's target is a texture of its camera.
    pub fn update_char_gen_screenshot(
        &mut self,
        paper_creature: bool,
        index: &mut u32,
        rand: impl FnMut() -> u32,
    ) -> bool {
        if !paper_creature {
            return false;
        }
        let screenshot = self.screenshot.get_or_insert_with(|| {
            let count = *index;
            *index = count.wrapping_add(1);
            CharGenScreenshot {
                doll: Box::new(Paperdoll::new(rand)),
                target: format!("{CHAR_GEN_SCREENSHOT_NAME}{count}"),
                draw_once: false,
            }
        });
        screenshot.draw_once = true;
        true
    }
}

impl Paperdoll {
    /// `GUI::GUIPaperdoll::GUIPaperdoll` (0x007BFE10), made anew each time a screen with a paperdoll shows (creation,
    /// the inventory, the character record): the figure at the origin (+0x130, 0x007BFFA7) turned by
    /// `FromYawPitchRoll(`[`CONSTRUCTED_YAW`]`, 0, 0)` (+0x120, 0x007BFFA0), the whole body's preset (+0x144), the camera's
    /// pitch at [`PITCH`] (+0x164, 0x007BFFF5) and its first call due (+0x1C4 = 1, 0x007C0071). The wait to the first
    /// twitch is drawn as `Update` draws each later one: `rand() % 0x28` + 10 seconds (the C runtime's `rand` at
    /// 0x007C007B, stored to +0x1CC at 0x007C00AE). Creation's `Setup` then puts it at its waypoint ([`Self::opened`]).
    /// The buttons' speed it stores at +0x11C is [`TURN_SPEED`].
    ///
    /// Left:
    /// - the `FADD` of 2^32 for a negative remainder (0x007C0095): the remainder of an unsigned `DIV` by 0x28 is never
    ///   negative;
    /// - the target's size (+0x2D4, +0x2D8, 0x007C00FB), its callers' value: the app's `SIZE` (ui/paperdoll.rs);
    /// - the `EquipmentChangedMessage` notifier on `GUI.SelectedChar.Equipment` (+0x8C, 0x007BFEF3): the app's book
    ///   paperdoll copies the figure again when its meshes change, with no subscription;
    /// - `ResetMorphEditor` (0x00808040 at 0x007C016E), a function of its own (`panels::appearance`);
    /// - the empty containers, pointers and attributes the rest of it zeroes, state this struct does not hold.
    pub fn new(mut rand: impl FnMut() -> u32) -> Self {
        Self {
            preset: 0,
            camera: PaperdollCamera {
                pitch: PITCH,
                ..PaperdollCamera::default()
            },
            recamera: true,
            reportrait: false,
            orientation: Quat::from_yaw_pitch_roll(CONSTRUCTED_YAW, 0.0, 0.0),
            position: Vec3::ZERO,
            twitch_in: twitch_wait(rand()),
            screenshot: None,
        }
    }

    /// The creation screen opens: the camera's first call again, due at once in the whole-body preset, and the figure at
    /// its waypoint (its place and orientation vector) where the area has one.
    pub fn opened(&mut self, waypoint: Option<(Vec3, Vec3)>) {
        self.camera.reset();
        self.recamera = true;
        self.preset = 0;
        if let Some((position, orientation)) = waypoint {
            self.position = position;
            self.orientation = first_turn(orientation);
        }
    }

    /// `UpdateCamera` (0x007B38A0) for the preset held: the pitch back at [`PITCH`] (stored before anything else), then
    /// the targets ([`target_of`]) and the camera put or its blend begun ([`PaperdollCamera::set_camera_target`]). False
    /// where the head's preset has no creature to take the head of: the exe leaves there, the camera as it was.
    pub fn update_camera(&mut self, head: Option<Vec3>) -> bool {
        self.camera.pitch = PITCH;
        let Some(target) = target_of(self.position, self.preset, head) else {
            return false;
        };
        self.camera.set_camera_target(target);
        true
    }

    /// Whether an `UpdateCamera` (0x007B38A0) that has run hides the figure's weapons: any preset but the whole body's ends in
    /// `SetModelParts3And4Flag(false)` (0x007B3A9D, the `preset == 0` test's else branch at 0x007B392C); the body's leaves
    /// them as they are.
    pub fn hides_weapons(&self) -> bool {
        self.preset != 0
    }

    /// `GUIPaperdoll::SetOrientation` (0x007B22A0): the figure's turn stored as it is given, its four floats copied with no
    /// normalizing (+0x120 to +0x12C, 0x007B22A4 to 0x007B22C4), then handed to the paper creature's model where there is
    /// a creature (`CCObject::GetModelObject` 0x006958D0, the model's slot +0x1C, 0x007B22EE). The app's figure is that
    /// model: it takes [`Self::orientation`] as it stands (ui/stage.rs, `turn_figure`).
    pub fn set_orientation(&mut self, orientation: Quat) {
        self.orientation = orientation;
    }

    /// The figure turned about the vertical by `degrees`: its orientation times `FromYawPitchRoll(degrees, 0, 0)`
    /// (`Quaternion::Multiply` 0x004CB640, as the three handlers call it), set by [`Self::set_orientation`] (each handler's
    /// call of 0x007B22A0).
    fn turn(&mut self, degrees: f32) {
        self.set_orientation(self.orientation * Quat::from_yaw_pitch_roll(degrees, 0.0, 0.0));
    }

    /// A `Paperdoll.*` message of the movies: the camera's preset, the figure turned by the buttons (a message each frame
    /// they are held, a frame's turn each) or by a drag. `frame_ms` is the frame's time in milliseconds, as the buttons'
    /// handlers read it (the graphics' +0x48). True where the message was one of them.
    pub fn message(&mut self, message: &str, frame_ms: f32) -> bool {
        let Some(rest) = message.strip_prefix("Paperdoll.") else {
            return false;
        };
        let (name, args) = rest.split_once(' ').unwrap_or((rest, ""));
        let numbers: Vec<f32> = args.split_whitespace().filter_map(|a| a.parse().ok()).collect();
        match name {
            // HandleMessage_SetCameraPresetMessage (0x007B49B0) is `UpdateCamera(preset)` and nothing else.
            "SetCameraPreset" => {
                self.preset = numbers.first().map_or(0.0, |n| *n) as u8;
                self.recamera = true;
            }
            // `RotatePaperdollLeftMessage` (0x007B2310) turns by the frame's time times the speed (+0x11C) times 0.001
            // about the vertical, `Right` (0x007B23A0) by the negation: the Left button is the positive turn.
            "RotatePaperdollLeft" => self.turn(button_turn(frame_ms)),
            "RotatePaperdollRight" => self.turn(button_turn(-frame_ms)),
            // The movies (inventory, character record and creation: `onMouseDrag`) send the mouse's change in x and then
            // in y, each already scaled; the engine turns the figure by the negation of the first about the vertical, and
            // the second is the camera's pitch change in degrees (0x007B2430 reads the message's floats at +4 and +8).
            "RotatePaperdollCamera" => {
                self.turn(-numbers.first().copied().unwrap_or(0.0));
                let pitch = numbers.get(1).copied().unwrap_or(0.0);
                self.camera.rotate(self.preset, pitch);
            }
            // `HandleMessage_UpdatePortraitMessage` (0x007BC6C0) renders the paper creature's portrait again.
            "UpdatePortrait" => self.reportrait = true,
            _ => return false,
        }
        true
    }

    /// The idle twitch's share of `Update` (0x007B4BB0): the wait runs down by `dt` seconds in any preset but the head's;
    /// once it is spent a twitch is drawn, row 0x280 + `rand() % 5`, and then the next wait, `rand() % 0x28` + 10 seconds
    /// more. `rand` is the C runtime's. The row drawn is answered, for the figure to play (the exe plays it at speed 1
    /// with the blend code -2.0, 0x007B4C16).
    pub fn twitch(&mut self, dt: f32, mut rand: impl FnMut() -> u32) -> Option<i32> {
        if self.preset != HEAD_PRESET {
            self.twitch_in -= dt;
        }
        if self.twitch_in > 0.0 {
            return None;
        }
        let row = TWITCH_FIRST_ANIMATION + (rand() % TWITCH_ANIMATIONS) as i32;
        self.twitch_in += twitch_wait(rand());
        Some(row)
    }
}

/// What follows the hero's folder in the name of the portrait `PortraitRenderer::SavePortraitImage` (0x007F3AB0) writes
/// when it is given no name (the string at 0x00B21CA4, appended at 0x007F3B7F); its `.png` goes with the request's
/// format 3 (`PUSH 0x3` at 0x007F3C5E).
pub const PORTRAIT_FILE_SUFFIX: &str = "_portrait";

/// The hero's pictures `GUIPaperdoll::UpdateCharacterPortrait` (0x007B2AF0) has its renderers write, each queued on its
/// renderer and written at once from that renderer's own surface ([`crate::app::screenshot::Save::Surface`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CharacterPortrait {
    /// The paper creature's portrait, by its portrait renderer: `<players><folder>\<folder>_portrait.png`.
    pub portrait: Option<Request>,
    /// The paper creature's whole figure, by the renderer of the paperdoll's own screenshot paperdoll:
    /// `<players><folder>\<folder>.jpg`, the picture `SaveGame::Read` copies from a save
    /// ([`crate::gui::panels::saves::save_game_read`]).
    pub screenshot: Option<Request>,
}

/// `GUI::GUIPaperdoll::UpdateCharacterPortrait` (0x007B2AF0): the hero's two pictures written into the hero's folder.
/// - The hero's folder is named and made first, paper creature or none (`SaveGame::CreateCharacterFolder` 0x00645FC0 at
///   0x007B2B3E, [`create_character_folder`] with `folder`, `players`, `new_folder_name` and `create_directory`; its answer
///   is not looked at).
/// - With no paper creature (the paperdoll's +0x5C, `JZ` at 0x007B2B4F: `paper_creature`) nothing more is done.
/// - Where the paper creature has a portrait renderer (creature +0x78C, 0x007B2B5C) with its renderer and its creature
///   (`SavePortraitImage`'s tests of +0x1C and +0xD40, 0x007F3B98 and 0x007F3BA2: `portrait_renderer`), its portrait is
///   queued as `<players><folder>\<folder>_portrait.png` ([`PORTRAIT_FILE_SUFFIX`]; the format `%ls%ls\%ls` at
///   0x007F3C31, the image format 3, PNG) and the renderer's queue written (`UpdateGraphicsObject` 0x007F3120 at
///   0x007B2B88, `SaveQueuedScreenshots` 0x0045A500 on its +0x1C).
/// - Where the paperdoll has its screenshot paperdoll (+0x30C, 0x007B2C94: `screenshot_paperdoll`, the one
///   `UpdateCharGenScreenshot` 0x007C0190 makes with a render target of its own), the figure is queued on that
///   paperdoll's scene's renderer (+0x84, then +0x84) as `<players><folder>\<folder>.jpg` (`%ls%ls\%ls.jpg` 0x00B06A64 at
///   0x007B2C67, the image format 4, JPG, `PUSH 0x4` at 0x007B2CB7) and written at once (0x007B2D22).
///
/// The call between them, in the paperdoll's mode 1 (+0x140, 0x007B2C7F), is `g_graphics`' slot +0x60 (0x007B2C92;
/// `IGraphicsInternal`'s vtable 0x00AF6D2C holds the folded getter of +0x5C there, 0x00874E40), whose answer is dropped:
/// nothing is done by it.
///
/// Left: the tests of the client, its party and its save-game object (0x007B2BA1, 0x007B2BBD, 0x007B2BC3, and the same
/// three in `SavePortraitImage`, 0x007F3B07 to 0x007F3B30, and the save's at 0x007B2B36 and 0x007B2BD0). The paperdoll's
/// callers run inside a game, where the client is made with its `SaveGame` (+0x14C) and the party is the player's from the
/// start, so the game cannot reach a miss; the name `hero` (0x00B21950) is what a miss of the save alone would leave the
/// files called.
pub fn update_character_portrait(
    folder: &mut Option<String>,
    players: &Path,
    new_folder_name: impl FnOnce() -> String,
    create_directory: impl FnOnce(&Path) -> bool,
    paper_creature: bool,
    portrait_renderer: bool,
    screenshot_paperdoll: bool,
) -> CharacterPortrait {
    create_character_folder(folder, players, new_folder_name, create_directory);
    let (true, Some(folder)) = (paper_creature, folder.as_deref()) else {
        return CharacterPortrait::default();
    };
    let request = |suffix: &str, format: ImageFormat| Request {
        path: players
            .join(folder)
            .join(format!("{folder}{suffix}.{}", format.extension())),
        format,
    };
    CharacterPortrait {
        portrait: portrait_renderer.then(|| request(PORTRAIT_FILE_SUFFIX, ImageFormat::Png)),
        screenshot: screenshot_paperdoll.then(|| request("", ImageFormat::Jpg)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x007B2D80: the walk from slot 3 while below 5 hides the main hand's weapon (3) and the off hand's (4).
    #[test]
    fn set_model_parts_3_and_4_flag_hides_the_weapons_of_slots_3_and_4() {
        assert_eq!(set_model_parts_3_and_4_flag([3, 4]), vec![0, 1]);
        assert_eq!(set_model_parts_3_and_4_flag([4, 3]), vec![0, 1]);
        assert!(HIDDEN_SLOTS.contains(&3) && HIDDEN_SLOTS.contains(&4));
    }

    /// 0x007B2D80: only slots 3 and 4 are walked (`GetWeapon` 0x00A66B40 gives none outside them): weapons elsewhere stay.
    #[test]
    fn set_model_parts_3_and_4_flag_leaves_the_other_slots() {
        assert_eq!(set_model_parts_3_and_4_flag([0, 1, 2, 5, 6, -1]), Vec::<usize>::new());
        assert_eq!(set_model_parts_3_and_4_flag([2, 3, 5]), vec![1]);
        assert_eq!(set_model_parts_3_and_4_flag([5, 4]), vec![1]);
    }

    /// 0x007B2DBC: a slot with no weapon is passed over and the walk goes on, so an off hand alone is still hidden, and no
    /// weapons at all hides nothing.
    #[test]
    fn set_model_parts_3_and_4_flag_skips_an_empty_slot() {
        assert_eq!(set_model_parts_3_and_4_flag([4]), vec![0]);
        assert_eq!(set_model_parts_3_and_4_flag([3]), vec![0]);
        assert_eq!(set_model_parts_3_and_4_flag([]), Vec::<usize>::new());
    }

    /// Fixture: the waypoint `char_chargen`'s orientation vector, its turn of 30 degrees applied to +y.
    const WAYPOINT: Vec3 = Vec3::new(-0.5, 0.866, 0.0);

    fn doll() -> Paperdoll {
        let mut doll = Paperdoll::new(|| 0);
        doll.opened(Some((mark(), WAYPOINT)));
        doll
    }

    fn mark() -> Vec3 {
        Vec3::new(1.0, 2.0, 0.5)
    }

    fn near(a: Vec3, b: Vec3, slack: f32) -> bool {
        a.distance(b) < slack
    }

    #[test]
    fn the_waypoints_facing_taken_as_degrees_leaves_the_figure_facing_the_camera() {
        // char_chargen's turn of 30 degrees faces (-0.5, 0.866, 0): FromYawPitchRoll(-0.5, 0.866, 0) in degrees.
        let turn = first_turn(WAYPOINT);
        assert!((turn.yaw() + 0.5).abs() < 1e-3);
        assert!(turn.y_axis().angle_between_unit_degrees(Vec3::Y) < 1.1);
    }

    /// `HandleMessage_RotatePaperdollLeftMessage` 0x007B2310 turns by +angle, `Right` 0x007B23A0 by -angle, about the vertical.
    #[test]
    fn the_left_button_is_the_positive_turn() {
        let mut stage = doll();
        let first = stage.orientation;
        // The turn since the first one, read with the first taken off (the first is pitched a little, so the bearing of
        // the whole does not add up to the thousandth).
        let turned = |stage: &Paperdoll| (first.conjugate() * stage.orientation).yaw();
        assert!(stage.message("Paperdoll.RotatePaperdollLeft", 1000.0));
        assert!((turned(&stage) - TURN_SPEED).abs() < 1e-3, "a second's turn");
        assert!(stage.message("Paperdoll.RotatePaperdollRight", 1000.0));
        assert!(stage.message("Paperdoll.RotatePaperdollRight", 1000.0));
        assert!((turned(&stage) + TURN_SPEED).abs() < 1e-3, "and two back");
    }

    /// `SetOrientation` (0x007B22A0) copies the four floats it is given (0x007B22A4 to 0x007B22C4) and does nothing else to
    /// them: a turn that is not of unit length is kept as it is, not normalized. The turn stored (+0x120) is what the
    /// model is handed (0x007B22EE), so the figure reads it as it stands.
    #[test]
    fn set_orientation_0x007b22a0_stores_the_turn_as_given() {
        let mut stage = doll();
        let given = Quat::from_xyzw(0.0, 0.0, 1.0, 1.0);
        stage.set_orientation(given);
        assert_eq!(stage.orientation, given, "not normalized");
    }

    /// The rotate handlers (0x007B2310, 0x007B23A0) multiply their turn onto the orientation stored at +0x120 and hand the
    /// product back to `SetOrientation`: the next turn builds on the turn as given, not on a normalized copy.
    #[test]
    fn set_orientation_0x007b22a0_the_next_turn_builds_on_the_turn_stored() {
        let mut stage = doll();
        let given = Quat::from_xyzw(0.0, 0.0, 1.0, 1.0);
        stage.set_orientation(given);
        assert!(stage.message("Paperdoll.RotatePaperdollLeft", 1000.0));
        assert_eq!(
            stage.orientation,
            given * Quat::from_yaw_pitch_roll(SECOND_TURN, 0.0, 0.0),
            "the button's turn is multiplied onto the turn stored"
        );
    }

    /// Fixture: the turn of a frame of 1000 ms, 1000 x 25 x the double at 0x00AE7118 (the float 0.001 widened), rounded to
    /// a float: one step above 25.
    const SECOND_TURN: f32 = 25.000_002;

    /// While a turn button is held, the paper doll shall turn by the frame's milliseconds times its speed (+0x11C) times
    /// the double at 0x00AE7118, the float 0.001 widened, on the x87 stack, rounded to a float once: a second's frame
    /// turns 25.000002, not the 25 the double nearest 0.001 would give. [RotatePaperdollLeft 0x007B2310: 0x007B2327,
    /// 0x007B233A, 0x007B2340]
    #[test]
    fn rotate_paperdoll_left_0x007b2310_turns_the_time_times_the_speed_rounded_once() {
        assert_eq!(button_turn(1000.0), SECOND_TURN);
        assert_eq!(button_turn(-1000.0), -SECOND_TURN, "Right's FCHS first (0x007B23B7)");
        assert_eq!(button_turn(0.0), 0.0);
    }

    /// 0x007B2310 builds `FromYawPitchRoll(angle, 0, 0)`: from no turn at all, the figure is turned by the angle about
    /// the vertical and by nothing else, the positive way.
    #[test]
    fn rotate_paperdoll_left_0x007b2310_is_a_positive_yaw_alone() {
        let mut stage = doll();
        stage.set_orientation(Quat::IDENTITY);
        assert!(stage.message("Paperdoll.RotatePaperdollLeft", 1000.0));
        assert_eq!(stage.orientation, Quat::from_yaw_pitch_roll(SECOND_TURN, 0.0, 0.0));
        assert!((stage.orientation.yaw() - TURN_SPEED).abs() < 1e-3);
    }

    /// 0x007B2310 calls `Multiply(out, stored, turn)` (0x007B235B..0x007B2362): the turn comes after the one stored, so
    /// with a pitched figure the product is stored * turn, not turn * stored.
    #[test]
    fn rotate_paperdoll_left_0x007b2310_multiplies_the_turn_after_the_one_stored() {
        let mut stage = doll();
        let stored = Quat::from_yaw_pitch_roll(0.0, 30.0, 0.0);
        stage.set_orientation(stored);
        assert!(stage.message("Paperdoll.RotatePaperdollLeft", 1000.0));
        let turn = Quat::from_yaw_pitch_roll(SECOND_TURN, 0.0, 0.0);
        assert_eq!(stage.orientation, stored * turn);
        assert_ne!(stage.orientation, turn * stored, "the order matters with a pitch");
    }

    /// 0x007B2310 copies the product into +0x120..+0x12C as it comes (0x007B2367..0x007B2380) and hands it to
    /// `SetOrientation` (0x007B2383): a stored turn not of unit length gives a product not normalized, and the next
    /// frame's turn is multiplied onto that product.
    #[test]
    fn rotate_paperdoll_left_0x007b2310_stores_the_product_unnormalized_for_the_next_turn() {
        let mut stage = doll();
        let given = Quat::from_xyzw(0.0, 0.0, 1.0, 1.0);
        stage.set_orientation(given);
        assert!(stage.message("Paperdoll.RotatePaperdollLeft", 1000.0));
        let turn = Quat::from_yaw_pitch_roll(SECOND_TURN, 0.0, 0.0);
        let once = given * turn;
        assert_eq!(stage.orientation, once);
        let o = stage.orientation;
        let length_squared = o.x * o.x + o.y * o.y + o.z * o.z + o.w * o.w;
        assert!(
            (length_squared - 2.0).abs() < 1e-4,
            "the length is kept, not made one: {o:?}"
        );
        assert!(stage.message("Paperdoll.RotatePaperdollLeft", 1000.0));
        assert_eq!(
            stage.orientation,
            once * turn,
            "the second turn builds on the product stored"
        );
    }

    /// 0x007B23A0 negates the frame's time (`FCHS` at 0x007B23B7), then multiplies by the speed (+0x11C) and the double
    /// 0.001 and rounds to a float once (0x007B23D2): a second's frame turns exactly the speed the other way.
    #[test]
    fn rotate_paperdoll_right_0x007b23a0_turns_the_negated_time_times_the_speed_rounded_once() {
        let mut stage = doll();
        stage.set_orientation(Quat::IDENTITY);
        assert!(stage.message("Paperdoll.RotatePaperdollRight", 1000.0));
        assert_eq!(stage.orientation, Quat::from_yaw_pitch_roll(-SECOND_TURN, 0.0, 0.0));
    }

    /// 0x007B23A0 builds `FromYawPitchRoll(-angle, 0, 0)`: a negative yaw alone, the inverse of Left's for the same
    /// frame, so Left then Right brings the figure back.
    #[test]
    fn rotate_paperdoll_right_0x007b23a0_is_a_negative_yaw_alone_undoing_left() {
        let mut stage = doll();
        stage.set_orientation(Quat::IDENTITY);
        assert!(stage.message("Paperdoll.RotatePaperdollRight", 16.0));
        assert!((stage.orientation.yaw() + button_turn(16.0)).abs() < 1e-4);
        assert!(stage.message("Paperdoll.RotatePaperdollLeft", 16.0));
        let back = stage.orientation;
        for (a, b) in [(back.x, 0.0), (back.y, 0.0), (back.z, 0.0), (back.w, 1.0)] {
            assert!((a - b).abs() < 1e-6, "Left undoes Right: {back:?}");
        }
    }

    /// 0x007B23A0 calls `Multiply(out, stored, turn)` (0x007B23ED..0x007B23F4): the turn comes after the one stored.
    #[test]
    fn rotate_paperdoll_right_0x007b23a0_multiplies_the_turn_after_the_one_stored() {
        let mut stage = doll();
        let stored = Quat::from_yaw_pitch_roll(0.0, 30.0, 0.0);
        stage.set_orientation(stored);
        assert!(stage.message("Paperdoll.RotatePaperdollRight", 1000.0));
        let turn = Quat::from_yaw_pitch_roll(-SECOND_TURN, 0.0, 0.0);
        assert_eq!(stage.orientation, stored * turn);
        assert_ne!(stage.orientation, turn * stored, "the order matters with a pitch");
    }

    /// 0x007B23A0 copies the product into +0x120 and hands it to `SetOrientation` (0x007B2415) as it is: a stored turn
    /// not of unit length gives a product not normalized.
    #[test]
    fn rotate_paperdoll_right_0x007b23a0_stores_the_product_unnormalized() {
        let mut stage = doll();
        let given = Quat::from_xyzw(0.0, 0.0, 1.0, 1.0);
        stage.set_orientation(given);
        assert!(stage.message("Paperdoll.RotatePaperdollRight", 1000.0));
        assert_eq!(
            stage.orientation,
            given * Quat::from_yaw_pitch_roll(-SECOND_TURN, 0.0, 0.0)
        );
    }

    /// 0x007B23A0 returns 1 (`MOV AL, 0x1` at 0x007B241B): the message is handled, even with no time passed.
    #[test]
    fn rotate_paperdoll_right_0x007b23a0_is_handled() {
        let mut stage = doll();
        assert!(stage.message("Paperdoll.RotatePaperdollRight", 0.0));
    }

    /// 0x007B2310 returns 1 (`MOV AL, 0x1` at 0x007B2389): the message is handled, and so is `Right`'s.
    #[test]
    fn rotate_paperdoll_left_0x007b2310_is_handled() {
        let mut stage = doll();
        assert!(stage.message("Paperdoll.RotatePaperdollLeft", 16.0));
        assert!(stage.message("Paperdoll.RotatePaperdollRight", 16.0));
    }

    /// `SetOrientation` writes only +0x120..+0x12C; with no creature (the jump at 0x007B22CE) it stops there. The
    /// paperdoll's place, preset, camera and twitch are left as they were.
    #[test]
    fn set_orientation_0x007b22a0_changes_nothing_but_the_turn() {
        let mut stage = doll();
        let (position, preset, recamera, twitch_in) = (stage.position, stage.preset, stage.recamera, stage.twitch_in);
        let given = Quat::from_xyzw(0.0, 0.0, 0.5, 0.5);
        stage.set_orientation(given);
        assert_eq!(stage.orientation, given);
        assert_eq!(stage.position, position);
        assert_eq!(stage.preset, preset);
        assert_eq!(stage.recamera, recamera);
        assert_eq!(stage.twitch_in, twitch_in);
    }

    /// 0x007B2430 turns the figure by the negation of the drag's first number, whatever the preset.
    #[test]
    fn a_drag_turns_the_figure_by_the_negation_of_its_first_number() {
        let mut stage = doll();
        let first = stage.orientation;
        assert!(stage.message("Paperdoll.RotatePaperdollCamera -60 0", 0.0));
        assert!(((first.conjugate() * stage.orientation).yaw() - 60.0).abs() < 1e-3);
    }

    /// A head of a fixture, over the mark.
    const HEAD: Vec3 = Vec3::new(1.0, 2.0, 2.4);

    /// A stage in the head preset with its camera put at the head's target by the first `UpdateCamera`.
    fn head_stage() -> Paperdoll {
        let mut stage = doll();
        stage.preset = HEAD_PRESET;
        assert!(stage.update_camera(Some(HEAD)));
        stage
    }

    fn quat_near(a: Quat, b: Quat, slack: f32) -> bool {
        (a.x - b.x).abs() < slack && (a.y - b.y).abs() < slack && (a.z - b.z).abs() < slack && (a.w - b.w).abs() < slack
    }

    /// 0x007B24C3..0x007B24F9: `Multiply(stored, FromYawPitchRoll(-x, 0, 0))`, the turn after the one stored (a pitched
    /// one tells the order), stored through `SetOrientation` as it comes.
    #[test]
    fn rotate_paperdoll_camera_0x007b2430_turns_the_figure_after_its_stored_turn() {
        let mut stage = doll();
        let stored = Quat::from_yaw_pitch_roll(0.0, 30.0, 0.0);
        stage.set_orientation(stored);
        assert!(stage.message("Paperdoll.RotatePaperdollCamera 15 0", 0.0));
        let turn = Quat::from_yaw_pitch_roll(-15.0, 0.0, 0.0);
        assert_eq!(stage.orientation, stored * turn);
        assert_ne!(stage.orientation, turn * stored);
    }

    /// 0x007B2442..0x007B24A7: a blend under way ends and the rig is given the target at once; the current place
    /// (+0x170) is not moved, so a later drag in the head preset turns from it, not from the target.
    #[test]
    fn rotate_paperdoll_camera_0x007b2430_cuts_a_blend_short_at_its_target_keeping_the_current() {
        let mut stage = doll();
        assert!(stage.update_camera(None));
        let body = target_of(stage.position, 0, None).unwrap();
        stage.preset = HEAD_PRESET;
        assert!(stage.update_camera(Some(HEAD)));
        assert!(stage.camera.blending());
        let head = target_of(stage.position, HEAD_PRESET, Some(HEAD)).unwrap();
        stage.preset = 0;
        assert!(stage.message("Paperdoll.RotatePaperdollCamera 0 5", 0.0));
        assert!(!stage.camera.blending(), "the blend ends");
        assert!(near(stage.camera.view().0, head.place, 1e-5), "the rig at the target");
        assert!(quat_near(stage.camera.rig.orientation, head.orientation, 1e-6));
        // No blend runs on after it.
        stage.camera.update(1.0);
        assert!(near(stage.camera.view().0, head.place, 1e-5));
        // The current place is still the body's: a drag of no pitch in the head preset hands it to the rig.
        stage.preset = HEAD_PRESET;
        assert!(stage.message("Paperdoll.RotatePaperdollCamera 0 0", 0.0));
        assert!(near(stage.camera.view().0, body.place, 1e-5));
    }

    /// 0x007B2509: the attribute +0x144 is 1 or the pitch is left alone: in the body's preset the second number changes
    /// neither the pitch nor the camera.
    #[test]
    fn rotate_paperdoll_camera_0x007b2430_pitches_only_in_the_head_preset() {
        let mut stage = doll();
        assert!(stage.update_camera(None));
        let before = stage.camera.view();
        let orientation = stage.camera.rig.orientation;
        assert!(stage.message("Paperdoll.RotatePaperdollCamera 0 -20", 0.0));
        assert_eq!(stage.camera.pitch, PITCH);
        assert_eq!(stage.camera.view(), before);
        assert_eq!(stage.camera.rig.orientation, orientation);
    }

    /// 0x007B2512..0x007B255F: the change is cut so the pitch stays within -60 (0x00AFEE58) and 10 (0x00AE7D48), and
    /// added (0x007B257E).
    #[test]
    fn rotate_paperdoll_camera_0x007b2430_holds_the_pitch_between_its_limits() {
        let mut stage = head_stage();
        assert!(stage.message("Paperdoll.RotatePaperdollCamera 0 -5", 0.0));
        assert_eq!(stage.camera.pitch, PITCH - 5.0, "within the limits, added as it comes");
        assert!(stage.message("Paperdoll.RotatePaperdollCamera 0 -100", 0.0));
        assert_eq!(stage.camera.pitch, PITCH_MIN);
        assert!(stage.message("Paperdoll.RotatePaperdollCamera 0 100", 0.0));
        assert_eq!(stage.camera.pitch, PITCH_MAX);
        let held = stage.camera.view();
        assert!(stage.message("Paperdoll.RotatePaperdollCamera 0 5", 0.0));
        assert_eq!(stage.camera.pitch, PITCH_MAX);
        assert!(
            near(stage.camera.view().0, held.0, 1e-5),
            "at the limit, no further turn"
        );
    }

    /// 0x007B2584..0x007B25FE: the degrees made radians by the double at 0x00AF14C0, `FromAxisAngle` about the current
    /// orientation's x axis normalized, and the orientation is turn * current.
    #[test]
    fn rotate_paperdoll_camera_0x007b2430_turns_the_camera_about_its_own_x_axis() {
        let mut stage = head_stage();
        let start = target_of(stage.position, HEAD_PRESET, Some(HEAD)).unwrap().orientation;
        assert!(stage.message("Paperdoll.RotatePaperdollCamera 0 -20", 0.0));
        let turn = Quat::from_axis_angle(start.x_axis().normalized(), degrees_to_radians(-20.0));
        assert!(quat_near(stage.camera.rig.orientation, turn * start, 1e-6));
        assert!(
            !quat_near(stage.camera.rig.orientation, start * turn, 1e-4),
            "the turn on the left"
        );
        assert!(
            stage.camera.view().1.z < start.y_axis().z,
            "a negative pitch looks further down"
        );
    }

    /// 0x007B25B3..0x007B25FB: the current place turns about the pivot (the head), its distance from it kept.
    #[test]
    fn rotate_paperdoll_camera_0x007b2430_orbits_the_camera_about_the_pivot() {
        let mut stage = head_stage();
        let start = target_of(stage.position, HEAD_PRESET, Some(HEAD)).unwrap();
        assert!(stage.message("Paperdoll.RotatePaperdollCamera 0 -20", 0.0));
        let turn = Quat::from_axis_angle(start.orientation.x_axis().normalized(), degrees_to_radians(-20.0));
        let place = stage.camera.view().0;
        assert!(near(place, HEAD + turn.rotate(start.place - HEAD), 1e-5));
        assert!((place.distance(HEAD) - start.place.distance(HEAD)).abs() < 1e-5);
    }

    /// 0x007B261C..0x007B265A: in mode 1 the rig is given the new place and orientation with 0 seconds: no blend
    /// begins, and a frame after it the camera is where the drag put it.
    #[test]
    fn rotate_paperdoll_camera_0x007b2430_gives_the_rig_the_turn_at_once() {
        let mut stage = head_stage();
        let start = target_of(stage.position, HEAD_PRESET, Some(HEAD)).unwrap();
        assert!(stage.message("Paperdoll.RotatePaperdollCamera 0 -20", 0.0));
        let put = (stage.camera.view().0, stage.camera.rig.orientation);
        assert!(!near(put.0, start.place, 1e-3), "the rig moved");
        assert!(!stage.camera.blending());
        stage.camera.update(1.0);
        assert_eq!((stage.camera.view().0, stage.camera.rig.orientation), put);
    }

    /// 0x007B265F and 0x007B271E: `MOV AL, 1` on both ways out: handled in either preset.
    #[test]
    fn rotate_paperdoll_camera_0x007b2430_is_handled() {
        let mut stage = head_stage();
        assert!(stage.message("Paperdoll.RotatePaperdollCamera 3 -2", 0.0));
        stage.preset = 0;
        assert!(stage.message("Paperdoll.RotatePaperdollCamera 3 -2", 0.0));
    }

    /// `HandleMessage_SetCameraPresetMessage` 0x007B49B0 calls `UpdateCamera` with the message's preset (+4): the preset
    /// is the stage's, and the camera is retargeted for it.
    #[test]
    fn a_set_camera_preset_message_retargets_the_camera_to_its_preset() {
        let mut stage = doll();
        stage.recamera = false;
        stage.message("Paperdoll.SetCameraPreset 1", 0.0);
        assert_eq!(stage.preset, 1);
        assert!(stage.recamera, "UpdateCamera is due");
        stage.recamera = false;
        stage.message("Paperdoll.SetCameraPreset 0", 0.0);
        assert_eq!(stage.preset, 0);
        assert!(stage.recamera, "a preset back to the body is retargeted as well");
    }

    /// 0x007B49BD: `MOV AL, 1`, the message is handled, whichever preset it names.
    #[test]
    fn a_set_camera_preset_message_is_handled() {
        let mut stage = doll();
        assert!(stage.message("Paperdoll.SetCameraPreset 1", 0.0));
        assert!(stage.message("Paperdoll.SetCameraPreset 0", 0.0));
    }

    /// `HandleMessage_UpdatePortraitMessage` 0x007BC6C0: `MOV AL,1` at 0x007BC792 on every path, and the render asked for
    /// (0x007BC74C) is the studio's to answer.
    #[test]
    fn an_update_portrait_message_is_always_handled() {
        let mut stage = doll();
        assert!(!stage.reportrait);
        assert!(stage.message("Paperdoll.UpdatePortrait", 0.0));
        assert!(stage.reportrait, "the portrait is asked for");
        assert!(
            stage.message("Paperdoll.UpdatePortrait", 0.0),
            "again, with one already asked for"
        );
        assert!(stage.reportrait);
    }

    /// `GUIPaperdoll::RegisterTokens` (0x007BD030) registers the SetCameraPresetMessage factory (0x007BBD40 at 0x007BD269),
    /// so the movie's `Paperdoll.SetCameraPreset <n>` is taken and its handler (0x007B49B0) puts the camera in preset n:
    /// the head's, then the body's again.
    #[test]
    fn register_tokens_0x007bd030_set_camera_preset_is_taken() {
        let mut stage = doll();
        assert_eq!(stage.preset, 0);
        assert!(stage.message("Paperdoll.SetCameraPreset 1", 0.0));
        assert_eq!(stage.preset, 1);
        assert!(stage.message("Paperdoll.SetCameraPreset 0", 0.0));
        assert_eq!(stage.preset, 0);
        assert!(!stage.message("Paperdoll.SetCameraPresetNot 1", 0.0));
    }

    #[test]
    fn the_body_preset_fits_the_figure_and_stands_it_left_of_the_middle() {
        // UpdateCamera 0x007B38A0: 1.1 x half the height over tan(half the field of view), 0.7 to the right.
        let t = target_of(mark(), 0, None).unwrap();
        let forward = t.orientation.rotate(Vec3::Y);
        assert!(near(
            forward,
            Vec3::new(0.0, -PITCH.to_radians().cos(), PITCH.to_radians().sin()),
            1e-5
        ));
        let right = t.orientation.rotate(Vec3::X);
        assert!(near(right, -Vec3::X, 1e-5));
        let middle = mark() + Vec3::Z * 0.95;
        let back = (middle + right * -BODY_SHIFT - t.place).dot(forward);
        assert!((back - 2.52).abs() < 0.01, "{back}");
        assert_eq!(t.pivot, middle);
    }

    #[test]
    fn the_head_preset_is_at_the_head_by_the_read_offsets() {
        let head = Vec3::new(1.0, 2.0, 2.4);
        let t = target_of(mark(), 1, Some(head)).unwrap();
        let forward = t.orientation.rotate(Vec3::Y);
        let right = t.orientation.rotate(Vec3::X);
        let expect = head + Vec3::Z * HEAD_HEIGHT_OFFSET - forward * HEAD_DISTANCE - right * HEAD_SIDE_OFFSET;
        assert!(near(t.place, expect, 1e-5));
        assert_eq!(t.pivot, head);
    }

    /// The constructor 0x007BFE10: +0x120 is `FromYawPitchRoll(30, 0, 0)` (the float at 0x00ADEBCC, 0x007BFFA0).
    #[test]
    fn gui_paperdoll_0x007bfe10_turns_the_figure_thirty_degrees() {
        let doll = Paperdoll::new(|| 0);
        assert_eq!(doll.orientation, Quat::from_yaw_pitch_roll(CONSTRUCTED_YAW, 0.0, 0.0));
        assert_eq!(CONSTRUCTED_YAW, 30.0);
    }

    /// The constructor 0x007BFE10: +0x130..+0x138 zeroed (0x007BFFA5..0x007BFFBA).
    #[test]
    fn gui_paperdoll_0x007bfe10_stands_the_figure_at_the_origin() {
        assert_eq!(Paperdoll::new(|| 0).position, Vec3::ZERO);
    }

    /// The constructor 0x007BFE10: the camera-mode attribute +0x144 starts at 0, the whole body (0x007BFFD1).
    #[test]
    fn gui_paperdoll_0x007bfe10_starts_in_the_whole_bodys_preset() {
        assert_eq!(Paperdoll::new(|| 0).preset, 0);
    }

    /// The constructor 0x007BFE10: +0x164 is -10 (0x00B217E8, 0x007BFFEF).
    #[test]
    fn gui_paperdoll_0x007bfe10_pitches_the_camera_down_ten_degrees() {
        assert_eq!(Paperdoll::new(|| 0).camera.pitch, PITCH);
    }

    /// The constructor 0x007BFE10: +0x1C4 = 1 and no blend (0x007C0065..0x007C0071): the first `UpdateCamera` puts the
    /// camera at its target at once.
    #[test]
    fn gui_paperdoll_0x007bfe10_first_camera_call_puts_the_camera_at_once() {
        let mut doll = Paperdoll::new(|| 0);
        assert!(doll.recamera);
        assert!(!doll.camera.blending());
        assert!(doll.update_camera(None));
        assert_eq!(doll.camera.view().0, target_of(Vec3::ZERO, 0, None).unwrap().place);
        assert!(!doll.camera.blending());
    }

    /// The constructor 0x007BFE10 draws `rand` once (0x007C007B) for the first wait, `% 0x28` + 10 seconds.
    #[test]
    fn gui_paperdoll_0x007bfe10_draws_its_first_wait_once() {
        let mut draws = 0;
        let doll = Paperdoll::new(|| {
            draws += 1;
            85
        });
        assert_eq!(draws, 1);
        assert_eq!(doll.twitch_in, (85 % TWITCH_WAIT_SPAN) as f32 + TWITCH_WAIT_LEAST);
    }

    /// The constructor 0x007BFE10 stores the buttons' speed at +0x11C (0x00AE7528, 0x007BFF7D): a new paperdoll's left
    /// button turns it [`TURN_SPEED`] degrees a second from the constructor's turn.
    #[test]
    fn gui_paperdoll_0x007bfe10_turns_by_the_buttons_speed() {
        let mut doll = Paperdoll::new(|| 0);
        let start = doll.orientation;
        assert!(doll.message("Paperdoll.RotatePaperdollLeft", 1000.0));
        assert!(((start.conjugate() * doll.orientation).yaw() - TURN_SPEED).abs() < 1e-3);
    }

    /// The screens' `OnShow` (0x007354D0, 0x00731280, 0x0073C1D0) each make a paperdoll anew: a turned figure and a spent
    /// wait do not carry over to the next screen's.
    #[test]
    fn gui_paperdoll_0x007bfe10_a_new_paperdoll_keeps_nothing_of_the_last() {
        let mut doll = Paperdoll::new(|| 0);
        assert!(doll.message("Paperdoll.RotatePaperdollLeft", 1000.0));
        doll.twitch_in = -1.0;
        doll.preset = HEAD_PRESET;
        doll = Paperdoll::new(|| 5);
        assert_eq!(doll.orientation, Quat::from_yaw_pitch_roll(CONSTRUCTED_YAW, 0.0, 0.0));
        assert_eq!(doll.twitch_in, 5.0 + TWITCH_WAIT_LEAST);
        assert_eq!(doll.preset, 0);
    }

    /// Setup 0x007BB9D6..0x007BBA2D: the figure takes the char_chargen waypoint's place (+0x120 into +0x130).
    #[test]
    fn setup_0x007bb890_puts_the_figure_at_the_waypoints_place() {
        let mut stage = doll();
        let at = Vec3::new(4.0, -3.0, 1.5);
        stage.opened(Some((at, WAYPOINT)));
        assert_eq!(stage.position, at);
    }

    /// Setup 0x007BB9D6: the first turn is `FromYawPitchRoll` of the waypoint's orientation vector taken as degrees.
    #[test]
    fn setup_0x007bb890_turns_the_figure_by_the_waypoints_vector_as_degrees() {
        let mut stage = doll();
        stage.set_orientation(Quat::from_xyzw(0.0, 0.0, 1.0, 1.0));
        let facing = Vec3::new(0.0, 1.0, 0.0);
        stage.opened(Some((mark(), facing)));
        assert_eq!(stage.orientation, Quat::from_yaw_pitch_roll(0.0, 1.0, 0.0));
    }

    /// Setup 0x007BB969: with no char_chargen waypoint the search ends and the place and turn stay as they were.
    #[test]
    fn setup_0x007bb890_with_no_waypoint_keeps_the_place_and_turn() {
        let mut stage = doll();
        let turn = Quat::from_xyzw(0.0, 0.0, 0.5, 0.5);
        stage.set_orientation(turn);
        let position = stage.position;
        stage.opened(None);
        assert_eq!(stage.position, position);
        assert_eq!(stage.orientation, turn);
    }

    /// Setup 0x007BBC49: `UpdateCamera(0)`: the camera call is due in the whole body's preset whatever was held.
    #[test]
    fn setup_0x007bb890_calls_update_camera_for_the_whole_body() {
        let mut stage = doll();
        stage.preset = HEAD_PRESET;
        stage.recamera = false;
        stage.opened(None);
        assert_eq!(stage.preset, 0);
        assert!(stage.recamera);
        assert!(stage.update_camera(None), "the body's preset needs no head");
        assert_eq!(stage.camera.view().0, target_of(stage.position, 0, None).unwrap().place);
    }

    /// 0x007B38F7: every `UpdateCamera` stores `s_pitchDegrees` at +0x164 first, whichever preset it is for.
    #[test]
    fn update_camera_0x007b38a0_sets_the_pitch_back_first() {
        let mut stage = doll();
        stage.camera.pitch = 5.0;
        assert!(stage.update_camera(None));
        assert_eq!(stage.camera.pitch, PITCH);
    }

    /// 0x007B397F and 0x007B3E97: both presets' orientation (+0x1B0) is `FromYawPitchRoll(s_yawDegrees, pitch, 0)`.
    #[test]
    fn update_camera_0x007b38a0_orients_both_presets_by_the_yaw_and_the_pitch() {
        let expect = Quat::from_yaw_pitch_roll(YAW, PITCH, 0.0);
        assert_eq!(target_of(mark(), 0, None).unwrap().orientation, expect);
        assert_eq!(
            target_of(mark(), 1, Some(Vec3::new(1.0, 2.0, 2.4)))
                .unwrap()
                .orientation,
            expect
        );
    }

    /// 0x007B3AD0..0x007B3F99, character creation: the subject 1.9 m; the camera at the place's x and y and half the
    /// height over its z (with `s_cameraHeightOffset`), `RotateVector(0, fit, 0)` taken off, then `GetXAxis` times
    /// `s_bodyShiftScale`; the pivot the place raised by half the height.
    #[test]
    fn update_camera_0x007b38a0_places_the_body_preset_by_the_fit_and_the_shift() {
        let position = mark();
        let t = target_of(position, 0, None).unwrap();
        let half = SUBJECT_HEIGHT * 0.5;
        let o = Quat::from_yaw_pitch_roll(YAW, PITCH, 0.0);
        let expect = Vec3::new(position.x, position.y, CAMERA_HEIGHT_OFFSET + half + position.z)
            - o.rotate(Vec3::new(0.0, fit_distance(half, FOV), 0.0))
            - o.x_axis() * BODY_SHIFT;
        assert!(near(t.place, expect, 1e-5), "{:?} {expect:?}", t.place);
        assert_eq!(t.pivot, Vec3::new(position.x, position.y, half + position.z));
    }

    /// 0x007B3A9D: only the head's preset ends in `SetModelParts3And4Flag(false)`.
    #[test]
    fn update_camera_0x007b38a0_hides_the_weapons_in_the_head_preset_only() {
        let mut stage = doll();
        assert!(!stage.hides_weapons());
        stage.preset = HEAD_PRESET;
        assert!(stage.hides_weapons());
    }

    /// 0x007B3FCC: in mode 1 the field of view is set at once, 45 degrees in character creation, on the first call and on
    /// a later one alike (the later one blends the place, not the view).
    #[test]
    fn update_camera_0x007b38a0_sets_the_field_of_view_at_once_on_every_call() {
        let mut cam = PaperdollCamera::default();
        cam.rig.fov = 10.0;
        cam.set_camera_target(target_of(mark(), 0, None).unwrap());
        assert_eq!(cam.rig.fov, FOV);
        cam.rig.fov = 10.0;
        cam.set_camera_target(target_of(mark(), 1, Some(Vec3::new(1.0, 2.0, 2.4))).unwrap());
        assert_eq!(cam.rig.fov, FOV, "set at once, not blended");
    }

    /// 0x007B3FD9..0x007B404D: the first call makes the target the current place and orientation and gives the rig both
    /// with 0 seconds; no blend is under way.
    #[test]
    fn update_camera_0x007b38a0_first_call_puts_the_camera_at_its_target() {
        let mut cam = PaperdollCamera::default();
        let body = target_of(mark(), 0, None).unwrap();
        cam.set_camera_target(body);
        assert_eq!(cam.view().0, body.place);
        assert!(cam.rig.orientation.dot(body.orientation).abs() > 1.0 - 1e-6);
        assert!(!cam.blending());
    }

    /// 0x007B4057: a later call begins the blend at 0 seconds (+0x1C0 = 1, +0x1C8 = 0) and leaves the camera where it is.
    #[test]
    fn update_camera_0x007b38a0_later_call_begins_the_blend_from_where_the_camera_is() {
        let mut cam = PaperdollCamera::default();
        let body = target_of(mark(), 0, None).unwrap();
        cam.set_camera_target(body);
        let head = target_of(mark(), 1, Some(Vec3::new(1.0, 2.0, 2.4))).unwrap();
        cam.set_camera_target(head);
        assert!(cam.blending());
        assert_eq!(cam.view().0, body.place);
        assert!(cam.rig.orientation.dot(body.orientation).abs() > 1.0 - 1e-6);
        // 0 seconds elapsed: the first step's fraction is dt over the blend's seconds.
        cam.update(1.0);
        assert!(near(
            cam.view().0,
            body.place.lerp(head.place, 1.0 / BLEND_SECONDS),
            1e-5
        ));
    }

    /// 0x007B38A0, the head's branch: the camera's x and y start from the paperdoll's own place (+0x130 copied to +0x180);
    /// only its height is the head's. A head off the figure's mark moves the pivot, not the camera across the floor.
    #[test]
    fn the_head_presets_camera_keeps_the_paperdolls_own_x_and_y() {
        let over = target_of(mark(), 1, Some(Vec3::new(1.0, 2.0, 2.4))).unwrap();
        let aside = target_of(mark(), 1, Some(Vec3::new(1.3, 1.8, 2.4))).unwrap();
        assert_eq!(aside.place, over.place);
        assert_eq!(aside.pivot, Vec3::new(1.3, 1.8, 2.4));
    }

    /// 0x007B38A0: the head's branch leaves at once with no creature, after the pitch is set back; the body's needs none
    /// in character creation.
    #[test]
    fn the_head_preset_with_no_creature_leaves_the_camera_as_it_was() {
        let mut stage = doll();
        assert!(stage.update_camera(None), "the body's preset needs no creature");
        let before = stage.camera.view();
        stage.preset = 1;
        stage.camera.pitch = 5.0;
        assert!(!stage.update_camera(None));
        assert_eq!(stage.camera.view(), before);
        assert!(!stage.camera.blending());
        assert_eq!(stage.camera.pitch, PITCH);
    }

    #[test]
    fn the_first_camera_is_put_at_once_and_a_later_one_blends_from_the_current_place() {
        let mut cam = PaperdollCamera::default();
        let body = target_of(mark(), 0, None).unwrap();
        cam.set_camera_target(body);
        assert_eq!(cam.view().0, body.place);
        assert!((cam.rig.fov - FOV).abs() < 1e-6);
        let head = target_of(mark(), 1, Some(Vec3::new(1.0, 2.0, 2.4))).unwrap();
        cam.set_camera_target(head);
        assert_eq!(cam.view().0, body.place, "a new preset leaves the camera where it is");
        // Update 0x007B4BB0: the first step's fraction is dt / 4, from the current place.
        cam.update(1.0);
        let expect = body.place.lerp(head.place, 0.25);
        assert!(near(cam.view().0, expect, 1e-5));
        // The next step lerps from there at 2 / 4: faster than a lerp from the start would be.
        cam.update(1.0);
        let expect = expect.lerp(head.place, 0.5);
        assert!(near(cam.view().0, expect, 1e-5));
        // Past 4 seconds it is the target and the blend is over.
        cam.update(2.5);
        assert_eq!(cam.view().0, head.place);
        assert!(cam.blending.is_none());
    }

    #[test]
    fn a_drag_ends_a_blend_and_pitches_the_head_view_within_its_limits() {
        let mut cam = PaperdollCamera::default();
        cam.set_camera_target(target_of(mark(), 0, None).unwrap());
        let head = target_of(mark(), 1, Some(Vec3::new(1.0, 2.0, 2.4))).unwrap();
        cam.set_camera_target(head);
        cam.update(1.0);
        // In the body preset a drag only ends the blend.
        let mut body = cam.clone();
        body.rotate(0, 5.0);
        assert!(body.blending.is_none());
        assert_eq!(body.view().0, head.place);
        cam.update(5.0);
        // In the head preset the pitch is clamped to -60..10 from -10: 20 degrees up asks 10, 60 down asks -50.
        cam.rotate(1, 20.0);
        assert!((cam.pitch - 10.0).abs() < 1e-4);
        cam.rotate(1, -100.0);
        assert!((cam.pitch + 60.0).abs() < 1e-4);
        // The camera turned about the head: its distance from it is as it was, and it looks 50 degrees further down.
        let (place, forward) = cam.view();
        assert!(((place - head.pivot).length() - (head.place - head.pivot).length()).abs() < 1e-3);
        assert!((forward.z - (-60f32).to_radians().sin()).abs() < 1e-3, "{forward:?}");
        // An UpdateCamera sets the pitch back.
        cam.set_camera_target(head);
        assert_eq!(cam.pitch, PITCH);
    }

    /// The constructor 0x007BFE10 draws the first wait as `Update` draws each later one: `rand() % 0x28` + 10 seconds
    /// (0x007C007B..0x007C00AE).
    #[test]
    fn the_first_twitch_waits_a_drawn_number_of_seconds_past_ten() {
        assert_eq!(Paperdoll::new(|| 43).twitch_in, 3.0 + 10.0, "43 % 40, and ten more");
        assert_eq!(Paperdoll::new(|| 39).twitch_in, 49.0);
    }

    /// 0x007B4BB0: the wait runs down outside the head's preset; spent, the row is drawn first (`rand() % 5 + 0x280`) and
    /// the wait second (`rand() % 0x28 + 10`), added to what is left of the old one.
    #[test]
    fn the_twitch_draws_its_row_and_then_its_wait_and_never_in_the_head_preset() {
        let mut stage = doll();
        stage.twitch_in = 1.0;
        let mut draws = [7u32, 43].into_iter();
        let mut rand = || draws.next().expect("two draws");
        assert_eq!(stage.twitch(0.25, &mut rand), None);
        assert_eq!(stage.twitch_in, 0.75);
        assert_eq!(stage.twitch(1.0, &mut rand), Some(0x280 + 2), "7 % 5");
        assert_eq!(stage.twitch_in, -0.25 + 3.0 + 10.0, "43 % 40, and ten more");
        // The head's preset: the wait stands still.
        stage.preset = 1;
        stage.twitch_in = 0.5;
        assert_eq!(stage.twitch(5.0, || panic!("no draw")), None);
        assert_eq!(stage.twitch_in, 0.5);
    }

    /// A camera whose blend from the whole body's preset to the head's has begun: the camera, and the two targets.
    fn blending_camera() -> (PaperdollCamera, Target, Target) {
        let mut cam = PaperdollCamera::default();
        let body = target_of(mark(), 0, None).unwrap();
        cam.set_camera_target(body);
        let head = target_of(mark(), 1, Some(Vec3::new(1.0, 2.0, 2.4))).unwrap();
        cam.set_camera_target(head);
        (cam, body, head)
    }

    /// Only a shown screen with a paperdoll calls `Update`: creation's (0x007343C0 from 0x007193C0 and 0x00718033), the
    /// inventory's (scene 8, 0x0071800C) and the character record's (scene 0, 0x0071805A). The start menu, the game with
    /// no screen up and the book's other pages have no paperdoll to update.
    #[test]
    fn update_0x007b4bb0_runs_only_while_a_screen_with_a_paperdoll_is_up() {
        let tree = |front_end, screen| {
            let mut t = Tree {
                front_end,
                ..Tree::default()
            };
            t.full_screens.show_only(screen);
            t
        };
        assert!(update_runs(&tree(1, Screen::None)), "character creation");
        assert!(update_runs(&tree(2, Screen::Inventory)));
        assert!(update_runs(&tree(2, Screen::CharacterRecord)));
        assert!(!update_runs(&tree(0, Screen::None)), "the start menu");
        assert!(!update_runs(&tree(2, Screen::None)), "the game with no screen up");
        assert!(!update_runs(&tree(2, Screen::Journal)), "a page with no paperdoll");
        assert!(!update_runs(&tree(3, Screen::None)), "a new game's opening");
    }

    /// 0x007B4BC9: the wait (+0x1CC) loses `dt` in any camera mode but 1, where the FSUB is jumped over.
    #[test]
    fn update_0x007b4bb0_runs_the_wait_down_except_in_the_head_mode() {
        let mut stage = doll();
        stage.twitch_in = 8.0;
        assert_eq!(stage.twitch(0.5, || panic!("no draw")), None);
        assert_eq!(stage.twitch_in, 7.5);
        stage.preset = 1;
        assert_eq!(stage.twitch(0.5, || panic!("no draw")), None);
        assert_eq!(stage.twitch_in, 7.5);
    }

    /// 0x007B4BDF: `FLDZ; FCOMP wait; TEST AH, 1; JNZ` skips only where 0 is below the wait, so a wait of exactly 0
    /// fires, in the head's mode too (the test is of the wait alone), and any wait above 0 does not.
    #[test]
    fn update_0x007b4bb0_fires_the_twitch_at_a_wait_of_exactly_zero() {
        let mut stage = doll();
        stage.twitch_in = 0.5;
        assert!(stage.twitch(0.5, || 0).is_some(), "0.5 - 0.5 is 0: it fires");
        stage.twitch_in = 0.5;
        assert_eq!(stage.twitch(0.25, || panic!("no draw")), None, "0.25 left");
        stage.preset = 1;
        stage.twitch_in = 0.0;
        assert!(
            stage.twitch(1.0, || 0).is_some(),
            "a spent wait fires in the head's mode"
        );
    }

    /// 0x007B4BEC..0x007B4C00 then 0x007B4C37..0x007B4C57: the first draw is the row, `rand() % 5 + 0x280`, the second
    /// the wait's gain, `rand() % 0x28 + 10`.
    #[test]
    fn update_0x007b4bb0_draws_the_row_first_and_the_wait_second() {
        let mut stage = doll();
        stage.twitch_in = 0.0;
        let mut draws = [9u32, 85].into_iter();
        let row = stage.twitch(0.0, || draws.next().expect("two draws"));
        assert_eq!(row, Some(0x280 + 4), "9 % 5");
        assert_eq!(stage.twitch_in, 5.0 + 10.0, "85 % 40, and ten more");
        assert_eq!(draws.next(), None, "both draws taken");
        // The rows are 0x280 to 0x284, the gains 10 to 49 seconds.
        for draw in 0..80u32 {
            stage.twitch_in = 0.0;
            let row = stage.twitch(0.0, || draw).unwrap();
            assert!((0x280..=0x284).contains(&row));
            assert!((10.0..=49.0).contains(&stage.twitch_in));
        }
    }

    /// 0x007B4C5D: the gain is added to the wait as it stands (`FADD [ESI + 0x1CC]`), so what the wait overshot below 0
    /// comes off the next one.
    #[test]
    fn update_0x007b4bb0_adds_the_gain_to_what_is_left_of_the_wait() {
        let mut stage = doll();
        stage.twitch_in = 1.0;
        assert!(stage.twitch(3.0, || 0).is_some());
        assert_eq!(stage.twitch_in, -2.0 + 10.0);
    }

    /// 0x007B4C0D: with no creature only the play is jumped over; the row's draw is already taken and the wait's follows
    /// (0x007B4C37). The rule takes no creature: both draws happen on every twitch and the row is answered for whoever
    /// has a figure to play it.
    #[test]
    fn update_0x007b4bb0_takes_both_draws_whether_or_not_there_is_a_creature() {
        let mut stage = Paperdoll::new(|| 0);
        stage.twitch_in = 0.0;
        let mut taken = 0;
        let row = stage.twitch(0.0, || {
            taken += 1;
            3
        });
        assert_eq!(taken, 2);
        assert_eq!(row, Some(0x280 + 3));
        assert_eq!(stage.twitch_in, 3.0 + 10.0);
    }

    /// 0x007B4C94 and 0x007B4CB4: with no blend under way nothing moves; with one under way and the current place within
    /// 1e-6 squared of the target, the step is jumped over whole: the camera stays and the blend's flag stays set.
    #[test]
    fn update_0x007b4bb0_leaves_the_camera_with_no_blend_or_at_its_target() {
        let mut cam = PaperdollCamera::default();
        let body = target_of(mark(), 0, None).unwrap();
        cam.set_camera_target(body);
        cam.update(1.0);
        assert_eq!(cam.view().0, body.place);
        assert!(!cam.blending());
        // The same target again: a blend begins, with nowhere to go.
        cam.set_camera_target(body);
        cam.update(1.0);
        cam.update(10.0);
        assert_eq!(cam.view().0, body.place);
        assert!(cam.blending(), "the flag +0x1C0 is not cleared by an arrived camera");
    }

    /// 0x007B4CC8..0x007B4DCF: the seconds gain `dt` and are kept; up to 4 the place is lerped and the orientation slerped
    /// by elapsed / 4 from where they are, not from the blend's start, and the blend stays under way. At exactly 4
    /// seconds the fraction is 1 (the compare at 0x007B4CF3 takes the lerp where 4 is not below the seconds).
    #[test]
    fn update_0x007b4bb0_lerps_from_the_current_place_by_the_seconds_over_four() {
        let (mut cam, body, head) = blending_camera();
        cam.update(1.0);
        let first = body.place.lerp(head.place, 0.25);
        assert!(near(cam.view().0, first, 1e-5));
        assert!(cam.blending());
        // The seconds are kept: the next step is at 3 / 4, from the place the first step left.
        cam.update(2.0);
        let second = first.lerp(head.place, 0.75);
        assert!(near(cam.view().0, second, 1e-5));
        assert!(
            !near(cam.view().0, body.place.lerp(head.place, 0.75), 1e-3),
            "not from the start"
        );
        assert!(cam.blending());
        // 4 seconds exactly is still the lerp, at the fraction 1: at the target, the blend not yet ended.
        cam.update(1.0);
        assert!(near(cam.view().0, head.place, 1e-5));
        assert!(cam.blending());
    }

    /// 0x007B4CFC..0x007B4D3E: past 4 seconds the place and orientation are the target's (copied, not lerped), the flag
    /// +0x1C0 is cleared and the seconds zeroed; a later `Update` moves nothing.
    #[test]
    fn update_0x007b4bb0_snaps_to_the_target_past_four_seconds_and_ends_the_blend() {
        let (mut cam, _, head) = blending_camera();
        cam.update(4.5);
        assert_eq!(cam.view().0, head.place);
        assert!(cam.rig.orientation.dot(head.orientation).abs() > 1.0 - 1e-6);
        assert!(!cam.blending());
        cam.update(1.0);
        assert_eq!(cam.view().0, head.place);
        assert!(!cam.blending());
    }

    /// 0x007B4DE6 and 0x007B4E03 (0x007B4D57 for the snap): each step hands the rig the place and the orientation with 0
    /// seconds, so the rig holds them at once, with no blend of its own.
    #[test]
    fn update_0x007b4bb0_gives_the_rig_each_steps_place_and_orientation_at_once() {
        let (mut cam, body, head) = blending_camera();
        cam.update(2.0);
        let place = body.place.lerp(head.place, 0.5);
        let p = cam.rig.place;
        assert!(near(Vec3::new(p[0], p[1], p[2]), place, 1e-5));
        let turn = body.orientation.slerp(head.orientation, 0.5);
        assert!(cam.rig.orientation.dot(turn).abs() > 1.0 - 1e-6);
    }

    use std::cell::RefCell;
    use std::path::PathBuf;

    /// `UpdateCharacterPortrait` for a game whose folder is `folder`, an unnamed one named "Aeducan": what it answers,
    /// the folder after it and the directories it made.
    fn portrait(
        folder: Option<&str>,
        paper_creature: bool,
        portrait_renderer: bool,
        screenshot_paperdoll: bool,
        made: bool,
    ) -> (CharacterPortrait, Option<String>, Vec<PathBuf>) {
        let mut folder = folder.map(str::to_owned);
        let dirs = RefCell::new(Vec::new());
        let answer = update_character_portrait(
            &mut folder,
            Path::new("players"),
            || "Aeducan".to_owned(),
            |path| {
                dirs.borrow_mut().push(path.to_path_buf());
                made
            },
            paper_creature,
            portrait_renderer,
            screenshot_paperdoll,
        );
        (answer, folder, dirs.into_inner())
    }

    fn file(folder: &str, name: &str) -> PathBuf {
        ["players", folder, name].iter().collect()
    }

    /// UpdateCharacterPortrait 0x007B2AF0: CreateCharacterFolder (0x007B2B3E) comes before the paper creature's test
    /// (0x007B2B4F), so a paperdoll with no creature still has the folder made, and asks for no picture.
    #[test]
    fn update_character_portrait_0x007b2af0_makes_the_folder_with_no_paper_creature() {
        let (answer, folder, dirs) = portrait(None, false, true, true, true);
        assert_eq!(answer, CharacterPortrait::default());
        assert_eq!(folder.as_deref(), Some("Aeducan"));
        assert_eq!(dirs, [Path::new("players").join("Aeducan")]);
    }

    /// CreateCharacterFolder 0x00645FC0 from 0x007B2B3E: a game with no hero folder (+0x2C zero) is given an unused name
    /// (0x00645FFC), which stays the game's, and `<players><folder>` is made (0x0064608F).
    #[test]
    fn update_character_portrait_0x007b2af0_names_a_game_with_no_folder() {
        let (answer, folder, dirs) = portrait(None, true, true, true, true);
        assert_eq!(folder.as_deref(), Some("Aeducan"));
        assert_eq!(dirs, [Path::new("players").join("Aeducan")]);
        assert_eq!(
            answer.screenshot.map(|r| r.path),
            Some(file("Aeducan", "Aeducan.jpg")),
            "the pictures go in the folder just named"
        );
    }

    /// CreateCharacterFolder 0x00645FC0: a game that has its folder keeps the name (JNZ at 0x00645FF5, no new name asked
    /// for); the folder is made again and the pictures are named by it.
    #[test]
    fn update_character_portrait_0x007b2af0_keeps_a_folder_the_game_has() {
        let mut folder = Some("Cousland2".to_owned());
        let dirs = RefCell::new(Vec::new());
        let answer = update_character_portrait(
            &mut folder,
            Path::new("players"),
            || panic!("a named folder is not named again"),
            |path| {
                dirs.borrow_mut().push(path.to_path_buf());
                true
            },
            true,
            true,
            true,
        );
        assert_eq!(folder.as_deref(), Some("Cousland2"));
        assert_eq!(dirs.into_inner(), [Path::new("players").join("Cousland2")]);
        assert_eq!(
            answer.portrait.map(|r| r.path),
            Some(file("Cousland2", "Cousland2_portrait.png"))
        );
        assert_eq!(
            answer.screenshot.map(|r| r.path),
            Some(file("Cousland2", "Cousland2.jpg"))
        );
    }

    /// SavePortraitImage 0x007F3AB0 from 0x007B2B76: the paper creature's portrait renderer queues
    /// `<players><folder>\<folder>_portrait.png` (the suffix 0x00B21CA4) in format 3, PNG (0x007F3C5E).
    #[test]
    fn update_character_portrait_0x007b2af0_asks_the_portrait_as_a_png() {
        let (answer, ..) = portrait(Some("Tabris"), true, true, false, true);
        assert_eq!(
            answer.portrait,
            Some(Request {
                path: file("Tabris", &format!("Tabris{PORTRAIT_FILE_SUFFIX}.png")),
                format: ImageFormat::Png,
            })
        );
        assert_eq!(PORTRAIT_FILE_SUFFIX, "_portrait");
    }

    /// 0x007B2B63 taken: a paper creature with no portrait renderer has no portrait asked for, and the figure's picture
    /// is asked for all the same.
    #[test]
    fn update_character_portrait_0x007b2af0_no_portrait_renderer_asks_no_portrait() {
        let (answer, ..) = portrait(Some("Tabris"), true, false, true, true);
        assert_eq!(answer.portrait, None);
        assert!(answer.screenshot.is_some());
    }

    /// 0x007B2C94 to 0x007B2D22: the screenshot paperdoll's renderer queues `<players><folder>\<folder>.jpg`
    /// (0x00B06A64) in format 4, JPG (0x007B2CB7).
    #[test]
    fn update_character_portrait_0x007b2af0_asks_the_figure_as_a_jpg() {
        let (answer, ..) = portrait(Some("Mahariel"), true, false, true, true);
        assert_eq!(
            answer.screenshot,
            Some(Request {
                path: file("Mahariel", "Mahariel.jpg"),
                format: ImageFormat::Jpg,
            })
        );
    }

    /// 0x007B2C9B taken: with no screenshot paperdoll (+0x30C null) no `.jpg` is asked for, with a portrait or without.
    #[test]
    fn update_character_portrait_0x007b2af0_no_screenshot_paperdoll_asks_no_jpg() {
        for portrait_renderer in [false, true] {
            let (answer, ..) = portrait(Some("Mahariel"), true, portrait_renderer, false, true);
            assert_eq!(answer.screenshot, None);
            assert_eq!(answer.portrait.is_some(), portrait_renderer);
        }
    }

    /// 0x007B2B43: CreateCharacterFolder's answer is dropped, so a folder that could not be made changes nothing asked.
    #[test]
    fn update_character_portrait_0x007b2af0_asks_the_pictures_where_the_folder_was_not_made() {
        let (failed, ..) = portrait(Some("Amell"), true, true, true, false);
        let (made, ..) = portrait(Some("Amell"), true, true, true, true);
        assert!(failed.portrait.is_some() && failed.screenshot.is_some());
        assert_eq!(failed, made);
    }

    /// 0x007C01CB: with no paper creature (+0x5C null) the function leaves at once: no screenshot paperdoll, the
    /// counter as it was, no draw of `rand`.
    #[test]
    fn update_char_gen_screenshot_0x007c0190_does_nothing_with_no_paper_creature() {
        let mut doll = Paperdoll::new(|| 0);
        let (mut index, mut draws) = (7, 0);
        let asked = doll.update_char_gen_screenshot(false, &mut index, || {
            draws += 1;
            0
        });
        assert!(!asked);
        assert!(doll.screenshot.is_none());
        assert_eq!((index, draws), (7, 0));
    }

    /// 0x007C01D3 to 0x007C0255: the first call makes the screenshot paperdoll (+0x30C), its target named
    /// `CharGenScreenshot` and the counter's value in decimal, and raises the counter (0x007C022F).
    #[test]
    fn update_char_gen_screenshot_0x007c0190_first_call_makes_the_paperdoll_named_by_the_counter() {
        let mut doll = Paperdoll::new(|| 0);
        assert!(doll.screenshot.is_none(), "0x007C0141: none as constructed");
        let mut index = 12;
        assert!(doll.update_char_gen_screenshot(true, &mut index, || 0));
        let screenshot = doll.screenshot.as_ref().expect("made");
        assert_eq!(screenshot.target, "CharGenScreenshot12");
        assert_eq!(screenshot.target, format!("{CHAR_GEN_SCREENSHOT_NAME}12"));
        assert_eq!(index, 13);
    }

    /// 0x007C01D9: with the screenshot paperdoll made already the making is jumped over: the same one and its name
    /// are kept, the counter is not raised and `rand` is not drawn again.
    #[test]
    fn update_char_gen_screenshot_0x007c0190_later_calls_keep_the_one_paperdoll() {
        let mut doll = Paperdoll::new(|| 0);
        let (mut index, mut draws) = (0, 0);
        for _ in 0..3 {
            assert!(doll.update_char_gen_screenshot(true, &mut index, || {
                draws += 1;
                0
            }));
        }
        assert_eq!(doll.screenshot.as_ref().expect("made").target, "CharGenScreenshot0");
        assert_eq!((index, draws), (1, 1));
    }

    /// 0x007C021E to 0x007C022F: the counter is the function's static (0x00C38BE4), so another paperdoll's first
    /// screenshot takes the next count.
    #[test]
    fn update_char_gen_screenshot_0x007c0190_each_paperdoll_takes_the_next_count() {
        let mut index = 0;
        let names: Vec<String> = (0..3)
            .map(|_| {
                let mut doll = Paperdoll::new(|| 0);
                doll.update_char_gen_screenshot(true, &mut index, || 0);
                doll.screenshot.expect("made").target
            })
            .collect();
        assert_eq!(
            names,
            ["CharGenScreenshot0", "CharGenScreenshot1", "CharGenScreenshot2"]
        );
        assert_eq!(index, 3);
    }

    /// 0x007C030B: the second paperdoll is the constructor's (0x007BFE10): its figure at the origin turned 30 degrees,
    /// and one draw of `rand` for its twitch's wait (`rand() % 0x28` + 10 seconds).
    #[test]
    fn update_char_gen_screenshot_0x007c0190_constructs_the_second_paperdoll() {
        let mut doll = Paperdoll::new(|| 0);
        let (mut index, mut draws) = (0, 0);
        doll.update_char_gen_screenshot(true, &mut index, || {
            draws += 1;
            45
        });
        let second = &doll.screenshot.as_ref().expect("made").doll;
        assert_eq!(draws, 1);
        assert_eq!(second.position, Vec3::ZERO);
        assert_eq!(second.orientation, Quat::from_yaw_pitch_roll(30.0, 0.0, 0.0));
        assert_eq!(second.twitch_in, 15.0);
        assert!(second.screenshot.is_none(), "the second paperdoll has none of its own");
    }

    /// 0x007C0362 and 0x007C0453: the scene is not drawn each frame (+0x10 cleared) and each call puts its draw-once
    /// flag up (+0x11), so it is active (`IsActive` 0x00537F40) until drawn (`ClearDrawFlag` 0x00537F60), and a later
    /// call puts the flag up again.
    #[test]
    fn update_char_gen_screenshot_0x007c0190_draws_the_scene_once_a_call() {
        let mut doll = Paperdoll::new(|| 0);
        let mut index = 0;
        doll.update_char_gen_screenshot(true, &mut index, || 0);
        let screenshot = doll.screenshot.as_mut().expect("made");
        assert!(screenshot.is_active());
        screenshot.clear_draw_flag();
        assert!(!screenshot.is_active(), "+0x10 is clear: drawn once, not each frame");
        doll.update_char_gen_screenshot(true, &mut index, || 0);
        assert!(doll.screenshot.as_ref().expect("kept").is_active());
        // A call with no paper creature leaves the flag as it is.
        doll.screenshot.as_mut().expect("kept").clear_draw_flag();
        doll.update_char_gen_screenshot(false, &mut index, || 0);
        assert!(!doll.screenshot.as_ref().expect("kept").is_active());
    }

    /// 0x007C0275, 0x007C0270: the target is 0x100 across and 0x200 down; 0x007C034C to 0x007C0391: the renderer
    /// clears to four zeros; 0x007C0379: the scene's +0x8C is set.
    #[test]
    fn update_char_gen_screenshot_0x007c0190_target_is_256_by_512_cleared_transparent_keeping_alpha() {
        assert_eq!(CHAR_GEN_SCREENSHOT_SIZE, (256, 512));
        assert_eq!(CHAR_GEN_SCREENSHOT_CLEAR_COLOR, [0.0, 0.0, 0.0, 0.0]);
        assert!(std::hint::black_box(CHAR_GEN_SCREENSHOT_KEEPS_ALPHA));
    }

    /// `SetCreature` (0x007BC110 at 0x007C03FC) ends in `UpdateCamera(0)` (0x007BC5B1) on a paperdoll in mode 0: the
    /// whole-body target of creation's game mode from the origin, with no shift along the camera's x axis
    /// (`s_bodyShiftScale` is mode 1's alone), so the camera has the figure's x.
    #[test]
    fn update_char_gen_screenshot_0x007c0190_frames_the_figure_in_the_middle() {
        let mut doll = Paperdoll::new(|| 0);
        let mut index = 0;
        doll.update_char_gen_screenshot(true, &mut index, || 0);
        let camera = doll.screenshot.as_ref().expect("made").camera();
        let stage = target_of(Vec3::ZERO, 0, None).expect("preset 0 has a target");
        assert_eq!(camera.orientation, stage.orientation);
        assert_eq!(camera.pivot, stage.pivot);
        assert_eq!(camera.pivot, Vec3::new(0.0, 0.0, 0.95));
        // The stage's camera is this one shifted 0.7 m along the orientation's x axis.
        let unshifted = stage.place + stage.orientation.x_axis() * -0.7;
        assert!(camera.place.distance_squared(unshifted) < 1e-10);
        assert!(camera.place.x.abs() < 1e-5, "in the middle: {}", camera.place.x);
        assert!((stage.place.x.abs() - 0.7).abs() < 1e-5, "the stage's is 0.7 m aside");
    }

    /// `UpdateCharacterPortrait` (0x007B2AF0) tests +0x30C at 0x007B2C94: once this function has made the screenshot
    /// paperdoll the figure's `.jpg` is asked for, and not before.
    #[test]
    fn update_char_gen_screenshot_0x007c0190_gives_update_character_portrait_its_jpg() {
        let mut doll = Paperdoll::new(|| 0);
        let (before, ..) = portrait(Some("Tabris"), true, true, doll.screenshot.is_some(), true);
        assert_eq!(before.screenshot, None);
        let mut index = 0;
        doll.update_char_gen_screenshot(true, &mut index, || 0);
        let (after, ..) = portrait(Some("Tabris"), true, true, doll.screenshot.is_some(), true);
        assert_eq!(after.screenshot.expect("asked").format, ImageFormat::Jpg);
    }
}
