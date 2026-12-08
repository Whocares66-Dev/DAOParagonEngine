//! The paperdoll in its game-camera mode (`GUIPaperdoll` with +0x140 = 1: character creation's stage, where it drives
//! the game's camera over a real area rather than a scene of its own): the camera's two presets and its blend between
//! them, the drag's pitch, the figure's turn by the buttons and the drag, and its idle twitch. The app's ui/stage.rs
//! keeps the figure, the area, the bones and the systems.
//!
//! - The camera has two presets (`UpdateCamera` 0x007B38A0): 0, the whole body, and 1, the head
//!   (`Paperdoll.SetCameraPreset`). The first call puts it at its target; a later one begins the paperdoll's own blend,
//!   not the rig's eased one: `Update` (0x007B4BB0) moves the current place to the target each frame by `Vector3::Lerp`
//!   and `Quaternion::Slerp` at the fraction elapsed over the blend's seconds, from the current place, not the start,
//!   so the camera speeds up, and past those seconds it is the target. In the head preset the drag's second number
//!   pitches the camera about the head (0x007B2430).
//! - The figure's first turn is `Quaternion::FromYawPitchRoll` of its waypoint's orientation vector taken as degrees
//!   (Setup 0x007BB890, at 0x007BB9D6), so a waypoint turned 30 degrees, facing (-0.5, 0.866, 0), leaves the figure
//!   turned half a degree: it faces the camera. The buttons and the drag turn it from there, each by a quaternion
//!   multiplied on.

mod camera;
mod pictures;

pub use camera::{FOV, PITCH, PaperdollCamera, Target, target_of};
pub use pictures::{
    CHAR_GEN_SCREENSHOT_CLEAR_COLOR, CHAR_GEN_SCREENSHOT_KEEPS_ALPHA, CHAR_GEN_SCREENSHOT_SIZE, CharGenScreenshot,
    CharacterPortrait, update_character_portrait,
};

use self::camera::HEAD_PRESET;
use super::{full_screen::Screen, tree::Tree};
use crate::ai::ai_slice::SECONDS_PER_MS;
use crate::math::{Quat, Vec3};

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

/// Whether `GUIPaperdoll::Update` (0x007B4BB0) runs this frame: only a screen that is shown and has a paperdoll calls
/// it. Creation's does (`GUICharGen::UpdatePaperdoll` 0x007343C0, from `GameModeCharGen::Update` 0x007193C0 and, for
/// scene 1, `GameModeGUI::Update` at 0x00718033), and the book's two with a paperdoll do, the inventory (scene 8,
/// 0x0071800C) and the character record (scene 0, 0x0071805A), both through 0x0073BF60, each only while its scene's
/// shown byte (+0xBC) is set and its paperdoll is made. With no such screen up there is no paperdoll: no wait runs down
/// and `rand` is not drawn.
///
/// What `Update` does beside the twitch ([`Paperdoll::twitch`]) and the camera's blend ([`PaperdollCamera::update`]):
/// - The twitch played (slot +0xB0 at 0x007B4C35) and the creature's animation events dispatched (0x0069A600 at
///   0x007B4C82) are the app's: creation's figure is a creature of the world, which plays the row (ui/stage.rs) and
///   whose events the world's own pass dispatches. The book's figure is a still copy of the member's (ui/paperdoll.rs,
///   `copy_of`), with no animation of its own: its wait runs down and its draws are taken, as with no creature
///   (0x007B4C0D), but no twitch is played on it. Left: it needs an animated paper creature in the book's scene.
/// - In mode 1 the module's area is updated (`CCArea::Update` 0x0068AF30 at 0x007B4E20): the stage is the world's
///   current area, updated by the world's frame. The effects' and the levels of detail's updates (0x0079EE20,
///   0x00619060) are the app's frame too.
/// - The queue of paperdoll commands (+0x2DC, the front one run each frame by its slot +4 and removed once its byte +4
///   is clear, 0x007B4E4B on) is not kept: the app builds the figure again from the hero's look whenever it changes
///   ([`crate::game_modes::chargen::gui_paperdoll::command_apply_morph_execute`]), which comes to the queue's end
///   state.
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
fn button_turn(frame_ms: f32) -> f32 {
    (f64::from(frame_ms) * f64::from(TURN_SPEED) * SECONDS_PER_MS) as f32
}

/// The wait to a twitch from a draw of the C runtime's `rand`: the draw modulo [`TWITCH_WAIT_SPAN`], whole seconds, and
/// [`TWITCH_WAIT_LEAST`] more (the constructor 0x007BFE10 at 0x007C0082..0x007C009B, `Update` 0x007B4BB0 at
/// 0x007B4C57).
fn twitch_wait(draw: u32) -> f32 {
    (draw % TWITCH_WAIT_SPAN) as f32 + TWITCH_WAIT_LEAST
}

/// The paperdoll's first turn from its waypoint's (Setup 0x007BB890, at 0x007BB9D6): `Quaternion::FromYawPitchRoll`
/// (0x004EE200) of the waypoint's orientation vector (+0x130, +0x134, +0x138: its facing, the y axis of its turn),
/// taken as yaw, pitch and roll in degrees.
fn first_turn(waypoint: Vec3) -> Quat {
    Quat::from_yaw_pitch_roll(waypoint.x, waypoint.y, waypoint.z)
}

/// The appearance slots whose weapons `SetModelParts3And4Flag` (0x007B2D80) walks: from 3 (`MOV ESI,0x3` at 0x007B2DA7)
/// while below 5 (`CMP ESI,0x5` at 0x007B2DD9); `AnimBaseWield::GetWeapon` (0x00A66B40) gives none outside them.
const HIDDEN_SLOTS: std::ops::Range<i32> = 3..5;

/// `GUIPaperdoll::SetModelParts3And4Flag(false)` (0x007B2D80): the weapons wielded, given as their appearance slots,
/// that are hidden (the weapon model's slot +0xA0 called with 1 at 0x007B2DD4): those in slots 3 and 4, each on its
/// own; a slot with no weapon is passed over (0x007B2DBC) and the walk goes on. Its callers all pass false
/// (`UpdateCamera` pushes 0 at 0x007B3A66, `CommandApplyMorph::Execute` at 0x007C14B5): the weapons are shown again
/// only by the figure made anew.
pub fn set_model_parts_3_and_4_flag(slots: impl IntoIterator<Item = i32>) -> Vec<usize> {
    slots
        .into_iter()
        .enumerate()
        .filter(|(_, slot)| HIDDEN_SLOTS.contains(slot))
        .map(|(i, _)| i)
        .collect()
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

impl Paperdoll {
    /// `GUI::GUIPaperdoll::GUIPaperdoll` (0x007BFE10), made anew each time a screen with a paperdoll shows (creation,
    /// the inventory, the character record): the figure at the origin (+0x130, 0x007BFFA7) turned by
    /// `FromYawPitchRoll(`[`CONSTRUCTED_YAW`]`, 0, 0)` (+0x120, 0x007BFFA0), the whole body's preset (+0x144), the
    /// camera's pitch at [`PITCH`] (+0x164, 0x007BFFF5) and its first call due (+0x1C4 = 1, 0x007C0071). The wait to
    /// the first twitch is drawn as `Update` draws each later one: `rand() % 0x28` + 10 seconds (the C runtime's `rand`
    /// at 0x007C007B, stored to +0x1CC at 0x007C00AE). Creation's `Setup` then puts it at its waypoint
    /// ([`Self::opened`]). The buttons' speed it stores at +0x11C is [`TURN_SPEED`].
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
            camera: PaperdollCamera::with_initial_pitch(),
            recamera: true,
            reportrait: false,
            orientation: Quat::from_yaw_pitch_roll(CONSTRUCTED_YAW, 0.0, 0.0),
            position: Vec3::ZERO,
            twitch_in: twitch_wait(rand()),
            screenshot: None,
        }
    }

    /// The creation screen opens: the camera's first call again, due at once in the whole-body preset, and the figure
    /// at its waypoint (its place and orientation vector) where the area has one.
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
    /// the targets ([`target_of`]) and the camera put or its blend begun ([`PaperdollCamera::set_camera_target`]).
    /// False where the head's preset has no creature to take the head of: the exe leaves there, the camera as it was.
    pub fn update_camera(&mut self, head: Option<Vec3>) -> bool {
        self.camera.pitch = PITCH;
        let Some(target) = target_of(self.position, self.preset, head) else {
            return false;
        };
        self.camera.set_camera_target(target);
        true
    }

    /// Whether an `UpdateCamera` (0x007B38A0) that has run hides the figure's weapons: any preset but the whole body's
    /// ends in `SetModelParts3And4Flag(false)` (0x007B3A9D, the `preset == 0` test's else branch at 0x007B392C); the
    /// body's leaves them as they are.
    pub fn hides_weapons(&self) -> bool {
        self.preset != 0
    }

    /// `GUIPaperdoll::SetOrientation` (0x007B22A0): the figure's turn stored as it is given, its four floats copied
    /// with no normalizing (+0x120 to +0x12C, 0x007B22A4 to 0x007B22C4), then handed to the paper creature's model
    /// where there is a creature (`CCObject::GetModelObject` 0x006958D0, the model's slot +0x1C, 0x007B22EE). The app's
    /// figure is that model: it takes [`Self::orientation`] as it stands (ui/stage.rs, `turn_figure`).
    pub fn set_orientation(&mut self, orientation: Quat) {
        self.orientation = orientation;
    }

    /// The figure turned about the vertical by `degrees`: its orientation times `FromYawPitchRoll(degrees, 0, 0)`
    /// (`Quaternion::Multiply` 0x004CB640, as the three handlers call it), set by [`Self::set_orientation`] (each
    /// handler's call of 0x007B22A0).
    fn turn(&mut self, degrees: f32) {
        self.set_orientation(self.orientation * Quat::from_yaw_pitch_roll(degrees, 0.0, 0.0));
    }

    /// A `Paperdoll.*` message of the movies: the camera's preset, the figure turned by the buttons (a message each
    /// frame they are held, a frame's turn each) or by a drag. `frame_ms` is the frame's time in milliseconds, as the
    /// buttons' handlers read it (the graphics' +0x48). True where the message was one of them.
    pub fn message(&mut self, message: &str, frame_ms: f32) -> bool {
        let Some(rest) = message.strip_prefix("Paperdoll.") else {
            return false;
        };
        let (name, args) = rest.split_once(' ').unwrap_or((rest, ""));
        let mut numbers = args.split_whitespace().filter_map(|arg| arg.parse::<f32>().ok());
        match name {
            // HandleMessage_SetCameraPresetMessage (0x007B49B0) is `UpdateCamera(preset)` and nothing else.
            "SetCameraPreset" => {
                self.preset = numbers.next().unwrap_or(0.0) as u8;
                self.recamera = true;
            }
            // `RotatePaperdollLeftMessage` (0x007B2310) turns by the frame's time times the speed (+0x11C) times 0.001
            // about the vertical, `Right` (0x007B23A0) by the negation: the Left button is the positive turn.
            "RotatePaperdollLeft" => self.turn(button_turn(frame_ms)),
            "RotatePaperdollRight" => self.turn(button_turn(-frame_ms)),
            // The movies (inventory, character record and creation: `onMouseDrag`) send the mouse's change in x and
            // then in y, each already scaled; the engine turns the figure by the negation of the first about the
            // vertical, and the second is the camera's pitch change in degrees (0x007B2430 reads the message's floats
            // at +4 and +8).
            "RotatePaperdollCamera" => {
                self.turn(-numbers.next().unwrap_or(0.0));
                let pitch = numbers.next().unwrap_or(0.0);
                self.camera.rotate(self.preset, pitch);
            }
            // `HandleMessage_UpdatePortraitMessage` (0x007BC6C0) renders the paper creature's portrait again.
            "UpdatePortrait" => self.reportrait = true,
            _ => return false,
        }
        true
    }

    /// The idle twitch's share of `Update` (0x007B4BB0): the wait runs down by `dt` seconds in any preset but the
    /// head's; once it is spent a twitch is drawn, row 0x280 + `rand() % 5`, and then the next wait, `rand() % 0x28` +
    /// 10 seconds more. `rand` is the C runtime's. The row drawn is answered, for the figure to play (the exe plays it
    /// at speed 1 with the blend code -2.0, 0x007B4C16).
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

#[cfg(test)]
mod tests;
